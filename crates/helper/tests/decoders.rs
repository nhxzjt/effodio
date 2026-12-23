//! What only Windows can decode (picture formats with a codec of its own, PDF pages drawn as pictures, the words it reads
//! in a picture) is done by the reader process, in its container, not by the helper.

#![cfg(windows)]

use effodio_core::readers::sandbox::{self, Limits, Start};
use effodio_core::readers::{images, winrt};
use std::path::PathBuf;
use std::sync::Once;

fn reader() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let start =
            Start { program: PathBuf::from(env!("CARGO_BIN_EXE_effodio-helper")), arguments: vec!["reader".into()] };
        assert!(sandbox::install(start, Limits::default()));
    });
}

fn avif() -> PathBuf {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("core").join("tests").join("data");
    path.join("words.avif").canonicalize().unwrap()
}

#[test]
fn a_phone_picture_this_windows_has_no_codec_for_is_read_by_ffmpeg() {
    if effodio_core::readers::media::ffmpeg().is_none() {
        eprintln!("FFmpeg isn't here: skipped");
        return;
    }
    reader();
    let mut bytes = std::fs::read(avif()).unwrap();
    bytes[8..12].copy_from_slice(b"zzzz");
    let folder = tempfile::tempdir().unwrap();
    let unknown = folder.path().join("unknown.avif");
    std::fs::write(&unknown, &bytes).unwrap();
    assert!(winrt::decode(&unknown, 4096).is_err());
    assert!(sandbox::wic_picture(&unknown, false).is_err());
    let (picture, _, words) = images::load_with_words(&unknown, true).unwrap();
    assert_eq!((picture.width, picture.height), (960, 240));
    assert!(words.is_none());
    let other = folder.path().join("unknown.png");
    std::fs::write(&other, &bytes).unwrap();
    assert!(images::load_with_words(&other, true).is_err());
}

#[test]
#[ignore]
fn phone_pictures_named_by_the_person_are_read_by_the_sealed_reader() {
    let Some(files) = std::env::var_os("EFFODIO_PHONE_PICTURES") else { return };
    reader();
    for file in std::env::split_paths(&files) {
        let (picture, exif, _) = sandbox::wic_picture(&file, false).expect("the sealed reader could not decode it");
        let again = effodio_core::readers::media::still(&file).unwrap();
        println!(
            "{}: {}x{} sealed, {}x{} FFmpeg, {exif:?}",
            file.display(),
            picture.width,
            picture.height,
            again.width,
            again.height
        );
        assert_eq!((picture.width, picture.height), (again.width, again.height));
        let far = effodio_core::readers::media::difference(
            &effodio_core::readers::media::signature(&picture),
            &effodio_core::readers::media::signature(&again),
        );
        println!("difference {far:.4}");
        assert!(far < 0.03);
    }
}

/// A PDF with one page that has nothing written on it, as a scan has no text layer.
fn pdf_without_text() -> Vec<u8> {
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] /Contents 4 0 R >>".to_string(),
        "<< /Length 28 >>\nstream\n0 0 0 rg 20 20 160 160 re f\nendstream".to_string(),
    ];
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (number, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend(format!("{} 0 obj\n{body}\nendobj\n", number + 1).bytes());
    }
    let xref = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len() + 1).bytes());
    for offset in &offsets {
        out.extend(format!("{offset:010} 00000 n \n").bytes());
    }
    out.extend(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", offsets.len() + 1).bytes());
    out
}

/// Whether this Windows can read the words in a picture at all (it needs a language installed for it).
fn windows_reads_words() -> bool {
    winrt::ocr(&effodio_core::readers::Picture { width: 64, height: 64, rgb: vec![255; 64 * 64 * 3] }).is_ok()
}

#[test]
fn a_picture_only_windows_can_open_is_decoded_and_read_by_the_reader() {
    reader();
    // The same pixels as Windows gives in this process: the container changes nothing about what is seen. A Windows
    // without the AV1 codec (a build machine) cannot open the file anywhere, and then there is nothing to compare.
    let Ok(direct) = winrt::decode(&avif(), 4096) else {
        eprintln!("skipped: this Windows has no codec for AVIF");
        return;
    };
    let started = sandbox::started();
    let (picture, _, words) = images::load_with_words(&avif(), true).expect("the reader did not give the picture");
    assert_eq!((picture.width, picture.height), (960, 240));
    assert_eq!(direct.rgb, picture.rgb);
    assert!(sandbox::started() > started, "no reader was started for the picture");
    // The words came from the reader, not from this process.
    let words = words.expect("the words were left to this process");
    if windows_reads_words() {
        let words = words.expect("the reader could not read the words");
        assert!(words.to_lowercase().contains("lanternfish"), "the words in the picture: {words:?}");
    } else {
        assert!(words.is_err(), "the reader read words that this Windows cannot read: {words:?}");
    }
}

#[test]
fn pages_of_a_pdf_are_drawn_and_read_by_the_reader() {
    reader();
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("scan.pdf");
    std::fs::write(&file, pdf_without_text()).unwrap();
    let counted = sandbox::render_pdf_pages(&file, &[], 1280).unwrap();
    assert_eq!(counted.pages, 1);
    let drawn = sandbox::render_pdf_pages(&file, &[(0, true), (7, false)], 1280).unwrap();
    assert_eq!(drawn.pages, 1);
    assert_eq!(drawn.done.len(), 1, "a page that is not there must not be given");
    let (index, picture, words) = &drawn.done[0];
    assert_eq!(*index, 0);
    assert!(picture.width > 0 && picture.rgb.len() == picture.width * picture.height * 3);
    // The black square is on it.
    assert!(picture.rgb.iter().step_by(3).any(|value| *value < 40));
    assert_eq!(matches!(words, Some(Ok(_))), windows_reads_words(), "the words of the page: {words:?}");
    assert!(sandbox::started() > 0, "no reader was started");
}
