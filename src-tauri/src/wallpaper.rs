use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use crate::ledger::LedgerResult;

const MAX_IMAGE_BYTES: u64 = 100 * 1024 * 1024;
pub const IMAGE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "bmp"];
/// The blurred backdrop is baked once, so it never needs to be wider than this.
const BAKED_WIDTH: u32 = 1920;

fn image_extension(header: &[u8; 12]) -> Option<&'static str> {
    match header {
        bytes if bytes.starts_with(b"\x89PNG\r\n\x1a\n") => Some("png"),
        bytes if bytes.starts_with(b"\xff\xd8\xff") => Some("jpg"),
        bytes if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") => Some("gif"),
        bytes if bytes.starts_with(b"RIFF") && &bytes[8..] == b"WEBP" => Some("webp"),
        bytes if bytes.starts_with(b"BM") => Some("bmp"),
        _ => None,
    }
}

pub fn copy_image(source: &Path, directory: &Path) -> LedgerResult<PathBuf> {
    let mut image = File::open(source).map_err(|error| error.to_string())?;
    let metadata = image.metadata().map_err(|error| error.to_string())?;
    if !metadata.is_file() || metadata.len() > MAX_IMAGE_BYTES {
        return Err("Choose an image up to 100 MB.".into());
    }
    let mut header = [0; 12];
    image
        .read_exact(&mut header)
        .map_err(|_| "The selected image is incomplete.")?;
    let extension =
        image_extension(&header).ok_or("Choose a PNG, JPEG, GIF, WebP, or BMP image.")?;
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| error.to_string())?
        .as_nanos();
    let destination = directory.join(format!("wallpaper-{stamp}.{extension}"));
    fs::create_dir_all(directory).map_err(|error| error.to_string())?;
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&destination)
        .map_err(|error| error.to_string())?;
    let result = (|| -> io::Result<()> {
        output.write_all(&header)?;
        let remaining = MAX_IMAGE_BYTES - header.len() as u64;
        if io::copy(&mut image.take(remaining + 1), &mut output)? > remaining {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Choose an image up to 100 MB.",
            ));
        }
        output.sync_all()
    })();
    drop(output);
    if let Err(error) = result {
        discard(Some(&destination), directory);
        return Err(error.to_string());
    }
    Ok(destination)
}

pub fn discard(path: Option<&Path>, directory: &Path) {
    let Some(path) = path else {
        return;
    };
    if path.parent() == Some(directory)
        && path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with("wallpaper-") || name.starts_with("baked-"))
    {
        let _ = fs::remove_file(path);
    }
}

/// Bakes a still wallpaper, including the first frame when the input is a GIF.
pub fn bake_blurred(source: &Path, directory: &Path, radius: u32) -> LedgerResult<PathBuf> {
    use image::{imageops::FilterType, DynamicImage};

    let image = image::open(source).map_err(|error| format!("The image could not be read: {error}"))?;
    let scaled = if image.width().max(image.height()) > BAKED_WIDTH {
        image.resize(BAKED_WIDTH, BAKED_WIDTH, FilterType::Triangle)
    } else {
        image
    };
    let rgb = DynamicImage::ImageRgb8(scaled.into_rgb8());
    let wallpaper = if radius == 0 { rgb } else { rgb.fast_blur(radius.min(40) as f32) };
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| error.to_string())?
        .as_nanos();
    fs::create_dir_all(directory).map_err(|error| error.to_string())?;
    let destination = directory.join(format!("baked-{stamp}.jpg"));
    if let Err(error) = wallpaper.save(&destination) {
        discard(Some(&destination), directory);
        return Err(format!("The blurred wallpaper could not be written: {error}"));
    }
    Ok(destination)
}
