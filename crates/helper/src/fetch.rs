//! Where a model or tool file comes from, in this order: a copy already on this computer (the full installer's
//! `models` folder beside the app, a pack someone put in `Models\Pack`, or `$EFFODIO_PACK`), then Effodio's own
//! mirror, then the place its makers publish it. Whatever the source, a file is only kept once its size and SHA-256
//! are the ones written in the app, so no source has to be trusted, and any one of them going away isn't the end.

use anyhow::{bail, Result};
use effodio_core::config;
use sha2::{Digest, Sha256};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// Effodio's own copy of every file, on its own site.
pub const MIRROR: &str = "https://effodio.nhaajt.com/models";

pub struct Wanted<'a> {
    pub name: &'a str,
    pub bytes: u64,
    pub sha256: &'a str,
    /// Where its makers publish it.
    pub origin: &'a str,
}

pub enum Step {
    /// This many of the file's bytes are here.
    Have(u64),
    /// All of it is here and its checksum is being worked out.
    Checking,
}

pub fn sha256(path: &Path) -> Result<String> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 4 << 20];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hasher.finalize().iter().map(|byte| format!("{byte:02x}")).collect())
}

/// The folders a file may already be in, on this computer.
pub fn packs() -> Vec<PathBuf> {
    let mut folders = Vec::new();
    if let Some(chosen) = std::env::var_os("EFFODIO_PACK") {
        folders.push(PathBuf::from(chosen));
    }
    if let Some(beside) = std::env::current_exe().ok().and_then(|exe| exe.parent().map(|folder| folder.join("models")))
    {
        folders.push(beside);
    }
    folders.push(config::models_folder().join("Pack"));
    folders
}

/// The places on the web to get a file from, the first tried first.
pub fn sources(wanted: &Wanted) -> Vec<String> {
    let mut urls = Vec::new();
    // `$EFFODIO_MIRROR` stands in for Effodio's own, for a company that keeps its own copy.
    let mirror = std::env::var("EFFODIO_MIRROR").unwrap_or_else(|_| MIRROR.to_string());
    urls.push(format!("{}/{}", mirror.trim_end_matches('/'), wanted.name));
    urls.extend(on_the_makers_own_github(wanted.name).map(str::to_string));
    urls.push(wanted.origin.to_string());
    urls.extend(on_modelscope(wanted.name).map(str::to_string));
    urls
}

fn on_the_makers_own_github(name: &str) -> Option<&'static str> {
    match name {
        "face_detection_yunet_2023mar.onnx" => Some(
            "https://github.com/opencv/opencv_zoo/raw/main/models/face_detection_yunet/face_detection_yunet_2023mar.onnx",
        ),
        "face_recognition_sface_2021dec.onnx" => Some(
            "https://github.com/opencv/opencv_zoo/raw/main/models/face_recognition_sface/face_recognition_sface_2021dec.onnx",
        ),
        _ => None,
    }
}

fn on_modelscope(name: &str) -> Option<&'static str> {
    match name {
        "embeddinggemma-2-Q8_0.gguf" => Some(
            "https://modelscope.cn/models/ggml-org/embeddinggemma-2-GGUF/resolve/51d98d5489e2d4e64c25081d3ef0b5379ba12a39/embeddinggemma-2-Q8_0.gguf",
        ),
        "mmproj-embeddinggemma-2-Q8_0.gguf" => Some(
            "https://modelscope.cn/models/ggml-org/embeddinggemma-2-GGUF/resolve/51d98d5489e2d4e64c25081d3ef0b5379ba12a39/mmproj-embeddinggemma-2-Q8_0.gguf",
        ),
        "ggml-small.bin" => Some(
            "https://modelscope.cn/models/cjc1887415157/whisper.cpp/resolve/ac12dbec310c2fd6e67398e808c40d80210ce4d0/ggml-small.bin",
        ),
        "ggml-silero-v5.1.2.bin" => Some(
            "https://modelscope.cn/models/ggml-org/whisper-vad/resolve/a862d97b76bc27d0f6355e16d93bed7dd809d277/ggml-silero-v5.1.2.bin",
        ),
        _ => None,
    }
}

fn partial(target: &Path) -> PathBuf {
    let mut name = target.file_name().unwrap_or_default().to_os_string();
    name.push(".part");
    target.with_file_name(name)
}

/// Whether the part file is the file wanted; it is removed if it isn't.
fn whole(part: &Path, wanted: &Wanted, step: &mut dyn FnMut(Step)) -> Result<bool> {
    if std::fs::metadata(part).map(|m| m.len()).ok() != Some(wanted.bytes) {
        std::fs::remove_file(part).ok();
        return Ok(false);
    }
    step(Step::Checking);
    if sha256(part)? != wanted.sha256 {
        std::fs::remove_file(part).ok();
        return Ok(false);
    }
    Ok(true)
}

