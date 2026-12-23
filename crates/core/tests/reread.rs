use effodio_core::crawler::{crawl, Root};
use effodio_core::indexer::{FakeEmbed, Indexer, Options};
use effodio_core::readers::media;
use effodio_core::reread::what_was_misread;
use effodio_core::rules::Custom;
use effodio_core::store::{Store, CRASHED_START};
use std::path::Path;
use std::process::Command;
use std::sync::atomic::AtomicBool;

fn film(ffmpeg: &Path, path: &Path, colours: &str) {
    let made = Command::new(ffmpeg)
        .args(["-v", "error", "-f", "lavfi", "-i", "testsrc2=s=64x64:d=4:r=5", "-pix_fmt", colours, "-c:v", "ffv1"])
        .arg(path)
        .status()
        .unwrap();
    assert!(made.success());
}

fn state(store: &Store, name: &str) -> String {
    let pattern = format!("%{name}");
    store.db.query_row("SELECT state FROM files WHERE path LIKE ?", [pattern], |row| row.get(0)).unwrap()
}

#[test]
fn deep_films_and_refused_phone_pictures_are_read_once_more_and_nothing_else_is() {
    let Some(ffmpeg) = media::ffmpeg() else {
        eprintln!("FFmpeg isn't here: skipped");
        return;
    };
    let work = tempfile::tempdir().unwrap();
    let files = work.path().join("files");
    std::fs::create_dir_all(&files).unwrap();
    film(&ffmpeg, &files.join("deep.mkv"), "yuv420p10le");
    film(&ffmpeg, &files.join("plain.mkv"), "yuv420p");
    for name in ["refused.heic", "deadly.heic", "broken.png"] {
        std::fs::write(files.join(name), vec![7u8; 9000]).unwrap();
    }
    let mut store = Store::open_with(&work.path().join("index.db"), None).unwrap();
    let roots = vec![Root { path: files.clone(), exclude: vec![] }];
    let (stop, pause) = (AtomicBool::new(false), AtomicBool::new(false));
    let found = crawl(&roots, &Custom::default(), &stop);
    store.reconcile(&[files], &found.files).unwrap();
    let options = Options { ocr: false, exposed: false, ..Options::default() };
    let mut embed = FakeEmbed;
    Indexer { store: &mut store, embed: &mut embed, options, stop: &stop, pause: &pause }.run(|_| {}).unwrap();
    let crashed = format!("{CRASHED_START}, twice.");
    store
        .db
        .execute("UPDATE files SET state = 'failed', error = ? WHERE path LIKE '%deadly.heic'", [&crashed])
        .unwrap();
    assert_eq!(state(&store, "deep.mkv"), "done");
    assert_eq!(state(&store, "refused.heic"), "failed");

    assert_eq!(what_was_misread(&mut store, &stop).unwrap(), 2);
    assert_eq!(state(&store, "deep.mkv"), "pending");
    assert_eq!(state(&store, "refused.heic"), "pending");
    assert_eq!(state(&store, "plain.mkv"), "done");
    assert_eq!(state(&store, "deadly.heic"), "failed");
    assert_eq!(state(&store, "broken.png"), "failed");
    let left = "SELECT COUNT(*) FROM segments JOIN files ON files.id = segments.file WHERE files.path LIKE '%deep.mkv'";
    assert_eq!(store.db.query_row(left, [], |row| row.get::<_, i64>(0)).unwrap(), 0);
    assert_eq!(what_was_misread(&mut store, &stop).unwrap(), 0);
}
