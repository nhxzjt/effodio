//! What Effodio can do with a download more, run as a program of its own on this computer: the words spoken in
//! recordings and videos (whisper.cpp). It is not fetched until someone asks for it. (FFmpeg, for videos, is fetched on
//! a computer that has none.)

use crate::emit;
use anyhow::{anyhow, bail, Result};
use effodio_core::config;
use effodio_core::store::{Store, SPEECH as STORE_SPEECH, STRIKES};
use effodio_core::text;
use serde_json::{json, Value};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

struct Part {
    name: &'static str,
    url: &'static str,
    bytes: u64,
    sha256: &'static str,
    /// A zip of programs (unpacked into the kit's folder) rather than a model (kept with the models).
    programs: bool,
}

struct Kit {
    name: &'static str,
    /// The program to run, somewhere in the unpacked zip.
    program: &'static str,
    parts: &'static [Part],
}

const SPEECH: Kit = Kit {
    name: "speech",
    program: "whisper-cli.exe",
    parts: &[
        Part {
            name: "whisper-bin-x64.zip",
            url: "https://github.com/ggml-org/whisper.cpp/releases/download/b5454/whisper-bin-x64.zip",
            bytes: 8_928_640,
            sha256: "6ba69e3482d7826214f90a6a9c84ca07782aec1e1d0c6a7c30c994fd5d816ccb",
            programs: true,
        },
        Part {
            name: "ggml-small.bin",
            url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/ggml-small.bin",
            bytes: 487_601_967,
            sha256: "1be3a9b2063867b937e64e2ec7483364a79917e157fa98c5d94b5c1fffea987b",
            programs: false,
        },
        VAD,
    ],
};

/// Finds where speech is, so silence and music are never given to Whisper (which writes words for them).
const VAD: Part = Part {
    name: "ggml-silero-v5.1.2.bin",
    url: "https://huggingface.co/ggml-org/whisper-vad/resolve/9ffd54a1e1ee413ddf265af9913beaf518d1639b/ggml-silero-v5.1.2.bin",
    bytes: 885_098,
    sha256: "29940d98d42b91fbd05ce489f3ecf7c72f0a42f027e4875919a28fb4c04ea2cf",
    programs: false,
};

/// The speech finder's file, when it is there and whole. A kit installed before it existed gets it the next time
/// recordings are read; without it Whisper still works, as before.
fn vad_file() -> Option<PathBuf> {
    let target = config::models_folder().join(VAD.name);
    let wanted = crate::fetch::Wanted { name: VAD.name, bytes: VAD.bytes, sha256: VAD.sha256, origin: VAD.url };
    if !crate::fetch::intact(&target, &wanted, &mut |_| {}).unwrap_or(false) {
        crate::fetch::obtain(&wanted, &target, &mut |_| {}).ok()?;
    }
    Some(target)
}

/// FFmpeg, for computers that don't have it: videos and recordings can't be read without.
const MEDIA: Kit = Kit {
    name: "media",
    program: "ffmpeg.exe",
    parts: &[Part {
        name: "ffmpeg-9.0.2-essentials_build.zip",
        url: "https://github.com/GyanD/codexffmpeg/releases/download/9.0.2/ffmpeg-9.0.2-essentials_build.zip",
        bytes: 114_768_076,
        sha256: "60f467265b1e312373dbcd92200c2618a74850f98d3d078e94296bb3fa2047ba",
        programs: true,
    }],
};

pub fn get_media() -> Result<()> {
    if ready(&MEDIA) {
        return Ok(());
    }
    get(&MEDIA).or_else(|error| effodio_core::readers::media::ffmpeg().map(|_| ()).ok_or(error))
}

const CPP_RUNTIME: [&str; 4] = ["msvcp140.dll", "vcruntime140.dll", "vcruntime140_1.dll", "vcomp140.dll"];

fn lend_runtime(from: &Path, program: &Path) -> Result<()> {
    for name in CPP_RUNTIME {
        let (ours, target) = (from.join(name), program.with_file_name(name));
        if ours.is_file() && !target.exists() {
            std::fs::copy(&ours, &target)?;
        }
    }
    Ok(())
}

