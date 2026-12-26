//! Reads the files that wait in the index: each becomes segments the size the model handles well, each segment a
//! vector with its place in the file.
//!
//! Nothing long is squeezed into one point. A long file gets its start in the first pass, so that everything is
//! searchable soon, and the rest in a later pass.

use crate::kinds::{FileKind, Modality, SegmentKind};
use crate::readers::{images, media, office, pdf, Picture};
use crate::store::{FileRow, Segment, Store};
use crate::text;
use anyhow::{anyhow, bail, Result};
use serde_json::{Map, Value};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

/// What turns text, pictures and sound into vectors.
pub trait Embed {
    /// One vector per text, in order. Texts arrive with their prompt.
    fn texts(&mut self, texts: &[String]) -> Result<Vec<Vec<f32>>>;
    /// `budget`: how many soft tokens the picture may fill (70, 140, 280, 560 or 1120).
    fn image(&mut self, picture: &Picture, budget: usize) -> Result<Vec<f32>>;
    /// Mono samples at 16 kHz, 30 seconds at most.
    fn audio(&mut self, samples: &[f32]) -> Result<Vec<f32>>;
}

pub fn document_prompt(title: Option<&str>, text: &str) -> String {
    let title = title.filter(|t| !t.is_empty()).unwrap_or("none");
    format!("title: {title} | text: {text}")
}

pub fn query_prompt(text: &str) -> String {
    format!("task: search result | query: {text}")
}

/// A question that is looked at to find the sentence that answers it.
pub fn question_prompt(text: &str) -> String {
    format!("task: question answering | query: {text}")
}

/// Soft-token budgets: a screenshot's small text needs twice a photo's detail; a video has many frames.
pub const PHOTO_BUDGET: usize = 140;
pub const SCREENSHOT_BUDGET: usize = 280;
pub const PAGE_BUDGET: usize = 280;
pub const FRAME_BUDGET: usize = 70;

#[derive(Clone, Debug)]
pub struct Options {
    /// Read the text in pictures and scanned pages (Windows' OCR), for exact words.
    pub ocr: bool,
    /// Look at the text of each file for private data lying open (`exposed`).
    pub exposed: bool,
    /// How much of a long file the first pass reads.
    pub first_pages: usize,
    pub first_passages: usize,
    pub first_seconds: f64,
    /// Where the later pass stops.
    pub max_pages: usize,
    pub max_passages: usize,
    pub max_seconds: f64,
    /// A new video frame is kept when it differs this much from the last one kept.
    pub shot_change: f64,
    /// Files larger than this are first told apart by their size and their first and last bytes alone; only files
    /// that still look alike are read whole, later (see `confirm_copies`).
    pub full_hash_limit: u64,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            ocr: true,
            exposed: true,
            first_pages: 30,
            first_passages: 40,
            first_seconds: 30.0 * 60.0,
            max_pages: 5000,
            max_passages: 4000,
            max_seconds: 12.0 * 3600.0,
            shot_change: 0.06,
            full_hash_limit: 256 << 20,
        }
    }
}

#[derive(Clone, Debug, serde::Serialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Event {
    Started {
        total: usize,
    },
    File {
        path: String,
        kind: FileKind,
        done: usize,
        total: usize,
        seconds: f64,
        segments: usize,
    },
    Failed {
        path: String,
        error: String,
        done: usize,
        total: usize,
    },
    /// The first pass is over; long files now get their later parts.
    Deepening {
        total: usize,
    },
    /// Documents and pictures are left waiting: the process that reads them can't be started. Said once in a run.
    NoReader {
        reason: String,
    },
    Finished {
        indexed: usize,
        failed: usize,
        seconds: f64,
        stopped: bool,
        /// Why files were left waiting, when no reader could be started.
        no_reader: Option<String>,
    },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Summary {
    pub indexed: usize,
    pub failed: usize,
    pub stopped: bool,
    pub no_reader: Option<String>,
}

/// The run was told to end in the middle of a file. That is not the file's doing: it waits as it did before.
#[derive(Debug)]
struct Stopped;

impl std::fmt::Display for Stopped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("stopped")
    }
}

impl std::error::Error for Stopped {}

/// What reading (part of) a file gave.
struct Read {
    segments: Vec<Segment>,
    info: Map<String, Value>,
    /// `Some(progress)`: more is left for the later pass, from there.
    more: Option<i64>,
    /// The text of the file in the pieces `exposed::try_pieces` gives: looked at for private data. The reason when
    /// the text could not be had: not looked at is not clean.
    pieces: std::result::Result<Vec<String>, String>,
}

pub struct Indexer<'a, E: Embed> {
    pub store: &'a mut Store,
    pub embed: &'a mut E,
    pub options: Options,
    pub stop: &'a AtomicBool,
    /// While set, the indexer waits between files.
    pub pause: &'a AtomicBool,
}

fn file_title(path: &Path) -> String {
    path.file_stem().map(|s| s.to_string_lossy().replace(['_', '-'], " ")).unwrap_or_default()
}

use crate::store::{search_name, READING};

/// The whole file's fingerprint: 32 hex digits.
pub fn full_hash(path: &Path) -> Option<String> {
    let mut hasher = blake3::Hasher::new();
    let mut file = std::fs::File::open(path).ok()?;
    std::io::copy(&mut file, &mut hasher).ok()?;
    Some(hasher.finalize().to_hex()[..32].to_string())
}

/// A big file's first fingerprint: its size and its first and last bytes. It starts with "p", which no whole-file
/// fingerprint does, so the two never equal each other.
fn partial_hash(path: &Path, size: u64) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    let edge = (1u64 << 20).min(size / 4) as usize;
    let mut file = std::fs::File::open(path).ok()?;
    let mut hasher = blake3::Hasher::new();
    hasher.update(&size.to_le_bytes());
    let mut bytes = vec![0u8; edge];
    file.read_exact(&mut bytes).ok()?;
    hasher.update(&bytes);
    file.seek(SeekFrom::Start(size - edge as u64)).ok()?;
    file.read_exact(&mut bytes).ok()?;
    hasher.update(&bytes);
    Some(format!("p{}", &hasher.finalize().to_hex()[..31]))
}

