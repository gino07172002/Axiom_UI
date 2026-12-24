//! Production Text Shaping, BiDi (UAX #9), CJK/Emoji/Complex Script Fallback, Multi-Line Wrapping,
//! Caret Hit-Testing, and Swash Glyph Rasterization (`REND-07`, `M8.1b`).
//!
//! Backed by `cosmic-text` (`harfrust` HarfBuzz shaping + `skrifa` + `swash` rasterization + `fontdb`)
//! and `unicode-bidi` + `unicode-segmentation`, with fast curated OS font loading and a clean
//! fallback box when running in zero-font sandboxes.

use axiom_ui_core::layout::TextMeasurer;
use cosmic_text::{
    Attrs, Buffer as CosmicBuffer, CacheKey, Family, FontSystem as CosmicFontSystem, Metrics,
    Shaping, SwashCache, SwashContent, Weight, Wrap,
};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use unicode_bidi::BidiInfo;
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

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct MeasureCacheKey {
    family: String,
    size_bits: u32,
    weight: u16,
    max_w_bits: Option<u32>,
    text: String,
}

const MAX_MEASURE_CACHE_ENTRIES: usize = 4096;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct ShapeCacheKey {
    family: String,
    size_bits: u32,
    weight: u16,
    max_w_bits: Option<u32>,
    dpi_bits: u32,
    text: String,
}

const MAX_SHAPE_CACHE_ENTRIES: usize = 4096;

struct CosmicState {
    fs: CosmicFontSystem,
    swash: SwashCache,
    font_id_map: HashMap<cosmic_text::fontdb::ID, usize>,
    raster_cache: HashMap<CacheKey, RasterizedGlyph>,
    measure_cache: HashMap<MeasureCacheKey, (f32, f32)>,
    /// Bounded cache of shaped glyph runs keyed by `(family, size, weight, max_width, dpi, text)`
    /// so partial DisplayList updates (e.g. scrolling 150 strings by 7 px) reuse shaped runs in O(1)
    /// without re-running HarfBuzz / cosmic-text (`F11`, `G-87`).
    shape_cache: HashMap<ShapeCacheKey, Arc<ShapedLine>>,
    family_aliases: HashMap<String, String>,
    /// Tracks fontdb face IDs loaded per logical family key so hot-reloading a family replaces
    /// prior faces cleanly instead of accumulating stale duplicates (`A8`, `G-54`).
    family_face_ids: HashMap<String, Vec<cosmic_text::fontdb::ID>>,
    /// Monotonic generation bumped whenever fonts are added, replaced, or removed (`G-54`).
    generation: u64,
    loaded_sources: usize,
}

impl CosmicState {
    fn from_db(db: cosmic_text::fontdb::Database, loaded_sources: usize) -> Self {
        let fs = CosmicFontSystem::new_with_locale_and_db("en-US".to_string(), db);
        Self {
            fs,
            swash: SwashCache::new(),
            font_id_map: HashMap::new(),
            raster_cache: HashMap::new(),
            measure_cache: HashMap::new(),
            shape_cache: HashMap::new(),
            family_aliases: HashMap::new(),
            family_face_ids: HashMap::new(),
            generation: 1,
            loaded_sources,
        }
    }

    fn font_index_for(&mut self, id: cosmic_text::fontdb::ID) -> usize {
        let next = self.font_id_map.len();
        *self.font_id_map.entry(id).or_insert(next)
    }
}

/// Production text shaping & rasterization engine backed by `cosmic-text` (`harfrust` + `swash`).
pub struct FontSystem {
    state: Mutex<CosmicState>,
}

impl Default for FontSystem {
    fn default() -> Self {
        Self::with_system_defaults()
    }
}

impl FontSystem {
    /// Empty font database (zero OS fonts loaded; renders deterministic fallback boxes).
    pub fn empty() -> Self {
        let db = cosmic_text::fontdb::Database::new();
        Self {
            state: Mutex::new(CosmicState::from_db(db, 0)),
        }
    }

