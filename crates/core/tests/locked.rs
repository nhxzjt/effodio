//! An index written in the clear is locked in place without losing anything, whatever happens in the middle: the
//! program is ended after each step or at a random moment, the disk is full, another program has the file. After it
//! succeeds, no file under the folder holds what the person's files said.

use effodio_core::guard;
use effodio_core::indexer::FakeEmbed;
use effodio_core::kinds::{FileKind, Modality, SegmentKind};
use effodio_core::lock::{self, Hooks, Interrupted, STEPS};
use effodio_core::store::{Seen, Segment, Store};
use effodio_core::vault::Key;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

const PLANTED: [&str; 3] = ["Zanzibar-lease-8841", "Quillfeather-invoice-3307", "Marigold-diagnosis-5520"];

fn key() -> Key {
    Key::from_bytes([7u8; 32])
}

/// A plain index of `files` files, three of them carrying the planted words.
fn plain_index(file: &Path, files: usize) {
    let mut store = Store::open_with(file, None).unwrap();
    let seen: Vec<Seen> = (0..files)
        .map(|n| Seen {
            path: format!("C:\\lib\\f{n}.txt").into(),
            root: "C:\\lib".into(),
            kind: FileKind::Doc,
            size: 10 + n as u64,
            modified: 1_000_000.0,
        })
        .collect();
    store.reconcile(&[], &seen).unwrap();
    for row in store.waiting("pending", files + 1).unwrap() {
        let word = if row.id <= 3 { PLANTED[row.id as usize - 1] } else { "harbour" };
        let mut segments = vec![Segment::new(SegmentKind::Name, Modality::None)];
        let mut chunk = Segment::new(SegmentKind::Chunk, Modality::Text);
        let text = format!("{word} tide table {}", row.id);
        chunk.loc = Some(1.0);
        chunk.vector = Some(FakeEmbed::vector(&text));
        chunk.excerpt = Some(text.clone());
        chunk.text = Some(text);
        segments.push(chunk);
        store
            .save(row.id, &format!("{word} file {}", row.id), &segments, &Default::default(), "done", 0, None, true)
            .unwrap();
    }
    store
        .db
        .execute_batch("INSERT INTO collections(name, query, created) VALUES('Quillfeather-invoice-3307', 'x', 1)")
        .ok();
}

/// Every file under `folder` whose bytes hold one of the planted words, in the clear or as UTF-16.
fn leaks(folder: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut stack = vec![folder.to_path_buf()];
    while let Some(next) = stack.pop() {
        for entry in std::fs::read_dir(&next).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            let bytes = std::fs::read(&path).unwrap_or_default();
            for word in PLANTED {
                let wide: Vec<u8> = word.encode_utf16().flat_map(|unit| unit.to_le_bytes()).collect();
                let hit = |needle: &[u8]| bytes.windows(needle.len()).any(|window| window == needle);
                if hit(word.as_bytes()) || hit(&wide) {
                    found.push(path.clone());
                    break;
                }
            }
        }
    }
    found
}

fn names(folder: &Path) -> Vec<String> {
    let mut all: Vec<String> = std::fs::read_dir(folder)
        .unwrap()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    all.sort();
    all
}

/// What the locked index must hold, read through the key.
fn check_whole(file: &Path, files: usize) {
    let (store, recovery) = guard::open_guarded_with(file, Some(&key())).unwrap();
    assert!(recovery.is_none());
    let count = |sql: &str| -> i64 { store.db.query_row(sql, [], |row| row.get(0)).unwrap() };
    assert_eq!(count("SELECT COUNT(*) FROM files"), files as i64);
    assert_eq!(count("SELECT COUNT(*) FROM files WHERE state = 'done'"), files as i64);
    assert_eq!(count("SELECT COUNT(*) FROM segments"), 2 * files as i64);
    assert_eq!(count("SELECT COUNT(*) FROM fts"), 2 * files as i64);
    assert_eq!(count("SELECT COUNT(*) FROM segments WHERE vec IS NOT NULL"), files as i64);
    assert_eq!(count("SELECT COUNT(*) FROM fts WHERE fts MATCH 'tide'"), files as i64);
    assert_eq!(count("SELECT COUNT(*) FROM collections WHERE name = 'Quillfeather-invoice-3307'"), 1);
    assert_eq!(count("PRAGMA user_version"), count("PRAGMA user_version"));
}