fn kit(name: &str) -> Result<&'static Kit> {
    match name {
        "media" => Ok(&MEDIA),
        "speech" => Ok(&SPEECH),
        _ => bail!("no such kit: {name}"),
    }
}

fn tools(kit: &Kit) -> PathBuf {
    config::models_folder().join("Tools").join(kit.name)
}

fn model(kit: &Kit) -> Option<PathBuf> {
    kit.parts.iter().find(|part| !part.programs).map(|part| config::models_folder().join(part.name))
}

/// The kit's program, wherever the zip put it.
fn program(kit: &Kit) -> Option<PathBuf> {
    fn find(folder: &Path, name: &str, depth: usize) -> Option<PathBuf> {
        for entry in std::fs::read_dir(folder).ok()?.flatten() {
            let path = entry.path();
            if path.is_dir() && depth < 3 {
                if let Some(found) = find(&path, name, depth + 1) {
                    return Some(found);
                }
            } else if path.file_name().is_some_and(|file| file.eq_ignore_ascii_case(name)) {
                return Some(path);
            }
        }
        None
    }
    find(&tools(kit), kit.program, 0)
}

fn ready(kit: &Kit) -> bool {
    tools(kit).join(".whole").exists() && model(kit).is_none_or(|file| file.exists()) && program(kit).is_some()
}

#[derive(Clone, Default)]
struct Progress {
    getting: bool,
    done: u64,
    error: Option<String>,
}

const IDLE: Progress = Progress { getting: false, done: 0, error: None };
static PROGRESS: Mutex<[Progress; 2]> = Mutex::new([IDLE, IDLE]);

fn slot(kit: &Kit) -> usize {
    match kit.name {
        "speech" => 0,
        _ => 1,
    }
}

/// One part to `target`, from wherever `fetch` finds it whole.
fn fetch(part: &Part, target: &Path, before: u64, kit: &Kit) -> Result<()> {
    let wanted = crate::fetch::Wanted { name: part.name, bytes: part.bytes, sha256: part.sha256, origin: part.url };
    crate::fetch::obtain(&wanted, target, &mut |step| {
        if let crate::fetch::Step::Have(have) = step {
            PROGRESS.lock().unwrap()[slot(kit)].done = before + have;
        }
    })
}

/// Every file the app can need, for a pack: the search model, the face models and FFmpeg, and with `all` the speech kit too. Each is (name, bytes, SHA-256, where its makers publish it).
pub fn every_file(all: bool) -> Vec<(&'static str, u64, &'static str, String)> {
    let mut list: Vec<_> = effodio_embed::files::ALL.iter().map(|f| (f.name, f.bytes, f.sha256, f.url())).collect();
    list.extend(effodio_faces::files::ALL.iter().map(|f| (f.name, f.bytes, f.sha256, f.url())));
    let kits: &[&Kit] = if all { &[&MEDIA, &SPEECH] } else { &[&MEDIA] };
    for kit in kits {
        list.extend(kit.parts.iter().map(|p| (p.name, p.bytes, p.sha256, p.url.to_string())));
    }
    list
}

/// What a file is, who made it and under what licence, and what in Effodio needs it: said to the person installing.
pub fn what(name: &str) -> &'static str {
    match name {
        "embeddinggemma-2-Q8_0.gguf" => "EmbeddingGemma 2, text (Google DeepMind, Gemma terms, ai.google.dev/gemma/terms): search by meaning",
        "mmproj-embeddinggemma-2-Q8_0.gguf" => {
            "EmbeddingGemma 2, pictures and sound (Google DeepMind, Gemma terms, ai.google.dev/gemma/terms): photos and audio by meaning"
        }
        "face_detection_yunet_2023mar.onnx" => "YuNet face finder (OpenCV, MIT): People",
        "face_recognition_sface_2021dec.onnx" => "SFace face recognizer (OpenCV, Apache-2.0): People",
        "ffmpeg-9.0.2-essentials_build.zip" => {
            "FFmpeg 9.0.2 essentials (gyan.dev build, GPL-3.0): reads videos and recordings"
        }
        "whisper-bin-x64.zip" => "whisper.cpp b5454 (ggml.ai, MIT): the program that turns speech into text",
        "ggml-small.bin" => "Whisper small (OpenAI, MIT): the speech-to-text model",
        "ggml-silero-v5.1.2.bin" => "Silero VAD v5.1.2 (Silero Team, MIT): finds speech, so silence and music are not transcribed",
        _ => "",
    }
}

