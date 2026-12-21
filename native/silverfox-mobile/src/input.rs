//! Bounded JPEG/PNG input validation, preallocation guards, core linear/ICC decode, and working resize.

use crate::protocol::{EngineError, ErrorCode};
use image::{ImageDecoder, ImageError, ImageFormat, ImageReader, Limits};
use silverfox_core::Photo;
use std::{
    fs::{self, File},
    io::{Cursor, Read},
    path::Path,
};

pub const MAX_ENCODED_BYTES: u64 = 20 * 1024 * 1024;
pub const MAX_DIM_PX: u32 = 8192;
pub const MAX_PIXELS: u64 = 6_000_000;
pub const WORKING_LONG_EDGE: usize = 1024;
const MAX_DECODE_ALLOC_BYTES: u64 = 64 * 1024 * 1024;

pub struct LoadedInput {
    pub source_width: usize,
    pub source_height: usize,
    pub working: Photo,
}

// Relax only the header probe. The renderer still enforces the original decode limits.
const PROBE_DIM: u32 = 16_384;
const PROBE_PIXELS: u64 = 64_000_000;

fn decoder(input: &Path, probe: bool) -> Result<impl ImageDecoder, EngineError> {
    if input.as_os_str().is_empty() {
        return Err(EngineError::new(
            ErrorCode::Input,
            "input path must not be empty",
        ));
    }

    let meta = fs::metadata(input).map_err(|_| {
        EngineError::new(ErrorCode::Input, "input file does not exist or is unreadable")
    })?;
    if !meta.is_file() {
        return Err(EngineError::new(
            ErrorCode::Input,
            "input path is not a regular file",
        ));
    }
    if silverfox_core::photo::is_raw_extension(input) {
        return Err(EngineError::new(
            ErrorCode::Input,
            "RAW input files are not supported",
        ));
    }
    if meta.len() == 0 {
        return Err(EngineError::new(ErrorCode::Input, "input file is empty"));
    }
    if meta.len() > MAX_ENCODED_BYTES {
        return Err(EngineError::new(
            ErrorCode::Limit,
            "input file exceeds 20 MiB encoded size limit",
        ));
    }

    let file = File::open(input)
        .map_err(|_| EngineError::new(ErrorCode::Input, "failed to open input file"))?;
    let mut bytes = Vec::with_capacity((meta.len() as usize).min(MAX_ENCODED_BYTES as usize));
    file.take(MAX_ENCODED_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| EngineError::new(ErrorCode::Input, "failed to read input file"))?;

    if bytes.is_empty() {
        return Err(EngineError::new(ErrorCode::Input, "input file is empty"));
    }
    if bytes.len() as u64 > MAX_ENCODED_BYTES {
        return Err(EngineError::new(
            ErrorCode::Limit,
            "input file exceeds 20 MiB encoded size limit",
        ));
    }

    let format = sniff_jpeg_or_png(&bytes)?;
    if format == ImageFormat::Png {
        prescan_png(&bytes, probe)?;
    } else if probe && !bytes.windows(2).any(|pair| pair == [0xff, 0xd9]) {
        // BitmapFactory may return a partial image on truncated JPEG streams.
        return Err(EngineError::new(ErrorCode::Decode, "incomplete JPEG"));
    }

    let mut limits = Limits::default();
    limits.max_image_width = Some(if probe { PROBE_DIM } else { MAX_DIM_PX });
    limits.max_image_height = Some(if probe { PROBE_DIM } else { MAX_DIM_PX });
    limits.max_alloc = Some(MAX_DECODE_ALLOC_BYTES);

    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(limits);

    let dec = reader.into_decoder().map_err(classify_image_error)?;
    let (w, h) = dec.dimensions();
    validate_dimensions(w, h, probe)?;
    if dec.color_type().has_alpha() {
        return Err(EngineError::new(
            ErrorCode::Input,
            "transparent images are not supported",
        ));
    }
    Ok(dec)
}

