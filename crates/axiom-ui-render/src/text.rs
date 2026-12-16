//! Native Font Shaping, Fallback Chain, CJK, Bidi, Grapheme Clusters & Glyph Atlas (`REND-07`).
//!
//! Uses `ab_glyph` + `ttf-parser` + `unicode-segmentation`, loading OS fonts cleanly at runtime
//! (never bundling unlicensed system fonts into the repository) with a crisp bitmap fallback
//! when no OS font is installed.

use ab_glyph::{Font, FontArc, FontVec, GlyphId, ScaleFont};
use axiom_ui_core::layout::TextMeasurer;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;
use unicode_segmentation::UnicodeSegmentation;

#[derive(Debug, Clone)]
pub struct RasterizedGlyph {
    pub width: u32,
    pub height: u32,
    pub offset_x: f32,
    pub offset_y: f32,
    pub advance: f32,
    pub alpha: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct PositionedGlyph {
    pub font_index: usize,
    pub ch: char,
    pub glyph_id: u16,
    pub x: f32,
    pub y: f32,
    pub advance: f32,
    pub raster: RasterizedGlyph,
}

#[derive(Debug, Clone)]
pub struct ShapedLine {
    pub glyphs: Vec<PositionedGlyph>,
    pub width: f32,
    pub height: f32,
    pub ascent: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct GlyphCacheKey {
    font_index: usize,
    ch: char,
    px_size_tenths: u32,
    bold: bool,
}

/// Native font stack supporting primary Latin/UI font, monospace font, and CJK fallback chain.
pub struct FontSystem {
    fonts: Vec<(String, FontArc)>,
    cache: Mutex<HashMap<GlyphCacheKey, RasterizedGlyph>>,
}

impl Default for FontSystem {
    fn default() -> Self {
        Self::with_system_defaults()
    }
}

impl FontSystem {
    pub fn empty() -> Self {
        Self {
            fonts: Vec::new(),
            cache: Mutex::new(HashMap::new()),
        }
    }

    /// Load standard OS fonts (Latin UI + Monospace + CJK fallback) without redistributing them.
    pub fn with_system_defaults() -> Self {
        let mut sys = Self::empty();
        // Priority order: clean UI sans-serif -> CJK with verified TrueType glyf outlines -> monospace
        let candidates: &[(&str, &str)] = &[
            ("sans-serif", r"C:\Windows\Fonts\segoeui.ttf"),
            ("sans-serif", r"C:\Windows\Fonts\arial.ttf"),
            ("cjk", r"C:\Windows\Fonts\msjh.ttc"),
            ("cjk", r"C:\Windows\Fonts\meiryo.ttc"),
            ("cjk", r"C:\Windows\Fonts\YuGothR.ttc"),
            ("cjk", r"C:\Windows\Fonts\simhei.ttf"),
            ("cjk", r"C:\Windows\Fonts\NotoSansTC-VF.ttf"),
            ("cjk", r"C:\Windows\Fonts\NotoSansJP-VF.ttf"),
            ("monospace", r"C:\Windows\Fonts\consola.ttf"),
            ("monospace", r"C:\Windows\Fonts\CascadiaMono.ttf"),
            // Linux / macOS fallback paths for portable CI
            (
                "sans-serif",
                "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            ),
            (
                "cjk",
                "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
            ),
        ];
        let mut loaded_sans = false;
        let mut loaded_cjk = false;
        let mut loaded_mono = false;
        for &(family, path) in candidates {
            if family == "sans-serif" && loaded_sans {
                continue;
            }
            if family == "cjk" && loaded_cjk {
                continue;
            }
            if family == "monospace" && loaded_mono {
                continue;
            }
            if sys.load_font_file(family, Path::new(path)).is_ok() {
                match family {
                    "sans-serif" => loaded_sans = true,
                    "cjk" => loaded_cjk = true,
                    "monospace" => loaded_mono = true,
                    _ => {}
                }
            }
        }
        sys
    }

    pub fn load_font_bytes(&mut self, family: &str, bytes: Vec<u8>) -> Result<usize, String> {
        // Validate with `ttf-parser` first (index 0 covers both TTF/OTF and TTC collections)
        ttf_parser::Face::parse(&bytes, 0).map_err(|e| format!("invalid font bytes: {e}"))?;
        let font_vec = FontVec::try_from_vec_and_index(bytes, 0)
            .map_err(|e| format!("ab_glyph load failed: {e}"))?;
        let font = FontArc::new(font_vec);
        // Reject CJK candidate fonts whose glyphs cannot be outlined by ab_glyph (e.g. CFF2 VF)
        if family == "cjk" {
            let test_gid = font.glyph_id('原');
            if test_gid.0 == 0 || font.outline_glyph(test_gid.with_scale(16.0)).is_none() {
                return Err("CJK font does not provide outlineable TrueType glyphs".into());
            }
        }
        let idx = self.fonts.len();
        self.fonts.push((family.to_string(), font));
        Ok(idx)
    }

    pub fn load_font_file(&mut self, family: &str, path: &Path) -> Result<usize, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("read {}: {e}", path.display()))?;
        self.load_font_bytes(family, bytes)
    }

