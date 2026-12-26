use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};

use super::repository::{self, ImageParameters};
use crate::{
    errors::{AppError, AppResult},
    storage::{require_single_link, Database},
};

const MAX_PNG: u64 = 8 * 1024 * 1024;
const STAGE_PREFIX: &str = ".pending-image-";
const OWNER: &str = ".neuraloc-owner-v1";

pub(super) struct Stage {
    pub directory: PathBuf,
    root: PathBuf,
    id: uuid::Uuid,
    owner: Option<File>,
}

fn reject_link(path: &Path) -> AppResult<fs::Metadata> {
    let meta = fs::symlink_metadata(path)?;
    check_metadata(&meta)?;
    Ok(meta)
}

fn check_metadata(meta: &fs::Metadata) -> AppResult<()> {
    #[cfg(windows)]
    let reparse = std::os::windows::fs::MetadataExt::file_attributes(meta) & 0x400 != 0;
    #[cfg(not(windows))]
    let reparse = false;
    if meta.is_symlink() || reparse {
        return Err(AppError::InvalidPath(
            "Linked image output paths are not supported.".into(),
        ));
    }
    Ok(())
}

fn output_root(data: &Path) -> AppResult<PathBuf> {
    let root = data.join("outputs").join("images");
    reject_link(data)?;
    reject_link(&data.join("outputs"))?;
    reject_link(&root)?;
    Ok(root)
}

fn read_png(path: &Path) -> AppResult<Vec<u8>> {
    if !reject_link(path)?.is_file() {
        return Err(invalid());
    }
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
        };
        options
            .share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = options.open(path)?;
    let info = file.metadata()?;
    check_metadata(&info)?;
    require_single_link(&file)?;
    if !info.is_file() || info.len() > MAX_PNG {
        return Err(invalid());
    }
    let mut bytes = Vec::new();
    file.take(MAX_PNG + 1).read_to_end(&mut bytes)?;
    Ok(bytes)
}

pub(super) fn preview(
    data: &Path,
    id: uuid::Uuid,
    width: u32,
    height: u32,
    thumbnail: bool,
) -> AppResult<Vec<u8>> {
    let bytes = output_root(data)
        .and_then(|root| read_png(&root.join(format!("{id}.png"))))
        .map_err(|error| match error {
            AppError::Io(e) if e.kind() == std::io::ErrorKind::NotFound => AppError::ImageMissing,
            _ => AppError::ImageUnavailable,
        })?;
    clean_png(&bytes, width, height, thumbnail).map_err(|_| AppError::ImageUnavailable)
}

impl Stage {
    pub fn new(data: &Path, id: uuid::Uuid) -> AppResult<Self> {
        let root = output_root(data)?;
        // Keep staging beside the Gallery directory so recovery never scans saved PNGs.
        let directory = root.with_file_name(format!("{STAGE_PREFIX}{id}"));
        fs::create_dir(&directory)?;
        let mut options = OpenOptions::new();
        options.read(true).write(true).create_new(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;
            options.share_mode(FILE_SHARE_READ);
        }
        let file = options.open(directory.join(OWNER))?;
        let stage = Self {
            directory,
            root,
            id,
            owner: Some(file),
        };
        let mut owner = stage.owner.as_ref().expect("new stage has a marker");
        owner.try_lock().map_err(std::io::Error::from)?;
        // Only a complete, locked marker authorizes writing private prompt files.
        owner.write_all(id.as_bytes())?;
        owner.sync_all()?;
        Ok(stage)
    }

    pub fn prompts(&self, prompt: &str, negative: &str) -> AppResult<()> {
        for (name, text) in [("prompt.txt", prompt), ("negative.txt", negative)] {
            File::create_new(self.directory.join(name))?.write_all(text.as_bytes())?;
        }
        Ok(())
    }

