//! Pictures as packed RGB, turned the way their EXIF says, plus what the camera wrote about them.

use super::Picture;
use anyhow::{anyhow, Result};
use image::{DynamicImage, ImageDecoder, ImageReader};
use std::path::Path;

/// Larger pictures are scaled down as they're read: the model looks at far fewer pixels anyway.
pub(crate) const MAX_SIDE: u32 = 4096;

/// The picture in the file, read by the reader process when there is one (see `sandbox`).
pub fn load(path: &Path) -> Result<Picture> {
    load_with_exif(path).map(|(picture, _)| picture)
}

/// The picture and what the camera wrote about it, from one read of the file.
pub fn load_with_exif(path: &Path) -> Result<(Picture, serde_json::Map<String, serde_json::Value>)> {
    load_with_words(path, false).map(|(picture, exif, _)| (picture, exif))
}

/// As `load_with_exif`, and with the words Windows reads in the picture when `ocr` is asked and the reader process did
/// the reading; `None` leaves the words to the caller.
pub fn load_with_words(
    path: &Path, ocr: bool,
) -> Result<(Picture, serde_json::Map<String, serde_json::Value>, Option<super::sandbox::Words>)> {
    match super::sandbox::picture_with_exif(path, ocr) {
        Ok(all) => Ok(all),
        // The reader had to be ended for this file, or there is none: no other decoder in this process may open it.
        Err(error) if super::sandbox::is_unreadable(&error) || super::sandbox::is_no_reader(&error) => Err(error),
        Err(error) => {
            // HEIC, AVIF, RAW and whatever else Windows has a codec for: the reader opens them too.
            #[cfg(windows)]
            match super::sandbox::wic_picture(path, ocr) {
                Ok(all) => return Ok(all),
                Err(second) if super::sandbox::is_unreadable(&second) || super::sandbox::is_no_reader(&second) => {
                    return Err(second);
                }
                Err(_) => {}
            }
            phone_picture(path).ok_or(error)
        }
    }
}

type Loaded = (Picture, serde_json::Map<String, serde_json::Value>, Option<super::sandbox::Words>);

fn phone_picture(path: &Path) -> Option<Loaded> {
    if !matches!(crate::kinds::extension(path).as_str(), "heic" | "heif" | "avif") {
        return None;
    }
    let exif = super::sandbox::exif_of(path).ok()?;
    let picture = super::media::still(path).ok()?;
    Some((shrunk(picture), exif, None))
}

fn shrunk(picture: Picture) -> Picture {
    let (width, height) = (picture.width as u32, picture.height as u32);
    if width <= MAX_SIDE && height <= MAX_SIDE {
        return picture;
    }
    match image::RgbImage::from_raw(width, height, picture.rgb) {
        Some(whole) => from_dynamic(DynamicImage::ImageRgb8(whole).resize(
            MAX_SIDE,
            MAX_SIDE,
            image::imageops::FilterType::Triangle,
        )),
        None => Picture { width: 0, height: 0, rgb: Vec::new() },
    }
}

/// The picture in the bytes of a file, in this process: this is what the reader process runs.
pub fn load_bytes(bytes: &[u8]) -> Result<Picture> {
    let mut reader = ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(1 << 30);
    reader.limits(limits);
    let mut decoder = reader.into_decoder()?;
    // What the picture says it is must fit in memory before anything is made for it: a header of a few bytes can claim
    // eleven gigabytes of pixels.
    if decoder.total_bytes() > MAX_DECODED_BYTES {
        return Err(anyhow!(OVERSIZE));
    }
    let orientation = decoder.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut picture = DynamicImage::from_decoder(decoder)?;
    if picture.width() > MAX_SIDE || picture.height() > MAX_SIDE {
        picture = picture.resize(MAX_SIDE, MAX_SIDE, image::imageops::FilterType::Triangle);
    }
    picture.apply_orientation(orientation);
    Ok(from_dynamic(picture))
}