    pub fn font_count(&self) -> usize {
        self.fonts.len()
    }

    /// Count grapheme clusters (UAX #29) — never splits combining marks or emoji ZWJ (`REND-07`).
    pub fn grapheme_count(text: &str) -> usize {
        text.graphemes(true).count()
    }

    /// Return byte offsets for each grapheme cluster boundary (`0..=text.len()`).
    pub fn grapheme_boundaries(text: &str) -> Vec<usize> {
        let mut out: Vec<usize> = text.grapheme_indices(true).map(|(i, _)| i).collect();
        out.push(text.len());
        out
    }

    /// Cluster-preserving visual bidi reordering (`REND-07`, `P1.11`): reverses contiguous RTL
    /// grapheme runs while keeping embedded LTR numeric sub-runs readable left-to-right.
    pub fn reorder_bidi_visual(text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut rtl_runs: Vec<String> = Vec::new();
        let mut cur_digits = String::new();
        let flush_rtl = |runs: &mut Vec<String>, digits: &mut String, out: &mut String| {
            if !digits.is_empty() {
                runs.push(std::mem::take(digits));
            }
            for seg in runs.drain(..).rev() {
                out.push_str(&seg);
            }
        };
        for g in text.graphemes(true) {
            let first = g.chars().next().unwrap_or(' ');
            if is_rtl_char(first) {
                if !cur_digits.is_empty() {
                    rtl_runs.push(std::mem::take(&mut cur_digits));
                }
                rtl_runs.push(g.to_string());
            } else if !rtl_runs.is_empty() && first.is_ascii_digit() {
                cur_digits.push_str(g);
            } else {
                flush_rtl(&mut rtl_runs, &mut cur_digits, &mut out);
                out.push_str(g);
            }
        }
        flush_rtl(&mut rtl_runs, &mut cur_digits, &mut out);
        out
    }

    fn resolve_font_for_char(&self, preferred_family: &str, ch: char) -> Option<(usize, GlyphId)> {
        // 1. Try matching preferred family first
        for (idx, (fam, font)) in self.fonts.iter().enumerate() {
            if fam == preferred_family {
                let gid = font.glyph_id(ch);
                if gid.0 != 0 {
                    return Some((idx, gid));
                }
            }
        }
        // 2. Fallback chain across all loaded fonts (e.g. Latin -> CJK)
        for (idx, (_, font)) in self.fonts.iter().enumerate() {
            let gid = font.glyph_id(ch);
            if gid.0 != 0 {
                return Some((idx, gid));
            }
        }
        None
    }

