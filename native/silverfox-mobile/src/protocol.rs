//! Versioned JSON protocol (v: 1), strict request validation, and sanitized errors.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const PROTOCOL_VERSION: u32 = 1;
pub const MAX_REQUEST_BYTES: usize = 64 * 1024;
const MAX_ERROR_MESSAGE_CHARS: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorCode {
    BadRequest,
    Profiles,
    Input,
    Limit,
    Decode,
    Render,
    Write,
    Internal,
}

impl ErrorCode {
    pub const fn as_str(self) -> &'static str {
        match self {
            ErrorCode::BadRequest => "BAD_REQUEST",
            ErrorCode::Profiles => "PROFILES",
            ErrorCode::Input => "INPUT",
            ErrorCode::Limit => "LIMIT",
            ErrorCode::Decode => "DECODE",
            ErrorCode::Render => "RENDER",
            ErrorCode::Write => "WRITE",
            ErrorCode::Internal => "INTERNAL",
        }
    }
}

#[derive(Debug, Clone)]
pub struct EngineError {
    pub code: ErrorCode,
    pub message: String,
}

impl EngineError {
    pub fn new(code: ErrorCode, message: impl AsRef<str>) -> Self {
        Self {
            code,
            message: sanitize_message(message.as_ref()),
        }
    }

    pub fn to_json(&self) -> String {
        error_json(self.code, &self.message)
    }
}

pub fn sanitize_message(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len().min(MAX_ERROR_MESSAGE_CHARS));
    let mut last_space = true;
    for ch in raw.chars() {
        let mapped = if ch.is_control() {
            if matches!(ch, '\n' | '\r' | '\t') {
                ' '
            } else {
                continue;
            }
        } else {
            ch
        };
        if mapped.is_whitespace() {
            if !last_space {
                out.push(' ');
                last_space = true;
            }
        } else {
            out.push(mapped);
            last_space = false;
        }
        if out.chars().count() >= MAX_ERROR_MESSAGE_CHARS {
            break;
        }
    }
    let trimmed = out.trim();
    if trimmed.is_empty() {
        "operation failed".to_owned()
    } else {
        trimmed.to_owned()
    }
}

#[derive(Debug, Serialize)]
struct ErrorEnvelope<'a> {
    v: u32,
    ok: bool,
    code: &'static str,
    message: &'a str,
}

pub fn error_json(code: ErrorCode, message: &str) -> String {
    let clean = sanitize_message(message);
    serde_json::to_string(&ErrorEnvelope {
        v: PROTOCOL_VERSION,
        ok: false,
        code: code.as_str(),
        message: &clean,
    })
    .unwrap_or_else(|_| {
        format!(
            r#"{{"v":1,"ok":false,"code":"{}","message":"operation failed"}}"#,
            code.as_str()
        )
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RenderMode {
    Statistical,
    Crystal,
}

/// Required JSON field that accepts either a string or `null`, but rejects omission.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RequiredNullableString {
    Null,
    Some(String),
}

impl RequiredNullableString {
    pub fn as_deref(&self) -> Option<&str> {
        match self {
            RequiredNullableString::Null => None,
            RequiredNullableString::Some(s) => Some(s.as_str()),
        }
    }
}

impl<'de> Deserialize<'de> for RequiredNullableString {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        struct Visitor;

        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = RequiredNullableString;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a string or null")
            }

            fn visit_unit<E>(self) -> Result<Self::Value, E> {
                Ok(RequiredNullableString::Null)
            }

            fn visit_none<E>(self) -> Result<Self::Value, E> {
                Ok(RequiredNullableString::Null)
            }

            fn visit_some<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                String::deserialize(deserializer).map(RequiredNullableString::Some)
            }

            fn visit_str<E>(self, v: &str) -> Result<Self::Value, E> {
                Ok(RequiredNullableString::Some(v.to_owned()))
            }

            fn visit_string<E>(self, v: String) -> Result<Self::Value, E> {
                Ok(RequiredNullableString::Some(v))
            }
        }

        // Unlike deserialize_option, this cannot turn Serde's missing-field sentinel into null.
        deserializer.deserialize_any(Visitor)
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RenderRequest {
    pub v: u32,
    pub mode: RenderMode,
    pub film: String,
    pub development: usize,
    pub ev: f64,
    pub grain: f64,
    #[serde(default = "stock_halation")]
    pub halation: f64,
    /// Explicit smaller sensor export. Finished pictures are sampled by Android.
    #[serde(default, rename = "smallerRaw")]
    pub smaller_raw: bool,
    pub print: RequiredNullableString,
    pub grade: usize,
    pub seed: i32,
    /// Only statistical renders can request the entire supplied raster.
    /// Omission preserves the v1 preview contract for existing clients.
    #[serde(default, rename = "fullResolution")]
    pub full_resolution: bool,
}

