//! The index: one SQLite file with every file, its segments (each with a half-precision vector or none) and a keyword
//! index over names and text.

use crate::kinds::{FileKind, Modality, SegmentKind};
use crate::text;
use crate::vault::{self, Key};
use anyhow::{bail, Context, Result};
use rusqlite::{params, Connection, OpenFlags, OptionalExtension};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

pub const DIMENSION: usize = 768;

/// A vector as stored: 768 × float16, little endian (1.5 KB).
pub fn to_half(vector: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(vector.len() * 2);
    for &value in vector {
        out.extend_from_slice(&half::f16::from_f32(value).to_le_bytes());
    }
    out
}

pub fn from_half(bytes: &[u8]) -> Vec<f32> {
    bytes.as_chunks::<2>().0.iter().map(|pair| half::f16::from_le_bytes([pair[0], pair[1]]).to_f32()).collect()
}

/// What keyword search knows a file by: its name and the two folders above it.
pub fn search_name(path: &Path) -> String {
    let mut parts: Vec<String> = path
        .ancestors()
        .skip(1)
        .take(2)
        .filter_map(|p| p.file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .collect();
    parts.reverse();
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    // "IMG_2214.jpg" also as "IMG 2214 jpg", so that parts of a name match.
    let spaced = name.replace(['_', '-', '.'], " ");
    parts.push(name);
    parts.push(spaced);
    parts.join(" ")
}

/// A file as the crawler saw it.
#[derive(Clone, Debug, PartialEq)]
pub struct Seen {
    pub path: PathBuf,
    pub root: PathBuf,
    pub kind: FileKind,
    pub size: u64,
    /// Seconds since 1970.
    pub modified: f64,
}

/// One piece of a file, ready to store.
#[derive(Clone, Debug)]
pub struct Segment {
    pub kind: SegmentKind,
    pub modality: Modality,
    /// A PDF page (from 1), or seconds into a recording.
    pub loc: Option<f64>,
    pub loc_end: Option<f64>,
    /// What a result shows under the file's name.
    pub excerpt: Option<String>,
    /// The text keyword search matches, as written.
    pub text: Option<String>,
    pub vector: Option<Vec<f32>>,
    /// Added by the later pass over a long file: scored, but it doesn't set a query's scale.
    pub late: bool,
}

impl Segment {
    pub fn new(kind: SegmentKind, modality: Modality) -> Segment {
        Segment { kind, modality, loc: None, loc_end: None, excerpt: None, text: None, vector: None, late: false }
    }
}

#[derive(Clone, Debug)]
pub struct FileRow {
    pub id: i64,
    pub path: String,
    pub kind: FileKind,
    pub size: u64,
    pub modified: f64,
    pub state: String,
    pub progress: i64,
    pub info: serde_json::Map<String, serde_json::Value>,
}

#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct Counts {
    pub files: i64,
    pub pending: i64,
    pub partial: i64,
    pub failed: i64,
    pub segments: i64,
    pub vectors: i64,
    pub by_kind: Vec<(String, i64)>,
}

/// A connection to an index file, keyed before anything else is asked of it. Whatever SQLite keeps for the file besides
/// the file itself (the log, the rollback journal, spilled sort pages) is locked by the same key, and temporary tables
/// stay in memory.
pub(crate) fn connect(file: &Path, flags: OpenFlags, key: Option<&Key>) -> Result<Connection> {
    let db = Connection::open_with_flags(file, flags).with_context(|| format!("can't open {}", file.display()))?;
    if let Some(key) = key {
        // A wrong key is an answer, not an event: SQLCipher need not print it.
        db.execute_batch("PRAGMA cipher_log_level = NONE;").ok();
        db.execute_batch(&format!("PRAGMA key = \"{}\";", key.pragma()))?;
        db.pragma_update(None, "temp_store", "MEMORY")?;
    }
    Ok(db)
}

/// A helper that is told to end and can't wait for the file it is on takes its marks away, over a connection of its own:
/// what ended the run was the person, not the file.
pub fn leave_no_mark(file: &Path) -> Result<()> {
    let db = connect(file, OpenFlags::SQLITE_OPEN_READ_WRITE, vault::current().as_ref())?;
    db.busy_timeout(std::time::Duration::from_secs(1))?;
    let (pid, began) = crate::alive::me();
    db.execute("DELETE FROM marks WHERE pid = ? AND began = ?", [pid, began])?;
    Ok(())
}

pub struct Store {
    pub db: Connection,
    pub file: PathBuf,
}

/// How the words for the person begin when runs ended while they were reading a file.
pub const CRASHED_START: &str = "Effodio stopped while it was reading this file";
/// How often a run may end in the middle of a file before the file is left out. Once is no proof against it: the power
/// may have gone, or the person ended the program.
pub const STRIKES: i64 = 2;