/// Every file, as JSON for the website's install script: what it is and every place to get it, the first first.
pub fn manifest() -> Value {
    Value::Array(
        every_file(true)
            .into_iter()
            .map(|(name, bytes, sha256, origin)| {
                let wanted = crate::fetch::Wanted { name, bytes, sha256, origin: &origin };
                json!({"name": name, "bytes": bytes, "sha256": sha256, "what": what(name), "urls": crate::fetch::sources(&wanted)})
            })
            .collect(),
    )
}

/// Fills `folder` with a pack: every file, checked. A pack beside the app (the full installer's `models` folder) or
/// in `Models\Pack` is used instead of the web.
pub fn pack(folder: &Path, all: bool) -> Result<()> {
    for (name, bytes, sha256, origin) in every_file(all) {
        let wanted = crate::fetch::Wanted { name, bytes, sha256, origin: &origin };
        crate::fetch::obtain(&wanted, &folder.join(name), &mut |_| {})?;
        emit(&json!({"event": "packed", "file": name, "bytes": bytes, "sha256": sha256}));
    }
    Ok(())
}

fn get(kit: &'static Kit) -> Result<()> {
    let folder = tools(kit);
    std::fs::create_dir_all(&folder)?;
    let mut before = 0;
    for part in kit.parts {
        if part.programs {
            if !folder.join(".whole").exists() {
                let archive = folder.join(part.name);
                fetch(part, &archive, before, kit)?;
                let mut zip = zip::ZipArchive::new(std::fs::File::open(&archive)?)?;
                zip.extract(&folder)?;
                std::fs::remove_file(&archive).ok();
                std::fs::write(folder.join(".whole"), part.sha256)?;
            }
        } else {
            let target = config::models_folder().join(part.name);
            // Whole and checked, or fetched again (`fetch` answers at once for a file it has already checked).
            fetch(part, &target, before, kit)?;
        }
        before += part.bytes;
        PROGRESS.lock().unwrap()[slot(kit)].done = before;
    }
    Ok(())
}

fn status_of(kit: &Kit) -> Value {
    let progress = PROGRESS.lock().unwrap()[slot(kit)].clone();
    json!({
        "ready": ready(kit), "getting": progress.getting, "done": progress.done,
        "total": kit.parts.iter().map(|part| part.bytes).sum::<u64>(), "error": progress.error,
    })
}

fn quiet(program: &Path) -> Command {
    let mut command = Command::new(program);
    command.stdin(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // No console window flashing up.
        command.creation_flags(0x0800_0000);
    }
    command
}

fn threads() -> String {
    std::thread::available_parallelism().map(|count| (count.get() / 2).clamp(2, 12)).unwrap_or(4).to_string()
}

// ---- The words spoken in recordings ------------------------------------------------------------------------

/// The most of one recording that is listened to, in seconds.
const LISTEN: u32 = 40 * 60;

pub fn prepare(store: &Store) -> Result<()> {
    store.db.execute_batch(
        "CREATE TABLE IF NOT EXISTS speech_scans(file INTEGER PRIMARY KEY REFERENCES files(id) ON DELETE CASCADE, mtime REAL NOT NULL);",
    )?;
    // An earlier version also wrote down as listened to what it could not hear. A recording without a word in the index
    // is listened to once more.
    if store.meta("speech_heard")?.is_none() {
        store.db.execute(
            "DELETE FROM speech_scans WHERE file NOT IN (SELECT file FROM segments WHERE kind = 'sound' AND modality = 'none')",
            [],
        )?;
        store.set_meta("speech_heard", "1")?;
    }
    Ok(())
}