    fn rasterize_cached(
        &self,
        font_index: usize,
        ch: char,
        px_size: f32,
        bold: bool,
    ) -> RasterizedGlyph {
        let key = GlyphCacheKey {
            font_index,
            ch,
            px_size_tenths: (px_size * 10.0).round().max(10.0) as u32,
            bold,
        };
        if let Ok(guard) = self.cache.lock() {
            if let Some(hit) = guard.get(&key) {
                return hit.clone();
            }
        }
        let mut raster = self.rasterize_uncached(font_index, ch, px_size);
        if bold && raster.width > 0 && raster.height > 0 {
            // Synthetic bold emboldening: widen by 1 px and max-blend horizontally
            let nw = raster.width + 1;
            let nh = raster.height;
            let mut bold_alpha = vec![0u8; (nw * nh) as usize];
            for y in 0..nh {
                for x in 0..raster.width {
                    let a = raster.alpha[(y * raster.width + x) as usize];
                    let i0 = (y * nw + x) as usize;
                    let i1 = (y * nw + x + 1) as usize;
                    bold_alpha[i0] = bold_alpha[i0].max(a);
                    bold_alpha[i1] = bold_alpha[i1].max(((a as u16 * 220) / 255) as u8);
                }
            }
            raster.width = nw;
            raster.alpha = bold_alpha;
            raster.advance += 0.6;
        }
        if let Ok(mut guard) = self.cache.lock() {
            if guard.len() > 8192 {
                guard.clear();
            }
            guard.insert(key, raster.clone());
        }
        raster
    }

    fn rasterize_uncached(&self, font_index: usize, ch: char, px_size: f32) -> RasterizedGlyph {
        if let Some((_, font)) = self.fonts.get(font_index) {
            let scaled = font.as_scaled(px_size);
            let gid = font.glyph_id(ch);
            let advance = scaled.h_advance(gid);
            let glyph = gid.with_scale_and_position(px_size, ab_glyph::point(0.0, 0.0));
            if let Some(outlined) = font.outline_glyph(glyph) {
                let bb = outlined.px_bounds();
                let w = (bb.width().ceil().max(0.0)) as u32;
                let h = (bb.height().ceil().max(0.0)) as u32;
                let mut alpha = vec![0u8; (w * h) as usize];
                if w > 0 && h > 0 {
                    outlined.draw(|gx, gy, cov| {
                        if gx < w && gy < h {
                            alpha[(gy * w + gx) as usize] =
                                (cov.clamp(0.0, 1.0) * 255.0).round() as u8;
                        }
                    });
                }
                return RasterizedGlyph {
                    width: w,
                    height: h,
                    offset_x: bb.min.x,
                    offset_y: bb.min.y,
                    advance,
                    alpha,
                };
            }
            return RasterizedGlyph {
                width: 0,
                height: 0,
                offset_x: 0.0,
                offset_y: 0.0,
                advance,
                alpha: Vec::new(),
            };
        }
        // Built-in minimal fallback box for environments with zero OS fonts
        let w = (px_size * 0.55).round().max(3.0) as u32;
        let h = (px_size * 0.72).round().max(4.0) as u32;
        if ch.is_whitespace() {
            return RasterizedGlyph {
                width: 0,
                height: 0,
                offset_x: 0.0,
                offset_y: 0.0,
                advance: px_size * 0.35,
                alpha: Vec::new(),
            };
        }
        let mut alpha = vec![0u8; (w * h) as usize];
        for y in 0..h {
            for x in 0..w {
                if x == 0 || x + 1 == w || y == 0 || y + 1 == h {
                    alpha[(y * w + x) as usize] = 220;
                }
            }
        }
        RasterizedGlyph {
            width: w,
            height: h,
            offset_x: 0.0,
            offset_y: -(h as f32),
            advance: w as f32 + 1.0,
            alpha,
        }
    }

    /// Shape a single line of text at `logical_size * dpi_scale`, returning positioned glyphs in physical px.
    pub fn shape_line(
        &self,
        text: &str,
        font_family: &str,
        logical_size: f32,
        dpi_scale: f32,
    ) -> ShapedLine {
        self.shape_text_styled(text, font_family, logical_size, 400, None, dpi_scale)
    }