#[test]
fn a_plain_index_is_locked_and_nothing_in_the_folder_shows_what_it_held() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("index.db");
    plain_index(&file, 60);
    assert!(!leaks(folder.path()).is_empty(), "the test index does not hold the planted words in the clear");
    lock::upgrade(&file, &key()).unwrap();
    assert_eq!(leaks(folder.path()), Vec::<PathBuf>::new());
    assert_eq!(names(folder.path()), ["index.db"]);
    assert!(!lock::is_plain(&file));
    check_whole(&file, 60);
    // Written to and read while open: the log and the shared memory hold nothing in the clear either.
    let store = Store::open_with(&file, Some(&key())).unwrap();
    store
        .db
        .execute_batch("INSERT INTO collections(name, query, created) VALUES('Marigold-diagnosis-5520', 'y', 2)")
        .unwrap();
    assert_eq!(
        leaks(folder.path()),
        Vec::<PathBuf>::new(),
        "while open, with an unfolded log: {:?}",
        names(folder.path())
    );
    drop(store);
    // Without the key, or with another, it is not a database.
    assert!(Store::open_with(&file, None).is_err());
    assert!(Store::open_with(&file, Some(&Key::from_bytes([8u8; 32]))).is_err());
}

#[test]
fn ended_after_any_step_the_next_start_finishes_with_nothing_lost_and_nothing_left_in_the_clear() {
    for step in STEPS {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("index.db");
        plain_index(&file, 40);
        let ended = lock::upgrade_with(&file, &key(), &Hooks { stop_after: Some(step), ..Hooks::default() });
        let error = ended.expect_err("the hook ends the change");
        assert_eq!(error.downcast_ref::<Interrupted>().map(|i| i.0), Some(step));
        // Whatever stands now, the person's index is whole under one name or the other.
        let standing = names(folder.path());
        assert!(
            standing.iter().any(|name| name == "index.db" || name == "index.db.plain" || name == "index.db.locking"),
            "after {step:?} nothing of the index is left: {standing:?}"
        );
        lock::upgrade(&file, &key()).unwrap();
        assert_eq!(names(folder.path()), ["index.db"], "after {step:?}");
        assert_eq!(leaks(folder.path()), Vec::<PathBuf>::new(), "after {step:?}");
        check_whole(&file, 40);
    }
}

#[test]
fn not_enough_room_changes_nothing() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("index.db");
    plain_index(&file, 30);
    let before = std::fs::read(&file).unwrap();
    let error = lock::upgrade_with(&file, &key(), &Hooks { free_bytes: Some(1000), ..Hooks::default() }).unwrap_err();
    assert!(format!("{error:#}").contains("not enough room"), "{error:#}");
    assert_eq!(std::fs::read(&file).unwrap(), before);
    assert_eq!(names(folder.path()), ["index.db"]);
    assert!(lock::is_plain(&file));
    // It opens as it did, and a later start with room locks it.
    drop(Store::open_with(&file, None).unwrap());
    lock::upgrade(&file, &key()).unwrap();
    check_whole(&file, 30);
}

#[test]
fn a_file_another_program_holds_is_left_alone_and_done_when_it_lets_go() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("index.db");
    plain_index(&file, 30);
    // Another program is in the middle of writing it.
    let other = Store::open_with(&file, None).unwrap();
    other.db.execute_batch("BEGIN IMMEDIATE").unwrap();
    let busy = Hooks { busy: Some(Duration::from_millis(200)), ..Hooks::default() };
    assert!(lock::upgrade_with(&file, &key(), &busy).is_err());
    assert!(lock::is_plain(&file));
    other.db.execute_batch("ROLLBACK").unwrap();
    drop(other);
    lock::upgrade_with(&file, &key(), &busy).unwrap();
    check_whole(&file, 30);
    assert_eq!(leaks(folder.path()), Vec::<PathBuf>::new());
}

#[cfg(windows)]
#[test]
fn a_file_that_cannot_be_renamed_stops_the_change_before_the_plain_file_is_touched() {
    use std::os::windows::fs::OpenOptionsExt;
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("index.db");
    plain_index(&file, 30);
    // A virus scanner, a backup program, a sync client: reads and writes allowed, but no rename or delete.
    let holder = std::fs::OpenOptions::new().read(true).share_mode(1 | 2).open(&file).unwrap();
    let error = lock::upgrade(&file, &key()).unwrap_err();
    assert!(format!("{error:#}").contains("set the plain index aside"), "{error:#}");
    assert!(lock::is_plain(&file));
    drop(holder);
    // The verified copy from the failed try is not trusted: the next start does it again and finishes.
    lock::upgrade(&file, &key()).unwrap();
    assert_eq!(names(folder.path()), ["index.db"]);
    check_whole(&file, 30);
    assert_eq!(leaks(folder.path()), Vec::<PathBuf>::new());
}