    /// Build a `FontSystem` exclusively from host-provided `(alias, font_bytes)` entries without
    /// touching OS font directories (fast, deterministic, background-thread safe — `B6`, `G-20`).
    pub fn from_font_bytes(fonts: Vec<(String, Vec<u8>)>) -> Result<Self, String> {
        let fs = Self::empty();
        let mut first_family: Option<String> = None;
        for (alias, bytes) in fonts {
            let extracted = extract_ttf_family_name(&bytes);
            if first_family.is_none() {
                first_family = extracted;
            }
            fs.load_font_bytes_shared(&alias, bytes)?;
        }
        if let Some(fam) = first_family {
            if let Ok(mut eng) = fs.state.lock() {
                eng.fs.db_mut().set_sans_serif_family(&fam);
                eng.fs.db_mut().set_serif_family(&fam);
                eng.fs.db_mut().set_monospace_family(&fam);
            }
        }
        Ok(fs)
    }

    /// Load curated OS UI, Bold, CJK, Monospace, Emoji, and Arabic/Hebrew fonts quickly (~5ms)
    /// without redistributing proprietary fonts (`REND-07`, `M8.1b`, `G-20`).
    pub fn with_system_defaults() -> Self {
        let mut db = cosmic_text::fontdb::Database::new();
        let mut loaded = 0usize;

        let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".to_string());
        let win_fonts = Path::new(&windir).join("Fonts");
        let win_files: &[&str] = &[
            // Windows UI Sans (Regular + Bold)
            "segoeui.ttf",
            "segoeuib.ttf",
            "arial.ttf",
            "arialbd.ttf",
            // Windows CJK (Traditional Chinese, Japanese, Simplified Chinese)
            "msjh.ttc",
            "msjhbd.ttc",
            "meiryo.ttc",
            "YuGothR.ttc",
            // Windows Monospace (Regular + Bold)
            "consola.ttf",
            "consolab.ttf",
            "CascadiaMono.ttf",
            // Windows Emoji + Symbols (◀ ▶ ▾ geometric glyphs, `G-72`, `G-81`) + BiDi / Arabic / Hebrew
            "seguiemj.ttf",
            "seguisym.ttf",
            "tahoma.ttf",
            "georgia.ttf",
        ];
        let unix_candidates: &[&str] = &[
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/truetype/noto/NotoColorEmoji.ttf",
            "/System/Library/Fonts/SFNS.ttf",
            "/System/Library/Fonts/Supplemental/Arial.ttf",
        ];

        let mut has_segoe = false;
        let mut has_dejavu = false;
        let mut has_consolas = false;
        let mut has_dejavu_mono = false;

        for fname in win_files {
            let p = win_fonts.join(fname);
            if p.exists() && db.load_font_file(&p).is_ok() {
                loaded += 1;
                if *fname == "segoeui.ttf" {
                    has_segoe = true;
                } else if *fname == "consola.ttf" {
                    has_consolas = true;
                }
            }
        }
        for path_str in unix_candidates {
            let p = Path::new(path_str);
            if p.exists() && db.load_font_file(p).is_ok() {
                loaded += 1;
                if path_str.ends_with("DejaVuSans.ttf") {
                    has_dejavu = true;
                } else if path_str.ends_with("DejaVuSansMono.ttf") {
                    has_dejavu_mono = true;
                }
            }
        }

        if loaded == 0 {
            db.load_system_fonts();
            loaded = db.faces().count();
        }

        if has_segoe {
            db.set_sans_serif_family("Segoe UI");
        } else if has_dejavu {
            db.set_sans_serif_family("DejaVu Sans");
        }
        if has_consolas {
            db.set_monospace_family("Consolas");
        } else if has_dejavu_mono {
            db.set_monospace_family("DejaVu Sans Mono");
        }
        db.set_serif_family("Georgia");

        Self {
            state: Mutex::new(CosmicState::from_db(db, loaded)),
        }
    }

    /// Load the full OS system font database (`cosmic_text::FontSystem::new()`).
    pub fn with_all_system_fonts() -> Self {
        let fs = CosmicFontSystem::new();
        let loaded = fs.db().faces().count();
        Self {
            state: Mutex::new(CosmicState {
                fs,
                swash: SwashCache::new(),
                font_id_map: HashMap::new(),
                raster_cache: HashMap::new(),
                measure_cache: HashMap::new(),
                shape_cache: HashMap::new(),
                family_aliases: HashMap::new(),
                family_face_ids: HashMap::new(),
                generation: 1,
                loaded_sources: loaded,
            }),
        }
    }