/// Whether the file at `path` has the fingerprint that was stored of a file of this size.
pub(crate) fn has_hash(path: &Path, size: u64, stored: &str) -> bool {
    let now = if stored.starts_with('p') { partial_hash(path, size) } else { full_hash(path) };
    now.as_deref() == Some(stored)
}

fn content_hash(path: &Path, size: u64, limit: u64) -> Option<String> {
    if size > limit {
        partial_hash(path, size)
    } else {
        full_hash(path)
    }
}

/// Reads whole the big files that another file matches by size and by first and last bytes, so that only real copies
/// end up with the same fingerprint. A big file nothing else resembles is never read whole. Returns how many it read.
pub fn confirm_copies(store: &Store, stop: &AtomicBool) -> Result<usize> {
    let mut select = store.db.prepare(
        "SELECT id, path FROM files WHERE hash LIKE 'p%' AND hash IN
           (SELECT hash FROM files WHERE hash LIKE 'p%' GROUP BY hash, size HAVING COUNT(*) > 1)",
    )?;
    let candidates: Vec<(i64, String)> =
        select.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?.collect::<std::result::Result<_, _>>()?;
    drop(select);
    let mut read = 0;
    for (id, path) in candidates {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        // A file that can't be read now is no longer a candidate: it keeps its first fingerprint, with no match left.
        match full_hash(Path::new(&path)) {
            Some(hash) => {
                store.db.execute("UPDATE files SET hash = ? WHERE id = ?", rusqlite::params![hash, id])?;
                read += 1;
            }
            None => {
                store.db.execute("UPDATE files SET hash = NULL WHERE id = ?", [id])?;
            }
        }
    }
    Ok(read)
}