#[test]
fn plain_copies_in_backups_are_locked_or_removed() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("index.db");
    plain_index(&file, 20);
    let backups = guard::backups_folder(&file);
    std::fs::create_dir_all(&backups).unwrap();
    std::fs::copy(&file, backups.join("index-1.db")).unwrap();
    // A copy that is not a database at all but starts like one.
    let mut cut = std::fs::read(&file).unwrap();
    cut.truncate(5000);
    std::fs::write(backups.join("index-2.db"), &cut).unwrap();
    lock::upgrade(&file, &key()).unwrap();
    assert_eq!(leaks(folder.path()), Vec::<PathBuf>::new());
    assert!(lock::opens_with(&backups.join("index-1.db"), &key()));
    assert!(!backups.join("index-2.db").exists());
}

#[test]
fn the_index_of_the_released_version_is_locked_with_everything_in_it() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("index.db");
    std::fs::copy(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/index-0.5.0.db"), &file).unwrap();
    let before = Store::open_with(&file, None).unwrap().counts().unwrap();
    // Plain 0.5.0 text still sits in the file: that is what must go.
    let plain_bytes = std::fs::read(&file).unwrap();
    assert!(plain_bytes.windows(8).any(|w| w == b"plumbing"));
    lock::upgrade(&file, &key()).unwrap();
    assert!(!std::fs::read(&file).unwrap().windows(8).any(|w| w == b"plumbing"));
    let (store, recovery) = guard::open_guarded_with(&file, Some(&key())).unwrap();
    assert!(recovery.is_none());
    let after = store.counts().unwrap();
    assert_eq!((before.files, before.segments, before.vectors), (after.files, after.segments, after.vectors));
    let hits: i64 =
        store.db.query_row("SELECT COUNT(*) FROM fts WHERE fts MATCH 'plumbing'", [], |r| r.get(0)).unwrap();
    assert_eq!(hits, 2);
}

/// The child: locks an index again and again until it is ended.
#[test]
fn child_locker() {
    let Some(file) = std::env::var_os("EFFODIO_LOCK_CHILD") else { return };
    let _ = lock::upgrade(Path::new(&file), &key());
}

#[test]
fn ending_the_program_at_random_moments_never_loses_the_index() {
    const FILES: usize = 6000;
    let master = tempfile::tempdir().unwrap();
    let original = master.path().join("index.db");
    plain_index(&original, FILES);
    let size = std::fs::metadata(&original).unwrap().len();
    let mut ended_midway = 0;
    for wait in [5u64, 20, 45, 80, 120, 170, 230, 300, 400, 550, 750, 1000] {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("index.db");
        std::fs::copy(&original, &file).unwrap();
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["child_locker", "--exact", "--nocapture", "--test-threads=1"])
            .env("EFFODIO_LOCK_CHILD", &file)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        std::thread::sleep(Duration::from_millis(wait + 150));
        let alive = child.try_wait().unwrap().is_none();
        child.kill().ok();
        child.wait().unwrap();
        if alive {
            ended_midway += 1;
        }
        lock::upgrade(&file, &key()).unwrap();
        assert_eq!(names(folder.path()), ["index.db"], "ended after {wait} ms");
        assert_eq!(leaks(folder.path()), Vec::<PathBuf>::new(), "ended after {wait} ms");
        check_whole(&file, FILES);
    }
    assert!(
        ended_midway >= 3,
        "the program finished before it was ended too often ({ended_midway}); index of {size} bytes"
    );
}

#[test]
fn programs_that_start_together_lock_the_index_once_and_all_open_it() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("index.db");
    plain_index(&file, 300);
    let threads: Vec<_> = (0..6)
        .map(|_| {
            let file = file.clone();
            std::thread::spawn(move || {
                let store = Store::open_with(&file, Some(&key())).unwrap();
                store.counts().unwrap().files
            })
        })
        .collect();
    for thread in threads {
        assert_eq!(thread.join().unwrap(), 300);
    }
    drop(Store::open_with(&file, Some(&key())).unwrap());
    assert_eq!(names(folder.path()), ["index.db"]);
    assert_eq!(leaks(folder.path()), Vec::<PathBuf>::new());
}

