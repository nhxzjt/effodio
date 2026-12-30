#![no_main]
use effodio_core::due::{reading, scan, Order};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data).into_owned();
    let pieces = [text];
    let how = reading(&pieces, Order::DayFirst);
    for found in scan(&pieces[0], how) {
        assert!(found.line.is_char_boundary(found.at) && found.line.is_char_boundary(found.at + found.len));
    }
});