/// Inspect metadata only. Do not allocate the oversized pixel buffer.
pub fn inspect_input(input: &Path) -> Result<String, EngineError> {
    let mut dec = decoder(input, true)?;
    let (width, height) = dec.dimensions();
    let orientation = dec.orientation().map_err(classify_image_error)?.to_exif();
    Ok(serde_json::json!({
        "v": 1, "ok": true, "width": width, "height": height, "orientation": orientation,
        "oversized": validate_dimensions(width, height, false).is_err(),
    }).to_string())
}

pub fn load_bounded_photo(input: &Path) -> Result<LoadedInput, EngineError> {
    let dec = decoder(input, false)?;
    if dec.total_bytes() > MAX_DECODE_ALLOC_BYTES {
        return Err(EngineError::new(
            ErrorCode::Limit,
            "decoded image exceeds preallocation memory limit",
        ));
    }

    let source = Photo::from_decoder(dec).map_err(classify_image_error)?;
    let (source_width, source_height) = (source.w, source.h);
    let working = source.resized(WORKING_LONG_EDGE);
    drop(source);

    Ok(LoadedInput {
        source_width,
        source_height,
        working,
    })
}

fn sniff_jpeg_or_png(bytes: &[u8]) -> Result<ImageFormat, EngineError> {
    if bytes.len() >= 3 && bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF {
        return Ok(ImageFormat::Jpeg);
    }
    if bytes.len() >= 8 && &bytes[0..8] == b"\x89PNG\r\n\x1a\n" {
        return Ok(ImageFormat::Png);
    }
    Err(EngineError::new(
        ErrorCode::Input,
        "unsupported input format: only JPEG and PNG are supported",
    ))
}

fn validate_dimensions(w: u32, h: u32, probe: bool) -> Result<(), EngineError> {
    if w == 0 || h == 0 {
        return Err(EngineError::new(
            ErrorCode::Decode,
            "image has zero width or height",
        ));
    }
    if probe {
        return if w > PROBE_DIM || h > PROBE_DIM || u64::from(w) * u64::from(h) > PROBE_PIXELS {
            Err(EngineError::new(ErrorCode::Limit, "image exceeds safe sampling limits"))
        } else {
            Ok(())
        };
    }
    if w > MAX_DIM_PX || h > MAX_DIM_PX {
        return Err(EngineError::new(
            ErrorCode::Limit,
            "image dimension exceeds 8192 px limit",
        ));
    }
    if u64::from(w) * u64::from(h) > MAX_PIXELS {
        return Err(EngineError::new(
            ErrorCode::Limit,
            "image exceeds 6 MP pixel limit",
        ));
    }
    Ok(())
}

/// Inspect PNG chunks before any pixel buffer allocation to enforce dimensions, reject APNG, and reject alpha/tRNS.
fn prescan_png(bytes: &[u8], probe: bool) -> Result<(), EngineError> {
    let mut offset = 8usize;
    let mut saw_ihdr = false;

    while offset < bytes.len() {
        if bytes.len() - offset < 12 {
            return Err(EngineError::new(
                ErrorCode::Decode,
                "truncated PNG chunk header",
            ));
        }
        let len = u32::from_be_bytes([
            bytes[offset],
            bytes[offset + 1],
            bytes[offset + 2],
            bytes[offset + 3],
        ]) as usize;
        let kind = &bytes[offset + 4..offset + 8];
        let data_start = offset + 8;
        let Some(data_end) = data_start.checked_add(len) else {
            return Err(EngineError::new(
                ErrorCode::Decode,
                "invalid PNG chunk length",
            ));
        };
        let Some(next_offset) = data_end.checked_add(4) else {
            return Err(EngineError::new(
                ErrorCode::Decode,
                "invalid PNG chunk length",
            ));
        };
        if next_offset > bytes.len() {
            return Err(EngineError::new(
                ErrorCode::Decode,
                "truncated PNG chunk payload",
            ));
        }

        if !saw_ihdr {
            if kind != b"IHDR" || len != 13 {
                return Err(EngineError::new(
                    ErrorCode::Decode,
                    "missing or malformed PNG IHDR chunk",
                ));
            }
            let w = u32::from_be_bytes([
                bytes[data_start],
                bytes[data_start + 1],
                bytes[data_start + 2],
                bytes[data_start + 3],
            ]);
            let h = u32::from_be_bytes([
                bytes[data_start + 4],
                bytes[data_start + 5],
                bytes[data_start + 6],
                bytes[data_start + 7],
            ]);
            let color_type = bytes[data_start + 9];
            validate_dimensions(w, h, probe)?;
            match color_type {
                0 | 2 | 3 => {}
                4 | 6 => {
                    return Err(EngineError::new(
                        ErrorCode::Input,
                        "transparent images are not supported",
                    ));
                }
                _ => {
                    return Err(EngineError::new(
                        ErrorCode::Decode,
                        "invalid PNG color type",
                    ));
                }
            }
            saw_ihdr = true;
        } else {
            match kind {
                b"acTL" | b"fcTL" | b"fdAT" => {
                    return Err(EngineError::new(
                        ErrorCode::Input,
                        "animated images are not supported",
                    ));
                }
                b"tRNS" => {
                    return Err(EngineError::new(
                        ErrorCode::Input,
                        "transparent images are not supported",
                    ));
                }
                b"IEND" if len == 0 => return Ok(()),
                b"IHDR" => return Err(EngineError::new(ErrorCode::Decode, "duplicate PNG header")),
                _ => {}
            }
        }
        offset = next_offset;
    }

    Err(EngineError::new(ErrorCode::Decode, "incomplete PNG"))
}

