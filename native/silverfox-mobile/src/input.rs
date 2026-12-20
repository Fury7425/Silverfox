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

pub fn load_bounded_photo(input: &Path) -> Result<LoadedInput, EngineError> {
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
        prescan_png(&bytes)?;
    }

    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_DIM_PX);
    limits.max_image_height = Some(MAX_DIM_PX);
    limits.max_alloc = Some(MAX_DECODE_ALLOC_BYTES);

    let mut reader = ImageReader::with_format(Cursor::new(&bytes), format);
    reader.limits(limits);

    let dec = reader.into_decoder().map_err(classify_image_error)?;
    let (w, h) = dec.dimensions();
    validate_dimensions(w, h)?;
    if dec.color_type().has_alpha() {
        return Err(EngineError::new(
            ErrorCode::Input,
            "transparent images are not supported",
        ));
    }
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

fn validate_dimensions(w: u32, h: u32) -> Result<(), EngineError> {
    if w == 0 || h == 0 {
        return Err(EngineError::new(
            ErrorCode::Decode,
            "image has zero width or height",
        ));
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
fn prescan_png(bytes: &[u8]) -> Result<(), EngineError> {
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
            validate_dimensions(w, h)?;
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
                b"IEND" => break,
                _ => {}
            }
        }
        offset = next_offset;
    }

    if !saw_ihdr {
        return Err(EngineError::new(
            ErrorCode::Decode,
            "missing PNG IHDR chunk",
        ));
    }
    Ok(())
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