fn stock_halation() -> f64 { 1.0 }

impl RenderRequest {
    pub fn parse(raw: &str) -> Result<Self, EngineError> {
        if raw.len() > MAX_REQUEST_BYTES {
            return Err(EngineError::new(
                ErrorCode::BadRequest,
                "request JSON exceeds maximum allowed size",
            ));
        }
        let req: RenderRequest = serde_json::from_str(raw).map_err(|_| {
            EngineError::new(
                ErrorCode::BadRequest,
                "invalid render request JSON or field type",
            )
        })?;
        req.validate_static()?;
        Ok(req)
    }

    fn validate_static(&self) -> Result<(), EngineError> {
        if self.v != PROTOCOL_VERSION {
            return Err(EngineError::new(
                ErrorCode::BadRequest,
                "unsupported request version: expected v = 1",
            ));
        }
        if self.full_resolution && self.mode != RenderMode::Statistical {
            return Err(EngineError::new(
                ErrorCode::BadRequest,
                "full resolution is only available for statistical photos",
            ));
        }
        if self.film.trim().is_empty() {
            return Err(EngineError::new(
                ErrorCode::BadRequest,
                "film id must not be empty",
            ));
        }
        if !self.ev.is_finite() || !(-3.0..=3.0).contains(&self.ev) {
            return Err(EngineError::new(
                ErrorCode::BadRequest,
                "ev must be a finite number in [-3, 3]",
            ));
        }
        if !self.grain.is_finite() || !(0.0..=2.0).contains(&self.grain) {
            return Err(EngineError::new(
                ErrorCode::BadRequest,
                "grain must be a finite number in [0, 2]",
            ));
        }
        if !self.halation.is_finite() || !(0.0..=5.0).contains(&self.halation) {
            return Err(EngineError::new(ErrorCode::BadRequest, "halation must be finite in [0, 5]"));
        }
        if self.smaller_raw && !self.full_resolution {
            return Err(EngineError::new(ErrorCode::BadRequest, "smallerRaw requires a photo export"));
        }
        if self.seed == 0 {
            return Err(EngineError::new(
                ErrorCode::BadRequest,
                "seed must be a non-zero 32-bit signed integer",
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogResponse {
    pub v: u32,
    pub ok: bool,
    pub films: Vec<CatalogFilm>,
    pub prints: Vec<CatalogPrint>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogFilm {
    pub id: String,
    pub maker: String,
    pub name: String,
    pub process: String,
    pub quality: String,
    pub iso: Option<serde_json::Number>,
    pub reversal: bool,
    pub bw: bool,
    pub developments: Vec<String>,
    pub default_print: Option<String>,
    pub print_ids: Vec<String>,
    pub sources: BTreeMap<String, String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogPrint {
    pub id: String,
    pub maker: String,
    pub name: String,
    pub quality: String,
    pub grades: Vec<String>,
    pub sources: BTreeMap<String, String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RenderResponse {
    pub v: u32,
    pub ok: bool,
    pub mode: RenderMode,
    pub width: usize,
    pub height: usize,
    pub source_width: usize,
    pub source_height: usize,
    pub working_width: usize,
    pub working_height: usize,
    pub film: String,
    pub effective_print: Option<String>,
    pub area_mm: Option<[f64; 4]>,
    pub crystal_count: Option<u64>,
    pub elapsed_ms: u64,
}