/// What a helper can be busy with when it ends: the first reading of a file, the faces in it, what is said in it.
pub const READING: &str = "reading";
pub const FACES: &str = "faces";
pub const SPEECH: &str = "speech";

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS meta(key TEXT PRIMARY KEY, value TEXT);
CREATE TABLE IF NOT EXISTS files(
    id INTEGER PRIMARY KEY,
    path TEXT NOT NULL UNIQUE,
    root TEXT NOT NULL,
    kind TEXT NOT NULL,
    size INTEGER NOT NULL,
    mtime REAL NOT NULL,
    info TEXT NOT NULL DEFAULT '{}',
    state TEXT NOT NULL DEFAULT 'pending',
    progress INTEGER NOT NULL DEFAULT 0,
    error TEXT,
    hash TEXT,
    indexed_at REAL
);
CREATE INDEX IF NOT EXISTS files_state ON files(state);
CREATE INDEX IF NOT EXISTS files_hash ON files(hash);
CREATE INDEX IF NOT EXISTS files_alike ON files(size, mtime);
CREATE TABLE IF NOT EXISTS segments(
    id INTEGER PRIMARY KEY,
    file INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
    kind TEXT NOT NULL,
    modality TEXT NOT NULL,
    loc REAL,
    loc_end REAL,
    excerpt TEXT,
    late INTEGER NOT NULL DEFAULT 0,
    vec BLOB
);
CREATE INDEX IF NOT EXISTS segments_file ON segments(file);
CREATE VIRTUAL TABLE IF NOT EXISTS fts USING fts5(
    name, body, original UNINDEXED, tokenize = 'porter unicode61 remove_diacritics 2'
);
-- What a helper is busy with right now, signed with its process. A mark whose process is gone was left by a run that
-- ended in the middle of that file.
CREATE TABLE IF NOT EXISTS marks(
    what TEXT NOT NULL, file INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
    pid INTEGER NOT NULL, began INTEGER NOT NULL, PRIMARY KEY(what, file)
);
-- How often a run ended in the middle of a file, with the size and time the file had: a changed file starts anew.
CREATE TABLE IF NOT EXISTS strikes(
    what TEXT NOT NULL, file INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
    count INTEGER NOT NULL, size INTEGER NOT NULL, mtime REAL NOT NULL, PRIMARY KEY(what, file)
);
CREATE TABLE IF NOT EXISTS collections(
    id INTEGER PRIMARY KEY, name TEXT NOT NULL, query TEXT NOT NULL, created REAL NOT NULL
);
";

impl Store {
    /// Opens the index under the key this program holds (see `vault`); with none, as a plain file (tests, tools). A plain
    /// index met while a key is held is locked first (`lock::upgrade`).
    pub fn open(file: &Path) -> Result<Store> {
        Store::open_with(file, vault::current().as_ref())
    }