/// What was said in a recording: (from, to, words), in seconds.
/// Whisper's own speech finder, when its file is there: only the stretches with speech in them are transcribed.
fn vad_args() -> Vec<std::ffi::OsString> {
    match vad_file() {
        Some(file) => vec!["--vad".into(), "--vad-model".into(), file.into_os_string()],
        None => Vec::new(),
    }
}

fn listen(kit: &Kit, path: &Path) -> Result<Vec<(f64, f64, String)>> {
    let ffmpeg = effodio_core::readers::media::ffmpeg().ok_or_else(|| anyhow!("FFmpeg isn't installed"))?;
    let folder = config::cache_folder().join("work");
    std::fs::create_dir_all(&folder)?;
    let wave = folder.join(format!("{}.wav", std::process::id()));
    let made = quiet(&ffmpeg)
        .args(["-v", "error", "-nostdin", "-y", "-protocol_whitelist", effodio_core::readers::media::LOCAL_ONLY, "-i"])
        .arg(path)
        .args(["-vn", "-ac", "1", "-ar", "16000", "-t", &LISTEN.to_string()])
        .arg(&wave)
        .stdout(Stdio::null())
        .status()?;
    if !made.success() || !wave.exists() {
        effodio_core::lock::scrub(&wave).ok();
        // A film without sound has nothing said in it. Anything else was not heard, which is not the same.
        if effodio_core::readers::media::probe(path).is_ok_and(|probe| !probe.has_audio) {
            return Ok(Vec::new());
        }
        bail!("FFmpeg could not read its sound");
    }
    let base = folder.join(format!("{}", std::process::id()));
    let whisper = program(kit).ok_or_else(|| anyhow!("the speech kit isn't there"))?;
    if let Some(home) = std::env::current_exe().ok().as_deref().and_then(Path::parent) {
        lend_runtime(home, &whisper)?;
    }
    let ran = quiet(&whisper)
        .arg("-m")
        .arg(model(kit).unwrap_or_default())
        .arg("-f")
        .arg(&wave)
        .args(["-l", "auto", "-oj", "-np", "-t", &threads()])
        .args(vad_args())
        .arg("-of")
        .arg(&base)
        .stdout(Stdio::null())
        .status();
    effodio_core::lock::scrub(&wave).ok();
    let written = base.with_extension("json");
    let read = std::fs::read(&written);
    effodio_core::lock::scrub(&written).ok();
    ran?;
    let value: Value = serde_json::from_slice(&read?)?;
    let mut out = Vec::new();
    for line in value["transcription"].as_array().map(Vec::as_slice).unwrap_or_default() {
        let words = line["text"].as_str().unwrap_or_default().trim();
        // What it writes for silence and music.
        if words.is_empty()
            || (words.starts_with('[') && words.ends_with(']'))
            || (words.starts_with('(') && words.ends_with(')'))
        {
            continue;
        }
        // What it makes up over music and silence.
        let folded = text::fold(words);
        if ["subscribe", "ghien mi go", "thanks for watching", "subtitles by", "amara.org"]
            .iter()
            .any(|made| folded.contains(made))
        {
            continue;
        }
        let from = line["offsets"]["from"].as_f64().unwrap_or(0.0) / 1000.0;
        let to = line["offsets"]["to"].as_f64().unwrap_or(0.0) / 1000.0;
        out.push((from, to, words.to_string()));
    }
    Ok(out)
}