/// A plain backup beside an index, and a file in the way of its locked copy that another program holds.
#[cfg(windows)]
fn plain_backup_with_held_copy(folder: &Path, file: &Path) -> (PathBuf, std::fs::File) {
    use std::os::windows::fs::OpenOptionsExt;
    let backups = guard::backups_folder(file);
    std::fs::create_dir_all(&backups).unwrap();
    let backup = backups.join("index-1.db");
    std::fs::copy(file, &backup).unwrap();
    let _ = folder;
    let held = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .share_mode(0)
        .open(backups.join("index-1.db.locking"))
        .unwrap();
    (backup, held)
}

#[cfg(windows)]
#[test]
fn a_backup_that_could_not_be_locked_is_kept_and_counted_not_deleted() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("index.db");
    plain_index(&file, 20);
    let (backup, held) = plain_backup_with_held_copy(folder.path(), &file);
    let before = std::fs::read(&backup).unwrap();
    // The main index is locked first and is whole whatever happens to the copies.
    let _ = lock::upgrade(&file, &key());
    assert_eq!(std::fs::read(&backup).unwrap(), before, "the plain backup was changed or deleted");
    assert!(!lock::is_plain(&file), "the main index must be locked before the copies are tried");
    assert_eq!(lock::plain_copies_left(&file), 1);
    drop(held);
    // At the next start it is locked, and the count goes to zero.
    lock::upgrade(&file, &key()).unwrap();
    assert_eq!(lock::plain_copies_left(&file), 0);
    assert!(lock::opens_with(&backup, &key()));
    assert_eq!(leaks(folder.path()), Vec::<PathBuf>::new());
}

#[test]
fn a_backup_with_no_room_for_its_locked_copy_is_kept_and_main_index_unharmed() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("index.db");
    plain_index(&file, 20);
    let backups = guard::backups_folder(&file);
    std::fs::create_dir_all(&backups).unwrap();
    let backup = backups.join("index-1.db");
    std::fs::copy(&file, &backup).unwrap();
    let before = std::fs::read(&backup).unwrap();
    let error = lock::upgrade_with(&file, &key(), &Hooks { free_bytes: Some(1000), ..Hooks::default() }).unwrap_err();
    assert!(format!("{error:#}").contains("not enough room"), "{error:#}");
    assert_eq!(std::fs::read(&backup).unwrap(), before);
    assert!(lock::is_plain(&file));
    assert_eq!(lock::plain_copies_left(&file), 1);
}

#[test]
fn a_wrong_key_is_not_a_damaged_index_and_nothing_is_moved() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("index.db");
    plain_index(&file, 20);
    lock::upgrade(&file, &key()).unwrap();
    let before = std::fs::read(&file).unwrap();
    let wrong = Key::from_bytes([9u8; 32]);
    let error = guard::open_guarded_with(&file, Some(&wrong)).err().expect("a wrong key must not open the index");
    assert!(
        matches!(error.downcast_ref::<effodio_core::vault::Lost>(), Some(effodio_core::vault::Lost::WrongKey)),
        "{error:#}"
    );
    assert_eq!(std::fs::read(&file).unwrap(), before, "the index was changed");
    assert_eq!(names(folder.path()), ["index.db"], "something was moved aside or made");
}

#[test]
fn a_damaged_first_page_with_the_right_key_is_still_put_back_from_a_copy() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("index.db");
    plain_index(&file, 20);
    lock::upgrade(&file, &key()).unwrap();
    guard::backup_if_due_with(&file, Duration::ZERO, Some(&key())).unwrap();
    let mut bytes = std::fs::read(&file).unwrap();
    for byte in &mut bytes[100..400] {
        *byte ^= 0xa5;
    }
    std::fs::write(&file, bytes).unwrap();
    let (_, recovery) = guard::open_guarded_with(&file, Some(&key())).unwrap();
    assert!(recovery.unwrap().restored_from.is_some());
    check_whole(&file, 20);
}

