//! Core typed values, geometry primitives, colors, diagnostics, and dirty flags.
//!
//! All numeric values enforced finite at construction/validation boundaries (`IR-01`).

use bitflags::bitflags;
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Exact 1-based line/column and byte span in an AUL source file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub struct SourceSpan {
    pub line: u32,
    pub col: u32,
    pub end_col: u32,
    pub byte_start: usize,
    pub byte_end: usize,
}

impl SourceSpan {
    pub fn new(line: u32, col: u32, end_col: u32, byte_start: usize, byte_end: usize) -> Self {
        Self {
            line,
            col,
            end_col,
            byte_start,
            byte_end,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Error,
    Warning,
    Info,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Diagnostic {
    pub severity: Severity,
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub span: Option<SourceSpan>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

impl Diagnostic {
    pub fn error(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            severity: Severity::Error,
            code: code.into(),
            message: message.into(),
            span: None,
            path: None,
        }
    }

    pub fn with_span(mut self, span: SourceSpan) -> Self {
        self.span = Some(span);
        self
    }

    pub fn with_path(mut self, path: impl Into<String>) -> Self {
        self.path = Some(path.into());
        self
    }
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
#[error("{summary}")]
pub struct UiError {
    pub summary: String,
    pub diagnostics: Vec<Diagnostic>,
}

impl UiError {
    pub fn single(diag: Diagnostic) -> Self {
        let summary = if let Some(s) = diag.span {
            format!(
                "[{}] line {}:{}: {}",
                diag.code, s.line, s.col, diag.message
            )
        } else {
            format!("[{}] {}", diag.code, diag.message)
        };
        Self {
            summary,
            diagnostics: vec![diag],
        }
    }

    pub fn code(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self::single(Diagnostic::error(code, message))
    }

    pub fn with_span(
        code: impl Into<String>,
        message: impl Into<String>,
        span: SourceSpan,
    ) -> Self {
        Self::single(Diagnostic::error(code, message).with_span(span))
    }

    pub fn from_diagnostics(diagnostics: Vec<Diagnostic>) -> Self {
        let summary = diagnostics
            .first()
            .map(|d| format!("[{}] {}", d.code, d.message))
            .unwrap_or_else(|| "UI error".to_string());
        Self {
            summary,
            diagnostics,
        }
    }
}

bitflags! {
    /// Fine-grained invalidation phases (`SPECIFICATION.md` §8, `PERF-01`).
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
    pub struct DirtyFlags: u16 {
        const NONE          = 0;
        const STRUCTURE     = 1 << 0;
        const LAYOUT        = 1 << 1;
        const TRANSFORM     = 1 << 2;
        const PAINT         = 1 << 3;
        const COMPOSITE     = 1 << 4;
        const HIT           = 1 << 5;
        const ACCESSIBILITY = 1 << 6;
        const BINDING       = 1 << 7;
        const ALL           = 0x00FF;
    }
}

/// Explicit color space profile for rendering & golden conformance (`SPECIFICATION.md` §9.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ColorProfile {
    /// Browser Canvas-compatible sRGB blending (matches v0.5 pixel fixtures within +/-1 channel).
    SrgbCompatibility,
    /// Production linear-light premultiplied compositing with sRGB encode on output.
    #[default]
    LinearPremultiplied,
}

/// 8-bit sRGB RGBA color.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const TRANSPARENT: Self = Self::rgba(0, 0, 0, 0);
    pub const BLACK: Self = Self::rgb(0, 0, 0);
    pub const WHITE: Self = Self::rgb(255, 255, 255);

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    /// Parse `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`, named keywords, `rgba(...)`, or `hsl(...)`.
    pub fn parse(input: &str) -> Result<Self, String> {
        let s = input.trim();
        if s.eq_ignore_ascii_case("transparent") || s.eq_ignore_ascii_case("none") {
            return Ok(Self::TRANSPARENT);
        }
        if s.eq_ignore_ascii_case("white") {
            return Ok(Self::WHITE);
        }
        if s.eq_ignore_ascii_case("black") {
            return Ok(Self::BLACK);
        }
        if let Some(hex) = s.strip_prefix('#') {
            return match hex.len() {
                3 => {
                    let r = parse_hex_nibble(hex.as_bytes()[0])?;
                    let g = parse_hex_nibble(hex.as_bytes()[1])?;
                    let b = parse_hex_nibble(hex.as_bytes()[2])?;
                    Ok(Self::rgb(r * 17, g * 17, b * 17))
                }
                4 => {
                    let r = parse_hex_nibble(hex.as_bytes()[0])?;
                    let g = parse_hex_nibble(hex.as_bytes()[1])?;
                    let b = parse_hex_nibble(hex.as_bytes()[2])?;
                    let a = parse_hex_nibble(hex.as_bytes()[3])?;
                    Ok(Self::rgba(r * 17, g * 17, b * 17, a * 17))
                }
                6 => {
                    let r = u8::from_str_radix(&hex[0..2], 16).map_err(|e| e.to_string())?;
                    let g = u8::from_str_radix(&hex[2..4], 16).map_err(|e| e.to_string())?;
                    let b = u8::from_str_radix(&hex[4..6], 16).map_err(|e| e.to_string())?;
                    Ok(Self::rgb(r, g, b))
                }
                8 => {
                    let r = u8::from_str_radix(&hex[0..2], 16).map_err(|e| e.to_string())?;
                    let g = u8::from_str_radix(&hex[2..4], 16).map_err(|e| e.to_string())?;
                    let b = u8::from_str_radix(&hex[4..6], 16).map_err(|e| e.to_string())?;
                    let a = u8::from_str_radix(&hex[6..8], 16).map_err(|e| e.to_string())?;
                    Ok(Self::rgba(r, g, b, a))
                }
                _ => Err(format!("invalid hex color '{s}'")),
            };
        }
        if let Some(inner) = s.strip_prefix("rgba(").and_then(|x| x.strip_suffix(')')) {
            let parts: Vec<&str> = inner.split(',').map(|p| p.trim()).collect();
            if parts.len() != 4 {
                return Err(format!("rgba() requires 4 channels: '{s}'"));
            }
            let r: u8 = parts[0]
                .parse()
                .map_err(|_| format!("invalid r in '{s}'"))?;
            let g: u8 = parts[1]
                .parse()
                .map_err(|_| format!("invalid g in '{s}'"))?;
            let b: u8 = parts[2]
                .parse()
                .map_err(|_| format!("invalid b in '{s}'"))?;
            let a_f: f32 = parts[3]
                .parse()
                .map_err(|_| format!("invalid a in '{s}'"))?;
            if !a_f.is_finite() {
                return Err(format!("nonfinite alpha in '{s}'"));
            }
            let a = if a_f <= 1.0 && parts[3].contains('.') {
                (a_f.clamp(0.0, 1.0) * 255.0).round() as u8
            } else if (0.0..=1.0).contains(&a_f) {
                (a_f * 255.0).round() as u8
            } else {
                a_f.clamp(0.0, 255.0).round() as u8
            };
            return Ok(Self::rgba(r, g, b, a));
        }
        if let Some(inner) = s.strip_prefix("rgb(").and_then(|x| x.strip_suffix(')')) {
            let parts: Vec<&str> = inner.split(',').map(|p| p.trim()).collect();
            if parts.len() != 3 {
                return Err(format!("rgb() requires 3 channels: '{s}'"));
            }
            let r: u8 = parts[0]
                .parse()
                .map_err(|_| format!("invalid r in '{s}'"))?;
            let g: u8 = parts[1]
                .parse()
                .map_err(|_| format!("invalid g in '{s}'"))?;
            let b: u8 = parts[2]
                .parse()
                .map_err(|_| format!("invalid b in '{s}'"))?;
            return Ok(Self::rgb(r, g, b));
        }
        if let Some(inner) = s.strip_prefix("hsl(").and_then(|x| x.strip_suffix(')')) {
            let parts: Vec<&str> = inner
                .split(|c: char| c == ',' || c.is_ascii_whitespace())
                .filter(|p| !p.is_empty())
                .collect();
            if parts.len() != 3 {
                return Err(format!("hsl() requires 3 components: '{s}'"));
            }
            let h: f32 = parts[0]
                .trim_end_matches("deg")
                .parse()
                .map_err(|_| format!("invalid hue in '{s}'"))?;
            let sat: f32 = parts[1]
                .trim_end_matches('%')
                .parse()
                .map_err(|_| format!("invalid saturation in '{s}'"))?;
            let lig: f32 = parts[2]
                .trim_end_matches('%')
                .parse()
                .map_err(|_| format!("invalid lightness in '{s}'"))?;
            if !h.is_finite() || !sat.is_finite() || !lig.is_finite() {
                return Err(format!("nonfinite hsl in '{s}'"));
            }
            return Ok(Self::from_hsl(h, sat, lig));
        }
        Err(format!("invalid color literal '{s}'"))
    }

    pub fn from_hsl(h_deg: f32, s_pct: f32, l_pct: f32) -> Self {
        let h = ((h_deg % 360.0) + 360.0) % 360.0;
        let s = (s_pct / 100.0).clamp(0.0, 1.0);
        let l = (l_pct / 100.0).clamp(0.0, 1.0);
        let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
        let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
        let m = l - c / 2.0;
        let (r1, g1, b1) = match h as i32 {
            0..=59 => (c, x, 0.0),
            60..=119 => (x, c, 0.0),
            120..=179 => (0.0, c, x),
            180..=239 => (0.0, x, c),
            240..=299 => (x, 0.0, c),
            _ => (c, 0.0, x),
        };
        Self::rgb(
            ((r1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
            ((g1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
            ((b1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        )
    }

    pub fn to_hex(self) -> String {
        if self.a == 255 {
            format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
        } else {
            format!("#{:02x}{:02x}{:02x}{:02x}", self.r, self.g, self.b, self.a)
        }
    }

    pub fn to_srgb_f32(self) -> [f32; 4] {
        [
            self.r as f32 / 255.0,
            self.g as f32 / 255.0,
            self.b as f32 / 255.0,
            self.a as f32 / 255.0,
        ]
    }

    pub fn to_linear_f32(self) -> [f32; 4] {
        [
            srgb_to_linear(self.r as f32 / 255.0),
            srgb_to_linear(self.g as f32 / 255.0),
            srgb_to_linear(self.b as f32 / 255.0),
            self.a as f32 / 255.0,
        ]
    }

    pub fn from_linear_f32(rgba: [f32; 4]) -> Self {
        Self::rgba(
            (linear_to_srgb(rgba[0].clamp(0.0, 1.0)) * 255.0).round() as u8,
            (linear_to_srgb(rgba[1].clamp(0.0, 1.0)) * 255.0).round() as u8,
            (linear_to_srgb(rgba[2].clamp(0.0, 1.0)) * 255.0).round() as u8,
            (rgba[3].clamp(0.0, 1.0) * 255.0).round() as u8,
        )
    }

    pub fn lerp(self, other: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        let mix = |a: u8, b: u8| -> u8 { ((a as f32) + (b as f32 - a as f32) * t).round() as u8 };
        Self::rgba(
            mix(self.r, other.r),
            mix(self.g, other.g),
            mix(self.b, other.b),
            mix(self.a, other.a),
        )
    }
}

fn parse_hex_nibble(b: u8) -> Result<u8, String> {
    match b {
        b'0'..=b'9' => Ok(b - b'0'),
        b'a'..=b'f' => Ok(b - b'a' + 10),
        b'A'..=b'F' => Ok(b - b'A' + 10),
        _ => Err(format!("invalid hex digit '{}'", b as char)),
    }
}

#[inline]
pub fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

#[inline]
pub fn linear_to_srgb(c: f32) -> f32 {
    if c <= 0.0031308 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "unit", content = "value", rename_all = "snake_case")]
pub enum Length {
    Px(f32),
    Percent(f32),
    Rem(f32),
    Fr(f32),
    Auto,
}

impl Length {
    pub fn parse(s: &str) -> Result<Self, String> {
        let s = s.trim();
        if s == "auto" {
            return Ok(Self::Auto);
        }
        if let Some(num) = s.strip_suffix("px") {
            let v: f32 = num.parse().map_err(|_| format!("invalid length '{s}'"))?;
            return if v.is_finite() {
                Ok(Self::Px(v))
            } else {
                Err(format!("nonfinite length '{s}'"))
            };
        }
        if let Some(num) = s.strip_suffix('%') {
            let v: f32 = num.parse().map_err(|_| format!("invalid length '{s}'"))?;
            return if v.is_finite() {
                Ok(Self::Percent(v))
            } else {
                Err(format!("nonfinite length '{s}'"))
            };
        }
        if let Some(num) = s.strip_suffix("rem") {
            let v: f32 = num.parse().map_err(|_| format!("invalid length '{s}'"))?;
            return if v.is_finite() {
                Ok(Self::Rem(v))
            } else {
                Err(format!("nonfinite length '{s}'"))
            };
        }
        if let Some(num) = s.strip_suffix("fr") {
            let v: f32 = num.parse().map_err(|_| format!("invalid length '{s}'"))?;
            return if v.is_finite() && v >= 0.0 {
                Ok(Self::Fr(v))
            } else {
                Err(format!("invalid fr length '{s}'"))
            };
        }
        let v: f32 = s.parse().map_err(|_| format!("invalid length '{s}'"))?;
        if v.is_finite() {
            Ok(Self::Px(v))
        } else {
            Err(format!("nonfinite length '{s}'"))
        }
    }

    pub fn is_finite(self) -> bool {
        match self {
            Self::Px(v) | Self::Percent(v) | Self::Rem(v) | Self::Fr(v) => v.is_finite(),
            Self::Auto => true,
        }
    }

    pub fn numeric_value(self) -> Option<f32> {
        match self {
            Self::Px(v) | Self::Percent(v) | Self::Rem(v) | Self::Fr(v) => Some(v),
            Self::Auto => None,
        }
    }

    pub fn resolve(self, reference: f32) -> Option<f32> {
        match self {
            Self::Px(v) => Some(v),
            Self::Percent(p) => Some(reference * p / 100.0),
            Self::Rem(r) => Some(r * 16.0),
            Self::Fr(_) | Self::Auto => None,
        }
    }

    pub fn to_aul(self) -> String {
        match self {
            Self::Px(v) => format_compact_f32(v),
            Self::Percent(v) => format!("{}%", format_compact_f32(v)),
            Self::Rem(v) => format!("{}rem", format_compact_f32(v)),
            Self::Fr(v) => format!("{}fr", format_compact_f32(v)),
            Self::Auto => "auto".to_string(),
        }
    }
}

pub fn format_compact_f32(v: f32) -> String {
    if v.is_finite() && v.fract() == 0.0 && v.abs() < 1e7 {
        format!("{}", v as i64)
    } else {
        v.to_string()
    }
}

pub fn format_compact_f64(v: f64) -> String {
    if v.is_finite() && v.fract() == 0.0 && v.abs() < 1e15 {
        format!("{}", v as i64)
    } else {
        v.to_string()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

impl Vec2 {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.z.is_finite()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub struct Insets {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

impl Insets {
    pub const fn all(v: f32) -> Self {
        Self {
            top: v,
            right: v,
            bottom: v,
            left: v,
        }
    }

    pub const fn xy(x: f32, y: f32) -> Self {
        Self {
            top: y,
            right: x,
            bottom: y,
            left: x,
        }
    }

    pub fn is_finite(self) -> bool {
        self.top.is_finite()
            && self.right.is_finite()
            && self.bottom.is_finite()
            && self.left.is_finite()
    }

    pub fn horizontal(self) -> f32 {
        self.left + self.right
    }

    pub fn vertical(self) -> f32 {
        self.top + self.bottom
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn is_valid(self) -> bool {
        self.x.is_finite()
            && self.y.is_finite()
            && self.w.is_finite()
            && self.h.is_finite()
            && self.w >= 0.0
            && self.h >= 0.0
    }

    pub fn is_positive(self) -> bool {
        self.is_valid() && self.w > 0.0 && self.h > 0.0
    }

    pub fn contains(self, px: f32, py: f32) -> bool {
        px >= self.x && py >= self.y && px < self.x + self.w && py < self.y + self.h
    }

    pub fn right(self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(self) -> f32 {
        self.y + self.h
    }

    pub fn intersect(self, other: Self) -> Self {
        let x0 = self.x.max(other.x);
        let y0 = self.y.max(other.y);
        let x1 = self.right().min(other.right());
        let y1 = self.bottom().min(other.bottom());
        Self::new(x0, y0, (x1 - x0).max(0.0), (y1 - y0).max(0.0))
    }

    pub fn union(self, other: Self) -> Self {
        if self.w <= 0.0 || self.h <= 0.0 {
            return other;
        }
        if other.w <= 0.0 || other.h <= 0.0 {
            return self;
        }
        let x0 = self.x.min(other.x);
        let y0 = self.y.min(other.y);
        let x1 = self.right().max(other.right());
        let y1 = self.bottom().max(other.bottom());
        Self::new(x0, y0, x1 - x0, y1 - y0)
    }

    pub fn expand(self, amount: f32) -> Self {
        Self::new(
            self.x - amount,
            self.y - amount,
            (self.w + 2.0 * amount).max(0.0),
            (self.h + 2.0 * amount).max(0.0),
        )
    }
}

/// 2D Affine transform `[a, b, c, d, tx, ty]` (`x' = a*x + c*y + tx`, `y' = b*x + d*y + ty`).
/// Matches SVG / Canvas / v0.3 / v0.5 matrix convention.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Affine2D(pub [f32; 6]);

impl Default for Affine2D {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Affine2D {
    pub const IDENTITY: Self = Self([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

    pub const fn translate(tx: f32, ty: f32) -> Self {
        Self([1.0, 0.0, 0.0, 1.0, tx, ty])
    }

    pub const fn scale(sx: f32, sy: f32) -> Self {
        Self([sx, 0.0, 0.0, sy, 0.0, 0.0])
    }

    pub fn trs(tx: f32, ty: f32, scale: f32, rot_rad: f32) -> Self {
        let (s, c) = rot_rad.sin_cos();
        Self([scale * c, scale * s, -scale * s, scale * c, tx, ty])
    }

    pub fn is_finite(self) -> bool {
        self.0.iter().all(|v| v.is_finite())
    }

    pub fn compose(self, rhs: Self) -> Self {
        let a = self.0;
        let b = rhs.0;
        Self([
            a[0] * b[0] + a[2] * b[1],
            a[1] * b[0] + a[3] * b[1],
            a[0] * b[2] + a[2] * b[3],
            a[1] * b[2] + a[3] * b[3],
            a[0] * b[4] + a[2] * b[5] + a[4],
            a[1] * b[4] + a[3] * b[5] + a[5],
        ])
    }

    pub fn transform_point(self, p: [f32; 2]) -> [f32; 2] {
        let m = self.0;
        [
            m[0] * p[0] + m[2] * p[1] + m[4],
            m[1] * p[0] + m[3] * p[1] + m[5],
        ]
    }

    pub fn determinant(self) -> f32 {
        self.0[0] * self.0[3] - self.0[1] * self.0[2]
    }

    /// Returns `None` if singular (`|det| <= 1e-10`) or nonfinite (`HIT-01`).
    pub fn inverse(self) -> Option<Self> {
        if !self.is_finite() {
            return None;
        }
        let m = self.0;
        let det = (m[0] as f64) * (m[3] as f64) - (m[1] as f64) * (m[2] as f64);
        if !det.is_finite() || det.abs() <= 1e-10 {
            return None;
        }
        let inv = [
            (m[3] as f64 / det) as f32,
            (-(m[1] as f64) / det) as f32,
            (-(m[2] as f64) / det) as f32,
            (m[0] as f64 / det) as f32,
            (((m[2] as f64) * (m[5] as f64) - (m[3] as f64) * (m[4] as f64)) / det) as f32,
            (((m[1] as f64) * (m[4] as f64) - (m[0] as f64) * (m[5] as f64)) / det) as f32,
        ];
        let out = Self(inv);
        out.is_finite().then_some(out)
    }

    pub fn transform_rect_bounds(self, r: Rect) -> Rect {
        let corners = [
            self.transform_point([r.x, r.y]),
            self.transform_point([r.x + r.w, r.y]),
            self.transform_point([r.x + r.w, r.y + r.h]),
            self.transform_point([r.x, r.y + r.h]),
        ];
        let min_x = corners.iter().map(|c| c[0]).fold(f32::INFINITY, f32::min);
        let min_y = corners.iter().map(|c| c[1]).fold(f32::INFINITY, f32::min);
        let max_x = corners
            .iter()
            .map(|c| c[0])
            .fold(f32::NEG_INFINITY, f32::max);
        let max_y = corners
            .iter()
            .map(|c| c[1])
            .fold(f32::NEG_INFINITY, f32::max);
        Rect::new(
            min_x,
            min_y,
            (max_x - min_x).max(0.0),
            (max_y - min_y).max(0.0),
        )
    }
}

/// Fill rule for polygon / path hit-testing and clipping.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum FillRule {
    #[default]
    EvenOdd,
    NonZero,
}

/// Geometry shape used independently for Layout, Paint, Clip, Mask, and Hit Testing (`ADR-006`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Shape {
    Rect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        #[serde(default)]
        radius: f32,
    },
    Circle {
        x: f32,
        y: f32,
        r: f32,
    },
    Polygon {
        points: Vec<[f32; 2]>,
    },
    /// Ring/wedge sector (annular arc), used by radial controls without special grammar.
    Sector {
        cx: f32,
        cy: f32,
        outer_r: f32,
        inner_r: f32,
        start_deg: f32,
        end_deg: f32,
    },
}

impl Shape {
    pub fn rect(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self::Rect {
            x,
            y,
            w,
            h,
            radius: 0.0,
        }
    }

    pub fn rounded_rect(x: f32, y: f32, w: f32, h: f32, radius: f32) -> Self {
        Self::Rect { x, y, w, h, radius }
    }

    pub fn circle(x: f32, y: f32, r: f32) -> Self {
        Self::Circle { x, y, r }
    }

    pub fn polygon(points: Vec<[f32; 2]>) -> Self {
        Self::Polygon { points }
    }

    /// A rect, circle or sector without any extent (a part of the interface that got no room):
    /// valid, contains no point, and is drawn as nothing at all (`G-94`).
    pub fn is_empty(&self) -> bool {
        match *self {
            Self::Rect { w, h, .. } => w <= 0.0 || h <= 0.0,
            Self::Circle { r, .. } => r <= 0.0,
            Self::Sector { outer_r, .. } => outer_r <= 0.0,
            Self::Polygon { .. } => false,
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        match self {
            Self::Rect { x, y, w, h, radius } => {
                if !(*x).is_finite()
                    || !(*y).is_finite()
                    || !(*w).is_finite()
                    || !(*h).is_finite()
                    || !(*radius).is_finite()
                    || *w < 0.0
                    || *h < 0.0
                    || *radius < 0.0
                {
                    return Err(format!("invalid rect shape ({x},{y},{w},{h},r={radius})"));
                }
            }
            Self::Circle { x, y, r } => {
                if !x.is_finite() || !y.is_finite() || !r.is_finite() || *r < 0.0 {
                    return Err(format!("invalid circle shape ({x},{y},r={r})"));
                }
            }
            Self::Polygon { points } => {
                if points.len() < 3 || !points.iter().all(|p| p[0].is_finite() && p[1].is_finite())
                {
                    return Err("polygon requires >= 3 finite points".to_string());
                }
            }
            Self::Sector {
                cx,
                cy,
                outer_r,
                inner_r,
                start_deg,
                end_deg,
            } => {
                if ![cx, cy, outer_r, inner_r, start_deg, end_deg]
                    .iter()
                    .all(|v| v.is_finite())
                    || *outer_r < 0.0
                    || *inner_r < 0.0
                    || (*inner_r >= *outer_r && *outer_r > 0.0)
                {
                    return Err("invalid sector shape".to_string());
                }
            }
        }
        Ok(())
    }

    pub fn bounds(&self) -> Rect {
        match *self {
            Self::Rect { x, y, w, h, .. } => Rect::new(x, y, w, h),
            Self::Circle { x, y, r } => Rect::new(x - r, y - r, r * 2.0, r * 2.0),
            Self::Polygon { ref points } => {
                if points.is_empty() {
                    return Rect::default();
                }
                let min_x = points.iter().map(|p| p[0]).fold(f32::INFINITY, f32::min);
                let min_y = points.iter().map(|p| p[1]).fold(f32::INFINITY, f32::min);
                let max_x = points
                    .iter()
                    .map(|p| p[0])
                    .fold(f32::NEG_INFINITY, f32::max);
                let max_y = points
                    .iter()
                    .map(|p| p[1])
                    .fold(f32::NEG_INFINITY, f32::max);
                Rect::new(min_x, min_y, max_x - min_x, max_y - min_y)
            }
            Self::Sector {
                cx, cy, outer_r, ..
            } => Rect::new(cx - outer_r, cy - outer_r, outer_r * 2.0, outer_r * 2.0),
        }
    }

    pub fn contains_point(&self, px: f32, py: f32) -> bool {
        self.contains_point_with_rule(px, py, FillRule::EvenOdd)
    }

    pub fn contains_point_with_rule(&self, px: f32, py: f32, rule: FillRule) -> bool {
        if !px.is_finite() || !py.is_finite() || self.is_empty() {
            return false;
        }
        match self {
            Self::Rect { x, y, w, h, radius } => {
                if px < *x || py < *y || px >= *x + *w || py >= *y + *h {
                    return false;
                }
                let r = (*radius).min(*w * 0.5).min(*h * 0.5);
                if r <= 0.0 {
                    return true;
                }
                // Signed distance to rounded box
                let cx = *x + *w * 0.5;
                let cy = *y + *h * 0.5;
                let qx = (px - cx).abs() - (*w * 0.5 - r);
                let qy = (py - cy).abs() - (*h * 0.5 - r);
                if qx <= 0.0 || qy <= 0.0 {
                    true
                } else {
                    qx * qx + qy * qy <= r * r
                }
            }
            Self::Circle { x, y, r } => {
                let dx = px - *x;
                let dy = py - *y;
                dx * dx + dy * dy <= (*r) * (*r)
            }
            Self::Polygon { points } => point_in_polygon([px, py], points, rule),
            Self::Sector {
                cx,
                cy,
                outer_r,
                inner_r,
                start_deg,
                end_deg,
            } => {
                let dx = px - *cx;
                let dy = py - *cy;
                let dist = dx.hypot(dy);
                if dist < *inner_r || dist > *outer_r {
                    return false;
                }
                let mut angle = dy.atan2(dx).to_degrees();
                let span = *end_deg - *start_deg;
                if span >= 360.0 {
                    return true;
                }
                while angle < *start_deg {
                    angle += 360.0;
                }
                while angle >= *start_deg + 360.0 {
                    angle -= 360.0;
                }
                angle <= *end_deg
            }
        }
    }

    /// Tessellate into a closed polygon ring for generic rasterization / clipping.
    pub fn to_polygon_points(&self, segments: usize) -> Vec<[f32; 2]> {
        let segs = segments.max(8);
        match self {
            Self::Rect { x, y, w, h, radius } => {
                let r = (*radius).min(*w * 0.5).min(*h * 0.5);
                if r <= 0.01 {
                    return vec![[*x, *y], [*x + *w, *y], [*x + *w, *y + *h], [*x, *y + *h]];
                }
                let corner_segs = (segs / 4).max(4);
                let mut pts = Vec::with_capacity(corner_segs * 4 + 4);
                let corners = [
                    (*x + *w - r, *y + r, -90.0_f32, 0.0_f32),
                    (*x + *w - r, *y + *h - r, 0.0_f32, 90.0_f32),
                    (*x + r, *y + *h - r, 90.0_f32, 180.0_f32),
                    (*x + r, *y + r, 180.0_f32, 270.0_f32),
                ];
                for (cx, cy, a0, a1) in corners {
                    for i in 0..=corner_segs {
                        let t = i as f32 / corner_segs as f32;
                        let rad = (a0 + (a1 - a0) * t).to_radians();
                        pts.push([cx + r * rad.cos(), cy + r * rad.sin()]);
                    }
                }
                pts
            }
            Self::Circle { x, y, r } => (0..segs)
                .map(|i| {
                    let a = (i as f32 / segs as f32) * std::f32::consts::TAU;
                    [*x + *r * a.cos(), *y + *r * a.sin()]
                })
                .collect(),
            Self::Polygon { points } => points.clone(),
            Self::Sector {
                cx,
                cy,
                outer_r,
                inner_r,
                start_deg,
                end_deg,
            } => {
                let arc_segs = (segs / 2).max(8);
                let mut pts = Vec::with_capacity(arc_segs * 2 + 2);
                for i in 0..=arc_segs {
                    let t = i as f32 / arc_segs as f32;
                    let a = (*start_deg + (*end_deg - *start_deg) * t).to_radians();
                    pts.push([*cx + *outer_r * a.cos(), *cy + *outer_r * a.sin()]);
                }
                for i in (0..=arc_segs).rev() {
                    let t = i as f32 / arc_segs as f32;
                    let a = (*start_deg + (*end_deg - *start_deg) * t).to_radians();
                    pts.push([*cx + *inner_r * a.cos(), *cy + *inner_r * a.sin()]);
                }
                pts
            }
        }
    }
}

pub fn point_in_polygon(p: [f32; 2], pts: &[[f32; 2]], rule: FillRule) -> bool {
    if pts.len() < 3 {
        return false;
    }
    match rule {
        FillRule::EvenOdd => {
            let mut inside = false;
            let mut j = pts.len() - 1;
            for i in 0..pts.len() {
                let [xi, yi] = pts[i];
                let [xj, yj] = pts[j];
                if ((yi > p[1]) != (yj > p[1])) && (p[0] < (xj - xi) * (p[1] - yi) / (yj - yi) + xi)
                {
                    inside = !inside;
                }
                j = i;
            }
            inside
        }
        FillRule::NonZero => {
            let mut winding: i32 = 0;
            let n = pts.len();
            for i in 0..n {
                let a = pts[i];
                let b = pts[(i + 1) % n];
                let is_left = (b[0] - a[0]) * (p[1] - a[1]) - (p[0] - a[0]) * (b[1] - a[1]);
                if a[1] <= p[1] {
                    if b[1] > p[1] && is_left > 0.0 {
                        winding += 1;
                    }
                } else if b[1] <= p[1] && is_left < 0.0 {
                    winding -= 1;
                }
            }
            winding != 0
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GradientStop {
    pub offset: f32,
    pub color: Color,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LinearGradient {
    pub angle_deg: f32,
    pub stops: Vec<GradientStop>,
}

impl LinearGradient {
    pub fn validate(&self) -> Result<(), String> {
        if !self.angle_deg.is_finite() {
            return Err("nonfinite gradient angle".to_string());
        }
        if self.stops.len() < 2 {
            return Err("gradient requires at least 2 stops".to_string());
        }
        for s in &self.stops {
            if !s.offset.is_finite() || !(0.0..=1.0).contains(&s.offset) {
                return Err(format!("invalid gradient stop offset {}", s.offset));
            }
        }
        Ok(())
    }

    pub fn sample(&self, t: f32) -> Color {
        let t = t.clamp(0.0, 1.0);
        if self.stops.is_empty() {
            return Color::TRANSPARENT;
        }
        if t <= self.stops[0].offset {
            return self.stops[0].color;
        }
        for pair in self.stops.windows(2) {
            let a = &pair[0];
            let b = &pair[1];
            if t <= b.offset {
                let span = (b.offset - a.offset).max(1e-6);
                let frac = (t - a.offset) / span;
                return a.color.lerp(b.color, frac);
            }
        }
        self.stops.last().unwrap().color
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ActionRef {
    pub name: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
}

impl ActionRef {
    pub fn parse(raw: &str) -> Result<Self, String> {
        let s = raw.trim();
        if s.is_empty() {
            return Err("empty action reference".to_string());
        }
        if let Some(open) = s.find('(') {
            if !s.ends_with(')') {
                return Err(format!("unclosed action arguments in '{s}'"));
            }
            let name = s[..open].trim().to_string();
            let inner = &s[open + 1..s.len() - 1];
            let args = inner
                .split(',')
                .map(|a| a.trim())
                .filter(|a| !a.is_empty())
                .map(String::from)
                .collect();
            if name.is_empty() {
                return Err(format!("empty action name in '{s}'"));
            }
            Ok(Self { name, args })
        } else {
            Ok(Self {
                name: s.to_string(),
                args: Vec::new(),
            })
        }
    }

    pub fn to_aul(&self) -> String {
        if self.args.is_empty() {
            self.name.clone()
        } else {
            format!("{}({})", self.name, self.args.join(","))
        }
    }
}

/// Canonical typed value in Axiom UI IR (`IR-01`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum TypedValue {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    String(String),
    Enum(String),
    Color(Color),
    Length(Length),
    Vec2(Vec2),
    Vec3(Vec3),
    Insets(Insets),
    Rect(Rect),
    Transform(Affine2D),
    PathRef(String),
    AssetRef(String),
    DurationMs(f64),
    List(Vec<TypedValue>),
    Record(IndexMap<String, TypedValue>),
    GridTracks(Vec<Length>),
    Shape(Shape),
    Gradient(LinearGradient),
    Action(ActionRef),
}

impl TypedValue {
    /// Recursively verifies that no `NaN` or `Infinity` exists anywhere in the value (`IR-01`).
    pub fn validate_finite(&self) -> Result<(), String> {
        match self {
            Self::Float(v) | Self::DurationMs(v) => {
                if !v.is_finite() {
                    return Err("nonfinite float value".to_string());
                }
            }
            Self::Length(l) => {
                if !l.is_finite() {
                    return Err("nonfinite length value".to_string());
                }
            }
            Self::Vec2(v) => {
                if !v.is_finite() {
                    return Err("nonfinite vec2 value".to_string());
                }
            }
            Self::Vec3(v) => {
                if !v.is_finite() {
                    return Err("nonfinite vec3 value".to_string());
                }
            }
            Self::Insets(i) => {
                if !i.is_finite() {
                    return Err("nonfinite insets value".to_string());
                }
            }
            Self::Rect(r) => {
                if !r.is_valid() {
                    return Err("invalid/nonfinite rect value".to_string());
                }
            }
            Self::Transform(m) => {
                if !m.is_finite() {
                    return Err("nonfinite transform matrix".to_string());
                }
            }
            Self::List(items) => {
                for item in items {
                    item.validate_finite()?;
                }
            }
            Self::Record(map) => {
                for v in map.values() {
                    v.validate_finite()?;
                }
            }
            Self::GridTracks(tracks) => {
                for t in tracks {
                    if !t.is_finite() {
                        return Err("nonfinite grid track".to_string());
                    }
                }
            }
            Self::Shape(s) => s.validate()?,
            Self::Gradient(g) => g.validate()?,
            _ => {}
        }
        Ok(())
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Float(v) | Self::DurationMs(v) => Some(*v),
            Self::Int(v) => Some(*v as f64),
            Self::Length(Length::Px(v)) => Some(*v as f64),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(s) | Self::Enum(s) | Self::PathRef(s) | Self::AssetRef(s) => Some(s),
            _ => None,
        }
    }
}

/// Schema type tag registered per property in `Catalog` (`IR-01`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ValueType {
    Any,
    Bool,
    Int,
    Float,
    String,
    Enum(Vec<String>),
    Color,
    ColorOrGradient,
    Length,
    Vec2,
    Vec3,
    Insets,
    Rect,
    Transform,
    PathRef,
    AssetRef,
    Duration,
    GridTracks,
    Shape,
    Action,
    List(Box<ValueType>),
    Record,
    Optional(Box<ValueType>),
}

impl ValueType {
    pub fn matches(&self, val: &TypedValue) -> bool {
        match (self, val) {
            (Self::Any, _) => true,
            (Self::Optional(_), TypedValue::Null) => true,
            (Self::Optional(inner), v) => inner.matches(v),
            (Self::Bool, TypedValue::Bool(_)) => true,
            (Self::Int, TypedValue::Int(_)) => true,
            (Self::Float, TypedValue::Float(_) | TypedValue::Int(_)) => true,
            (Self::String, TypedValue::String(_) | TypedValue::Enum(_)) => true,
            (Self::Enum(allowed), TypedValue::Enum(s) | TypedValue::String(s)) => {
                allowed.iter().any(|a| a == s)
            }
            (Self::Color, TypedValue::Color(_)) => true,
            (
                Self::ColorOrGradient,
                TypedValue::Color(_) | TypedValue::Gradient(_) | TypedValue::String(_),
            ) => true,
            (Self::Length, TypedValue::Length(_)) => true,
            (Self::Vec2, TypedValue::Vec2(_)) => true,
            (Self::Vec3, TypedValue::Vec3(_)) => true,
            (Self::Insets, TypedValue::Insets(_) | TypedValue::Length(_)) => true,
            (Self::Rect, TypedValue::Rect(_)) => true,
            (Self::Transform, TypedValue::Transform(_)) => true,
            (Self::PathRef, TypedValue::PathRef(_) | TypedValue::String(_)) => true,
            (Self::AssetRef, TypedValue::AssetRef(_) | TypedValue::String(_)) => true,
            (
                Self::Duration,
                TypedValue::DurationMs(_) | TypedValue::Float(_) | TypedValue::Int(_),
            ) => true,
            (Self::GridTracks, TypedValue::GridTracks(_) | TypedValue::Int(_)) => true,
            (Self::Shape, TypedValue::Shape(_)) => true,
            (Self::Action, TypedValue::Action(_)) => true,
            (Self::List(inner), TypedValue::List(items)) => items.iter().all(|i| inner.matches(i)),
            (Self::Record, TypedValue::Record(_)) => true,
            _ => false,
        }
    }
}

/// Mouse / pointer button identifier for unified runtime & widget input (`M8.1`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PointerButton {
    #[default]
    Left,
    Right,
    Middle,
    None,
}

/// Keyboard modifier flags for shortcuts, text editing, and multi-selection (`M8.1`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct KeyModifiers {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub meta: bool,
}

/// Backend-neutral keyboard event consumed by `UnifiedUiEngine` and interactive widgets (`M8.1`, `N14`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiKeyEvent {
    /// Canonical logical key name (`"Enter"`, `"Escape"`, `"Tab"`, `"Backspace"`, `"Delete"`,
    /// `"ArrowUp"`, `"ArrowDown"`, `"ArrowLeft"`, `"ArrowRight"`, `"Home"`, `"End"`,
    /// `"PageUp"`, `"PageDown"`, `"Space"`, `"Shift"`, `"Control"`, `"Alt"`, `"Super"`,
    /// or single character `"a"`, `"c"`, `"v"`, `"z"`, `"s"`...).
    pub key: String,
    /// Optional physical scancode / USB HID key name (e.g. `"KeyW"`, `"ShiftLeft"`, `"Digit1"`, `"Space"` — `N14`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub physical_key: Option<String>,
    pub pressed: bool,
    pub repeat: bool,
    pub modifiers: KeyModifiers,
    /// Optional printable text produced by this key press.
    pub text: Option<String>,
}

impl UiKeyEvent {
    pub fn press(key: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: KeyModifiers::default(),
            text: None,
        }
    }

    pub fn release(key: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers: KeyModifiers::default(),
            text: None,
        }
    }

    pub fn with_physical_key(mut self, physical_key: impl Into<String>) -> Self {
        self.physical_key = Some(physical_key.into());
        self
    }

    pub fn with_modifiers(mut self, modifiers: KeyModifiers) -> Self {
        self.modifiers = modifiers;
        self
    }

    pub fn with_text(mut self, text: impl Into<String>) -> Self {
        self.text = Some(text.into());
        self
    }

    /// True when this key event represents a standalone modifier key press/release (`N14`).
    pub fn is_modifier_key(&self) -> bool {
        matches!(
            self.key.as_str(),
            "Shift"
                | "Control"
                | "Alt"
                | "Meta"
                | "Super"
                | "ShiftLeft"
                | "ShiftRight"
                | "ControlLeft"
                | "ControlRight"
                | "AltLeft"
                | "AltRight"
                | "MetaLeft"
                | "MetaRight"
                | "SuperLeft"
                | "SuperRight"
        )
    }

    pub fn shortcut_string(&self) -> String {
        let mut parts = Vec::new();
        if self.modifiers.ctrl {
            parts.push("Ctrl".to_string());
        }
        if self.modifiers.alt {
            parts.push("Alt".to_string());
        }
        if self.modifiers.shift {
            parts.push("Shift".to_string());
        }
        if self.modifiers.meta {
            parts.push("Meta".to_string());
        }
        parts.push(if self.key.len() == 1 {
            self.key.to_ascii_uppercase()
        } else {
            self.key.clone()
        });
        parts.join("+")
    }
}

/// Semantic accessibility node snapshot exported directly from `UnifiedUiEngine` (`M8.1`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CoreAccessibleNode {
    pub id: u64,
    pub author_id: String,
    pub role: String,
    pub label: String,
    pub bounds: Rect,
    pub disabled: bool,
    pub focused: bool,
    pub value_num: Option<f64>,
    pub value_text: Option<String>,
    pub children: Vec<u64>,
}