    pub fn publish(&self, db: &Database, parameters: &ImageParameters) -> AppResult<String> {
        reject_link(&self.root)?;
        reject_link(&self.directory)?;
        let bytes = read_png(&self.directory.join("result.png"))?;
        let png = clean_png(&bytes, parameters.width, parameters.height, false)?;
        let temporary = self.directory.join("checked.png");
        let mut file = File::create_new(&temporary)?;
        file.write_all(&png)?;
        file.sync_all()?;
        drop(file);
        let id = self.id.to_string();
        let path = self.root.join(format!("{id}.png"));
        let path_text = path
            .to_str()
            .ok_or_else(|| AppError::InvalidPath("Invalid output directory.".into()))?;
        // Publish without overwriting an existing result, even on a name collision.
        fs::hard_link(&temporary, &path)?;
        // Readers require a single link as soon as the row becomes visible.
        if let Err(error) = fs::remove_file(temporary)
            .map_err(AppError::from)
            .and_then(|_| repository::insert(db, self.id, path_text, parameters))
        {
            let _ = fs::remove_file(path);
            return Err(error);
        }
        Ok(path_text.to_owned())
    }
}

// A second app instance can start while an image is running. An exclusive lock
// distinguishes a live job from a process that exited without running Drop.
pub(super) fn recover_interrupted(data: &Path) {
    let Ok(root) = output_root(data) else { return };
    let Ok(entries) = fs::read_dir(data.join("outputs")) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(suffix) = name.to_str().and_then(|s| s.strip_prefix(STAGE_PREFIX)) else {
            continue;
        };
        let Ok(id) = uuid::Uuid::parse_str(suffix) else {
            continue;
        };
        if id.to_string() != suffix {
            continue;
        }
        let directory = entry.path();
        let Ok(owner) = claim_interrupted(&directory, id) else {
            continue;
        };
        // Reuse exactly the same cleanup rules as a normal exit.
        drop(Stage {
            directory,
            root: root.clone(),
            id,
            owner: Some(owner),
        });
    }
}

fn claim_interrupted(directory: &Path, id: uuid::Uuid) -> AppResult<File> {
    if !reject_link(directory)?.is_dir() {
        return Err(AppError::ImageUnavailable);
    }
    let marker = directory.join(OWNER);
    let info = reject_link(&marker)?;
    if !info.is_file() || info.len() != 16 {
        return Err(AppError::ImageUnavailable);
    }
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let mut owner = options.open(marker)?;
    owner.try_lock().map_err(std::io::Error::from)?;
    let meta = owner.metadata()?;
    check_metadata(&meta)?;
    require_single_link(&owner)?;
    if !meta.is_file() || meta.len() != 16 {
        return Err(AppError::ImageUnavailable);
    }
    let mut bytes = [0; 16];
    owner.read_exact(&mut bytes)?;
    if bytes != *id.as_bytes() {
        return Err(AppError::ImageUnavailable);
    }
    Ok(owner)
}

impl Drop for Stage {
    fn drop(&mut self) {
        if reject_link(self.directory.parent().expect("image output directory")).is_err()
            || reject_link(&self.directory).is_err()
        {
            return;
        }
        let mut clean = true;
        for name in ["prompt.txt", "negative.txt", "result.png", "checked.png"] {
            let path = self.directory.join(name);
            match reject_link(&path) {
                Ok(meta) if meta.is_file() => clean &= fs::remove_file(path).is_ok(),
                Err(AppError::Io(error)) if error.kind() == std::io::ErrorKind::NotFound => (),
                _ => clean = false,
            }
        }
        // Leave the marker for a later retry if a file is still held by the CLI.
        if clean {
            drop(self.owner.take());
            let _ = fs::remove_file(self.directory.join(OWNER));
            let _ = fs::remove_dir(&self.directory);
        }
    }
}

fn invalid() -> AppError {
    AppError::Engine("Expected a complete, single RGB or RGBA PNG at the requested size.".into())
}