/// Listens to the recordings and videos that haven't been listened to (or have changed since), and keeps what
/// was said, half a minute at a time, where a search for the words finds it at its second.
pub fn listen_all(store: &mut Store, stop: &AtomicBool) -> Result<usize> {
    if !ready(&SPEECH) {
        return Ok(0);
    }
    prepare(store)?;
    let waiting: Vec<(i64, String, f64, i64)> = {
        let mut select = store.db.prepare(
            "SELECT files.id, files.path, files.mtime, files.size FROM files
             LEFT JOIN speech_scans ON speech_scans.file = files.id
             WHERE files.kind IN ('audio', 'video') AND files.state = 'done'
               AND (speech_scans.file IS NULL OR speech_scans.mtime != files.mtime) ORDER BY files.id",
        )?;
        let rows = select.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)))?;
        rows.collect::<effodio_core::rusqlite::Result<_>>()?
    };
    if waiting.is_empty() {
        return Ok(0);
    }
    // Speech goes one file at a time. A recording that a run ended on, or that could not be heard, is tried once more
    // after all the others, and left out when it happens again.
    let ended_on = store.take_marks(STORE_SPEECH)?;
    let strikes = store.strikes(STORE_SPEECH)?;
    let struck = |id: &i64| strikes.get(id).copied().unwrap_or(0);
    if ended_on.iter().any(|id| struck(id) >= STRIKES) {
        emit(&json!({"event": "note", "note": "a recording that stopped the speech search twice was left out"}));
    }
    let mut waiting: Vec<_> = waiting.into_iter().filter(|(file, ..)| struck(file) < STRIKES).collect();
    waiting.sort_by_key(|(file, ..)| struck(file));
    if waiting.is_empty() {
        return Ok(0);
    }
    emit(&json!({"event": "deepening", "total": waiting.len()}));
    let mut done = 0;
    for (file, path, mtime, size) in &waiting {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        emit(&json!({"event": "file", "done": done, "total": waiting.len(), "path": path}));
        store.mark(STORE_SPEECH, &[*file])?;
        let listened = listen(&SPEECH, Path::new(path));
        store.unmark(STORE_SPEECH, &[*file])?;
        let failed =
            listened.as_ref().err().map(|error| format!("what is said in it could not be written down ({error})"));
        let said = listened.unwrap_or_default();
        // Half a minute of talk to a passage.
        let mut passages: Vec<(f64, f64, String)> = Vec::new();
        for (from, to, words) in said {
            match passages.last_mut() {
                Some(last) if to - last.0 <= 30.0 => {
                    last.1 = to;
                    last.2.push(' ');
                    last.2.push_str(&words);
                }
                _ => passages.push((from, to, words)),
            }
        }
        let change = store.db.transaction()?;
        change.execute(
            "DELETE FROM fts WHERE rowid IN (SELECT id FROM segments WHERE file = ? AND kind = 'sound' AND modality = 'none')",
            [file],
        )?;
        change.execute("DELETE FROM segments WHERE file = ? AND kind = 'sound' AND modality = 'none'", [file])?;
        for (from, to, words) in &passages {
            change.execute(
                "INSERT INTO segments(file, kind, modality, loc, loc_end, excerpt, late, vec) VALUES(?, 'sound', 'none', ?, ?, ?, 1, NULL)",
                (file, from, to, text::excerpt(words, 200)),
            )?;
            change.execute(
                "INSERT INTO fts(rowid, name, body, original) VALUES(?, '', ?, ?)",
                (change.last_insert_rowid(), text::fold(words), words),
            )?;
        }
        // Only what was heard is done with; the rest is tried once more in another run.
        if failed.is_none() {
            change.execute("INSERT OR REPLACE INTO speech_scans(file, mtime) VALUES(?, ?)", (file, mtime))?;
        }
        // What was said is looked at for private data like any text. Without a transcript the file is not known.
        match &failed {
            None => {
                let spoken: Vec<String> = passages.iter().map(|(_, _, words)| words.clone()).collect();
                let found = effodio_core::exposed::scan_pieces(&spoken);
                effodio_core::exposed::set(&change, *file, path, *size as u64, *mtime, &found)?;
            }
            Some(why) => effodio_core::exposed::set_unknown(&change, *file, *size as u64, *mtime, why)?,
        }
        change.commit()?;
        if failed.is_some() {
            store.strike(STORE_SPEECH, *file)?;
        } else {
            store.forgive(STORE_SPEECH, *file)?;
        }
        done += 1;
    }
    Ok(done)
}

// ---- What an earlier version downloaded for a chat model -------------------------------------------------