fn classify_image_error(err: ImageError) -> EngineError {
    match err {
        ImageError::Limits(_) => EngineError::new(
            ErrorCode::Limit,
            "image exceeds dimension or memory limits",
        ),
        ImageError::Unsupported(_) => EngineError::new(
            ErrorCode::Decode,
            "unsupported image encoding features",
        ),
        _ => EngineError::new(ErrorCode::Decode, "failed to decode input image"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ExtendedColorType, ImageEncoder, codecs::{jpeg::JpegEncoder, png::PngEncoder}};

    #[test]
    fn sampling_limits_do_not_relax_render_limits() {
        for (w, h) in [(3001, 2000), (8193, 12), (8000, 8000)] {
            assert!(validate_dimensions(w, h, true).is_ok());
            assert!(validate_dimensions(w, h, false).is_err());
        }
        for (w, h) in [(0, 12), (16385, 1), (8000, 8001), (u32::MAX, u32::MAX)] {
            assert!(validate_dimensions(w, h, true).is_err());
        }
        assert!(validate_dimensions(3000, 2000, false).is_ok());
    }

    #[test]
    fn probe_reads_exif_and_rejects_truncation_in_both_formats() {
        let tmp = tempfile::tempdir().unwrap();
        // Little-endian TIFF, orientation 7 (transverse).
        let exif = vec![
            73, 73, 42, 0, 8, 0, 0, 0, 1, 0, 18, 1, 3, 0, 1, 0, 0, 0, 7, 0, 0, 0, 0, 0, 0, 0,
        ];
        for png in [false, true] {
            let file = tmp.path().join(if png { "source.png" } else { "source.jpg" });
            let mut bytes = Vec::new();
            let pixels = vec![120; 100 * 50 * 3];
            if png {
                let mut encoder = PngEncoder::new(&mut bytes);
                encoder.set_exif_metadata(exif.clone()).unwrap();
                encoder.write_image(&pixels, 100, 50, ExtendedColorType::Rgb8).unwrap();
            } else {
                let mut encoder = JpegEncoder::new(&mut bytes);
                encoder.set_exif_metadata(exif.clone()).unwrap();
                encoder.write_image(&pixels, 100, 50, ExtendedColorType::Rgb8).unwrap();
            }
            fs::write(&file, &bytes).unwrap();
            let header: serde_json::Value = serde_json::from_str(&inspect_input(&file).unwrap()).unwrap();
            assert_eq!(header["orientation"], 7);
            assert_eq!(header["width"], 100);
            assert_eq!(header["height"], 50);
            assert_eq!(header["oversized"], false);
            fs::write(&file, &bytes[..bytes.len() - 2]).unwrap();
            assert!(inspect_input(&file).is_err());
        }
    }
}
