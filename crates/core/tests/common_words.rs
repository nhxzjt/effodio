//! A word found in nearly every segment ranks nothing, so it must not cost anything either: a query with it takes about
//! as long as the same query without it, and a query of only such words is answered from a bounded, newest-first set.

use effodio_core::query;
use effodio_core::search::{Searcher, Settings};
use effodio_core::store::Store;
use std::time::Instant;

const SEGMENTS: usize = 30_000;

fn index(file: &std::path::Path) {
    let store = Store::open_with(file, None).unwrap();
    store.db.execute_batch("BEGIN").unwrap();
    {
        let mut add_file = store
            .db
            .prepare("INSERT INTO files(id, path, root, kind, size, mtime, state) VALUES(?, ?, 'C:\\lib', 'doc', 100, 1000000, 'done')")
            .unwrap();
        let mut add_segment = store
            .db
            .prepare("INSERT INTO segments(id, file, kind, modality, loc, excerpt) VALUES(?, ?, 'chunk', 'text', ?, ?)")
            .unwrap();
        let mut add_words =
            store.db.prepare("INSERT INTO fts(rowid, name, body, original) VALUES(?, ?, ?, ?)").unwrap();
        for file in 0..SEGMENTS / 3 {
            add_file.execute((file as i64 + 1, format!("C:\\lib\\f{file}.txt"))).unwrap();
        }
        for segment in 0..SEGMENTS {
            let id = segment as i64 + 1;
            let words = format!("item{segment} group{} note", segment % 997);
            add_segment.execute((id, (segment / 3) as i64 + 1, (segment % 3 + 1) as f64, &words)).unwrap();
            add_words.execute((id, format!("f{}", segment / 3), &words, &words)).unwrap();
        }
    }
    store.db.execute_batch("COMMIT").unwrap();
}

fn fastest_ms(searcher: &mut Searcher, text: &str) -> (f64, Vec<i64>) {
    let settings = Settings { floor: 0.0, ..Settings::default() };
    let mut fastest = f64::MAX;
    let mut files = Vec::new();
    for _ in 0..25 {
        let started = Instant::now();
        let hits = searcher.search(&query::parse(text, 0.0), None, None, None, &settings).unwrap();
        fastest = fastest.min(started.elapsed().as_secs_f64() * 1000.0);
        files = hits.iter().map(|hit| hit.file).collect();
    }
    (fastest, files)
}

#[test]
fn a_word_in_every_segment_neither_costs_time_nor_changes_the_answer() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("index.db");
    index(&file);
    let mut searcher = Searcher::new(Store::open_with(&file, None).unwrap(), false).unwrap();
    let (rare, rare_files) = fastest_ms(&mut searcher, "group7");
    let (with_common, with_files) = fastest_ms(&mut searcher, "group7 note");
    eprintln!("rare {rare:.1} ms, with the common word {with_common:.1} ms");
    assert_eq!(rare_files.first(), with_files.first(), "the common word changed what comes first");
    assert_eq!(rare_files.len(), with_files.len());
    assert!(
        with_common < rare * 3.0 + 5.0,
        "the common word costs {with_common:.1} ms against {rare:.1} ms without it"
    );
}

#[test]
fn a_query_of_only_common_words_is_bounded_and_newest_first() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("index.db");
    index(&file);
    let mut searcher = Searcher::new(Store::open_with(&file, None).unwrap(), false).unwrap();
    let (rare, _) = fastest_ms(&mut searcher, "group7");
    let (only_common, files) = fastest_ms(&mut searcher, "note");
    eprintln!("rare {rare:.1} ms, only common {only_common:.1} ms, {} files", files.len());
    assert!(!files.is_empty() && files.len() <= 200, "{} files", files.len());
    // Newest first: the files of the last segments, which have the highest numbers.
    let newest = (SEGMENTS / 3) as i64;
    assert!(files.iter().all(|&f| f > newest - 700), "an old file came up for a common word: {files:?}");
    assert!(only_common < rare * 4.0 + 10.0, "{only_common:.1} ms against {rare:.1} ms for one rare word");
}
