//! A file that kills the helper must not stop the index for good: what runs in the helper process leaves a mark before
//! it starts on a file, and a run that finds the mark of a run that died puts that file last; when a run dies on it
//! again it "could not be read" and the rest goes on. A run that ends for another reason (the power, the person) loses no
//! file. The helper is stood in for by a copy of this test program that is ended in the middle of a file.

use effodio_core::crawler::{crawl, Root};
use effodio_core::indexer::{Embed, FakeEmbed, Indexer, Options};
use effodio_core::kinds::FileKind;
use effodio_core::readers::Picture;
use effodio_core::rules::Custom;
use effodio_core::store::{Seen, Store, READING, SPEECH, STRIKES};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;

/// The size of the pictures that end the process, as a decoder that crashes on a hostile file would.
const BOMB_SIDE: usize = 50;

struct Planted(FakeEmbed);

impl Embed for Planted {
    fn texts(&mut self, texts: &[String]) -> anyhow::Result<Vec<Vec<f32>>> {
        self.0.texts(texts)
    }
    fn image(&mut self, picture: &Picture, budget: usize) -> anyhow::Result<Vec<f32>> {
        if picture.width == BOMB_SIDE {
            std::process::abort();
        }
        self.0.image(picture, budget)
    }
    fn audio(&mut self, samples: &[f32]) -> anyhow::Result<Vec<f32>> {
        self.0.audio(samples)
    }
}

fn noise(path: &Path, side: usize, seed: u64) {
    let mut state = seed | 1;
    let bytes: Vec<u8> = (0..side * side * 3)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state as u8
        })
        .collect();
    image::RgbImage::from_raw(side as u32, side as u32, bytes).unwrap().save(path).unwrap();
}

/// What the helper's `index` does with a folder, in the child run of this program.
#[test]
fn child_run() {
    let Some(work) = std::env::var_os("EFFODIO_CRASH_CHILD").map(PathBuf::from) else { return };
    let mut store = Store::open_with(&work.join("index.db"), None).unwrap();
    let roots = vec![Root { path: work.join("files"), exclude: vec![] }];
    let found = crawl(&roots, &Custom::default(), &AtomicBool::new(false));
    store.reconcile(&[work.join("files")], &found.files).unwrap();
    let (stop, pause) = (AtomicBool::new(false), AtomicBool::new(false));
    let mut embed = Planted(FakeEmbed);
    let options = Options { ocr: false, exposed: false, ..Options::default() };
    let mut indexer = Indexer { store: &mut store, embed: &mut embed, options, stop: &stop, pause: &pause };
    indexer.run(|_| {}).unwrap();
}

fn run_child(work: &Path) -> bool {
    Command::new(std::env::current_exe().unwrap())
        .args(["child_run", "--exact", "--test-threads=1"])
        .env("EFFODIO_CRASH_CHILD", work)
        .output()
        .unwrap()
        .status
        .success()
}

#[test]
fn files_after_two_files_that_kill_the_helper_are_indexed() {
    let work = tempfile::tempdir().unwrap();
    let files = work.path().join("files");
    std::fs::create_dir_all(&files).unwrap();
    // The two that end the process are the smallest, so every other file waits behind them.
    noise(&files.join("bomb-one.png"), BOMB_SIDE, 11);
    noise(&files.join("bomb-two.png"), BOMB_SIDE, 12);
    for n in 0..6u64 {
        noise(&files.join(format!("fine-{n}.png")), 60, 100 + n);
    }
    // Each of the two ends a run twice: once where it stands, and once more after all the others.
    for run in ["first", "second", "third", "fourth"] {
        assert!(!run_child(work.path()), "the {run} run was not ended by one of the two files");
    }
    assert!(run_child(work.path()), "the fifth run did not get past the two files that ended the others");
    let store = Store::open_with(&work.path().join("index.db"), None).unwrap();
    let state = |pattern: &str| -> Vec<(String, Option<String>)> {
        let mut select = store.db.prepare("SELECT state, error FROM files WHERE path LIKE ? ORDER BY path").unwrap();
        select.query_map([pattern], |row| Ok((row.get(0)?, row.get(1)?))).unwrap().map(Result::unwrap).collect()
    };
    let fine = state("%fine-%");
    assert_eq!(fine.len(), 6);
    assert!(fine.iter().all(|(state, _)| state == "done"), "files behind the two were not indexed: {fine:?}");
    let bombs = state("%bomb-%");
    assert_eq!(bombs.len(), 2);
    for (state, error) in &bombs {
        let error = error.clone().unwrap_or_default();
        assert_eq!(state, "failed");
        assert!(error.starts_with("Effodio stopped while it was reading this file"), "reason in plain words: {error}");
    }
    // "Try them again" is the person's word: the two get their two goes once more.
    assert_eq!(store.retry_failed().unwrap(), 2);
    assert!(state("%bomb-%").iter().all(|(state, _)| state == "pending"));
    assert!(store.strikes(READING).unwrap().is_empty());
}

