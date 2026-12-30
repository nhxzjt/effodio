use effodio_core::crawler::{crawl, Root};
use effodio_core::due::{self, Day, Order};
use effodio_core::indexer::{FakeEmbed, Indexer, Options};
use effodio_core::rules::Custom;
use effodio_core::store::Store;
use std::fs;
use std::path::Path;
use std::sync::atomic::AtomicBool;

fn day(number: i64) -> Day {
    Day::from_number(Day::new(2027, 1, 10).unwrap().number() + number)
}

fn index(folder: &Path, store: &mut Store) {
    let files = folder.join("files");
    let roots = vec![Root { path: files.clone(), exclude: vec![] }];
    let found = crawl(&roots, &Custom::default(), &AtomicBool::new(false));
    store.reconcile(&[files], &found.files).unwrap();
    let (stop, pause) = (AtomicBool::new(false), AtomicBool::new(false));
    let options = Options { ocr: false, ..Options::default() };
    Indexer { store, embed: &mut FakeEmbed, options, stop: &stop, pause: &pause }.run(|_| {}).unwrap();
}

fn world(files: &[(&str, &str)]) -> (tempfile::TempDir, Store) {
    let folder = tempfile::tempdir().unwrap();
    fs::create_dir_all(folder.path().join("files")).unwrap();
    for (name, text) in files {
        fs::write(folder.path().join("files").join(name), text).unwrap();
    }
    let mut store = Store::open(&folder.path().join("index.db")).unwrap();
    index(folder.path(), &mut store);
    (folder, store)
}

fn look(store: &mut Store) -> usize {
    let mut checked = 0;
    loop {
        let step = due::look(&mut store.db, 2, Order::DayFirst).unwrap();
        checked += step.checked;
        if step.left == 0 {
            return checked;
        }
    }
}

fn names(rows: &[due::Row]) -> Vec<(String, String)> {
    let name = |path: &str| Path::new(path).file_name().unwrap().to_string_lossy().into_owned();
    rows.iter().map(|row| (row.day.clone(), name(&row.path))).collect()
}

const LEASE: &str = "The lease of the flat ends on 31 January 2027 unless it is renewed in writing.\n";
const BILL: &str = "Water bill number 42 for the flat. Please pay by 12 January 2027.\n";
const NOTE: &str = "A quiet note about the garden and the weather of the week, with no day in it.\n";

#[test]
fn a_file_with_curly_quotes_and_bullets_leaves_the_others_their_dates() {
    let letter =
        "Thank you for your stay. “The deposit” is held until 5 February 2027.\n• Keys; • due by 3 February 2027\n";
    let (_folder, mut store) = world(&[("a letter.txt", letter), ("bill.txt", BILL), ("lease.txt", LEASE)]);
    assert_eq!(look(&mut store), 3);
    let rows = due::list(&store.db, day(0), None, false).unwrap();
    let found = names(&rows);
    for (day, name) in [("2027-01-12", "bill.txt"), ("2027-01-31", "lease.txt"), ("2027-02-03", "a letter.txt")] {
        assert!(found.contains(&(day.into(), name.into())), "{name}: {found:?}");
    }
}

#[test]
fn every_file_is_looked_at_once_and_a_changed_one_again() {
    let (folder, mut store) = world(&[("lease.txt", LEASE), ("bill.txt", BILL), ("note.txt", NOTE)]);
    assert_eq!(look(&mut store), 3);
    assert_eq!(look(&mut store), 0);
    let rows = due::list(&store.db, day(0), None, false).unwrap();
    assert_eq!(names(&rows), [("2027-01-12".into(), "bill.txt".into()), ("2027-01-31".into(), "lease.txt".into())]);
    assert_eq!((rows[0].kind.as_str(), rows[0].date.as_str()), ("pay", "12 January 2027"));
    fs::write(
        folder.path().join("files/bill.txt"),
        "Water bill number 43 for the flat. Please pay by 12 February 2027.\n",
    )
    .unwrap();
    index(folder.path(), &mut store);
    assert_eq!(look(&mut store), 1);
    let rows = due::list(&store.db, day(0), None, false).unwrap();
    assert_eq!(names(&rows), [("2027-01-31".into(), "lease.txt".into()), ("2027-02-12".into(), "bill.txt".into())]);
    fs::remove_file(folder.path().join("files/lease.txt")).unwrap();
    index(folder.path(), &mut store);
    assert_eq!(due::list(&store.db, day(0), None, false).unwrap().len(), 1);
}