/// Transparent pixels over white, as a viewer shows them.
pub fn from_dynamic(picture: DynamicImage) -> Picture {
    let (width, height) = (picture.width() as usize, picture.height() as usize);
    let rgb = if picture.color().has_alpha() {
        let rgba = picture.into_rgba8();
        let mut out = Vec::with_capacity(width * height * 3);
        for pixel in rgba.pixels() {
            let alpha = pixel[3] as u32;
            for channel in 0..3 {
                out.push(((pixel[channel] as u32 * alpha + 255 * (255 - alpha)) / 255) as u8);
            }
        }
        out
    } else {
        picture.into_rgb8().into_raw()
    };
    Picture { width, height, rgb }
}

pub fn decode_bytes(bytes: &[u8]) -> Result<Picture> {
    let fail = |error: &dyn std::fmt::Display| anyhow!("can't read the picture: {error}");
    let decoder = ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| fail(&e))?
        .into_decoder()
        .map_err(|e| fail(&e))?;
    if decoder.total_bytes() > MAX_DECODED_BYTES {
        return Err(fail(&"it says it is larger than can be read safely"));
    }
    Ok(from_dynamic(DynamicImage::from_decoder(decoder).map_err(|e| fail(&e))?))
}

/// What is said of a picture whose header claims more pixels than can be held.
pub const OVERSIZE: &str = "the picture says it is larger than can be read safely";

/// The most pixel memory a picture may claim.
const MAX_DECODED_BYTES: u64 = 1 << 30;

/// Puts a cached picture in place whole or not at all: written beside the target first, then renamed to it, so a
/// crash or a full disk never leaves half a picture under the name that is trusted.
pub fn write_cache(target: &std::path::Path, bytes: &[u8]) -> Result<()> {
    // Under the vault the picture is locked before it touches the disk (see `private`).
    crate::private::write_file(target, bytes)
}

/// A cached picture's bytes: unlocked when it was locked, as they are when it is plain. `None` when it is not whole.
pub fn read_cache(path: &std::path::Path) -> Option<Vec<u8>> {
    let bytes = crate::private::read_file(path).ok()?;
    looks_whole(&bytes).then_some(bytes)
}

fn looks_whole(bytes: &[u8]) -> bool {
    let length = bytes.len();
    if length < 16 {
        return false;
    }
    let (head, tail) = (&bytes[..8], &bytes[length - 8..]);
    let jpeg = head[..2] == [0xff, 0xd8] && tail[6..] == [0xff, 0xd9];
    let png = head == b"\x89PNG\r\n\x1a\n" && tail[..4] == *b"IEND";
    jpeg || png
}

/// Whether a cached JPEG or PNG is complete: it starts and ends as such a file does. A cache made by an older version
/// may hold a file cut short by a crash; that one is made again.
pub fn is_whole(path: &std::path::Path) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    if crate::vault::active() {
        // A picture that is not locked is one from before the vault: it is made again, locked, over the plain one.
        return std::fs::read(path)
            .ok()
            .and_then(|bytes| crate::vault::current().and_then(|key| crate::private::unlock_bytes(&key, path, &bytes)))
            .and_then(|opened| opened.ok())
            .is_some_and(|bytes| looks_whole(&bytes));
    }
    let Ok(mut file) = std::fs::File::open(path) else { return false };
    let Ok(length) = file.metadata().map(|m| m.len()) else { return false };
    let (mut head, mut tail) = ([0u8; 8], [0u8; 8]);
    if length < 16
        || file.read_exact(&mut head).is_err()
        || file.seek(SeekFrom::Start(length - 8)).is_err()
        || file.read_exact(&mut tail).is_err()
    {
        return false;
    }
    let jpeg = head[..2] == [0xff, 0xd8] && tail[6..] == [0xff, 0xd9];
    let png = head == *b"\x89PNG\r\n\x1a\n" && tail[..4] == *b"IEND";
    jpeg || png
}

/// A picture as JPEG bytes (thumbnails, and frames handed to the interface).
pub fn jpeg(picture: &Picture, quality: u8) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality);
    image::ImageEncoder::write_image(
        encoder,
        &picture.rgb,
        picture.width as u32,
        picture.height as u32,
        image::ExtendedColorType::Rgb8,
    )?;
    Ok(out)
}

/// What the camera recorded: when the picture was taken, with what, and where.
pub fn exif(path: &Path) -> serde_json::Map<String, serde_json::Value> {
    super::sandbox::exif_of(path).unwrap_or_default()
}