#[test]
fn the_files_behind_one_that_kills_the_helper_are_read_in_the_very_next_run() {
    let work = tempfile::tempdir().unwrap();
    let files = work.path().join("files");
    std::fs::create_dir_all(&files).unwrap();
    noise(&files.join("bomb.png"), BOMB_SIDE, 11);
    for n in 0..4u64 {
        noise(&files.join(format!("fine-{n}.png")), 60, 100 + n);
    }
    assert!(!run_child(work.path()));
    assert!(!run_child(work.path()), "the file was not tried once more");
    let store = Store::open_with(&work.path().join("index.db"), None).unwrap();
    let fine: i64 = store
        .db
        .query_row("SELECT COUNT(*) FROM files WHERE path LIKE '%fine-%' AND state = 'done'", [], |r| r.get(0))
        .unwrap();
    assert_eq!(fine, 4, "the second run stood still at the file that ended the first");
}

fn one_file(name: &str) -> (tempfile::TempDir, Store, i64) {
    let work = tempfile::tempdir().unwrap();
    let mut store = Store::open_with(&work.path().join("index.db"), None).unwrap();
    let root = work.path().join("files");
    std::fs::create_dir_all(&root).unwrap();
    let file = Seen { path: root.join(name), root: root.clone(), kind: FileKind::Doc, size: 5000, modified: 1.7e9 };
    store.reconcile(&[root], &[file]).unwrap();
    let id = store.db.query_row("SELECT id FROM files", [], |r| r.get(0)).unwrap();
    (work, store, id)
}

/// The helper that signed the marks is gone.
fn the_power_goes(store: &Store) {
    store.db.execute("UPDATE marks SET pid = 0", []).unwrap();
}

