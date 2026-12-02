use std::fs;
use std::path::Path;
use std::sync::Arc;

use image::codecs::png::{CompressionType, FilterType as PngFilterType, PngEncoder};
use image::imageops::FilterType;
use image::{ExtendedColorType, ImageEncoder, ImageError, Rgb, RgbImage};
use sha2::{Digest, Sha256};

pub const AVATAR_WIDTH: u32 = 64;
pub const AVATAR_HEIGHT: u32 = 64;
pub const PHYS_96DPI_CHUNK: [u8; 21] = [
    0x00, 0x00, 0x00, 0x09, 0x70, 0x48, 0x59, 0x73, 0x00, 0x00, 0x0E, 0xC3, 0x00, 0x00, 0x0E, 0xC3,
    0x01, 0xC7, 0x6F, 0xA8, 0x64,
];

const BG_RGB: [u8; 3] = [16, 24, 36];
const PNG_MAGIC: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];

#[derive(Clone, Debug)]
pub struct NormalizedAvatar {
    pub bytes: Arc<[u8]>,
    pub sha256: String,
    pub source: &'static str,
}

impl NormalizedAvatar {
    pub fn from_png_bytes(bytes: Vec<u8>, source: &'static str) -> Self {
        let sha256 = compute_sha256_hex(&bytes);
        Self {
            bytes: Arc::from(bytes),
            sha256,
            source,
        }
    }
}

pub fn normalize_to_64_rgb_png(raw: &[u8]) -> Result<Vec<u8>, ImageError> {
    let decoded = image::load_from_memory(raw)?;
    let resized = decoded.resize_exact(AVATAR_WIDTH, AVATAR_HEIGHT, FilterType::Lanczos3);
    let rgba = resized.to_rgba8();

    let rgb = RgbImage::from_fn(AVATAR_WIDTH, AVATAR_HEIGHT, |x, y| {
        let [r, g, b, a] = rgba.get_pixel(x, y).0;
        if a == u8::MAX {
            return Rgb([r, g, b]);
        }
        if a == 0 {
            return Rgb(BG_RGB);
        }
        let alpha = u16::from(a);
        let inv = 255 - alpha;
        Rgb([
            blend_channel(r, BG_RGB[0], alpha, inv),
            blend_channel(g, BG_RGB[1], alpha, inv),
            blend_channel(b, BG_RGB[2], alpha, inv),
        ])
    });

    let mut out = Vec::with_capacity(8_192);
    let encoder =
        PngEncoder::new_with_quality(&mut out, CompressionType::Best, PngFilterType::Adaptive);
    encoder.write_image(
        rgb.as_raw(),
        AVATAR_WIDTH,
        AVATAR_HEIGHT,
        ExtendedColorType::Rgb8,
    )?;
    Ok(insert_phys_96dpi_chunk(out))
}

fn insert_phys_96dpi_chunk(png_bytes: Vec<u8>) -> Vec<u8> {
    const IHDR_END: usize = 33;

    if png_bytes.len() < IHDR_END {
        return png_bytes;
    }

    let mut result = Vec::with_capacity(png_bytes.len() + PHYS_96DPI_CHUNK.len());
    result.extend_from_slice(&png_bytes[..IHDR_END]);
    result.extend_from_slice(&PHYS_96DPI_CHUNK);
    result.extend_from_slice(&png_bytes[IHDR_END..]);
    result
}

pub fn load_fallback_avatars(dir: &Path) -> Vec<NormalizedAvatar> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };

    let mut candidates: Vec<(Option<u32>, String, Vec<u8>)> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            continue;
        };
        if !ext.eq_ignore_ascii_case("png") {
            continue;
        }
        let Ok(bytes) = fs::read(&path) else {
            continue;
        };
        if !bytes.starts_with(&PNG_MAGIC) {
            continue;
        }
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .map_or_else(String::new, ToOwned::to_owned);
        let numeric_key = stem.trim().parse::<u32>().ok();
        candidates.push((numeric_key, stem, bytes));
    }

    candidates.sort_by(|a, b| match (a.0, b.0) {
        (Some(na), Some(nb)) => na.cmp(&nb),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => a.1.cmp(&b.1),
    });

    candidates
        .into_iter()
        .map(|(_, _, bytes)| NormalizedAvatar::from_png_bytes(bytes, "fallback"))
        .collect()
}

pub fn select_fallback_index(slot_1_based: u32, total_count: usize) -> Option<usize> {
    if slot_1_based == 0 || total_count == 0 {
        return None;
    }
    let idx = usize::try_from(slot_1_based - 1).ok()?;
    Some(idx % total_count)
}

fn blend_channel(fg: u8, bg: u8, alpha: u16, inv: u16) -> u8 {
    let mixed = ((u16::from(fg) * alpha + u16::from(bg) * inv + 127) / 255).min(255);
    mixed.to_le_bytes()[0]
}

fn compute_sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    hex::encode(digest)
}