impl<'a, E: Embed> Indexer<'a, E> {
    fn halted(&self) -> bool {
        while self.pause.load(Ordering::Relaxed) && !self.stop.load(Ordering::Relaxed) {
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        self.stop.load(Ordering::Relaxed)
    }

    /// Reads every waiting file, then the later parts of long ones.
    pub fn run(&mut self, mut on_event: impl FnMut(Event)) -> Result<Summary> {
        let started = std::time::Instant::now();
        let mut summary = Summary::default();
        for (path, error) in self.store.settle_unfinished()? {
            summary.failed += 1;
            on_event(Event::Failed { path, error, done: 0, total: 0 });
        }
        let counts = self.store.counts()?;
        let total = counts.pending as usize;
        on_event(Event::Started { total });
        let mut done = 0;
        'first: loop {
            let batch = self.store.waiting("pending", 64)?;
            if batch.is_empty() {
                break;
            }
            for file in batch {
                if self.halted() {
                    summary.stopped = true;
                    break 'first;
                }
                done += 1;
                self.one(&file, false, done, total.max(done), &mut summary, &mut on_event)?;
            }
        }
        if !summary.stopped {
            let total = self.store.counts()?.partial as usize;
            if total > 0 {
                on_event(Event::Deepening { total });
            }
            let mut done = 0;
            'later: loop {
                let batch = self.store.waiting("partial", 16)?;
                if batch.is_empty() {
                    break;
                }
                for file in batch {
                    if self.halted() {
                        summary.stopped = true;
                        break 'later;
                    }
                    done += 1;
                    self.one(&file, true, done, total.max(done), &mut summary, &mut on_event)?;
                }
            }
        }
        if !summary.stopped {
            confirm_copies(self.store, self.stop)?;
        }
        on_event(Event::Finished {
            indexed: summary.indexed,
            failed: summary.failed,
            seconds: started.elapsed().as_secs_f64(),
            stopped: summary.stopped,
            no_reader: summary.no_reader.clone(),
        });
        Ok(summary)
    }

    fn one(
        &mut self, file: &FileRow, later: bool, done: usize, total: usize, summary: &mut Summary,
        on_event: &mut impl FnMut(Event),
    ) -> Result<()> {
        let started = std::time::Instant::now();
        let path = Path::new(&file.path);
        // What reads a file in this process (FFmpeg's output, the model) may end the process. The mark is made before
        // and taken away after, so a run that finds it knows which file it was.
        self.store.mark(READING, &[file.id])?;
        let read = self.read(file, later);
        self.store.unmark(READING, &[file.id])?;
        self.store.forgive(READING, file.id)?;
        match read {
            Err(error) if error.is::<Stopped>() => {}
            Err(error) if crate::readers::sandbox::is_no_reader(&error) => {
                self.store.put_off(file.id)?;
                if summary.no_reader.is_none() {
                    let reason = crate::readers::sandbox::why_no_reader(&error).unwrap_or_else(|| format!("{error:#}"));
                    summary.no_reader = Some(reason.clone());
                    on_event(Event::NoReader { reason });
                }
            }
            Err(_) if self.store.is_away(file.id)? => self.store.put_off(file.id)?,
            Ok(read) => {
                let hash = if later { None } else { content_hash(path, file.size, self.options.full_hash_limit) };
                let (state, progress) = match read.more {
                    Some(progress) => ("partial", progress),
                    None => ("done", 0),
                };
                let mut info = file.info.clone();
                info.extend(read.info);
                let places = (self.options.exposed && !later)
                    .then(|| read.pieces.as_ref().map(|pieces| crate::exposed::scan_pieces(pieces)));
                self.store.save(
                    file.id,
                    &search_name(path),
                    &read.segments,
                    &info,
                    state,
                    progress,
                    hash.as_deref(),
                    !later,
                )?;
                match places {
                    Some(Ok(places)) => {
                        crate::exposed::set(&self.store.db, file.id, &file.path, file.size, file.modified, &places)?
                    }
                    Some(Err(why)) => {
                        crate::exposed::set_unknown(&self.store.db, file.id, file.size, file.modified, why)?
                    }
                    None => {}
                }
                summary.indexed += 1;
                on_event(Event::File {
                    path: file.path.clone(),
                    kind: file.kind,
                    done,
                    total,
                    seconds: started.elapsed().as_secs_f64(),
                    segments: read.segments.len(),
                });
            }
            Err(error) => {
                let message = format!("{error:#}");
                if self.options.exposed && !later {
                    crate::exposed::set_unknown(&self.store.db, file.id, file.size, file.modified, &message)?;
                }
                if later {
                    self.store.give_up_rest(file.id, &message)?;
                } else {
                    self.store.fail(file.id, &message)?;
                }
                summary.failed += 1;
                on_event(Event::Failed { path: file.path.clone(), error: message, done, total });
            }
        }
        Ok(())
    }

    fn read(&mut self, file: &FileRow, later: bool) -> Result<Read> {
        let path = Path::new(&file.path);
        if !path.exists() {
            bail!("the file is gone");
        }
        let mut read = match file.kind {
            FileKind::Image | FileKind::Screenshot => self.picture(path, file.kind)?,
            FileKind::Pdf => self.pdf(path, file, later)?,
            FileKind::Doc => self.document(path, file, later)?,
            FileKind::Audio => self.audio(path, file, later)?,
            FileKind::Video => self.video(path, file, later)?,
        };
        if later {
            for segment in &mut read.segments {
                segment.late = true;
            }
        } else {
            read.segments.insert(0, Segment::new(SegmentKind::Name, Modality::None));
        }
        Ok(read)
    }

    /// The words Windows reads in the picture, or why they were not read.
    fn ocr_run(&self, picture: &Picture) -> std::result::Result<String, String> {
        if !self.options.ocr {
            return Err(crate::exposed::WORDS_NOT_READ.to_string());
        }
        #[cfg(windows)]
        {
            crate::readers::winrt::ocr(picture)
                .map_err(|error| format!("Windows could not read the words in the picture ({error})"))
        }
        #[cfg(not(windows))]
        {
            let _ = picture;
            Err(crate::exposed::WORDS_NOT_READ.to_string())
        }
    }

    /// Whether what was read is text (a stray "I" or "0" in a photo of a fence isn't).
    fn is_text(read: &str) -> bool {
        let letters = read.chars().filter(|c| c.is_alphanumeric()).count();
        letters >= 8 && read.split_whitespace().count() >= 2
    }

    fn ocr(&self, picture: &Picture) -> Option<String> {
        self.ocr_run(picture).ok().filter(|read| Self::is_text(read))
    }

    fn picture(&mut self, path: &Path, kind: FileKind) -> Result<Read> {
        let (picture, mut info, reader_words) = images::load_with_words(path, self.options.ocr)?;
        info.insert("width".into(), picture.width.into());
        info.insert("height".into(), picture.height.into());
        crate::insight::look(&picture, &mut info);
        let budget = if kind == FileKind::Screenshot { SCREENSHOT_BUDGET } else { PHOTO_BUDGET };
        let mut whole = Segment::new(SegmentKind::Image, Modality::Image);
        whole.vector = Some(self.embed.image(&picture, budget)?);
        let mut segments = vec![whole];
        // The reader process has read the words already when it was asked and did the reading; else they are read here.
        let looked_at = reader_words.unwrap_or_else(|| self.ocr_run(&picture));
        if let Some(read) = looked_at.as_ref().ok().filter(|read| Self::is_text(read)).cloned() {
            if kind == FileKind::Screenshot {
                segments[0].excerpt = Some(text::excerpt(&read, 200));
            }
            let mut words = Segment::new(SegmentKind::Ocr, Modality::None);
            words.excerpt = Some(text::excerpt(&read, 200));
            words.text = Some(read);
            segments.push(words);
        }
        // Every word Windows read is looked at, not only what was kept for searching.
        if let Ok(read) = &looked_at {
            info.insert("words".into(), if read.trim().is_empty() { "none" } else { "read" }.into());
        }
        let pieces = looked_at.map(|read| Some(read).filter(|read| !read.trim().is_empty()).into_iter().collect());
        Ok(Read { segments, info, more: None, pieces })
    }

    /// Embeds the texts of `segments` that have words (each with the document prompt), in batches.
    fn embed_texts(&mut self, title: &str, segments: &mut [Segment]) -> Result<()> {
        let wanted: Vec<usize> = segments
            .iter()
            .enumerate()
            .filter(|(_, s)| s.vector.is_none() && s.text.as_deref().is_some_and(text::has_words))
            .map(|(index, _)| index)
            .collect();
        for batch in wanted.chunks(16) {
            let prompts: Vec<String> = batch
                .iter()
                .map(|&index| document_prompt(Some(title), segments[index].text.as_deref().unwrap_or_default()))
                .collect();
            let vectors = self.embed.texts(&prompts)?;
            if vectors.len() != batch.len() {
                bail!("the model returned {} vectors for {} texts", vectors.len(), batch.len());
            }
            for (&index, vector) in batch.iter().zip(vectors) {
                segments[index].vector = Some(vector);
                segments[index].modality = Modality::Text;
            }
        }
        Ok(())
    }

    fn pdf(&mut self, path: &Path, file: &FileRow, later: bool) -> Result<Read> {
        use crate::readers::sandbox::{is_no_reader, is_unreadable};
        let texts = match pdf::page_texts(path) {
            // The reader had to be ended for this file, or there is none: it is not tried by any other means.
            Err(error) if is_unreadable(&error) || is_no_reader(&error) => return Err(error),
            other => other.unwrap_or_default(),
        };
        // Windows' PDF reader counts the pages of a PDF whose text could not be taken out; it runs in the reader process.
        #[cfg(windows)]
        let pages = match texts.len() {
            0 => match crate::readers::sandbox::render_pdf_pages(path, &[], 1280) {
                Ok(counted) => counted.pages,
                Err(error) if is_unreadable(&error) || is_no_reader(&error) => return Err(error),
                Err(_) => 0,
            },
            known => known,
        };
        #[cfg(not(windows))]
        let pages = texts.len();
        if pages == 0 {
            bail!("the PDF has no pages that can be read (it may need a password)");
        }
        let from = if later { file.progress.max(0) as usize } else { 0 };
        let until = if later { pages.min(self.options.max_pages) } else { pages.min(self.options.first_pages) };
        let title = file_title(path);
        let mut segments = Vec::new();
        // Why pages that are pictures could not be drawn: the rest of them is not tried then.
        #[cfg(windows)]
        let mut undrawn: Option<String> = None;
        // Pages that are pictures come from the reader a few at a time.
        #[cfg(windows)]
        let mut pictures: std::collections::HashMap<usize, (Picture, Option<crate::readers::sandbox::Words>)> =
            std::collections::HashMap::new();
        for page in from..until {
            if self.stop.load(Ordering::Relaxed) {
                return Err(Stopped.into());
            }
            let page_text = texts.get(page).map(String::as_str).unwrap_or_default();
            if pdf::has_text(page_text) {
                for (_, passage) in text::passages(page_text, text::PASSAGE) {
                    let mut segment = Segment::new(SegmentKind::Page, Modality::Text);
                    segment.loc = Some((page + 1) as f64);
                    segment.excerpt = Some(text::excerpt(&passage, 200));
                    segment.text = Some(passage);
                    segments.push(segment);
                }
                continue;
            }
            // Little or no text: a scan, a drawing, a slide. The page is read as a picture.
            #[cfg(windows)]
            if undrawn.is_none() && !pictures.contains_key(&page) {
                pictures.clear();
                let wanted: Vec<(usize, bool)> = (page..until)
                    .filter(|at| !texts.get(*at).is_some_and(|text| pdf::has_text(text)))
                    .take(12)
                    .map(|at| (at, self.options.ocr && texts.get(at).is_none_or(|text| text.trim().is_empty())))
                    .collect();
                match crate::readers::sandbox::render_pdf_pages(path, &wanted, 1280) {
                    Ok(rendered) => pictures.extend(rendered.done.into_iter().map(|(at, p, w)| (at, (p, w)))),
                    Err(error) if is_no_reader(&error) => return Err(error),
                    // The words the file gave stay, even when its pages can't be drawn; with no words at all there is
                    // nothing to keep.
                    Err(error) if is_unreadable(&error) && !texts.iter().any(|text| pdf::has_text(text)) => {
                        return Err(error);
                    }
                    Err(error) => {
                        undrawn = Some(format!("{error:#}"));
                        pictures.clear();
                    }
                }
            }
            #[cfg(windows)]
            if let Some((picture, reader_words)) = pictures.remove(&page) {
                if media::is_blank(&media::signature(&picture)) {
                    continue;
                }
                let mut segment = Segment::new(SegmentKind::Page, Modality::Image);
                segment.loc = Some((page + 1) as f64);
                segment.vector = Some(self.embed.image(&picture, PAGE_BUDGET)?);
                let words = if page_text.trim().is_empty() {
                    match reader_words {
                        Some(read) => read.ok().filter(|read| Self::is_text(read)),
                        None => self.ocr(&picture),
                    }
                } else {
                    Some(page_text.to_string())
                };
                if let Some(words) = words {
                    segment.excerpt = Some(text::excerpt(&words, 200));
                    segment.text = Some(words);
                }
                segments.push(segment);
                continue;
            }
            if !page_text.trim().is_empty() {
                let mut segment = Segment::new(SegmentKind::Page, Modality::Text);
                segment.loc = Some((page + 1) as f64);
                segment.excerpt = Some(text::excerpt(page_text, 200));
                segment.text = Some(page_text.to_string());
                segments.push(segment);
            }
        }
        self.embed_texts(&title, &mut segments)?;
        // A page read as a picture keeps its image vector; its words are for keyword search.
        let mut info = Map::new();
        info.insert("pages".into(), pages.into());
        let more = (!later && until < pages.min(self.options.max_pages)).then_some(until as i64);
        // Pages nobody saw may hold anything: such a file is not known to be clean.
        #[cfg(windows)]
        let pieces = match undrawn {
            None => Ok(texts),
            Some(why) => Err(format!("some of its pages are pictures that could not be drawn ({why})")),
        };
        #[cfg(not(windows))]
        let pieces = Ok(texts);
        Ok(Read { segments, info, more, pieces })
    }

    fn document(&mut self, path: &Path, file: &FileRow, later: bool) -> Result<Read> {
        let parts = office::read(path)?;
        let title = file_title(path);
        let mut passages: Vec<(Option<String>, String)> = Vec::new();
        for part in &parts {
            for (_, passage) in text::passages(&part.text, text::PASSAGE) {
                passages.push((part.label.clone(), passage));
            }
        }
        if passages.is_empty() {
            bail!("no text in the file");
        }
        let total = passages.len();
        let from = if later { (file.progress.max(0) as usize).min(total) } else { 0 };
        let until = if later { total.min(self.options.max_passages) } else { total.min(self.options.first_passages) };
        let mut segments = Vec::new();
        for (index, (label, passage)) in passages.into_iter().enumerate().skip(from).take(until.saturating_sub(from)) {
            let mut segment = Segment::new(SegmentKind::Chunk, Modality::Text);
            segment.loc = Some((index + 1) as f64);
            let shown = text::excerpt(&passage, 200);
            segment.excerpt = Some(match &label {
                Some(label) => format!("{label} · {shown}"),
                None => shown,
            });
            segment.text = Some(passage);
            segments.push(segment);
        }
        self.embed_texts(&title, &mut segments)?;
        for segment in &mut segments {
            if segment.vector.is_none() {
                segment.modality = Modality::None;
            }
        }
        let mut info = Map::new();
        info.insert("passages".into(), total.into());
        let more = (!later && until < total.min(self.options.max_passages)).then_some(until as i64);
        Ok(Read { segments, info, more, pieces: Ok(parts.into_iter().map(|part| part.text).collect()) })
    }

    /// The seconds a pass covers: (from, until).
    fn span(&self, file: &FileRow, duration: f64, later: bool) -> (f64, f64) {
        if later {
            (file.progress.max(0) as f64, duration.min(self.options.max_seconds))
        } else {
            (0.0, duration.min(self.options.first_seconds))
        }
    }

    fn sound(&mut self, path: &Path, from: f64, until: f64, duration: f64, segments: &mut Vec<Segment>) -> Result<()> {
        // Windows start every 25 s; one that would start in the overlap of the last pass is where this one begins.
        for (start, samples) in media::windows(path, from)? {
            if start >= until {
                break;
            }
            if self.stop.load(Ordering::Relaxed) {
                return Err(Stopped.into());
            }
            let mut segment = Segment::new(SegmentKind::Sound, Modality::Audio);
            segment.loc = Some(start);
            let end = start + samples.len() as f64 / media::SAMPLE_RATE as f64;
            segment.loc_end = Some(if duration > 0.0 { end.min(duration) } else { end });
            segment.vector = Some(self.embed.audio(&samples)?);
            segments.push(segment);
        }
        Ok(())
    }

    fn media_info(probe: &media::Probe) -> Map<String, Value> {
        let mut info = Map::new();
        info.insert("duration".into(), ((probe.duration * 10.0).round() / 10.0).into());
        if probe.has_video {
            info.insert("width".into(), probe.width.into());
            info.insert("height".into(), probe.height.into());
        }
        if let Some(title) = &probe.title {
            info.insert("title".into(), title.clone().into());
        }
        if let Some(artist) = &probe.artist {
            info.insert("artist".into(), artist.clone().into());
        }
        info
    }

    /// A song's title and artist, for keyword search.
    fn tags(probe: &media::Probe) -> Option<Segment> {
        let words: Vec<&str> = [probe.title.as_deref(), probe.artist.as_deref()].into_iter().flatten().collect();
        if words.is_empty() {
            return None;
        }
        let mut segment = Segment::new(SegmentKind::Ocr, Modality::None);
        segment.text = Some(words.join(" · "));
        Some(segment)
    }

    fn audio(&mut self, path: &Path, file: &FileRow, later: bool) -> Result<Read> {
        let probe = media::probe(path)?;
        if !probe.has_audio {
            bail!("no sound in the file");
        }
        let (from, until) = self.span(file, probe.duration.max(1.0), later);
        let mut segments = Vec::new();
        if !later {
            segments.extend(Self::tags(&probe));
        }
        self.sound(path, from, until, probe.duration, &mut segments)?;
        if segments.iter().all(|s| s.vector.is_none()) && !later {
            bail!("the recording is silent");
        }
        let more = (!later && until < probe.duration.min(self.options.max_seconds)).then_some(until as i64);
        Ok(Read {
            segments,
            info: Self::media_info(&probe),
            more,
            pieces: Err(crate::exposed::SPEECH_NOT_WRITTEN.to_string()),
        })
    }

    fn video(&mut self, path: &Path, file: &FileRow, later: bool) -> Result<Read> {
        let probe = media::probe(path)?;
        if !probe.has_video {
            // A recording in a video container.
            return self.audio(path, file, later);
        }
        let duration = probe.duration.max(1.0);
        let (from, until) = self.span(file, duration, later);
        let mut segments = Vec::new();
        if !later {
            segments.extend(Self::tags(&probe));
        }
        let mut last: Option<[u8; 256]> = None;
        for (second, frame) in media::frames(path, from)? {
            if second >= until {
                break;
            }
            if self.stop.load(Ordering::Relaxed) {
                return Err(Stopped.into());
            }
            let signature = media::signature(&frame);
            if media::is_blank(&signature) {
                continue;
            }
            if last.as_ref().is_some_and(|last| media::difference(last, &signature) < self.options.shot_change) {
                continue;
            }
            last = Some(signature);
            let mut segment = Segment::new(SegmentKind::Frame, Modality::Image);
            segment.loc = Some(second);
            segment.vector = Some(self.embed.image(&frame, FRAME_BUDGET)?);
            segments.push(segment);
        }
        if probe.has_audio {
            self.sound(path, from, until, probe.duration, &mut segments)?;
        }
        if segments.iter().all(|s| s.vector.is_none()) && !later {
            return Err(anyhow!("nothing to see or hear in the video"));
        }
        let more = (!later && until < duration.min(self.options.max_seconds)).then_some(until as i64);
        Ok(Read {
            segments,
            info: Self::media_info(&probe),
            more,
            pieces: Err(crate::exposed::SPEECH_NOT_WRITTEN.to_string()),
        })
    }
}

