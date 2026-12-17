//! Standalone `winit 0.30` + `wgpu 24` Axiom UI desktop window (zero game runtime dependency).
//! Pass `--smoke N` to render N frames headlessly and exit cleanly for CI verification.

use axiom_ui_core::{
    Color, ColorProfile, DisplayCmd, DisplayList, PaintFill, Shape, StrokeStyle, TextAlign,
};
use axiom_ui_platform::{run_standalone_window, FrameMetrics, StandaloneUiApp, UiNavEvent};

struct M3StandaloneDemo {
    clicks: u32,
    slider: f32,
    ime_text: String,
    metrics: FrameMetrics,
}

impl StandaloneUiApp for M3StandaloneDemo {
    fn title(&self) -> &str {
        "Axiom UI — Standalone wgpu 24 Vertical Slice"
    }

    fn initial_size(&self) -> (u32, u32) {
        (640, 360)
    }

    fn on_pointer_down(&mut self, x: f32, y: f32) {
        if (24.0..=220.0).contains(&x) && (90.0..=126.0).contains(&y) {
            self.clicks += 1;
        }
        if (24.0..=616.0).contains(&x) && (160.0..=200.0).contains(&y) {
            self.slider = ((x - 24.0) / 592.0).clamp(0.0, 1.0);
        }
    }

    fn on_nav(&mut self, nav: UiNavEvent) {
        match nav {
            UiNavEvent::Confirm => self.clicks += 1,
            UiNavEvent::Right | UiNavEvent::Up => self.slider = (self.slider + 0.05).min(1.0),
            UiNavEvent::Left | UiNavEvent::Down => self.slider = (self.slider - 0.05).max(0.0),
            _ => {}
        }
    }

    fn on_ime_commit(&mut self, text: &str) {
        self.ime_text.push_str(text);
    }

    fn on_frame_metrics(&mut self, _surface_id: u64, metrics: FrameMetrics) {
        self.metrics = metrics;
    }

    fn build_display_list(&mut self, logical_w: f32, logical_h: f32) -> DisplayList {
        let mut dl = DisplayList::new(
            logical_w.max(1.0),
            logical_h.max(1.0),
            ColorProfile::LinearPremultiplied,
        );
        dl.push(DisplayCmd::DrawGeometry {
            shape: Shape::rect(0.0, 0.0, logical_w.max(1.0), logical_h.max(1.0)),
            fill: Some(PaintFill::Solid(Color::parse("#23252a").unwrap())),
            stroke: None,
            shadow: None,
            antialias: false,
        });
        dl.push(DisplayCmd::DrawGlyphRun {
            font_family: "sans-serif".into(),
            text: "Axiom UI Standalone Window (winit 0.30 + wgpu 24)".into(),
            x: 24.0,
            y: 36.0,
            size: 16.0,
            weight: 600,
            color: Color::parse("#e8eaef").unwrap(),
            align: TextAlign::Left,
            max_width: None,
            glyphs: vec![],
        });
        dl.push(DisplayCmd::DrawGeometry {
            shape: Shape::rounded_rect(24.0, 90.0, 196.0, 36.0, 3.0),
            fill: Some(PaintFill::Solid(Color::parse("#3769a8").unwrap())),
            stroke: Some(StrokeStyle {
                color: Color::parse("#68a3eb").unwrap(),
                width: 1.0,
            }),
            shadow: None,
            antialias: true,
        });
        dl.push(DisplayCmd::DrawGlyphRun {
            font_family: "sans-serif".into(),
            text: format!("Activate · {}", self.clicks),
            x: 122.0,
            y: 108.0,
            size: 14.0,
            weight: 600,
            color: Color::WHITE,
            align: TextAlign::Center,
            max_width: None,
            glyphs: vec![],
        });
        let track_w = (logical_w - 48.0).max(40.0);
        dl.push(DisplayCmd::DrawGeometry {
            shape: Shape::rounded_rect(24.0, 176.0, track_w, 6.0, 3.0),
            fill: Some(PaintFill::Solid(Color::parse("#17191d").unwrap())),
            stroke: None,
            shadow: None,
            antialias: true,
        });
        dl.push(DisplayCmd::DrawGeometry {
            shape: Shape::rounded_rect(24.0, 176.0, (track_w * self.slider).max(1.0), 6.0, 3.0),
            fill: Some(PaintFill::Solid(Color::parse("#5591cf").unwrap())),
            stroke: None,
            shadow: None,
            antialias: true,
        });
        dl.push(DisplayCmd::DrawGlyphRun {
            font_family: "sans-serif".into(),
            text: format!(
                "Value: {:.0}%  ·  Live {:.0} FPS · DPI {:.0}%  ·  IME: {}",
                self.slider * 100.0,
                self.metrics.fps,
                self.metrics.dpi_scale * 100.0,
                self.ime_text
            ),
            x: 24.0,
            y: 220.0,
            size: 13.0,
            weight: 400,
            color: Color::parse("#cfd4dc").unwrap(),
            align: TextAlign::Left,
            max_width: None,
            glyphs: vec![],
        });
        dl
    }
}

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let smoke = args
        .windows(2)
        .find(|w| w[0] == "--smoke")
        .and_then(|w| w[1].parse::<u32>().ok());
    run_standalone_window(
        M3StandaloneDemo {
            clicks: 0,
            slider: 0.42,
            ime_text: String::new(),
            metrics: FrameMetrics::default(),
        },
        smoke,
    )
}