/// The rest of the file from `url` into the part file, continuing what is there. Returns the byte it started from.
fn download(url: &str, wanted: &Wanted, part: &Path, step: &mut dyn FnMut(Step)) -> Result<u64> {
    let mut have = std::fs::metadata(part).map(|m| m.len()).unwrap_or(0);
    if have > wanted.bytes {
        std::fs::remove_file(part).ok();
        have = 0;
    }
    let from = have;
    if have == wanted.bytes {
        return Ok(from);
    }
    let response = crate::web::get(url).set("Range", &format!("bytes={have}-")).call()?;
    // A server that ignores the range sends the whole file again.
    let resumed = response.status() == 206;
    let mut output = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(part)?;
    if resumed {
        output.seek(SeekFrom::End(0))?;
    } else {
        output.set_len(0)?;
        have = 0;
    }
    let from = have;
    // Never more than the file is known to be: a server that keeps sending can't fill the disk.
    let mut reader = response.into_reader().take(wanted.bytes - have);
    let mut buffer = vec![0u8; 1 << 20];
    let mut last = std::time::Instant::now();
    loop {
        let read = reader.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        output.write_all(&buffer[..read])?;
        have += read as u64;
        if last.elapsed().as_millis() >= 250 {
            last = std::time::Instant::now();
            step(Step::Have(have));
        }
    }
    output.flush()?;
    step(Step::Have(have));
    if have != wanted.bytes {
        bail!("stopped at {have} of {} bytes", wanted.bytes);
    }
    Ok(from)
}