/// The same from the bytes of the file, in this process: this is what the reader process runs.
pub fn exif_bytes(bytes: &[u8]) -> serde_json::Map<String, serde_json::Value> {
    let mut out = serde_json::Map::new();
    let Ok(data) = exif::Reader::new().read_from_container(&mut std::io::Cursor::new(bytes)) else { return out };
    let text = |tag: exif::Tag| -> Option<String> {
        data.get_field(tag, exif::In::PRIMARY)
            .map(|field| field.display_value().to_string().trim_matches('"').trim().to_string())
            .filter(|value| !value.is_empty())
    };
    if let Some(taken) = text(exif::Tag::DateTimeOriginal).or_else(|| text(exif::Tag::DateTime)) {
        out.insert("taken".into(), taken.into());
    }
    let camera = [text(exif::Tag::Make), text(exif::Tag::Model)].into_iter().flatten().collect::<Vec<_>>().join(" ");
    if !camera.is_empty() {
        out.insert("camera".into(), camera.into());
    }
    let degrees = |tag: exif::Tag, reference: exif::Tag| -> Option<f64> {
        let field = data.get_field(tag, exif::In::PRIMARY)?;
        let exif::Value::Rational(parts) = &field.value else { return None };
        if parts.len() < 3 {
            return None;
        }
        let value = parts[0].to_f64() + parts[1].to_f64() / 60.0 + parts[2].to_f64() / 3600.0;
        let negative = text(reference).is_some_and(|r| r.starts_with('S') || r.starts_with('W'));
        Some(if negative { -value } else { value })
    };
    if let (Some(latitude), Some(longitude)) = (
        degrees(exif::Tag::GPSLatitude, exif::Tag::GPSLatitudeRef),
        degrees(exif::Tag::GPSLongitude, exif::Tag::GPSLongitudeRef),
    ) {
        if latitude.is_finite() && longitude.is_finite() && (latitude != 0.0 || longitude != 0.0) {
            out.insert("lat".into(), ((latitude * 1e5).round() / 1e5).into());
            out.insert("lon".into(), ((longitude * 1e5).round() / 1e5).into());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transparent_pixels_sit_on_white() {
        let mut image = image::RgbaImage::new(2, 1);
        image.put_pixel(0, 0, image::Rgba([0, 0, 0, 0]));
        image.put_pixel(1, 0, image::Rgba([10, 20, 30, 255]));
        let picture = from_dynamic(DynamicImage::ImageRgba8(image));
        assert_eq!(picture.rgb, vec![255, 255, 255, 10, 20, 30]);
    }

    #[test]
    fn pictures_round_trip_through_files() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a.png");
        image::RgbImage::from_fn(40, 20, |x, _| image::Rgb([(x * 6) as u8, 100, 50])).save(&path).unwrap();
        let picture = load(&path).unwrap();
        assert_eq!((picture.width, picture.height), (40, 20));
        assert_eq!(&picture.rgb[..3], &[0, 100, 50]);
        let small = picture.fit(10);
        assert_eq!((small.width, small.height), (10, 5));
        assert!(jpeg(&picture, 80).unwrap().starts_with(&[0xFF, 0xD8]));
    }
}

#[cfg(test)]
mod cache_tests {
    use super::*;

    #[test]
    fn a_cut_short_picture_is_not_whole() {
        let folder = tempfile::tempdir().unwrap();
        let picture = Picture { width: 64, height: 64, rgb: vec![120; 64 * 64 * 3] };
        let bytes = jpeg(&picture, 80).unwrap();
        let good = folder.path().join("good.jpg");
        write_cache(&good, &bytes).unwrap();
        assert!(is_whole(&good));
        assert!(!good.with_extension("tmp").exists());
        let cut = folder.path().join("cut.jpg");
        std::fs::write(&cut, &bytes[..bytes.len() / 2]).unwrap();
        assert!(!is_whole(&cut));
        assert!(!is_whole(&folder.path().join("missing.jpg")));
        let png = folder.path().join("a.png");
        image::RgbImage::from_raw(32, 32, vec![9; 32 * 32 * 3]).unwrap().save(&png).unwrap();
        assert!(is_whole(&png));
        let all = std::fs::read(&png).unwrap();
        std::fs::write(&png, &all[..all.len() - 12]).unwrap();
        assert!(!is_whole(&png));
    }
}