    pub fn open_with(file: &Path, key: Option<&Key>) -> Result<Store> {
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder).ok();
        }
        if let Some(key) = key {
            crate::lock::upgrade(file, key)?;
        }
        let db = connect(file, OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE, key)?;
        db.busy_timeout(std::time::Duration::from_secs(10))?;
        db.pragma_update(None, "journal_mode", "WAL")?;
        db.pragma_update(None, "synchronous", "NORMAL")?;
        db.pragma_update(None, "foreign_keys", "ON")?;
        db.execute_batch(SCHEMA)?;
        db.execute_batch(crate::exposed::SCHEMA)?;
        crate::exposed::migrate(&db)?;
        db.execute_batch(crate::due::SCHEMA)?;
        db.execute_batch(crate::assistants::SCHEMA)?;
        db.execute_batch("CREATE TEMP TABLE IF NOT EXISTS put_off(file INTEGER PRIMARY KEY)")?;
        Ok(Store { db, file: file.to_path_buf() })
    }

    pub fn open_read_only(file: &Path) -> Result<Store> {
        let key = vault::current();
        let db = connect(file, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX, key.as_ref())?;
        db.busy_timeout(std::time::Duration::from_secs(10))?;
        Ok(Store { db, file: file.to_path_buf() })
    }

    pub fn meta(&self, key: &str) -> Result<Option<String>> {
        Ok(self.db.query_row("SELECT value FROM meta WHERE key = ?", [key], |row| row.get(0)).optional()?)
    }

    pub fn set_meta(&self, key: &str, value: &str) -> Result<()> {
        self.db.execute(
            "INSERT INTO meta(key, value) VALUES(?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    /// Makes sure every vector in the index came from `source` (the model, its revision, the vector version). An
    /// index made by another one is emptied, so its files are read again. Returns whether it was.
    pub fn claim_vector_source(&self, source: &str) -> Result<bool> {
        self.claim_vector_source_with(source, usize::MAX)
    }

    /// As `claim_vector_source`; `crash_after` stops after that many steps, as a power cut would (for tests). All the
    /// steps are one transaction, so a stop in the middle changes nothing.
    fn claim_vector_source_with(&self, source: &str, crash_after: usize) -> Result<bool> {
        let current = self.meta("vector_source")?;
        if current.as_deref() == Some(source) {
            return Ok(false);
        }
        let emptied = current.is_some();
        let empty = [
            "DELETE FROM fts; DELETE FROM segments;",
            "UPDATE files SET state = 'pending', progress = 0, error = NULL, indexed_at = NULL;",
        ];
        let remember = "INSERT INTO meta(key, value) VALUES('vector_source', ?1) ON CONFLICT(key) DO UPDATE SET value = excluded.value";
        let transaction = self.db.unchecked_transaction()?;
        let mut done = 0;
        if emptied {
            for step in empty {
                if done >= crash_after {
                    bail!("stopped after {done} steps");
                }
                transaction.execute_batch(step)?;
                done += 1;
            }
        }
        if done >= crash_after {
            bail!("stopped after {done} steps");
        }
        transaction.execute(remember, [source])?;
        transaction.commit()?;
        Ok(emptied)
    }

    /// Records what the crawler saw: new files and changed ones become pending, and files of `roots` that are gone
    /// leave the index. Returns (added, changed, removed).
    pub fn reconcile(&mut self, roots: &[PathBuf], seen: &[Seen]) -> Result<(usize, usize, usize)> {
        let mut known: HashMap<String, (OldRow, String)> = {
            let mut select = self.db.prepare(&format!("SELECT {OLD_ROW}, root FROM files"))?;
            let rows = select.query_map([], |row| Ok((old_row(row)?, row.get::<_, String>(OLD_ROW_COLUMNS)?)))?;
            rows.map(|row| row.map(|(old, root)| (old.path.clone(), (old, root)))).collect::<rusqlite::Result<_>>()?
        };
        // Files at a path the index has not seen are new, or old ones that were moved.
        let (mut fresh, mut changed): (Vec<&Seen>, Vec<(i64, &Seen)>) = (Vec::new(), Vec::new());
        for file in seen {
            match known.remove(file.path.to_string_lossy().as_ref()) {
                None => fresh.push(file),
                Some((old, _)) if old.differs(file) => changed.push((old.id, file)),
                Some(_) => {}
            }
        }
        // What's left wasn't seen: gone, or its folder isn't searched any more. A root that couldn't be crawled this time
        // (an unplugged drive, a share that's offline, a folder that can't be listed) keeps its files.
        let away: HashSet<String> = roots
            .iter()
            .filter(|root| crate::crawler::is_away(root))
            .map(|root| root.to_string_lossy().into_owned())
            .collect();
        let gone: Vec<OldRow> =
            known.into_values().filter(|(_, root)| !away.contains(root)).map(|(old, _)| old).collect();
        // A file that is gone and a new one that are the same file moved keep the row with everything it holds (faces
        // named by hand, words read, vectors); only its place changes. In any doubt the old row goes and the new file is
        // read.
        let moves = pair_moves(&gone, &fresh);
        let transaction = self.db.transaction()?;
        for (id, file) in &changed {
            read_again(&transaction, *id, file)?;
        }
        let (added, removed) = settle_moves(&transaction, &gone, &fresh, &moves)?;
        transaction.commit()?;
        Ok((added, changed.len(), removed))
    }

    /// One file seen again (the watcher): pending when new or changed. Returns whether it needs indexing.
    pub fn touch(&mut self, file: &Seen) -> Result<bool> {
        let path = file.path.to_string_lossy().into_owned();
        let known: Option<(i64, i64, f64)> = self
            .db
            .query_row("SELECT id, size, mtime FROM files WHERE path = ?", [&path], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })
            .optional()?;
        match known {
            None => {
                self.db.execute(
                    "INSERT INTO files(path, root, kind, size, mtime) VALUES(?, ?, ?, ?, ?)",
                    params![path, file.root.to_string_lossy(), file.kind.as_str(), file.size as i64, file.modified],
                )?;
                Ok(true)
            }
            Some((id, size, mtime)) if size != file.size as i64 || (mtime - file.modified).abs() > 1.0 => {
                let transaction = self.db.transaction()?;
                delete_segments(&transaction, id)?;
                transaction.execute(
                    "UPDATE files SET size = ?, mtime = ?, state = 'pending', progress = 0, error = NULL, hash = NULL
                     WHERE id = ?",
                    params![file.size as i64, file.modified, id],
                )?;
                transaction.commit()?;
                Ok(true)
            }
            Some(_) => Ok(false),
        }
    }

    /// What the watcher gave together, one batch: paths that are gone (a file, or a folder with all it held), files the
    /// rules now leave out, and files seen. A gone row and a new file that are the same file moved keep the row, as in
    /// `reconcile`. A move that arrives in two rounds (the copy seen first, the original gone later) is the same: a
    /// forgotten row takes the place of the one row added after it that is alike and holds nothing by hand. Returns
    /// whether something is left to read.
    pub fn watched(&mut self, gone: &[PathBuf], left_out: &[PathBuf], seen: &[Seen]) -> Result<bool> {
        // A path told as gone and as seen in one batch is there: a program that saves by deleting and renaming.
        let given: HashSet<&Path> = seen.iter().map(|file| file.path.as_path()).collect();
        // The rows that lost their place: a gone path is a file or a folder, a left-out one a file. Only what is gone can
        // have moved; a file left out is still where it was.
        let (mut lost, mut dropped): (Vec<OldRow>, Vec<OldRow>) = (Vec::new(), Vec::new());
        let mut lost_ids: HashSet<i64> = HashSet::new();
        {
            let mut select = self.db.prepare(&format!(
                "SELECT {OLD_ROW} FROM files WHERE path = ?1 OR (?2 AND path LIKE ?3 ESCAPE '\\')"
            ))?;
            for (paths, folders, into) in [(gone, true, &mut lost), (left_out, false, &mut dropped)] {
                for path in paths {
                    let exact = path.to_string_lossy().into_owned();
                    let prefix = format!("{}%", like_escape(&format!("{exact}{}", std::path::MAIN_SEPARATOR)));
                    for row in select.query_map(params![exact, folders, prefix], old_row)? {
                        let row = row?;
                        if !given.contains(Path::new(&row.path)) && lost_ids.insert(row.id) {
                            into.push(row);
                        }
                    }
                }
            }
        }
        // Files seen: a known one is read again when it changed, a new one is a candidate for a moved row.
        let (mut fresh, mut changed): (Vec<&Seen>, Vec<(i64, &Seen)>) = (Vec::new(), Vec::new());
        {
            let mut select = self.db.prepare(&format!("SELECT {OLD_ROW} FROM files WHERE path = ?"))?;
            for file in seen {
                match select.query_row([file.path.to_string_lossy()], old_row).optional()? {
                    None => fresh.push(file),
                    Some(old) if old.differs(file) => changed.push((old.id, file)),
                    Some(_) => {}
                }
            }
        }
        let moves = pair_moves(&lost, &fresh);
        let later = self.told_before(&lost, &lost_ids, &fresh)?;
        let transaction = self.db.transaction()?;
        for (id, file) in &changed {
            read_again(&transaction, *id, file)?;
        }
        let mut places: HashSet<i64> = HashSet::new();
        for (id, (place, path, root)) in &later {
            delete_segments(&transaction, *place)?;
            transaction.execute("DELETE FROM files WHERE id = ?", [place])?;
            move_row(&transaction, *id, Path::new(path), Path::new(root))?;
            places.insert(*id);
        }
        lost.extend(dropped);
        lost.retain(|row| !places.contains(&row.id));
        let (added, _) = settle_moves(&transaction, &lost, &fresh, &moves)?;
        transaction.commit()?;
        Ok(added > 0 || !changed.is_empty())
    }

    /// Rows that are lost while the same file already has a newer row: the watcher told the new place first. Each takes
    /// the place of that row, unless another row is like them, or the newer one holds names given by hand. Returns, by
    /// lost row, the newer row with its path and root.
    fn told_before(
        &self, lost: &[OldRow], lost_ids: &HashSet<i64>, fresh: &[&Seen],
    ) -> Result<HashMap<i64, (i64, String, String)>> {
        let mut like: HashMap<Alike, usize> = HashMap::new();
        for row in lost {
            *like.entry(row.alike()).or_default() += 1;
        }
        let fresh: HashSet<Alike> = fresh.iter().map(|file| alike(file)).collect();
        let by_hand = table_exists(&self.db, "faces");
        let mut select = self
            .db
            .prepare("SELECT id, path, root FROM files WHERE size = ? AND mtime = ? AND kind = ? AND id != ?")?;
        let mut out = HashMap::new();
        let mut budget = BUDGET;
        for row in lost {
            if like[&row.alike()] != 1 || fresh.contains(&row.alike()) {
                continue;
            }
            let others: Vec<(i64, String, String)> = select
                .query_map(params![row.size, row.mtime, row.kind, row.id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                .collect::<rusqlite::Result<_>>()?;
            // One that was there before this row, or that is going too, makes it a doubt.
            let [(place, path, _)] = others.as_slice() else { continue };
            if *place < row.id || lost_ids.contains(place) || !row.is_now(Path::new(path), &mut budget) {
                continue;
            }
            let named = by_hand
                && self.db.query_row("SELECT COUNT(*) FROM faces WHERE file = ? AND fixed = 1", [place], |r| {
                    r.get::<_, i64>(0)
                })? > 0;
            if !named {
                out.extend(others.into_iter().map(|place| (row.id, place)));
            }
        }
        Ok(out)
    }

    /// A file that's gone (the watcher), or a whole folder (`path` as a prefix).
    pub fn forget(&mut self, path: &Path) -> Result<usize> {
        let exact = path.to_string_lossy().into_owned();
        let prefix = format!("{}%", like_escape(&format!("{exact}{}", std::path::MAIN_SEPARATOR)));
        let transaction = self.db.transaction()?;
        let ids: Vec<i64> = {
            let mut select = transaction.prepare("SELECT id FROM files WHERE path = ? OR path LIKE ? ESCAPE '\\'")?;
            let rows = select.query_map(params![exact, prefix], |row| row.get(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        for id in &ids {
            delete_segments(&transaction, *id)?;
            transaction.execute("DELETE FROM files WHERE id = ?", [id])?;
        }
        transaction.commit()?;
        Ok(ids.len())
    }

    /// One file leaves the index; nothing else, whatever else shares the start of its path.
    pub fn forget_file(&mut self, path: &Path) -> Result<bool> {
        let exact = path.to_string_lossy().into_owned();
        let transaction = self.db.transaction()?;
        let id: Option<i64> =
            transaction.query_row("SELECT id FROM files WHERE path = ?", [&exact], |row| row.get(0)).optional()?;
        if let Some(id) = id {
            delete_segments(&transaction, id)?;
            transaction.execute("DELETE FROM files WHERE id = ?", [id])?;
        }
        transaction.commit()?;
        Ok(id.is_some())
    }

    /// Files waiting to be read (`pending`), or long files waiting for their later pages (`partial`), smallest first
    /// within a kind so that the index fills quickly. A file a run ended on comes last, so that it holds up no other;
    /// one that was put off (`put_off`) is not given again by this connection.
    pub fn waiting(&self, state: &str, limit: usize) -> Result<Vec<FileRow>> {
        let mut select = self.db.prepare(
            "SELECT id, path, kind, size, mtime, state, progress, info FROM files
             WHERE state = ? AND id NOT IN (SELECT file FROM temp.put_off)
             ORDER BY id IN (SELECT file FROM strikes WHERE what = 'reading'),
                      CASE kind WHEN 'screenshot' THEN 0 WHEN 'image' THEN 1 WHEN 'doc' THEN 2 WHEN 'pdf' THEN 3
                                WHEN 'audio' THEN 4 ELSE 5 END, size LIMIT ?",
        )?;
        let rows = select.query_map(params![state, limit as i64], file_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn file(&self, id: i64) -> Result<Option<FileRow>> {
        Ok(self
            .db
            .query_row(
                "SELECT id, path, kind, size, mtime, state, progress, info FROM files WHERE id = ?",
                [id],
                file_row,
            )
            .optional()?)
    }

    pub fn file_by_path(&self, path: &str) -> Result<Option<FileRow>> {
        Ok(self
            .db
            .query_row(
                "SELECT id, path, kind, size, mtime, state, progress, info FROM files WHERE path = ?",
                [path],
                file_row,
            )
            .optional()?)
    }

    /// Stores a file's segments. `state`: `done`, or `partial` with `progress` (the last page or passage read) when
    /// a later pass has more to do. `replace` drops what the file had (a first pass); a later pass adds to it.
    #[allow(clippy::too_many_arguments)]
    pub fn save(
        &mut self, file: i64, name: &str, segments: &[Segment], info: &serde_json::Map<String, serde_json::Value>,
        state: &str, progress: i64, hash: Option<&str>, replace: bool,
    ) -> Result<()> {
        let transaction = self.db.transaction()?;
        if replace {
            delete_segments(&transaction, file)?;
        }
        {
            let mut insert = transaction.prepare(
                "INSERT INTO segments(file, kind, modality, loc, loc_end, excerpt, late, vec)
                 VALUES(?, ?, ?, ?, ?, ?, ?, ?)",
            )?;
            let mut index = transaction.prepare("INSERT INTO fts(rowid, name, body, original) VALUES(?, ?, ?, ?)")?;
            for segment in segments {
                insert.execute(params![
                    file,
                    segment.kind.as_str(),
                    segment.modality.as_str(),
                    segment.loc,
                    segment.loc_end,
                    segment.excerpt,
                    segment.late as i64,
                    segment.vector.as_deref().map(to_half),
                ])?;
                let id = transaction.last_insert_rowid();
                let folded_name = if segment.kind == SegmentKind::Name { text::fold(name) } else { String::new() };
                match &segment.text {
                    Some(original) if !original.trim().is_empty() => {
                        index.execute(params![id, folded_name, text::fold(original), original])?;
                    }
                    _ if segment.kind == SegmentKind::Name => {
                        index.execute(params![id, folded_name, "", name])?;
                    }
                    _ => {}
                }
            }
        }
        let now =
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
        transaction.execute(
            "UPDATE files SET state = ?, progress = ?, info = ?, error = NULL, indexed_at = ?,
             hash = coalesce(?, hash) WHERE id = ?",
            params![state, progress, serde_json::Value::Object(info.clone()).to_string(), now, hash, file],
        )?;
        transaction.commit()?;
        Ok(())
    }

    pub fn fail(&self, file: i64, error: &str) -> Result<()> {
        let error: String = error.chars().take(300).collect();
        self.db.execute("UPDATE files SET state = 'failed', error = ? WHERE id = ?", params![error, file])?;
        Ok(())
    }

    pub fn is_away(&self, file: i64) -> Result<bool> {
        let root: Option<String> =
            self.db.query_row("SELECT root FROM files WHERE id = ?", [file], |row| row.get(0)).optional()?;
        Ok(root.is_some_and(|root| crate::crawler::is_away(Path::new(&root))))
    }

    pub fn holds_under(&self, folder: &Path) -> Result<bool> {
        let inside = format!("{}{}", folder.to_string_lossy(), std::path::MAIN_SEPARATOR);
        let pattern = format!("{}%", like_escape(&inside));
        Ok(self.db.query_row("SELECT EXISTS(SELECT 1 FROM files WHERE path LIKE ? ESCAPE '\\')", [pattern], |row| {
            row.get(0)
        })?)
    }

    /// Leaves this file waiting and does not give it again in this run: what stood in the way was not the file.
    pub fn put_off(&self, file: i64) -> Result<()> {
        self.db.execute("INSERT OR IGNORE INTO temp.put_off(file) VALUES(?)", [file])?;
        Ok(())
    }

    /// Leaves a mark, signed with this process, that the helper starts on these files. It stays until `unmark`: a run
    /// that ends in the middle of them (a decoder that crashes, the power that goes) leaves it for the next run to find.
    pub fn mark(&self, what: &str, files: &[i64]) -> Result<()> {
        let (pid, began) = crate::alive::me();
        let mut insert =
            self.db.prepare_cached("INSERT OR REPLACE INTO marks(what, file, pid, began) VALUES(?, ?, ?, ?)")?;
        for file in files {
            insert.execute(params![what, file, pid, began])?;
        }
        Ok(())
    }

    /// The helper is through with these files, whatever came of it.
    pub fn unmark(&self, what: &str, files: &[i64]) -> Result<()> {
        let mut delete = self.db.prepare_cached("DELETE FROM marks WHERE what = ? AND file = ?")?;
        for file in files {
            delete.execute(params![what, file])?;
        }
        Ok(())
    }

    /// The files that runs which are gone ended on while doing `what`; their marks are taken away. A helper that still
    /// runs keeps its marks. One file alone gets a strike: it may be what ended the run. Several went together, so none
    /// of them is to blame yet: they are to be tried one by one.
    pub fn take_marks(&self, what: &str) -> Result<Vec<i64>> {
        let transaction = self.db.unchecked_transaction()?;
        let marks: Vec<(i64, i64, i64)> = {
            let mut select = transaction.prepare("SELECT file, pid, began FROM marks WHERE what = ? ORDER BY file")?;
            let rows = select.query_map([what], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        let mut left: std::collections::BTreeMap<(i64, i64), Vec<i64>> = std::collections::BTreeMap::new();
        for (file, pid, began) in marks {
            left.entry((pid, began)).or_default().push(file);
        }
        left.retain(|(pid, began), _| !crate::alive::runs(*pid, *began));
        for files in left.values() {
            for file in files {
                transaction.execute("DELETE FROM marks WHERE what = ? AND file = ?", params![what, file])?;
            }
            if let [alone] = files.as_slice() {
                add_strike(&transaction, what, *alone)?;
            }
        }
        transaction.commit()?;
        Ok(left.into_values().flatten().collect())
    }

    pub fn read_again(&mut self, files: &[i64]) -> Result<()> {
        let transaction = self.db.transaction()?;
        let listened_to = table_exists(&transaction, "speech_scans");
        for file in files {
            delete_segments(&transaction, *file)?;
            transaction.execute(
                "UPDATE files SET state = 'pending', progress = 0, error = NULL, indexed_at = NULL WHERE id = ?",
                [file],
            )?;
            if listened_to {
                transaction.execute("DELETE FROM speech_scans WHERE file = ?", [file])?;
            }
        }
        transaction.commit()?;
        Ok(())
    }

    pub fn a_run_ended_on_a_file(&self, what: &str) -> Result<bool> {
        if !self.strikes(what)?.is_empty() {
            return Ok(true);
        }
        let mut select = self.db.prepare("SELECT DISTINCT pid, began FROM marks WHERE what = ?")?;
        let runs = select.query_map([what], |row| Ok((row.get(0)?, row.get(1)?)))?;
        let runs: Vec<(i64, i64)> = runs.collect::<rusqlite::Result<_>>()?;
        Ok(runs.into_iter().any(|(pid, began)| !crate::alive::runs(pid, began)))
    }

    /// Holds it against the file that `what` could not be done with it, as when a run ends on it.
    pub fn strike(&self, what: &str, file: i64) -> Result<()> {
        add_strike(&self.db, what, file)
    }

    /// How often a run ended on each file while doing `what`, for the files that are still as they were then.
    pub fn strikes(&self, what: &str) -> Result<HashMap<i64, i64>> {
        let mut select = self.db.prepare(
            "SELECT strikes.file, strikes.count FROM strikes JOIN files ON files.id = strikes.file
             WHERE what = ? AND strikes.size = files.size AND strikes.mtime = files.mtime",
        )?;
        let rows = select.query_map([what], |row| Ok((row.get(0)?, row.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The file was got through after all.
    pub fn forgive(&self, what: &str, file: i64) -> Result<()> {
        self.db.execute("DELETE FROM strikes WHERE what = ? AND file = ?", params![what, file])?;
        Ok(())
    }

    /// At the start of a run: what runs that are gone ended on. A file that did it twice, unchanged, is left out (a long
    /// file whose beginning is in the index keeps that beginning). Returns the paths left out and the reason given.
    pub fn settle_unfinished(&self) -> Result<Vec<(String, String)>> {
        let found = self.take_marks(READING)?;
        let strikes = self.strikes(READING)?;
        let reason =
            format!("{CRASHED_START}, twice. The file is left out until it changes or you choose to try it again.");
        let mut settled = Vec::new();
        for id in found {
            if strikes.get(&id).is_none_or(|count| *count < STRIKES) {
                continue;
            }
            let Some(file) = self.file(id)? else { continue };
            match file.state.as_str() {
                "partial" => self.give_up_rest(id, &reason)?,
                "pending" => self.fail(id, &reason)?,
                _ => continue,
            }
            settled.push((file.path, reason.clone()));
        }
        Ok(settled)
    }

    /// The first part of a long file stays searchable; the rest is given up on.
    pub fn give_up_rest(&self, file: i64, error: &str) -> Result<()> {
        let error: String = error.chars().take(300).collect();
        self.db.execute("UPDATE files SET state = 'done', error = ? WHERE id = ?", params![error, file])?;
        Ok(())
    }

    /// The person asks for another go: every file that failed, with whatever was held against it, and the rest of the
    /// long files that was given up on. Returns how many.
    pub fn retry_failed(&self) -> Result<usize> {
        let transaction = self.db.unchecked_transaction()?;
        transaction.execute("DELETE FROM strikes", [])?;
        if table_exists(&transaction, "face_scans") {
            transaction
                .execute("DELETE FROM face_scans WHERE file IN (SELECT id FROM files WHERE state = 'failed')", [])?;
        }
        let whole =
            transaction.execute("UPDATE files SET state = 'pending', error = NULL WHERE state = 'failed'", [])?;
        let rest = transaction.execute(
            "UPDATE files SET state = 'partial', error = NULL
             WHERE state = 'done' AND error IS NOT NULL AND progress > 0",
            [],
        )?;
        transaction.commit()?;
        Ok(whole + rest)
    }

    pub fn counts(&self) -> Result<Counts> {
        let mut counts = Counts::default();
        let mut select = self.db.prepare("SELECT kind, state, COUNT(*) FROM files GROUP BY kind, state")?;
        let rows = select
            .query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get::<_, i64>(2)?)))?;
        let mut by_kind = std::collections::BTreeMap::new();
        for row in rows {
            let (kind, state, count) = row?;
            counts.files += count;
            match state.as_str() {
                "pending" => counts.pending += count,
                "partial" => counts.partial += count,
                "failed" => counts.failed += count,
                _ => {}
            }
            *by_kind.entry(kind).or_insert(0) += count;
        }
        counts.by_kind = by_kind.into_iter().collect();
        counts.segments = self.db.query_row("SELECT COUNT(*) FROM segments", [], |row| row.get(0))?;
        counts.vectors =
            self.db.query_row("SELECT COUNT(*) FROM segments WHERE vec IS NOT NULL", [], |row| row.get(0))?;
        Ok(counts)
    }

    pub fn failures(&self, limit: usize) -> Result<Vec<(String, String)>> {
        let mut select =
            self.db.prepare("SELECT path, coalesce(error, '') FROM files WHERE state = 'failed' LIMIT ?")?;
        let rows = select.query_map([limit as i64], |row| Ok((row.get(0)?, row.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

fn add_strike(db: &Connection, what: &str, file: i64) -> Result<()> {
    db.execute(
        "INSERT INTO strikes(what, file, count, size, mtime) SELECT ?1, id, 1, size, mtime FROM files WHERE id = ?2
         ON CONFLICT(what, file) DO UPDATE SET
            count = CASE WHEN size = excluded.size AND mtime = excluded.mtime THEN count + 1 ELSE 1 END,
            size = excluded.size, mtime = excluded.mtime",
        params![what, file],
    )?;
    Ok(())
}

fn file_row(row: &rusqlite::Row) -> rusqlite::Result<FileRow> {
    let info: String = row.get(7)?;
    Ok(FileRow {
        id: row.get(0)?,
        path: row.get(1)?,
        kind: FileKind::parse(&row.get::<_, String>(2)?).unwrap_or(FileKind::Doc),
        size: row.get::<_, i64>(3)? as u64,
        modified: row.get(4)?,
        state: row.get(5)?,
        progress: row.get(6)?,
        info: serde_json::from_str(&info).unwrap_or_default(),
    })
}

/// What makes two files alike without opening them: size, time to the last bit, kind.
type Alike = (u64, u64, String);

fn alike(file: &Seen) -> Alike {
    (file.size, file.modified.to_bits(), file.kind.as_str().to_string())
}

/// A row, as far as the matching of moved files needs it, and the columns it is made of.
struct OldRow {
    id: i64,
    path: String,
    size: i64,
    mtime: f64,
    kind: String,
    state: String,
    hash: Option<String>,
}

const OLD_ROW: &str = "id, path, size, mtime, kind, state, hash";
const OLD_ROW_COLUMNS: usize = 7;

fn old_row(row: &rusqlite::Row) -> rusqlite::Result<OldRow> {
    Ok(OldRow {
        id: row.get(0)?,
        path: row.get(1)?,
        size: row.get(2)?,
        mtime: row.get(3)?,
        kind: row.get(4)?,
        state: row.get(5)?,
        hash: row.get(6)?,
    })
}

impl OldRow {
    /// Whether the file at this row's path is another one than when it was read.
    fn differs(&self, file: &Seen) -> bool {
        self.size != file.size as i64 || (self.mtime - file.modified).abs() > 1.0
    }

    fn alike(&self) -> Alike {
        (self.size as u64, self.mtime.to_bits(), self.kind.clone())
    }

    /// Whether the file at `path`, alike in size, time and kind, is the one this row was made from. It must have the same
    /// content, or it would be given the words, and the "nothing private in it", of a file it has nothing to do with.
    /// Files that kept their name went with their folder, and a folder may hold a hundred gigabytes: of those only small
    /// ones are read, where two files of one size, time and name are to be met at all, and no more than `budget` bytes.
    fn is_now(&self, path: &Path, budget: &mut u64) -> bool {
        let same_name = Path::new(&self.path).file_name() == path.file_name();
        let size = self.size as u64;
        match &self.hash {
            // Never read: it has nothing to give away. Read by a version that kept no fingerprint: only with its folder.
            None => same_name || self.state == "pending",
            Some(_) if same_name && (size > SMALL || size > *budget) => true,
            Some(hash) => {
                if same_name {
                    *budget -= size;
                }
                crate::indexer::has_hash(path, size, hash)
            }
        }
    }
}

/// Files up to this size that moved with their folder are compared by content too, and how many bytes of them at once.
const SMALL: u64 = 1 << 20;
const BUDGET: u64 = 256 << 20;

/// Which gone row and which new file are the same file moved: alike, one to one, with nothing else like either of them,
/// and the same content when the name changed. In any doubt nothing is paired. Returns the place in `fresh` by row.
fn pair_moves(old: &[OldRow], fresh: &[&Seen]) -> HashMap<i64, usize> {
    let mut budget = BUDGET;
    let mut groups: HashMap<Alike, (Vec<&OldRow>, Vec<usize>)> = HashMap::new();
    for row in old {
        groups.entry(row.alike()).or_default().0.push(row);
    }
    for (at, file) in fresh.iter().enumerate() {
        if let Some((_, new)) = groups.get_mut(&alike(file)) {
            new.push(at);
        }
    }
    groups
        .into_values()
        .filter_map(|(old, new)| match (old.as_slice(), new.as_slice()) {
            ([row], [at]) if row.is_now(&fresh[*at].path, &mut budget) => Some((row.id, *at)),
            _ => None,
        })
        .collect()
}

/// Rows that moved take their new place, new files get a row, and what is gone leaves the index. Returns how many rows
/// were added and removed.
fn settle_moves(
    transaction: &rusqlite::Transaction, gone: &[OldRow], fresh: &[&Seen], moves: &HashMap<i64, usize>,
) -> Result<(usize, usize)> {
    let (mut added, mut removed) = (0, 0);
    for (id, to) in moves {
        move_row(transaction, *id, &fresh[*to].path, &fresh[*to].root)?;
    }
    let taken: HashSet<usize> = moves.values().copied().collect();
    let mut insert = transaction.prepare("INSERT INTO files(path, root, kind, size, mtime) VALUES(?, ?, ?, ?, ?)")?;
    for (_, file) in fresh.iter().enumerate().filter(|(at, _)| !taken.contains(at)) {
        insert.execute(params![
            file.path.to_string_lossy(),
            file.root.to_string_lossy(),
            file.kind.as_str(),
            file.size as i64,
            file.modified
        ])?;
        added += 1;
    }
    for row in gone.iter().filter(|row| !moves.contains_key(&row.id)) {
        delete_segments(transaction, row.id)?;
        transaction.execute("DELETE FROM files WHERE id = ?", [row.id])?;
        removed += 1;
    }
    Ok((added, removed))
}

/// The file at a known path changed: what the index holds of it goes, and it waits to be read.
fn read_again(transaction: &rusqlite::Transaction, id: i64, file: &Seen) -> Result<()> {
    delete_segments(transaction, id)?;
    transaction.execute(
        "UPDATE files SET size = ?, mtime = ?, kind = ?, root = ?, state = 'pending', progress = 0, error = NULL,
         hash = NULL WHERE id = ?",
        params![file.size as i64, file.modified, file.kind.as_str(), file.root.to_string_lossy(), id],
    )?;
    Ok(())
}

/// The row of a file that moved takes its new place; everything else it holds stays.
fn move_row(transaction: &rusqlite::Transaction, id: i64, path: &Path, root: &Path) -> Result<()> {
    transaction.execute(
        "UPDATE files SET path = ?, root = ? WHERE id = ?",
        params![path.to_string_lossy(), root.to_string_lossy(), id],
    )?;
    // The keyword index knows a file by its name and the two folders above it.
    transaction.execute(
        "UPDATE fts SET name = ?, original = ? WHERE rowid IN (SELECT id FROM segments WHERE file = ? AND kind = 'name')",
        params![text::fold(&search_name(path)), search_name(path), id],
    )?;
    Ok(())
}

fn table_exists(db: &Connection, name: &str) -> bool {
    db.query_row("SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?", [name], |_| Ok(())).is_ok()
}

fn delete_segments(db: &Connection, file: i64) -> rusqlite::Result<()> {
    db.execute("DELETE FROM fts WHERE rowid IN (SELECT id FROM segments WHERE file = ?)", [file])?;
    db.execute("DELETE FROM segments WHERE file = ?", [file])?;
    Ok(())
}

fn like_escape(text: &str) -> String {
    text.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(path: &str, size: u64) -> Seen {
        Seen { path: path.into(), root: "C:\\root".into(), kind: FileKind::Doc, size, modified: 100.0 }
    }

    #[test]
    fn changing_the_model_is_all_or_nothing() {
        for crash_after in 0..3 {
            let folder = tempfile::tempdir().unwrap();
            let mut store = Store::open(&folder.path().join("index.db")).unwrap();
            store.reconcile(&[], &[seen("C:\\root\\a.txt", 5)]).unwrap();
            let row = store.file_by_path("C:\\root\\a.txt").unwrap().unwrap();
            let mut segment = Segment::new(SegmentKind::Chunk, Modality::Text);
            segment.text = Some("harbour tide tables".into());
            store.save(row.id, "a", &[segment], &Default::default(), "done", 0, None, true).unwrap();
            assert!(!store.claim_vector_source("model-one").unwrap());
            let state = |store: &Store| -> (i64, i64, String, Option<String>) {
                (
                    store.db.query_row("SELECT COUNT(*) FROM segments", [], |r| r.get(0)).unwrap(),
                    store.db.query_row("SELECT COUNT(*) FROM files WHERE state = 'done'", [], |r| r.get(0)).unwrap(),
                    store
                        .db
                        .query_row("SELECT COUNT(*) FROM fts WHERE fts MATCH 'harbour'", [], |r| r.get::<_, i64>(0))
                        .unwrap()
                        .to_string(),
                    store.meta("vector_source").unwrap(),
                )
            };
            let before = state(&store);
            assert!(store.claim_vector_source_with("model-two", crash_after).is_err());
            assert_eq!(state(&store), before, "stopped after {crash_after} steps");
            assert!(store.claim_vector_source("model-two").unwrap());
            let after = state(&store);
            assert_eq!((after.0, after.1, after.3.as_deref()), (0, 0, Some("model-two")));
        }
    }

    #[test]
    fn half_precision_round_trips_closely() {
        let vector: Vec<f32> = (0..DIMENSION).map(|i| ((i as f32) * 0.37).sin() * 0.05).collect();
        let back = from_half(&to_half(&vector));
        assert_eq!(back.len(), DIMENSION);
        assert!(vector.iter().zip(&back).all(|(a, b)| (a - b).abs() < 1e-4));
    }

    #[test]
    fn reconcile_adds_changes_and_removes() {
        let folder = tempfile::tempdir().unwrap();
        let mut store = Store::open(&folder.path().join("index.db")).unwrap();
        let roots = vec![PathBuf::from("C:\\root")];
        assert_eq!(
            store.reconcile(&roots, &[seen("C:\\root\\a.txt", 10), seen("C:\\root\\b.txt", 20)]).unwrap(),
            (2, 0, 0)
        );
        let a = store.file_by_path("C:\\root\\a.txt").unwrap().unwrap();
        let mut segment = Segment::new(SegmentKind::Chunk, Modality::Text);
        segment.text = Some("the lease allows pets".into());
        segment.vector = Some(vec![0.1; DIMENSION]);
        store
            .save(
                a.id,
                "a.txt",
                &[Segment::new(SegmentKind::Name, Modality::None), segment],
                &Default::default(),
                "done",
                0,
                None,
                true,
            )
            .unwrap();
        assert_eq!(store.counts().unwrap().vectors, 1);
        // b is gone and a changed: a's segments go, and it's pending again.
        let roots: Vec<PathBuf> = vec![];
        assert_eq!(store.reconcile(&roots, &[seen("C:\\root\\a.txt", 11)]).unwrap(), (0, 1, 1));
        let counts = store.counts().unwrap();
        assert_eq!((counts.files, counts.pending, counts.segments), (1, 1, 0));
        let matches: i64 =
            store.db.query_row("SELECT COUNT(*) FROM fts WHERE fts MATCH 'lease'", [], |r| r.get(0)).unwrap();
        assert_eq!(matches, 0);
    }

    #[test]
    fn a_folder_that_cant_be_listed_keeps_its_files() {
        let folder = tempfile::tempdir().unwrap();
        let mut store = Store::open(&folder.path().join("index.db")).unwrap();
        // A path that's there but can't be listed as a folder, as a share does when it drops for a moment.
        let root = folder.path().join("root");
        std::fs::write(&root, b"").unwrap();
        let roots = vec![root.clone()];
        let inside = root.join("a.txt").to_string_lossy().into_owned();
        let file = Seen { root: root.clone(), ..seen(&inside, 10) };
        assert_eq!(store.reconcile(&roots, &[file]).unwrap(), (1, 0, 0));
        assert_eq!(store.reconcile(&roots, &[]).unwrap(), (0, 0, 0));
        assert!(store.file_by_path(&inside).unwrap().is_some());
    }

    #[test]
    fn another_model_empties_the_index() {
        let folder = tempfile::tempdir().unwrap();
        let mut store = Store::open(&folder.path().join("index.db")).unwrap();
        assert!(!store.claim_vector_source("model-a").unwrap());
        store.reconcile(&[], &[seen("C:\\root\\a.txt", 10)]).unwrap();
        let a = store.file_by_path("C:\\root\\a.txt").unwrap().unwrap();
        store
            .save(
                a.id,
                "a.txt",
                &[Segment::new(SegmentKind::Name, Modality::None)],
                &Default::default(),
                "done",
                0,
                None,
                true,
            )
            .unwrap();
        assert!(!store.claim_vector_source("model-a").unwrap());
        assert!(store.claim_vector_source("model-b").unwrap());
        let counts = store.counts().unwrap();
        assert_eq!((counts.pending, counts.segments), (1, 0));
    }

    #[test]
    fn forgetting_a_folder_takes_its_files() {
        let folder = tempfile::tempdir().unwrap();
        let mut store = Store::open(&folder.path().join("index.db")).unwrap();
        let sep = std::path::MAIN_SEPARATOR;
        let inside = format!("C:{sep}root{sep}sub{sep}a.txt");
        let beside = format!("C:{sep}root{sep}sub_other.txt");
        store.reconcile(&[], &[seen(&inside, 1), seen(&beside, 1)]).unwrap();
        assert_eq!(store.forget(Path::new(&format!("C:{sep}root{sep}sub"))).unwrap(), 1);
        assert_eq!(store.counts().unwrap().files, 1);
        // One file by its exact path: a folder's path takes nothing with it.
        store.reconcile(&[], &[seen(&inside, 1), seen(&beside, 1)]).unwrap();
        assert!(!store.forget_file(Path::new(&format!("C:{sep}root{sep}sub"))).unwrap());
        assert_eq!(store.counts().unwrap().files, 2);
        assert!(store.forget_file(Path::new(&inside)).unwrap());
        assert_eq!(store.counts().unwrap().files, 1);
    }
}
