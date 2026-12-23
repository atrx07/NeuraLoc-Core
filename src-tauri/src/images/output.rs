use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
};

use crate::{
    errors::{AppError, AppResult},
    storage::Database,
};

const MAX_PNG: u64 = 8 * 1024 * 1024;

pub(super) struct Stage {
    pub directory: PathBuf,
    root: PathBuf,
    id: uuid::Uuid,
}

fn reject_link(path: &Path) -> AppResult<fs::Metadata> {
    let meta = fs::symlink_metadata(path)?;
    #[cfg(windows)]
    let reparse = std::os::windows::fs::MetadataExt::file_attributes(&meta) & 0x400 != 0;
    #[cfg(not(windows))]
    let reparse = false;
    if meta.is_symlink() || reparse {
        return Err(AppError::InvalidPath(
            "Linked image output paths are not supported.".into(),
        ));
    }
    Ok(meta)
}

impl Stage {
    pub fn new(data: &Path, id: uuid::Uuid) -> AppResult<Self> {
        let root = data.join("outputs").join("images");
        reject_link(&data.join("outputs"))?;
        reject_link(&root)?;
        let directory = root.join(format!(".pending-{id}"));
        fs::create_dir(&directory)?;
        Ok(Self {
            directory,
            root,
            id,
        })
    }

    pub fn prompts(&self, prompt: &str, negative: &str) -> AppResult<()> {
        for (name, text) in [("prompt.txt", prompt), ("negative.txt", negative)] {
            File::create_new(self.directory.join(name))?.write_all(text.as_bytes())?;
        }
        Ok(())
    }

    pub fn publish(
        &self,
        db: &Database,
        width: u32,
        height: u32,
        metadata: &str,
    ) -> AppResult<(String, Vec<u8>)> {
        reject_link(&self.root)?;
        reject_link(&self.directory)?;
        let raw = self.directory.join("result.png");
        let info = reject_link(&raw)?;
        if !info.is_file() || info.len() > MAX_PNG {
            return Err(invalid());
        }
        let mut bytes = Vec::new();
        File::open(raw)?.take(MAX_PNG + 1).read_to_end(&mut bytes)?;
        let png = clean_png(&bytes, width, height)?;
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
        fs::hard_link(temporary, &path)?;
        if let Err(error) = db.connection().execute(
            "INSERT INTO outputs(id, kind, file_path, source_job_id, metadata_json, created_at)
             VALUES (?1,'image',?2,?1,?3,?4)",
            rusqlite::params![id, path_text, metadata, chrono::Utc::now().to_rfc3339()],
        ) {
            let _ = fs::remove_file(path);
            return Err(error.into());
        }
        Ok((path_text.to_owned(), png))
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        if reject_link(&self.root).is_err() || reject_link(&self.directory).is_err() {
            return;
        }
        for name in ["prompt.txt", "negative.txt", "result.png", "checked.png"] {
            let _ = fs::remove_file(self.directory.join(name));
        }
        let _ = fs::remove_dir(&self.directory);
    }
}

fn invalid() -> AppError {
    AppError::Engine("Expected a complete, single RGB or RGBA PNG at the requested size.".into())
}

// Decode only bounded pixels, then encode afresh to strip CLI text and ancillary data.
fn clean_png(bytes: &[u8], width: u32, height: u32) -> AppResult<Vec<u8>> {
    if bytes.len() as u64 > MAX_PNG || width > 1024 || height > 1024 {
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
    let mut output = Vec::new();
    let mut encoder = png::Encoder::new(&mut output, width, height);
    encoder.set_color(color);
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder.write_header().map_err(|_| invalid())?;
    writer.write_image_data(&pixels).map_err(|_| invalid())?;
    writer.finish().map_err(|_| invalid())?;
    Ok(output)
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
    fn bounds_decoding_and_discards_metadata() {
        let bytes = fixture();
        let clean = clean_png(&bytes, 256, 256).unwrap();
        assert!(!String::from_utf8_lossy(&clean).contains("private-text"));
        assert!(clean_png(&bytes, 512, 256).is_err());
        assert!(clean_png(&bytes[..bytes.len() - 12], 256, 256).is_err());
        assert!(clean_png(&[0; 32], 256, 256).is_err());
        assert!(clean_png(&vec![0; MAX_PNG as usize + 1], 256, 256).is_err());
    }
}