/// What was found true of a file the last time its checksum was worked out.
fn memory_of(folder: &Path) -> serde_json::Map<String, serde_json::Value> {
    std::fs::read(folder.join("verified.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_default()
}

fn stamp(metadata: &std::fs::Metadata) -> u128 {
    metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|since| since.as_nanos())
        .unwrap_or(0)
}

/// Whether the file at `target` is the file wanted. Its SHA-256 is worked out once and remembered with its size and
/// time of last change (in `verified.json` beside it); until one of those changes, the memory answers. A file that
/// has its final name but other bytes is not trusted.
pub fn intact(target: &Path, wanted: &Wanted, step: &mut dyn FnMut(Step)) -> Result<bool> {
    let Ok(metadata) = std::fs::metadata(target) else { return Ok(false) };
    if metadata.len() != wanted.bytes {
        return Ok(false);
    }
    let folder = target.parent().unwrap_or(Path::new("."));
    let key = target.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let mut memory = memory_of(folder);
    let now =
        serde_json::json!({"size": metadata.len(), "modified": stamp(&metadata).to_string(), "sha256": wanted.sha256});
    if memory.get(&key) == Some(&now) {
        return Ok(true);
    }
    step(Step::Checking);
    if sha256(target)? != wanted.sha256 {
        return Ok(false);
    }
    memory.insert(key, now);
    let temporary = folder.join("verified.json.tmp");
    // The memory only saves work: if it can't be written, the file is checked again next time.
    if std::fs::write(&temporary, serde_json::Value::Object(memory).to_string()).is_ok() {
        std::fs::rename(&temporary, folder.join("verified.json")).ok();
    }
    Ok(true)
}

/// Puts the file at `target`, from the first source that has it whole.
pub fn obtain(wanted: &Wanted, target: &Path, step: &mut dyn FnMut(Step)) -> Result<()> {
    if intact(target, wanted, step)? {
        return Ok(());
    }
    // Whatever else has the final name is not the file wanted: it goes, and the file is fetched again.
    if target.exists() {
        std::fs::remove_file(target)?;
    }
    if let Some(folder) = target.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let part = partial(target);
    for folder in packs() {
        let copy = folder.join(wanted.name);
        if std::fs::metadata(&copy).map(|m| m.len()).ok() != Some(wanted.bytes) {
            continue;
        }
        // A second name for the same bytes when it's on the same drive (the full installer's copy then takes no more
        // room), a copy when not. Either way it is what gets checked, under the name it will keep.
        std::fs::remove_file(&part).ok();
        if std::fs::hard_link(&copy, &part).is_err() {
            std::fs::copy(&copy, &part)?;
        }
        if whole(&part, wanted, step)? {
            std::fs::rename(&part, target)?;
            step(Step::Have(wanted.bytes));
            intact(target, wanted, &mut |_| {})?;
            return Ok(());
        }
    }
    let mut failures = Vec::new();
    for url in sources(wanted) {
        // Twice when what was there before came out wrong: once more from the first byte.
        for _ in 0..2 {
            match download(&url, wanted, &part, step) {
                Ok(from) => {
                    if whole(&part, wanted, step)? {
                        std::fs::rename(&part, target)?;
                        intact(target, wanted, &mut |_| {})?;
                        return Ok(());
                    }
                    failures.push(format!("{url}: not the file it should be"));
                    if from == 0 {
                        break;
                    }
                }
                Err(error) => {
                    failures.push(format!("{url}: {error:#}"));
                    break;
                }
            }
        }
    }
    bail!("can't get {} (run it again to go on): {}", wanted.name, failures.join("; "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wanted<'a>(name: &'a str, bytes: &[u8], sha: &'a mut String) -> Wanted<'a> {
        *sha = Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect();
        Wanted { name, bytes: bytes.len() as u64, sha256: sha, origin: "http://127.0.0.1:9/nowhere" }
    }

    #[test]
    fn the_face_models_have_a_second_home() {
        for file in effodio_faces::files::ALL {
            let origin = file.url();
            let wanted = Wanted { name: file.name, bytes: file.bytes, sha256: file.sha256, origin: &origin };
            let hosts = sources(&wanted);
            assert!(hosts.iter().any(|url| url.starts_with("https://github.com/opencv/") && url.ends_with(file.name)));
            assert!(hosts.contains(&origin));
        }
    }

    #[test]
    fn every_model_has_a_second_home_and_modelscope_is_asked_last() {
        let speech =
            ["ggml-small.bin", "ggml-silero-v5.1.2.bin"].map(|name| (name, format!("https://huggingface.co/{name}")));
        let search = effodio_embed::files::ALL.map(|file| (file.name, file.url()));
        for (name, origin) in search.into_iter().chain(speech) {
            let hosts = sources(&Wanted { name, bytes: 1, sha256: "", origin: &origin });
            let last = hosts.last().unwrap();
            assert!(last.starts_with("https://modelscope.cn/models/") && last.ends_with(&format!("/{name}")), "{name}");
            assert_eq!(hosts[hosts.len() - 2], origin);
        }
    }

    #[test]
    #[ignore = "goes online"]
    fn the_speech_finder_comes_from_modelscope_when_hugging_face_is_down() {
        let out = tempfile::tempdir().unwrap();
        let target = out.path().join("ggml-silero-v5.1.2.bin");
        let wanted = Wanted {
            name: "ggml-silero-v5.1.2.bin",
            bytes: 885_098,
            sha256: "29940d98d42b91fbd05ce489f3ecf7c72f0a42f027e4875919a28fb4c04ea2cf",
            origin: "http://127.0.0.1:9/down",
        };
        obtain(&wanted, &target, &mut |_| {}).unwrap();
        assert_eq!(sha256(&target).unwrap(), wanted.sha256);
    }

    #[test]
    fn a_pack_on_this_computer_is_used_and_a_wrong_one_is_not() {
        let pack = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        // The only test that sets these. Nothing listens on port 9, so the web has nothing either.
        std::env::set_var("EFFODIO_PACK", pack.path());
        std::env::set_var("EFFODIO_MIRROR", "http://127.0.0.1:9");
        let mut sha = String::new();
        let good = wanted("good.bin", b"the right bytes", &mut sha);
        std::fs::write(pack.path().join("good.bin"), b"the right bytes").unwrap();
        let target = out.path().join("good.bin");
        obtain(&good, &target, &mut |_| {}).unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"the right bytes");

        let mut sha = String::new();
        let bad = wanted("bad.bin", b"the right bytes", &mut sha);
        std::fs::write(pack.path().join("bad.bin"), b"the wrong bytes").unwrap();
        let target = out.path().join("bad.bin");
        // Same size, other bytes: refused, and with nowhere else to get it from, an error.
        assert!(obtain(&bad, &target, &mut |_| {}).is_err());
        assert!(!target.exists() && !partial(&target).exists());
    }

    #[test]
    fn a_file_with_its_final_name_is_checked_once_and_again_when_it_changes() {
        let folder = tempfile::tempdir().unwrap();
        let mut sha = String::new();
        let wanted = wanted("model.bin", b"the right bytes", &mut sha);
        let target = folder.path().join("model.bin");
        // Right size, wrong bytes: not trusted for having the name.
        std::fs::write(&target, b"the wrong bytes").unwrap();
        assert!(!intact(&target, &wanted, &mut |_| {}).unwrap());
        // The right bytes: worked out, and remembered.
        std::fs::write(&target, b"the right bytes").unwrap();
        let mut checked = 0;
        assert!(intact(&target, &wanted, &mut |_| checked += 1).unwrap());
        assert_eq!(checked, 1);
        assert!(intact(&target, &wanted, &mut |_| checked += 1).unwrap());
        assert_eq!(checked, 1, "the second time the memory answers");
        // Other bytes of the same size, a later time of change: checked again, and refused.
        let before = std::fs::metadata(&target).unwrap().modified().unwrap();
        std::fs::write(&target, b"the wrong bytes").unwrap();
        let file = std::fs::OpenOptions::new().write(true).open(&target).unwrap();
        file.set_modified(before + std::time::Duration::from_secs(5)).unwrap();
        drop(file);
        assert!(!intact(&target, &wanted, &mut |_| checked += 1).unwrap());
        assert_eq!(checked, 2);
    }
}