// Decode only bounded pixels, then encode afresh to strip CLI text and ancillary data.
fn clean_png(bytes: &[u8], width: u32, height: u32, thumbnail: bool) -> AppResult<Vec<u8>> {
    if bytes.len() as u64 > MAX_PNG
        || width > 1024
        || height > 1024
        || (thumbnail && (!width.is_multiple_of(4) || !height.is_multiple_of(4)))
    {
        return Err(invalid());
    }
    let mut decoder = png::Decoder::new(bytes);
    decoder.set_limits(png::Limits {
        bytes: 16 * 1024 * 1024,
    });
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    let mut reader = decoder.read_info().map_err(|_| invalid())?;
    let header = reader.info();
    let color = header.color_type;
    if (header.width, header.height) != (width, height)
        || header.animation_control.is_some()
        || header.bit_depth != png::BitDepth::Eight
        || !matches!(color, png::ColorType::Rgb | png::ColorType::Rgba)
    {
        return Err(invalid());
    }
    let mut pixels = vec![0; reader.output_buffer_size()];
    reader.next_frame(&mut pixels).map_err(|_| invalid())?;
    reader.finish().map_err(|_| invalid())?;
    let (width, height) = if thumbnail {
        reduce(&mut pixels, width, height, color.samples())
    } else {
        (width, height)
    };
    let mut output = Vec::new();
    let mut encoder = png::Encoder::new(&mut output, width, height);
    encoder.set_color(color);
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder.write_header().map_err(|_| invalid())?;
    writer.write_image_data(&pixels).map_err(|_| invalid())?;
    writer.finish().map_err(|_| invalid())?;
    Ok(output)
}

// All admitted dimensions are multiples of 64. Average 2x2 or 4x4 blocks in place
// to preserve the aspect ratio while bounding the longer edge at 256 pixels.
fn reduce(pixels: &mut Vec<u8>, width: u32, height: u32, channels: usize) -> (u32, u32) {
    let factor = if width.max(height) > 512 { 4 } else { 2 };
    let (w, h) = (width as usize, height as usize);
    let mut dest = 0;
    for y in (0..h).step_by(factor) {
        for x in (0..w).step_by(factor) {
            let mut sum = [0u32; 4];
            for dy in 0..factor {
                let first = ((y + dy) * w + x) * channels;
                for pixel in pixels[first..first + factor * channels].chunks_exact(channels) {
                    for (total, value) in sum.iter_mut().zip(pixel) {
                        *total += u32::from(*value);
                    }
                }
            }
            for total in &sum[..channels] {
                pixels[dest] = (total / (factor * factor) as u32) as u8;
                dest += 1;
            }
        }
    }
    pixels.truncate(dest);
    (width / factor as u32, height / factor as u32)
}

#[cfg(test)]
pub(super) fn fixture() -> Vec<u8> {
    let mut data = Vec::new();
    let mut encoder = png::Encoder::new(&mut data, 256, 256);
    encoder.set_color(png::ColorType::Rgb);
    encoder
        .add_text_chunk("prompt".into(), "private-text".into())
        .unwrap();
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&vec![42; 256 * 256 * 3]).unwrap();
    writer.finish().unwrap();
    data
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thumbnails_preserve_aspect_ratio_and_average_rgba_blocks() {
        let mut pixels = [0, 20, 40, 255, 200, 60, 80, 255].repeat(1024 * 320 / 2);
        assert_eq!(reduce(&mut pixels, 1024, 320, 4), (256, 80));
        assert_eq!(pixels, [100, 40, 60, 255].repeat(256 * 80));
    }

    #[test]
    fn bounds_decoding_and_discards_metadata() {
        let bytes = fixture();
        let clean = clean_png(&bytes, 256, 256, false).unwrap();
        assert!(!String::from_utf8_lossy(&clean).contains("private-text"));
        assert!(clean_png(&bytes, 512, 256, true).is_err());
        assert!(clean_png(&bytes[..bytes.len() - 12], 256, 256, false).is_err());
        assert!(clean_png(&[0; 32], 256, 256, false).is_err());
        assert!(clean_png(&vec![0; MAX_PNG as usize + 1], 256, 256, true).is_err());
    }
}