fn state_of(store: &Store) -> (String, Option<String>) {
    store.db.query_row("SELECT state, error FROM files", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap()
}

#[test]
fn a_file_that_was_being_read_when_the_power_went_is_read_in_the_next_run() {
    let (_work, store, id) = one_file("thesis.docx");
    store.mark(READING, &[id]).unwrap();
    the_power_goes(&store);
    assert!(store.settle_unfinished().unwrap().is_empty());
    assert_eq!(state_of(&store), ("pending".into(), None));
    assert_eq!(store.waiting("pending", 10).unwrap().len(), 1);
    // A second time, unchanged: now it is the file. What the person asks for brings it back all the same.
    store.mark(READING, &[id]).unwrap();
    the_power_goes(&store);
    assert_eq!(store.settle_unfinished().unwrap().len(), 1);
    assert_eq!(state_of(&store).0, "failed");
    assert_eq!(store.retry_failed().unwrap(), 1);
    assert_eq!(state_of(&store), ("pending".into(), None));
}

#[test]
fn a_run_that_died_on_a_file_is_known_to_the_next_until_the_file_is_read() {
    let (_work, store, file) = one_file("a.png");
    store.mark(READING, &[file]).unwrap();
    assert!(!store.a_run_ended_on_a_file(READING).unwrap());
    the_power_goes(&store);
    assert!(store.a_run_ended_on_a_file(READING).unwrap());
    store.settle_unfinished().unwrap();
    assert!(store.a_run_ended_on_a_file(READING).unwrap());
    store.forgive(READING, file).unwrap();
    assert!(!store.a_run_ended_on_a_file(READING).unwrap());
}

#[test]
fn a_file_that_changed_since_starts_anew() {
    let (_work, store, id) = one_file("thesis.docx");
    for size in 5000..5004 {
        store.db.execute("UPDATE files SET size = ?", [size]).unwrap();
        store.mark(READING, &[id]).unwrap();
        the_power_goes(&store);
        assert!(store.settle_unfinished().unwrap().is_empty(), "held against a file that is another one now");
    }
    assert_eq!(state_of(&store).0, "pending");
}

#[test]
fn a_long_file_that_ends_two_runs_in_its_later_part_keeps_its_first() {
    let (_work, store, id) = one_file("long.pdf");
    store.db.execute("UPDATE files SET state = 'partial', progress = 30", []).unwrap();
    for _ in 0..STRIKES {
        store.mark(READING, &[id]).unwrap();
        the_power_goes(&store);
        store.settle_unfinished().unwrap();
    }
    let (state, error) = state_of(&store);
    assert_eq!(state, "done", "the pages in the index can't be found any more");
    assert!(error.unwrap().contains("twice"));
    store.retry_failed().unwrap();
    assert_eq!(state_of(&store), ("partial".into(), None), "the rest of it can't be asked for again");
}

#[test]
fn a_helper_that_still_runs_keeps_its_mark() {
    let (work, store, id) = one_file("big.pdf");
    store.mark(READING, &[id]).unwrap();
    let second = Store::open_with(&work.path().join("index.db"), None).unwrap();
    assert!(second.settle_unfinished().unwrap().is_empty());
    assert!(second.strikes(READING).unwrap().is_empty(), "a file that is being read right now was held to blame");
    let marks: i64 = store.db.query_row("SELECT COUNT(*) FROM marks", [], |r| r.get(0)).unwrap();
    assert_eq!(marks, 1, "the running helper's mark was taken by the second one");
}

#[test]
fn a_helper_told_to_quit_takes_its_marks_away_over_another_connection() {
    let (work, store, id) = one_file("film.mp4");
    store.mark(READING, &[id]).unwrap();
    store.mark(SPEECH, &[id]).unwrap();
    effodio_core::store::leave_no_mark(&work.path().join("index.db")).unwrap();
    let marks: i64 = store.db.query_row("SELECT COUNT(*) FROM marks", [], |r| r.get(0)).unwrap();
    assert_eq!(marks, 0);
}

/// The stop comes while a long document is being read: the file waits as before, and does not "fail" with "stopped".
#[test]
fn a_file_that_is_being_read_when_the_run_is_told_to_stop_waits() {
    struct StopAt<'a>(FakeEmbed, &'a AtomicBool, usize);
    impl Embed for StopAt<'_> {
        fn texts(&mut self, texts: &[String]) -> anyhow::Result<Vec<Vec<f32>>> {
            self.0.texts(texts)
        }
        fn image(&mut self, picture: &Picture, budget: usize) -> anyhow::Result<Vec<f32>> {
            self.0.image(picture, budget)
        }
        fn audio(&mut self, samples: &[f32]) -> anyhow::Result<Vec<f32>> {
            self.2 += 1;
            if self.2 == 2 {
                self.1.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            self.0.audio(samples)
        }
    }
    if effodio_core::readers::media::ffmpeg().is_none() {
        eprintln!("FFmpeg isn't here: skipped");
        return;
    }
    let work = tempfile::tempdir().unwrap();
    let files = work.path().join("files");
    std::fs::create_dir_all(&files).unwrap();
    // Two minutes of sound: several windows of it, and the stop comes in the second.
    let rate = 8000u32;
    let data: Vec<u8> = (0..rate * 120).flat_map(|n| (((n % 80) * 300) as i16).to_le_bytes()).collect();
    let mut wave = b"RIFF".to_vec();
    wave.extend((36 + data.len() as u32).to_le_bytes());
    wave.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    wave.extend(rate.to_le_bytes());
    wave.extend((rate * 2).to_le_bytes());
    wave.extend(b"\x02\0\x10\0data");
    wave.extend((data.len() as u32).to_le_bytes());
    wave.extend(&data);
    std::fs::write(files.join("talk.wav"), wave).unwrap();
    let mut store = Store::open_with(&work.path().join("index.db"), None).unwrap();
    let roots = vec![Root { path: files.clone(), exclude: vec![] }];
    let found = crawl(&roots, &Custom::default(), &AtomicBool::new(false));
    store.reconcile(&[files], &found.files).unwrap();
    let (stop, pause) = (AtomicBool::new(false), AtomicBool::new(false));
    let mut embed = StopAt(FakeEmbed, &stop, 0);
    let options = Options { ocr: false, exposed: false, ..Options::default() };
    let summary =
        Indexer { store: &mut store, embed: &mut embed, options, stop: &stop, pause: &pause }.run(|_| {}).unwrap();
    assert!(summary.stopped);
    assert_eq!(summary.failed, 0);
    assert_eq!(state_of(&store), ("pending".into(), None), "stopped by the person, held against the file");
    assert!(store.strikes(READING).unwrap().is_empty());
}

#[test]
fn marks_of_faces_and_speech_are_found_once_and_kept_apart() {
    let (_work, store, id) = one_file("one.jpg");
    store
        .db
        .execute_batch(
            "INSERT INTO files(path, root, kind, size, mtime) VALUES('b', 'r', 'image', 1, 1), ('c', 'r', 'image', 2, 2);",
        )
        .unwrap();
    store.mark("faces", &[id, id + 1, id + 2]).unwrap();
    store.mark(SPEECH, &[id + 1]).unwrap();
    store.unmark("faces", &[id + 1]).unwrap();
    the_power_goes(&store);
    assert_eq!(store.take_marks("faces").unwrap(), vec![id, id + 2]);
    assert!(store.strikes("faces").unwrap().is_empty(), "two went together: neither is to blame yet");
    assert!(store.take_marks("faces").unwrap().is_empty(), "a mark is found once");
    assert_eq!(store.take_marks(SPEECH).unwrap(), vec![id + 1]);
    assert_eq!(store.strikes(SPEECH).unwrap().get(&(id + 1)), Some(&1), "one alone");
}