    /// Monotonic generation incremented whenever fonts are loaded, replaced, or removed (`G-54`).
    /// Renderers compare this value to flush stale GPU glyph atlases automatically on hot reload.
    pub fn font_generation(&self) -> u64 {
        self.state.lock().map(|g| g.generation).unwrap_or(0)
    }

    /// Remove all font faces previously loaded under `family` (and its alias mapping), flushing
    /// the CPU raster cache and bumping `font_generation()` (`A8`, `G-54`).
    pub fn remove_font_family(&self, family: &str) -> usize {
        let Ok(mut eng) = self.state.lock() else {
            return 0;
        };
        let mut removed = 0usize;
        if let Some(ids) = eng.family_face_ids.remove(family) {
            for id in ids {
                eng.fs.db_mut().remove_face(id);
                eng.font_id_map.remove(&id);
                removed += 1;
            }
        }
        eng.family_aliases.remove(family);
        if removed > 0 {
            eng.raster_cache.clear();
            eng.measure_cache.clear();
            eng.shape_cache.clear();
            eng.swash = SwashCache::new();
            eng.generation = eng.generation.wrapping_add(1);
        }
        removed
    }

    /// Replace any existing font faces loaded under `family` with `bytes` atomically (`A8`, `G-54`).
    pub fn replace_font_bytes_shared(&self, family: &str, bytes: Vec<u8>) -> Result<usize, String> {
        self.load_font_bytes_shared(family, bytes)
    }

    /// Register an explicit alias mapping a logical font ID (e.g. `ui.document` font ID)
    /// to an installed font family name (`A8`, `G-22`).
    pub fn register_family_alias(&self, alias: impl Into<String>, real_family: impl Into<String>) {
        if let Ok(mut eng) = self.state.lock() {
            eng.family_aliases.insert(alias.into(), real_family.into());
            eng.raster_cache.clear();
            eng.measure_cache.clear();
            eng.shape_cache.clear();
            eng.generation = eng.generation.wrapping_add(1);
        }
    }

    /// Thread-safe font bytes loader usable on a shared `Arc<FontSystem>` (`A8`, `B6`, `G-22`, `G-54`).
    /// Automatically extracts the internal TTF/OTF family name, replaces any previously loaded
    /// faces for the same `family` key, invalidates glyph caches, and binds `family` as an alias!
    pub fn load_font_bytes_shared(&self, family: &str, bytes: Vec<u8>) -> Result<usize, String> {
        let extracted = extract_ttf_family_name(&bytes);
        ttf_parser::Face::parse(&bytes, 0).map_err(|e| format!("invalid font bytes: {e}"))?;
        let mut eng = self.state.lock().map_err(|_| "font lock poisoned")?;
        // Remove prior faces loaded under this same logical family key so hot reload never leaves
        // ambiguous old+new faces in fontdb (`G-54`).
        let track_key = if !family.is_empty() {
            Some(family.to_string())
        } else {
            extracted.clone()
        };
        if let Some(ref key) = track_key {
            if let Some(old_ids) = eng.family_face_ids.remove(key) {
                for id in old_ids {
                    eng.fs.db_mut().remove_face(id);
                    eng.font_id_map.remove(&id);
                }
            }
        }
        let existing_ids: std::collections::HashSet<cosmic_text::fontdb::ID> =
            eng.fs.db().faces().map(|f| f.id).collect();
        eng.fs.db_mut().load_font_data(bytes);
        let added_ids: Vec<cosmic_text::fontdb::ID> = eng
            .fs
            .db()
            .faces()
            .map(|f| f.id)
            .filter(|id| !existing_ids.contains(id))
            .collect();
        let added_count = added_ids.len();
        let resolved_name = extracted.or_else(|| {
            added_ids.first().and_then(|id| {
                eng.fs
                    .db()
                    .face(*id)
                    .and_then(|f| f.families.first().map(|(n, _)| n.clone()))
            })
        });
        if let Some(key) = track_key {
            if !added_ids.is_empty() {
                eng.family_face_ids.insert(key, added_ids);
            }
        }
        if !family.is_empty() {
            if let Some(real_name) = resolved_name {
                eng.family_aliases.insert(family.to_string(), real_name);
            }
        }
        // Flush cached glyph rasters, shaped lines, and text measurements so hot reload refreshes immediately!
        eng.raster_cache.clear();
        eng.measure_cache.clear();
        eng.shape_cache.clear();
        eng.swash = SwashCache::new();
        eng.generation = eng.generation.wrapping_add(1);
        eng.loaded_sources += 1;
        Ok(added_count.max(1))
    }