/// The chat model and its programs that 0.5 could download (Gemma 3 4B, 2.5 GB, and llama.cpp's command-line
/// programs). Nothing in this version uses them: answers come from the files' own sentences now.
const RETIRED_MODEL: &str = "gemma-3-4b-it-Q4_K_M.gguf";
const RETIRED_PROGRAMS: &str = "llama-b12283-bin-win-cpu-x64.zip";

fn retired_paths(models: &Path) -> Vec<PathBuf> {
    let mut paths = vec![models.join("Tools").join("answers")];
    for folder in [models.to_path_buf(), models.join("Pack")] {
        paths.extend([folder.join(RETIRED_MODEL), folder.join(RETIRED_PROGRAMS)]);
    }
    paths
}

fn retired_bytes(models: &Path) -> u64 {
    retired_paths(models).iter().map(|path| size_of(path)).sum()
}

fn remove_retired(models: &Path) -> u64 {
    let before = retired_bytes(models);
    for path in retired_paths(models) {
        if path.is_dir() {
            std::fs::remove_dir_all(path).ok();
        } else {
            std::fs::remove_file(path).ok();
        }
    }
    before - retired_bytes(models)
}

fn size_of(path: &Path) -> u64 {
    match std::fs::metadata(path) {
        Ok(meta) if meta.is_dir() => std::fs::read_dir(path)
            .map(|entries| entries.flatten().map(|entry| size_of(&entry.path())).sum())
            .unwrap_or(0),
        Ok(meta) => meta.len(),
        Err(_) => 0,
    }
}

/// The requests about the kits themselves. `None`: not one of them.
pub fn handle(request: &Value) -> Option<Result<Value>> {
    match request["op"].as_str().unwrap_or_default() {
        "kits" => {
            let mut media = status_of(&MEDIA);
            // FFmpeg from anywhere will do: installed on the computer, or the copy fetched here.
            media["ready"] = json!(effodio_core::readers::media::ffmpeg().is_some());
            Some(Ok(json!({"speech": status_of(&SPEECH), "media": media})))
        }
        // Is there a newer Effodio? Asks the website for its version number, and sends nothing.
        "update_check" => Some((|| {
            let current = env!("CARGO_PKG_VERSION");
            let reply = crate::web::get("https://effodio.nhaajt.com/version.json")
                .set("User-Agent", "effodio")
                .timeout(std::time::Duration::from_secs(8))
                .call()?;
            let mut body = String::new();
            reply.into_reader().take(4096).read_to_string(&mut body)?;
            let latest = serde_json::from_str::<Value>(&body)?["version"].as_str().unwrap_or_default().to_string();
            let parts =
                |version: &str| -> Vec<u64> { version.split('.').map(|part| part.parse().unwrap_or(0)).collect() };
            Ok(
                json!({"current": current, "latest": latest, "newer": !latest.is_empty() && parts(&latest) > parts(current)}),
            )
        })()),
        // Starts the download and returns at once: `kits` says how far it is.
        "kit_get" => Some((|| {
            let kit = kit(request["kit"].as_str().unwrap_or_default())?;
            {
                let mut all = PROGRESS.lock().unwrap();
                if all[slot(kit)].getting {
                    return Ok(json!({}));
                }
                all[slot(kit)] = Progress { getting: true, done: 0, error: None };
            }
            std::thread::spawn(move || {
                let result = get(kit);
                let mut all = PROGRESS.lock().unwrap();
                all[slot(kit)].getting = false;
                all[slot(kit)].error = result.err().map(|error| format!("{error:#}"));
            });
            Ok(json!({}))
        })()),
        // What the earlier chat model left on the disk, and taking it away.
        "retired" => Some(Ok(json!({"bytes": retired_bytes(&config::models_folder())}))),
        "retired_remove" => Some(Ok(json!({"bytes": remove_retired(&config::models_folder())}))),
        "kit_remove" => Some((|| {
            let kit = kit(request["kit"].as_str().unwrap_or_default())?;
            std::fs::remove_dir_all(tools(kit)).ok();
            if let Some(file) = model(kit) {
                std::fs::remove_file(file).ok();
            }
            Ok(json!({}))
        })()),
        _ => None,
    }
}