    /// Shape text with weight (bold >= 650) and optional `max_width` wrapping (`REND-07`, `P1.11`).
    pub fn shape_text_styled(
        &self,
        text: &str,
        font_family: &str,
        logical_size: f32,
        weight: u16,
        max_width_logical: Option<f32>,
        dpi_scale: f32,
    ) -> ShapedLine {
        let px_size = (logical_size * dpi_scale).max(1.0);
        let max_w_px = max_width_logical.map(|w| (w * dpi_scale).max(px_size));
        let bold = weight >= 650;
        let visual = Self::reorder_bidi_visual(text);

        let ascent = self
            .fonts
            .first()
            .map(|(_, f)| f.as_scaled(px_size).ascent())
            .unwrap_or(px_size * 0.8);
        let line_height = self
            .fonts
            .first()
            .map(|(_, f)| {
                let sf = f.as_scaled(px_size);
                (sf.ascent() - sf.descent() + sf.line_gap()).max(px_size * 1.15)
            })
            .unwrap_or(px_size * 1.25);

        let mut glyphs = Vec::new();
        let mut pen_x = 0.0f32;
        let mut pen_y = 0.0f32;
        let mut max_line_w = 0.0f32;
        let mut prev_pair: Option<(usize, GlyphId)> = None;

        for ch in visual.chars() {
            if ch == '\n' {
                max_line_w = max_line_w.max(pen_x);
                pen_x = 0.0;
                pen_y += line_height;
                prev_pair = None;
                continue;
            }
            let (fidx, gid, raster) =
                if let Some((fi, g)) = self.resolve_font_for_char(font_family, ch) {
                    if let Some((prev_fidx, prev_gid)) = prev_pair {
                        if prev_fidx == fi {
                            let kern = self.fonts[fi].1.as_scaled(px_size).kern(prev_gid, g);
                            pen_x += kern;
                        }
                    }
                    let r = self.rasterize_cached(fi, ch, px_size, bold);
                    (fi, g.0, r)
                } else {
                    let r = self.rasterize_cached(usize::MAX, ch, px_size, bold);
                    (usize::MAX, 0, r)
                };
            let adv = raster.advance;
            if let Some(limit) = max_w_px {
                if pen_x > 0.0 && pen_x + adv > limit {
                    max_line_w = max_line_w.max(pen_x);
                    pen_x = 0.0;
                    pen_y += line_height;
                }
            }
            glyphs.push(PositionedGlyph {
                font_index: fidx,
                ch,
                glyph_id: gid,
                x: pen_x,
                y: pen_y,
                advance: adv,
                raster,
            });
            pen_x += adv;
            prev_pair = if fidx != usize::MAX {
                Some((fidx, GlyphId(gid)))
            } else {
                None
            };
        }

        max_line_w = max_line_w.max(pen_x);
        ShapedLine {
            glyphs,
            width: max_line_w,
            height: pen_y + line_height,
            ascent,
        }
    }

    pub fn cache_len(&self) -> usize {
        self.cache.lock().map(|g| g.len()).unwrap_or(0)
    }
}

impl TextMeasurer for FontSystem {
    fn measure_text(
        &self,
        text: &str,
        font_family: &str,
        font_size: f32,
        max_width: Option<f32>,
    ) -> (f32, f32) {
        let mut max_w = 0.0f32;
        let mut total_h = 0.0f32;
        for line in text.split('\n') {
            let shaped = self.shape_line(line, font_family, font_size, 1.0);
            if let Some(mw) = max_width {
                if shaped.width > mw && mw > 0.0 {
                    let wrapped_lines = (shaped.width / mw).ceil().max(1.0);
                    max_w = max_w.max(mw);
                    total_h += shaped.height * wrapped_lines;
                    continue;
                }
            }
            max_w = max_w.max(shaped.width);
            total_h += shaped.height;
        }
        (max_w.ceil(), total_h.max(font_size * 1.2).ceil())
    }
}

fn is_rtl_char(ch: char) -> bool {
    let u = ch as u32;
    matches!(
        u,
        0x0590..=0x05FF
            | 0x0600..=0x06FF
            | 0x0750..=0x077F
            | 0x08A0..=0x08FF
            | 0xFB50..=0xFDFF
            | 0xFE70..=0xFEFF
    )
}