    pub fn load_font_bytes(&mut self, family: &str, bytes: Vec<u8>) -> Result<usize, String> {
        self.load_font_bytes_shared(family, bytes)
    }

    pub fn load_font_file(&mut self, family: &str, path: &Path) -> Result<usize, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("read {}: {e}", path.display()))?;
        self.load_font_bytes_shared(family, bytes)
    }

    /// Resolve a logical font ID / alias to its effective font family name (`A8`, `G-22`).
    pub fn resolve_alias(&self, family: &str) -> Option<String> {
        self.state
            .lock()
            .ok()
            .and_then(|g| g.family_aliases.get(family).cloned())
    }

    /// Check whether `ch` resolves to a real non-missing glyph (`glyph_id != 0`) through the
    /// active font + system fallback chain (`N7`, replaces `egui::FontDefinitions` coverage check).
    pub fn has_glyph(&self, font_family: &str, ch: char) -> bool {
        if ch.is_whitespace() || ch.is_control() {
            return true;
        }
        let Ok(mut eng) = self.state.lock() else {
            return false;
        };
        if eng.fs.db().faces().next().is_none() {
            return false;
        }
        let resolved = eng.family_aliases.get(font_family).cloned();
        let fam = map_family(resolved.as_deref().unwrap_or(font_family));
        let attrs = Attrs::new().family(fam);
        let metrics = Metrics::new(16.0, 21.0);
        let mut buf = CosmicBuffer::new(&mut eng.fs, metrics);
        buf.set_wrap(Wrap::None);
        let mut s = [0u8; 4];
        let txt = ch.encode_utf8(&mut s);
        buf.set_text(txt, &attrs, Shaping::Advanced, None);
        buf.shape_until_scroll(&mut eng.fs, false);
        buf.layout_runs()
            .flat_map(|r| r.glyphs.iter())
            .any(|g| g.glyph_id != 0)
    }

    /// Return unique non-whitespace characters in `text` that have no glyph in the active font
    /// + fallback chain (`N7`).
    pub fn find_missing_glyphs(&self, font_family: &str, text: &str) -> Vec<char> {
        let mut seen = std::collections::BTreeSet::new();
        let mut missing = Vec::new();
        for ch in text.chars() {
            if ch.is_whitespace() || ch.is_control() || !seen.insert(ch) {
                continue;
            }
            if !self.has_glyph(font_family, ch) {
                missing.push(ch);
            }
        }
        missing
    }

    /// Pre-shape and pre-rasterize `chars` into the CPU swash cache ahead of frame 0 (`B4`).
    pub fn preload_chars(&self, font_family: &str, logical_size: f32, dpi_scale: f32, chars: &str) {
        if !chars.is_empty() {
            let _ = self.shape_text_styled(chars, font_family, logical_size, 400, None, dpi_scale);
        }
    }

    pub fn font_count(&self) -> usize {
        self.state
            .lock()
            .map(|g| g.loaded_sources.max(g.fs.db().faces().count()))
            .unwrap_or(0)
    }

    /// Number of cached text measurement entries (`G-61`).
    pub fn measure_cache_len(&self) -> usize {
        self.state
            .lock()
            .map(|g| g.measure_cache.len())
            .unwrap_or(0)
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

    /// Standards-compliant UAX #9 visual BiDi reordering via `unicode-bidi` (`REND-07`, `M8.1b`).
    pub fn reorder_bidi_visual(text: &str) -> String {
        if text.is_ascii() {
            return text.to_string();
        }
        let bidi = BidiInfo::new(text, None);
        let mut out = String::with_capacity(text.len());
        for (i, para) in bidi.paragraphs.iter().enumerate() {
            if i > 0 {
                out.push('\n');
            }
            let line = para.range.clone();
            let visual = bidi.reorder_line(para, line);
            out.push_str(&visual);
        }
        out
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

    /// Shape text using `cosmic-text` (`harfrust` + `unicode-bidi` + `swash`) with real font
    /// weights, font fallback (Latin -> CJK -> Emoji -> Symbols -> RTL), ligatures, and optional
    /// `max_width` wrapping. Results are cached in `shape_cache` (`F11`, `G-87`).
    pub fn shape_text_styled(
        &self,
        text: &str,
        font_family: &str,
        logical_size: f32,
        weight: u16,
        max_width_logical: Option<f32>,
        dpi_scale: f32,
    ) -> ShapedLine {
        (*self.shape_text_styled_cached(
            text,
            font_family,
            logical_size,
            weight,
            max_width_logical,
            dpi_scale,
        ))
        .clone()
    }

    /// Zero-clone cached variant of [`Self::shape_text_styled`] returning a shared `Arc<ShapedLine>`
    /// so scrolling or moving text across frames avoids re-shaping unchanged strings (`F11`, `G-87`).
    pub fn shape_text_styled_cached(
        &self,
        text: &str,
        font_family: &str,
        logical_size: f32,
        weight: u16,
        max_width_logical: Option<f32>,
        dpi_scale: f32,
    ) -> Arc<ShapedLine> {
        let px_size = (logical_size * dpi_scale).max(1.0);
        let line_height = (px_size * 1.32).ceil().max(px_size + 2.0);
        if text.is_empty() {
            return Arc::new(ShapedLine {
                glyphs: Vec::new(),
                width: 0.0,
                height: line_height,
                ascent: px_size * 0.8,
            });
        }

        let cache_key = ShapeCacheKey {
            family: font_family.to_string(),
            size_bits: logical_size.to_bits(),
            weight,
            max_w_bits: max_width_logical.map(f32::to_bits),
            dpi_bits: dpi_scale.to_bits(),
            text: text.to_string(),
        };

        let Ok(mut eng) = self.state.lock() else {
            return Arc::new(fallback_shape_boxes(
                text,
                px_size,
                line_height,
                max_width_logical,
                dpi_scale,
            ));
        };
        if let Some(hit) = eng.shape_cache.get(&cache_key) {
            return Arc::clone(hit);
        }
        if eng.fs.db().faces().next().is_none() {
            return Arc::new(fallback_shape_boxes(
                text,
                px_size,
                line_height,
                max_width_logical,
                dpi_scale,
            ));
        }

        let resolved = eng.family_aliases.get(font_family).cloned();
        let fam = map_family(resolved.as_deref().unwrap_or(font_family));
        let attrs = Attrs::new().family(fam).weight(Weight(weight));
        let metrics = Metrics::new(px_size, line_height);

        let mut buffer = CosmicBuffer::new(&mut eng.fs, metrics);
        let wrap = if max_width_logical.is_some() {
            Wrap::WordOrGlyph
        } else {
            Wrap::None
        };
        buffer.set_wrap(wrap);
        let max_w_px = max_width_logical.map(|w| (w * dpi_scale).max(px_size));
        buffer.set_size(max_w_px, None);
        buffer.set_text(text, &attrs, Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut eng.fs, false);

        let mut glyphs = Vec::new();
        let mut max_line_w = 0.0f32;
        let mut first_baseline: Option<f32> = None;
        let mut last_bottom = line_height;
        let mut ascent = px_size * 0.8;

        for run in buffer.layout_runs() {
            let base0 = *first_baseline.get_or_insert(run.line_y);
            if first_baseline == Some(run.line_y) {
                ascent = (run.line_y - run.line_top).max(px_size * 0.65);
            }
            let line_dy = run.line_y - base0;
            max_line_w = max_line_w.max(run.line_w);
            last_bottom = last_bottom.max(run.line_top + run.line_height);

            for g in run.glyphs {
                let phys = g.physical((0.0, 0.0), 1.0);
                let font_index = eng.font_index_for(g.font_id);
                let ch = run
                    .text
                    .get(g.start..g.end)
                    .and_then(|s| s.chars().next())
                    .unwrap_or(' ');

                let raster = if let Some(hit) = eng.raster_cache.get(&phys.cache_key) {
                    hit.clone()
                } else {
                    let built = {
                        let CosmicState { fs, swash, .. } = &mut *eng;
                        rasterize_swash_glyph(fs, swash, phys.cache_key, g.w)
                    };
                    if eng.raster_cache.len() > 8192 {
                        eng.raster_cache.clear();
                    }
                    eng.raster_cache.insert(phys.cache_key, built.clone());
                    built
                };

                glyphs.push(PositionedGlyph {
                    font_index,
                    ch,
                    glyph_id: g.glyph_id,
                    x: phys.x as f32,
                    y: line_dy + phys.y as f32,
                    advance: g.w,
                    raster,
                });
            }
        }

        let shaped = Arc::new(ShapedLine {
            glyphs,
            width: max_line_w,
            height: last_bottom.max(line_height),
            ascent,
        });
        if eng.shape_cache.len() >= MAX_SHAPE_CACHE_ENTRIES {
            eng.shape_cache.clear();
        }
        eng.shape_cache.insert(cache_key, Arc::clone(&shaped));
        shaped
    }

    /// Measure caret X position (in logical px) for a UTF-8 byte offset within a single line (`M8.1b`, `M8.5`).
    /// Never re-locks `self.state` on fallback paths (`P0` deadlock fix).
    pub fn cursor_x_for_byte(
        &self,
        text: &str,
        byte_offset: usize,
        font_family: &str,
        logical_size: f32,
        weight: u16,
    ) -> f32 {
        let clamped = clamp_char_boundary(text, byte_offset);
        if clamped == 0 || text.is_empty() {
            return 0.0;
        }
        let Ok(mut eng) = self.state.lock() else {
            return fallback_cursor_x(text, clamped, logical_size);
        };
        if eng.fs.db().faces().next().is_none() {
            return fallback_cursor_x(text, clamped, logical_size);
        }
        let resolved = eng.family_aliases.get(font_family).cloned();
        let fam = map_family(resolved.as_deref().unwrap_or(font_family));
        let attrs = Attrs::new().family(fam).weight(Weight(weight));
        let metrics = Metrics::new(logical_size.max(1.0), (logical_size * 1.32).ceil());
        let mut buffer = CosmicBuffer::new(&mut eng.fs, metrics);
        buffer.set_wrap(Wrap::None);
        buffer.set_text(text, &attrs, Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut eng.fs, false);
        let cursor = cosmic_text::Cursor::new(0, clamped);
        let mut line_width: Option<f32> = None;
        for run in buffer.layout_runs() {
            if let Some(x) = run.cursor_position(&cursor) {
                return x;
            }
            line_width.get_or_insert(run.line_w);
        }
        if clamped >= text.len() {
            if let Some(w) = line_width {
                return w;
            }
        }
        // Shape the prefix using the already-locked `eng.fs` — zero nested Mutex locking!
        let mut prefix_buf = CosmicBuffer::new(&mut eng.fs, metrics);
        prefix_buf.set_wrap(Wrap::None);
        prefix_buf.set_text(&text[..clamped], &attrs, Shaping::Advanced, None);
        prefix_buf.shape_until_scroll(&mut eng.fs, false);
        prefix_buf
            .layout_runs()
            .next()
            .map(|r| r.line_w)
            .unwrap_or_else(|| {
                line_width.unwrap_or_else(|| fallback_cursor_x(text, clamped, logical_size))
            })
    }

    /// Hit-test a logical `(x, y)` click point inside multi-line text, returning `(line_idx, byte_offset)` (`M8.1b`, `M8.5`).
    #[allow(clippy::too_many_arguments)]
    pub fn hit_test_text(
        &self,
        text: &str,
        x: f32,
        y: f32,
        font_family: &str,
        logical_size: f32,
        weight: u16,
        max_width_logical: Option<f32>,
    ) -> (usize, usize) {
        if text.is_empty() || (x <= 0.0 && y <= 0.0) {
            return (0, 0);
        }
        if x <= 0.0 && max_width_logical.is_none() && !text.contains('\n') {
            return (0, 0);
        }
        let Ok(mut eng) = self.state.lock() else {
            return (0, 0);
        };
        if eng.fs.db().faces().next().is_none() {
            return (0, 0);
        }
        let resolved = eng.family_aliases.get(font_family).cloned();
        let fam = map_family(resolved.as_deref().unwrap_or(font_family));
        let attrs = Attrs::new().family(fam).weight(Weight(weight));
        let metrics = Metrics::new(logical_size.max(1.0), (logical_size * 1.32).ceil());
        let mut buffer = CosmicBuffer::new(&mut eng.fs, metrics);
        buffer.set_wrap(if max_width_logical.is_some() {
            Wrap::WordOrGlyph
        } else {
            Wrap::None
        });
        buffer.set_size(max_width_logical, None);
        buffer.set_text(text, &attrs, Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut eng.fs, false);
        if let Some(c) = buffer.hit(x.max(0.0), y.max(0.0)) {
            (c.line, c.index)
        } else if x <= 0.0 {
            (0, 0)
        } else {
            let line_count = text.split('\n').count();
            let last_line = line_count.saturating_sub(1);
            let last_len = text.rsplit('\n').next().map(str::len).unwrap_or(0);
            (last_line, last_len)
        }
    }

    pub fn cache_len(&self) -> usize {
        self.state.lock().map(|g| g.raster_cache.len()).unwrap_or(0)
    }
}

fn extract_ttf_family_name(bytes: &[u8]) -> Option<String> {
    let face = ttf_parser::Face::parse(bytes, 0).ok()?;
    let mut fallback: Option<String> = None;
    for name in face.names() {
        let nid = name.name_id;
        if nid != ttf_parser::name_id::TYPOGRAPHIC_FAMILY && nid != ttf_parser::name_id::FAMILY {
            continue;
        }
        if let Some(s) = name.to_string() {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                continue;
            }
            if nid == ttf_parser::name_id::TYPOGRAPHIC_FAMILY {
                return Some(trimmed.to_string());
            }
            if fallback.is_none() {
                fallback = Some(trimmed.to_string());
            }
        }
    }
    fallback
}