#[cfg(test)]
mod runtime_tests {
    use super::*;

    #[test]
    fn the_speech_program_gets_the_runtime_the_app_brought() {
        let work = std::env::temp_dir().join(format!("effodio-runtime-{}", std::process::id()));
        let (app, speech) = (work.join("app"), work.join("speech"));
        std::fs::create_dir_all(&app).unwrap();
        std::fs::create_dir_all(&speech).unwrap();
        for name in CPP_RUNTIME {
            std::fs::write(app.join(name), b"ours").unwrap();
        }
        std::fs::write(speech.join("vcomp140.dll"), b"its own").unwrap();
        lend_runtime(&app, &speech.join("whisper-cli.exe")).unwrap();
        let there = |name: &str| std::fs::read(speech.join(name)).unwrap();
        assert_eq!(there("msvcp140.dll"), b"ours");
        assert_eq!(there("vcomp140.dll"), b"its own");
        assert!(CPP_RUNTIME.iter().all(|name| speech.join(name).is_file()));
        std::fs::remove_dir_all(&work).unwrap();
    }
}

#[cfg(test)]
mod retired_tests {
    use super::*;

    #[test]
    fn the_old_answers_model_goes_from_the_pack_too_and_nothing_else_does() {
        let models = std::env::temp_dir().join(format!("effodio-retired-{}", std::process::id()));
        let pack = models.join("Pack");
        let programs = models.join("Tools").join("answers");
        std::fs::create_dir_all(&pack).unwrap();
        std::fs::create_dir_all(&programs).unwrap();
        std::fs::write(programs.join("llama-cli.exe"), [0; 10]).unwrap();
        std::fs::write(models.join(RETIRED_MODEL), [0; 100]).unwrap();
        std::fs::write(pack.join(RETIRED_MODEL), [0; 1000]).unwrap();
        std::fs::write(pack.join(RETIRED_PROGRAMS), [0; 10_000]).unwrap();
        let kept = [pack.join("embeddinggemma-2-Q8_0.gguf"), pack.join("ggml-small.bin")];
        for file in &kept {
            std::fs::write(file, [0; 7]).unwrap();
        }
        assert_eq!(retired_bytes(&models), 11_110);
        assert_eq!(remove_retired(&models), 11_110);
        assert_eq!(retired_bytes(&models), 0);
        assert!(!pack.join(RETIRED_MODEL).exists() && !pack.join(RETIRED_PROGRAMS).exists() && !programs.exists());
        assert!(kept.iter().all(|file| file.exists()));
        assert_eq!(remove_retired(&models), 0);
        std::fs::remove_dir_all(&models).unwrap();
    }
}

#[cfg(test)]
mod speech_tests {
    use super::*;

    /// Silence, hiss and music must give no words; speech, alone or after silence, must. Needs the speech kit and
    /// clips (made by bench/speech_clips.py): run with `-- --ignored`, with EFFODIO_MODELS and EFFODIO_SPEECH_CLIPS set.
    #[test]
    #[ignore]
    fn silence_and_music_are_not_transcribed() {
        let clips = PathBuf::from(std::env::var("EFFODIO_SPEECH_CLIPS").expect("EFFODIO_SPEECH_CLIPS"));
        for quiet in ["silence", "hiss", "music"] {
            let heard = listen(&SPEECH, &clips.join(format!("{quiet}.wav"))).unwrap();
            assert!(heard.is_empty(), "{quiet}: {heard:?}");
        }
        for spoken in ["speech", "mixed"] {
            let heard = listen(&SPEECH, &clips.join(format!("{spoken}.wav"))).unwrap();
            let all: String = heard.iter().map(|(_, _, words)| words.to_lowercase()).collect();
            assert!(all.contains("ferry") && all.contains("coat"), "{spoken}: {heard:?}");
        }
    }
}

#[cfg(test)]
mod pack_tests {
    /// Every file the install script fetches says what it is.
    #[test]
    fn every_file_is_described() {
        for (name, ..) in super::every_file(true) {
            assert!(!super::what(name).is_empty(), "{name} has no description");
        }
    }
}