/// An embedder for tests: every word is its own random direction, and a text is the sum of its words', so texts
/// that share words are close and unrelated ones spread as real embeddings do. Pictures are told apart by their
/// average colour, sound by its loudness.
pub struct FakeEmbed;

impl FakeEmbed {
    pub fn vector(words: &str) -> Vec<f32> {
        let mut vector = vec![0f32; crate::store::DIMENSION];
        for word in text::fold(words).split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 2) {
            let mut bytes = vec![0u8; crate::store::DIMENSION];
            blake3::Hasher::new().update(word.as_bytes()).finalize_xof().fill(&mut bytes);
            for (value, byte) in vector.iter_mut().zip(bytes) {
                *value += byte as f32 / 127.5 - 1.0;
            }
        }
        normalize(vector)
    }
}

pub fn normalize(mut vector: Vec<f32>) -> Vec<f32> {
    let length = vector.iter().map(|v| (v * v) as f64).sum::<f64>().sqrt() as f32;
    if length > 0.0 {
        for value in &mut vector {
            *value /= length;
        }
    }
    vector
}

impl Embed for FakeEmbed {
    fn texts(&mut self, texts: &[String]) -> Result<Vec<Vec<f32>>> {
        Ok(texts
            .iter()
            .map(|text| {
                // The prompt's own words are the same for every text.
                let body = text
                    .rsplit_once(" | text: ")
                    .or_else(|| text.rsplit_once(" | query: "))
                    .map_or(text.as_str(), |p| p.1);
                Self::vector(body)
            })
            .collect())
    }