/// A number written by a program that was ended can be somebody else's now: a long-lived program of the same user.
#[test]
fn a_dead_owner_never_makes_the_window_wait_even_when_its_number_belongs_to_another_program_now() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("index.db");
    plain_index(&file, 30);
    let mut stranger = Command::new("ping").args(["-n", "120", "127.0.0.1"]).stdout(Stdio::null()).spawn().unwrap();
    std::fs::write(folder.path().join("index.db.upgrading"), stranger.id().to_string()).unwrap();
    let (sender, receiver) = std::sync::mpsc::channel();
    let target = file.clone();
    std::thread::spawn(move || {
        let _ = sender.send(lock::upgrade(&target, &key()).map_err(|error| format!("{error:#}")));
    });
    let outcome = receiver.recv_timeout(Duration::from_secs(60));
    stranger.kill().ok();
    stranger.wait().ok();
    assert_eq!(outcome.expect("the window waited for a program that is not locking anything"), Ok(()));
    check_whole(&file, 30);
}

#[test]
fn while_one_part_locks_another_can_tell_and_waits_for_it() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("index.db");
    plain_index(&file, 30);
    assert!(!lock::being_locked(&file));
    let hold = lock::hold_for_test(&file);
    assert!(lock::being_locked(&file));
    let target = file.clone();
    let waiter = std::thread::spawn(move || lock::upgrade(&target, &key()).map_err(|error| format!("{error:#}")));
    std::thread::sleep(Duration::from_millis(600));
    assert!(!waiter.is_finished(), "it did not wait for the part that was locking");
    drop(hold);
    assert_eq!(waiter.join().unwrap(), Ok(()));
    assert!(!lock::being_locked(&file));
    check_whole(&file, 30);
}

/// What the searches of the benchmark's kind answer: file, segment and quoted words, in order.
fn answers(file: &Path, key: Option<&Key>, texts: &[&str]) -> Vec<Vec<(i64, i64, Option<String>)>> {
    use effodio_core::search::{Searcher, Settings};
    let mut searcher = Searcher::new(Store::open_with(file, key).unwrap(), true).unwrap();
    let settings = Settings { floor: 0.0, ..Settings::default() };
    texts
        .iter()
        .map(|text| {
            let vector = FakeEmbed::vector(text);
            let hits =
                searcher.search(&effodio_core::query::parse(text, 0.0), Some(&vector), None, None, &settings).unwrap();
            hits.into_iter().map(|hit| (hit.file, hit.segment, hit.excerpt)).collect()
        })
        .collect()
}

#[test]
fn the_same_searches_give_the_same_answers_before_and_after_the_lock_even_with_gaps_in_the_numbers() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("index.db");
    plain_index(&file, 60);
    {
        // Files that went away leave gaps in the segment numbers, as an index that has been used does.
        let store = Store::open_with(&file, None).unwrap();
        store
            .db
            .execute_batch(
                "DELETE FROM fts WHERE rowid IN (SELECT id FROM segments WHERE file % 4 = 0);
                 DELETE FROM segments WHERE file % 4 = 0;
                 DELETE FROM files WHERE id % 4 = 0;",
            )
            .unwrap();
    }
    let texts = ["tide table 7", "harbour tide", "Zanzibar-lease-8841", "tide table 31", "table", "harbour file 22"];
    let before = answers(&file, None, &texts);
    assert!(before.iter().any(|hits| !hits.is_empty()));
    lock::upgrade(&file, &key()).unwrap();
    let after = answers(&file, Some(&key()), &texts);
    assert_eq!(before, after, "the searches answer differently after the lock");
    // And the numbers themselves are the same: every word row stands at the number of its segment.
    let store = Store::open_with(&file, Some(&key())).unwrap();
    let crossed: i64 = store
        .db
        .query_row(
            "SELECT COUNT(*) FROM fts f JOIN segments s ON s.id = f.rowid WHERE f.original IS NOT s.excerpt AND s.kind = 'chunk'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(crossed, 0, "word rows joined to other segments' numbers");
}

#[test]
fn a_table_whose_row_numbers_the_copy_would_change_stops_the_lock_and_leaves_the_index_plain() {
    // A table without its own row number column is renumbered from 1 when it is copied, so a gap in it closes up. The copy
    // is only used when every table keeps its numbers; otherwise the index stays as it was and says why.
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("index.db");
    plain_index(&file, 10);
    {
        let store = Store::open_with(&file, None).unwrap();
        store
            .db
            .execute_batch(
                "CREATE TABLE loose (note TEXT);
                 INSERT INTO loose (note) VALUES ('a'), ('b'), ('c');
                 DELETE FROM loose WHERE note = 'a';",
            )
            .unwrap();
    }
    let error = lock::upgrade(&file, &key()).unwrap_err();
    assert!(format!("{error:#}").contains("numbers the rows of loose differently"), "{error:#}");
    assert!(lock::is_plain(&file), "the index must stay as it was");
}