fn map_family(font_family: &str) -> Family<'_> {
    match font_family {
        "" | "sans" | "sans-serif" | "system-ui" => Family::SansSerif,
        "mono" | "monospace" | "code" => Family::Monospace,
        "serif" => Family::Serif,
        other => Family::Name(other),
    }
}

fn fallback_cursor_x(text: &str, clamped: usize, logical_size: f32) -> f32 {
    text[..clamped]
        .chars()
        .map(|c| {
            if c as u32 > 0x2E7F {
                logical_size
            } else {
                logical_size * 0.56
            }
        })
        .sum()
}

fn clamp_char_boundary(s: &str, mut idx: usize) -> usize {
    idx = idx.min(s.len());
    while idx > 0 && !s.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}

fn rasterize_swash_glyph(
    fs: &mut CosmicFontSystem,
    swash: &mut SwashCache,
    cache_key: CacheKey,
    advance: f32,
) -> RasterizedGlyph {
    if let Some(image) = swash.get_image(fs, cache_key) {
        let w = image.placement.width;
        let h = image.placement.height;
        let alpha = match image.content {
            SwashContent::Mask => image.data.clone(),
            SwashContent::Color => {
                let mut out = Vec::with_capacity((w * h) as usize);
                for px in image.data.as_chunks::<4>().0 {
                    out.push(px[3]);
                }
                out
            }
            SwashContent::SubpixelMask => {
                let mut out = Vec::with_capacity((w * h) as usize);
                for px in image.data.as_chunks::<3>().0 {
                    let avg = ((px[0] as u16 + px[1] as u16 + px[2] as u16) / 3) as u8;
                    out.push(avg);
                }
                out
            }
        };
        RasterizedGlyph {
            width: w,
            height: h,
            offset_x: image.placement.left as f32,
            offset_y: -(image.placement.top as f32),
            advance,
            alpha,
        }
    } else {
        RasterizedGlyph {
            width: 0,
            height: 0,
            offset_x: 0.0,
            offset_y: 0.0,
            advance,
            alpha: Vec::new(),
        }
    }
}