    fn image(&mut self, picture: &Picture, _budget: usize) -> Result<Vec<f32>> {
        let mut sums = [0f64; 3];
        for pixel in picture.rgb.as_chunks::<3>().0 {
            for channel in 0..3 {
                sums[channel] += pixel[channel] as f64;
            }
        }
        let mut vector = vec![0f32; crate::store::DIMENSION];
        for channel in 0..3 {
            vector[channel] = (sums[channel] / (picture.rgb.len() / 3).max(1) as f64 / 255.0) as f32 + 0.01;
        }
        Ok(normalize(vector))
    }

    fn audio(&mut self, samples: &[f32]) -> Result<Vec<f32>> {
        let mut vector = vec![0f32; crate::store::DIMENSION];
        vector[10] = 1.0;
        vector[11] = samples.iter().map(|s| s.abs()).sum::<f32>() / samples.len().max(1) as f32;
        Ok(normalize(vector))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crawler::{crawl, Root};
    use crate::rules::Custom;
    use std::fs;

    fn indexed(folder: &Path, options: Options) -> (Store, Summary, Vec<Event>) {
        let mut store = Store::open(&folder.join("index.db")).unwrap();
        let roots = vec![Root { path: folder.join("files"), exclude: vec![] }];
        let found = crawl(&roots, &Custom::default(), &AtomicBool::new(false));
        store.reconcile(&[folder.join("files")], &found.files).unwrap();
        let (stop, pause) = (AtomicBool::new(false), AtomicBool::new(false));
        let mut events = Vec::new();
        let summary = {
            let mut embed = FakeEmbed;
            let mut indexer = Indexer { store: &mut store, embed: &mut embed, options, stop: &stop, pause: &pause };
            indexer.run(|event| events.push(event)).unwrap()
        };
        (store, summary, events)
    }

    /// Resting while a run is under way (the pause the window asks for) and being stopped in the middle must leave the
    /// index whole, and a later run must end with exactly what an undisturbed run ends with.
    #[test]
    fn resting_and_stopping_in_the_middle_lose_nothing() {
        let make = |folder: &Path| {
            let files = folder.join("files");
            fs::create_dir_all(&files).unwrap();
            for n in 0..60 {
                fs::write(
                    files.join(format!("note-{n:02}.txt")),
                    format!("Note {n}: the invoice number is {} and it is due soon. ", n * 7919).repeat(6),
                )
                .unwrap();
            }
        };
        let list = |store: &Store| -> Vec<(String, i64)> {
            let mut statement = store.db.prepare("SELECT f.path, COUNT(s.id) FROM files f LEFT JOIN segments s ON s.file = f.id GROUP BY f.id ORDER BY f.path").unwrap();
            statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?))).unwrap().map(|row| row.unwrap()).collect()
        };
        let clean = tempfile::tempdir().unwrap();
        make(clean.path());
        let (clean_store, _, _) = indexed(clean.path(), Options { ocr: false, ..Default::default() });
        let wanted: Vec<i64> = list(&clean_store).iter().map(|(_, n)| *n).collect();
        assert_eq!(wanted.len(), 60);

        let folder = tempfile::tempdir().unwrap();
        make(folder.path());
        let mut store = Store::open(&folder.path().join("index.db")).unwrap();
        let roots = vec![Root { path: folder.path().join("files"), exclude: vec![] }];
        let found = crawl(&roots, &Custom::default(), &AtomicBool::new(false));
        store.reconcile(&[folder.path().join("files")], &found.files).unwrap();
        let (stop, pause) = (AtomicBool::new(false), AtomicBool::new(false));
        std::thread::scope(|scope| {
            scope.spawn(|| {
                // A game starts and ends three times; the last time the run is stopped while it rests.
                for round in 0..3 {
                    std::thread::sleep(std::time::Duration::from_millis(30));
                    pause.store(true, Ordering::Relaxed);
                    std::thread::sleep(std::time::Duration::from_millis(300));
                    if round == 2 {
                        stop.store(true, Ordering::Relaxed);
                    }
                    pause.store(false, Ordering::Relaxed);
                }
            });
            let mut embed = FakeEmbed;
            let mut indexer = Indexer {
                store: &mut store,
                embed: &mut embed,
                options: Options { ocr: false, ..Default::default() },
                stop: &stop,
                pause: &pause,
            };
            let _ = indexer.run(|_| {});
        });
        let check: String = store.db.query_row("PRAGMA integrity_check", [], |row| row.get(0)).unwrap();
        assert_eq!(check, "ok");
        // Whatever is marked done is whole: it has its segments.
        let done_without_segments: i64 = store.db.query_row("SELECT COUNT(*) FROM files f WHERE f.state = 'done' AND NOT EXISTS (SELECT 1 FROM segments s WHERE s.file = f.id)", [], |row| row.get(0)).unwrap();
        assert_eq!(done_without_segments, 0);
        let (stop, pause) = (AtomicBool::new(false), AtomicBool::new(false));
        let mut embed = FakeEmbed;
        let mut indexer = Indexer {
            store: &mut store,
            embed: &mut embed,
            options: Options { ocr: false, ..Default::default() },
            stop: &stop,
            pause: &pause,
        };
        let summary = indexer.run(|_| {}).unwrap();
        assert!(!summary.stopped);
        assert_eq!(list(&store).iter().map(|(_, n)| *n).collect::<Vec<_>>(), wanted);
    }

    #[test]
    fn documents_and_pictures_become_segments() {
        let folder = tempfile::tempdir().unwrap();
        let files = folder.path().join("files");
        fs::create_dir_all(&files).unwrap();
        fs::write(files.join("lease.txt"), "The lease allows pets with a deposit of two hundred dollars. ".repeat(4))
            .unwrap();
        fs::write(files.join("numbers.csv"), "1,2,3,4\n".repeat(200)).unwrap();
        fs::write(files.join("broken.docx"), "not a zip").unwrap();
        image::RgbImage::from_fn(200, 200, |x, y| {
            image::Rgb([(x * 7919 % 251) as u8, (y * 104729 % 241) as u8, ((x * y) % 239) as u8])
        })
        .save(files.join("beach.png"))
        .unwrap();
        let options = Options { ocr: false, ..Default::default() };
        let (store, summary, events) = indexed(folder.path(), options);
        assert_eq!(summary, Summary { indexed: 3, failed: 1, ..Summary::default() });
        assert!(matches!(events.first(), Some(Event::Started { total: 4 })));
        assert!(matches!(events.last(), Some(Event::Finished { indexed: 3, failed: 1, .. })));
        let counts = store.counts().unwrap();
        assert_eq!((counts.pending, counts.failed), (0, 1));
        // lease: name + 1 passage with a vector; numbers: name + passage without one; beach: name + image.
        assert_eq!(counts.vectors, 2);
        let found: i64 =
            store.db.query_row("SELECT COUNT(*) FROM fts WHERE fts MATCH 'deposit'", [], |r| r.get(0)).unwrap();
        assert_eq!(found, 1);
        let by_name: i64 =
            store.db.query_row("SELECT COUNT(*) FROM fts WHERE fts MATCH 'name:beach'", [], |r| r.get(0)).unwrap();
        assert_eq!(by_name, 1);
        assert!(store.failures(5).unwrap()[0].0.ends_with("broken.docx"));
        let hashed: i64 =
            store.db.query_row("SELECT COUNT(*) FROM files WHERE hash IS NOT NULL", [], |r| r.get(0)).unwrap();
        assert_eq!(hashed, 3);
    }

    #[test]
    fn files_on_a_drive_that_was_unplugged_wait_until_it_is_back() {
        let folder = tempfile::tempdir().unwrap();
        let (drive, unplugged) = (folder.path().join("ổ đĩa"), folder.path().join("unplugged"));
        fs::create_dir_all(&drive).unwrap();
        for name in ["a.txt", "b.txt"] {
            fs::write(drive.join(name), "The ferry leaves the harbour at dawn. ".repeat(20)).unwrap();
        }
        let roots = [crate::crawler::Root { path: drive.clone(), exclude: vec![] }];
        let stop = AtomicBool::new(false);
        let seen = crate::crawler::crawl(&roots, &Default::default(), &stop).files;
        let mut store = Store::open(&folder.path().join("index.db")).unwrap();
        store.reconcile(std::slice::from_ref(&drive), &seen).unwrap();
        let read = |store: &mut Store| {
            let mut indexer = Indexer {
                store,
                embed: &mut FakeEmbed,
                options: Options { ocr: false, ..Default::default() },
                stop: &stop,
                pause: &AtomicBool::new(false),
            };
            indexer.run(|_| {}).unwrap()
        };
        fs::rename(&drive, &unplugged).unwrap();
        assert_eq!(read(&mut store), Summary::default(), "a drive that is away is no fault of its files");
        fs::rename(&unplugged, &drive).unwrap();
        drop(store);
        let mut store = Store::open(&folder.path().join("index.db")).unwrap();
        fs::remove_file(drive.join("b.txt")).unwrap();
        assert_eq!(read(&mut store), Summary { indexed: 1, failed: 1, ..Summary::default() });
    }

    #[test]
    fn big_files_are_read_whole_only_when_another_looks_the_same() {
        let folder = tempfile::tempdir().unwrap();
        let files = folder.path().join("files");
        fs::create_dir_all(&files).unwrap();
        let text =
            |middle: &str| format!("{}{middle}{}", "start of the file. ".repeat(300), "end of the file. ".repeat(300));
        // Same size, same first and last bytes; a and b are the same file, c differs in the middle, d is alone.
        fs::write(files.join("a.txt"), text("the middle of it, here  ")).unwrap();
        fs::write(files.join("b.txt"), text("the middle of it, here  ")).unwrap();
        fs::write(files.join("c.txt"), text("the middle of it, there ")).unwrap();
        fs::write(files.join("d.txt"), "a different big file. ".repeat(500)).unwrap();
        fs::write(files.join("small.txt"), "tiny").unwrap();
        let options = Options { ocr: false, full_hash_limit: 1000, ..Default::default() };
        let (store, _, _) = indexed(folder.path(), options);
        let hash = |name: &str| -> Option<String> {
            store.db.query_row("SELECT hash FROM files WHERE path LIKE ?", [format!("%{name}")], |r| r.get(0)).unwrap()
        };
        let (a, b, c, d) =
            (hash("a.txt").unwrap(), hash("b.txt").unwrap(), hash("c.txt").unwrap(), hash("d.txt").unwrap());
        assert_eq!(a, b);
        assert!(!a.starts_with('p') && a.len() == 32, "a copy is read whole: {a}");
        assert!(!c.starts_with('p') && c != a, "alike at the ends, different inside: {c}");
        assert!(d.starts_with('p'), "nothing looks like it, so it was never read whole: {d}");
        assert_eq!(hash("small.txt").unwrap().len(), 32);
    }

    #[test]
    fn long_documents_finish_in_a_later_pass() {
        let folder = tempfile::tempdir().unwrap();
        let files = folder.path().join("files");
        fs::create_dir_all(&files).unwrap();
        let paragraph = "Chapter notes about the harbour, the tide tables and the ferry that leaves at dawn. ";
        fs::write(files.join("book.txt"), paragraph.repeat(200)).unwrap();
        let options = Options { ocr: false, first_passages: 3, ..Default::default() };
        let (store, summary, events) = indexed(folder.path(), options);
        // Once in the first pass and once more for the rest.
        assert_eq!(summary.indexed, 2);
        assert!(events.iter().any(|e| matches!(e, Event::Deepening { total: 1 })));
        let (early, late): (i64, i64) = store
            .db
            .query_row("SELECT SUM(late = 0 AND kind = 'chunk'), SUM(late = 1) FROM segments", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        assert_eq!(early, 3);
        assert!(late >= 5);
        let total: i64 = store
            .db
            .query_row("SELECT COUNT(DISTINCT loc) FROM segments WHERE kind = 'chunk'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(total, early + late);
        assert_eq!(store.counts().unwrap().partial, 0);
    }

    #[test]
    fn stopping_leaves_the_rest_pending() {
        let folder = tempfile::tempdir().unwrap();
        let files = folder.path().join("files");
        fs::create_dir_all(&files).unwrap();
        for index in 0..5 {
            fs::write(
                files.join(format!("note {index}.txt")),
                "A note with enough words to be worth a vector, surely.",
            )
            .unwrap();
        }
        let mut store = Store::open(&folder.path().join("index.db")).unwrap();
        let found =
            crawl(&[Root { path: files.clone(), exclude: vec![] }], &Custom::default(), &AtomicBool::new(false));
        store.reconcile(&[files], &found.files).unwrap();
        let (stop, pause) = (AtomicBool::new(false), AtomicBool::new(false));
        let mut embed = FakeEmbed;
        let mut indexer =
            Indexer { store: &mut store, embed: &mut embed, options: Options::default(), stop: &stop, pause: &pause };
        let summary = indexer
            .run(|event| {
                if matches!(event, Event::File { done: 2, .. }) {
                    stop.store(true, Ordering::Relaxed);
                }
            })
            .unwrap();
        assert!(summary.stopped);
        assert_eq!(summary.indexed, 2);
        assert_eq!(store.counts().unwrap().pending, 3);
    }

    const CARD: &str = "4539 1488 0343 6467";

    fn with_a_card(folder: &Path) -> (Store, i64) {
        fs::create_dir_all(folder.join("files")).unwrap();
        fs::write(
            folder.join("files").join("bank.txt"),
            format!("Bank details.\nmy visa card: {CARD} exp 11/28\nThanks.\n"),
        )
        .unwrap();
        fs::write(folder.join("files").join("other.txt"), "Nothing private in here at all, only the weather.\n")
            .unwrap();
        let (store, _, _) = indexed(folder, Options { ocr: false, ..Default::default() });
        let id = store.db.query_row("SELECT id FROM exposed", [], |r| r.get(0)).unwrap();
        (store, id)
    }

    #[test]
    fn a_finding_has_no_value_and_the_value_is_read_again_from_the_file() {
        let folder = tempfile::tempdir().unwrap();
        let (store, id) = with_a_card(folder.path());
        let rows = crate::exposed::list(&store.db, false).unwrap();
        assert_eq!((rows.len(), rows[0].kind.as_str(), rows[0].line), (1, "card", 2));
        // Nothing the table holds is the number or a piece of it.
        let all: String = store
            .db
            .query_row("SELECT group_concat(kind || level || why || piece || start || len || line || size || mtime) FROM exposed", [], |r| r.get(0))
            .unwrap();
        assert!(!all.contains("4539") && !all.contains("6467") && !all.contains("0343"));
        assert_eq!(crate::exposed::reveal_finding(&store.db, id, false).unwrap(), Ok(CARD.to_string()));
    }

    #[test]
    fn a_file_that_changed_or_moved_shows_nothing_and_is_not_recycled() {
        let folder = tempfile::tempdir().unwrap();
        let (store, id) = with_a_card(folder.path());
        let path = folder.path().join("files").join("bank.txt");
        let recycled = std::cell::RefCell::new(Vec::new());
        let bin = |p: &Path| -> Result<()> {
            recycled.borrow_mut().push(p.to_path_buf());
            Ok(())
        };
        // Changed since it was looked at.
        let original = fs::read_to_string(&path).unwrap();
        fs::write(&path, format!("{original}One more line.\n")).unwrap();
        assert_eq!(crate::exposed::reveal_finding(&store.db, id, false).unwrap(), Err("changed"));
        assert_eq!(crate::exposed::recycle_finding(&store.db, id, &bin).unwrap(), Err("changed"));
        // Moved away.
        let moved = folder.path().join("files").join("moved.txt");
        fs::rename(&path, &moved).unwrap();
        assert_eq!(crate::exposed::reveal_finding(&store.db, id, false).unwrap(), Err("moved"));
        assert_eq!(crate::exposed::recycle_finding(&store.db, id, &bin).unwrap(), Err("moved"));
        // Another file put in its place.
        fs::write(&path, "A different file with the same name.\n").unwrap();
        assert_eq!(crate::exposed::recycle_finding(&store.db, id, &bin).unwrap(), Err("changed"));
        assert!(recycled.borrow().is_empty(), "nothing may be touched");
        assert!(moved.exists() && path.exists());
    }

    #[test]
    fn recycling_takes_exactly_the_one_file_and_only_while_it_is_unchanged() {
        let folder = tempfile::tempdir().unwrap();
        let (store, id) = with_a_card(folder.path());
        let seen = std::cell::RefCell::new(Vec::new());
        let bin = |p: &Path| -> Result<()> {
            seen.borrow_mut().push(p.to_path_buf());
            Ok(())
        };
        let done = crate::exposed::recycle_finding(&store.db, id, &bin).unwrap();
        assert_eq!(done, Ok(folder.path().join("files").join("bank.txt").to_string_lossy().into_owned()));
        assert_eq!(seen.borrow().len(), 1);
        assert!(folder.path().join("files").join("other.txt").exists());
    }

    #[test]
    fn a_place_without_a_bin_is_refused_and_the_file_stays_in_the_index() {
        let folder = tempfile::tempdir().unwrap();
        let (store, id) = with_a_card(folder.path());
        let bin = |_: &Path| -> Result<()> { Err(crate::recycle::NoRecycleBin.into()) };
        assert_eq!(crate::exposed::recycle_finding(&store.db, id, &bin).unwrap(), Err("no_bin"));
        assert!(folder.path().join("files").join("bank.txt").exists());
        // Any other failure is still a failure, not a refusal.
        let broken = |_: &Path| -> Result<()> { anyhow::bail!("the disk said no") };
        assert!(crate::exposed::recycle_finding(&store.db, id, &broken).is_err());
    }

    #[test]
    fn not_a_problem_is_remembered_while_the_file_is_the_same() {
        let folder = tempfile::tempdir().unwrap();
        let (mut store, id) = with_a_card(folder.path());
        crate::exposed::dismiss(&store.db, id, true).unwrap();
        assert_eq!(crate::exposed::counts(&store.db).unwrap(), (0, 0));
        // The file is looked at again, unchanged: still not a problem.
        let row: (i64, String, i64, f64) = store
            .db
            .query_row("SELECT id, path, size, mtime FROM files WHERE path LIKE '%bank.txt'", [], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
            })
            .unwrap();
        let places = crate::exposed::scan_pieces(&crate::exposed::pieces(Path::new(&row.1), FileKind::Doc, None));
        assert_eq!(places.len(), 1);
        crate::exposed::set(&store.db, row.0, &row.1, row.2 as u64, row.3, &places).unwrap();
        assert_eq!(crate::exposed::counts(&store.db).unwrap(), (0, 0));
        // The file changed (new size): it is looked at as new.
        crate::exposed::set(&store.db, row.0, &row.1, row.2 as u64 + 5, row.3, &places).unwrap();
        assert_eq!(crate::exposed::counts(&store.db).unwrap(), (1, 1));
        let _ = &mut store;
    }
}