#[test]
fn copies_are_one_line_and_done_covers_them_all() {
    let (_folder, mut store) = world(&[("bill.txt", BILL), ("bill (1).txt", BILL), ("lease.txt", LEASE)]);
    look(&mut store);
    let rows = due::list(&store.db, day(0), None, false).unwrap();
    assert_eq!((rows.len(), rows[0].copies, rows[1].copies), (2, 1, 0));
    assert_eq!(due::list_all(&store.db, day(0), None, false).unwrap().len(), 3);
    due::set_done(&store.db, rows[0].id, true).unwrap();
    assert_eq!(names(&due::list(&store.db, day(0), None, false).unwrap()), [("2027-01-31".into(), "lease.txt".into())]);
    let all = due::list(&store.db, day(0), None, true).unwrap();
    assert!(all[0].is_done && !all[1].is_done);
    due::clear(&store.db).unwrap();
    look(&mut store);
    assert_eq!(due::list(&store.db, day(0), None, false).unwrap().len(), 1);
    let again = due::list(&store.db, day(0), None, true).unwrap();
    due::set_done(&store.db, again[0].id, false).unwrap();
    assert_eq!(due::list(&store.db, day(0), None, false).unwrap().len(), 2);
}

#[test]
fn each_notice_comes_once() {
    let (_folder, mut store) = world(&[("bill.txt", BILL), ("lease.txt", LEASE)]);
    look(&mut store);
    let tell = |today: Day| {
        let found = due::to_tell(&store.db, today).unwrap();
        due::told(&store.db, &found).unwrap();
        found.iter().map(|(row, left)| (row.day.clone(), *left)).collect::<Vec<_>>()
    };
    assert_eq!(tell(day(-9)), []);
    assert_eq!(tell(day(-4)), [("2027-01-12".to_string(), 6)]);
    assert_eq!(tell(day(-4)), []);
    assert_eq!(tell(day(0)), []);
    assert_eq!(tell(day(1)), [("2027-01-12".to_string(), 1)]);
    assert_eq!(tell(day(2)), [("2027-01-12".to_string(), 0)]);
    assert_eq!(tell(day(2)), []);
    assert_eq!(tell(day(3)), []);
    assert_eq!(tell(day(21)), [("2027-01-31".to_string(), 0)]);
}

#[test]
fn a_calendar_file_holds_whole_days_and_safe_text() {
    let (_folder, mut store) = world(&[
        ("a, b; c.txt", BILL),
        (
            "thue nha.txt",
            "Hợp đồng thuê nhà có hiệu lực đến ngày 31/01/2027, sau đó hai bên thỏa thuận lại; xem phụ lục.\n",
        ),
    ]);
    look(&mut store);
    let text = due::calendar(&due::list(&store.db, day(0), None, false).unwrap(), day(0));
    assert!(text.starts_with("BEGIN:VCALENDAR\r\n") && text.ends_with("END:VCALENDAR\r\n"));
    assert_eq!(text.matches("BEGIN:VEVENT").count(), 2);
    assert!(text.contains("DTSTART;VALUE=DATE:20270112\r\nDTEND;VALUE=DATE:20270113\r\n"), "{text}");
    let whole = text.replace("\r\n ", "");
    assert!(whole.contains("SUMMARY:pay by: a\\, b\\; c.txt"), "{whole}");
    assert!(whole.contains("hiệu lực đến ngày 31/01/2027\\, sau đó"), "{whole}");
    assert!(text.split("\r\n").all(|line| line.len() <= 75), "{text}");
}