fn fallback_shape_boxes(
    text: &str,
    px_size: f32,
    line_height: f32,
    max_width_logical: Option<f32>,
    dpi_scale: f32,
) -> ShapedLine {
    let max_w_px = max_width_logical.map(|w| (w * dpi_scale).max(px_size));
    let visual = FontSystem::reorder_bidi_visual(text);
    let mut glyphs = Vec::new();
    let mut pen_x = 0.0f32;
    let mut pen_y = 0.0f32;
    let mut max_line_w = 0.0f32;
    let w = (px_size * 0.55).round().max(3.0) as u32;
    let h = (px_size * 0.72).round().max(4.0) as u32;

    for ch in visual.chars() {
        if ch == '\n' {
            max_line_w = max_line_w.max(pen_x);
            pen_x = 0.0;
            pen_y += line_height;
            continue;
        }
        let raster = if ch.is_whitespace() {
            RasterizedGlyph {
                width: 0,
                height: 0,
                offset_x: 0.0,
                offset_y: 0.0,
                advance: px_size * 0.35,
                alpha: Vec::new(),
            }
        } else {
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
            font_index: usize::MAX,
            ch,
            glyph_id: 0,
            x: pen_x,
            y: pen_y,
            advance: adv,
            raster,
        });
        pen_x += adv;
    }
    max_line_w = max_line_w.max(pen_x);
    ShapedLine {
        glyphs,
        width: max_line_w,
        height: pen_y + line_height,
        ascent: px_size * 0.8,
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
        self.measure_text_weighted(text, font_family, font_size, 400, max_width)
    }

    fn measure_text_weighted(
        &self,
        text: &str,
        font_family: &str,
        font_size: f32,
        weight: u16,
        max_width: Option<f32>,
    ) -> (f32, f32) {
        let px_size = font_size.max(1.0);
        let line_height = (px_size * 1.32).ceil().max(px_size + 2.0);
        if text.is_empty() {
            return (0.0, line_height);
        }
        let Ok(mut eng) = self.state.lock() else {
            return axiom_ui_core::HeuristicTextMeasurer.measure_text_weighted(
                text,
                font_family,
                font_size,
                weight,
                max_width,
            );
        };
        if eng.fs.db().faces().next().is_none() {
            return axiom_ui_core::HeuristicTextMeasurer.measure_text_weighted(
                text,
                font_family,
                font_size,
                weight,
                max_width,
            );
        }

        let norm_max_w = max_width.map(|w| w.max(px_size));
        let cache_key = MeasureCacheKey {
            family: font_family.to_string(),
            size_bits: (px_size * 100.0).round() as u32,
            weight,
            max_w_bits: norm_max_w.map(|w| (w * 10.0).round() as u32),
            text: text.to_string(),
        };
        if let Some(&cached) = eng.measure_cache.get(&cache_key) {
            return cached;
        }

        let resolved = eng.family_aliases.get(font_family).cloned();
        let fam = map_family(resolved.as_deref().unwrap_or(font_family));
        let attrs = Attrs::new().family(fam).weight(Weight(weight));
        let metrics = Metrics::new(px_size, line_height);
        let mut buffer = CosmicBuffer::new(&mut eng.fs, metrics);
        buffer.set_wrap(if norm_max_w.is_some() {
            Wrap::WordOrGlyph
        } else {
            Wrap::None
        });
        buffer.set_size(norm_max_w, None);
        buffer.set_text(text, &attrs, Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut eng.fs, false);

        let mut max_line_w = 0.0f32;
        let mut last_bottom = line_height;
        for run in buffer.layout_runs() {
            max_line_w = max_line_w.max(run.line_w);
            last_bottom = last_bottom.max(run.line_top + run.line_height);
        }
        // Add +0.5 px before ceil so measured width always fits the identical cosmic-text shape
        // pass without spuriously wrapping the last character (`G-58`, `G-64`).
        let result = (
            (max_line_w + 0.5).ceil(),
            last_bottom.max(line_height).ceil(),
        );
        if eng.measure_cache.len() >= MAX_MEASURE_CACHE_ENTRIES {
            eng.measure_cache.clear();
        }
        eng.measure_cache.insert(cache_key, result);
        result
    }

    fn cursor_x_for_byte(
        &self,
        text: &str,
        byte_offset: usize,
        font_family: &str,
        font_size: f32,
        weight: u16,
    ) -> f32 {
        FontSystem::cursor_x_for_byte(self, text, byte_offset, font_family, font_size, weight)
    }

    fn byte_offset_for_x(
        &self,
        text: &str,
        x: f32,
        font_family: &str,
        font_size: f32,
        weight: u16,
    ) -> usize {
        if x <= 0.0 || text.is_empty() {
            return 0;
        }
        let (_, byte_idx) = FontSystem::hit_test_text(
            self,
            text,
            x,
            font_size * 0.5,
            font_family,
            font_size,
            weight,
            None,
        );
        clamp_char_boundary(text, byte_idx)
    }
}
