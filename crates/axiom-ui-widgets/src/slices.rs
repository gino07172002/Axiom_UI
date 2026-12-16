//! Web Responsive Dashboard, AAA Game UI ("Astral Armory"), and Custom Pluggable Layouts
//! (`LAY-02`, `VIS-01`, `VIS-02`, `VIS-03`).

use axiom_ui_core::{
    compute_layout, BlendMode, Color, ColorProfile, Constraints, CustomLayoutAlgorithm, DisplayCmd,
    DisplayList, DropShadow, GradientStop, Insets, LayoutNode, LayoutRegistry, Length,
    LinearGradient, PaintFill, Rect, ResourceHandle, Shape, StrokeStyle, TextAlign, TextMeasurer,
};
use indexmap::IndexMap;

/// Custom pluggable Radial Layout algorithm registered without modifying grammar (`LAY-02`).
pub struct RadialLayout {
    pub radius: f32,
    pub start_deg: f32,
}

impl CustomLayoutAlgorithm for RadialLayout {
    fn measure(
        &self,
        _node: &LayoutNode,
        constraints: Constraints,
        child_sizes: &[(f32, f32)],
    ) -> (f32, f32) {
        let max_c = child_sizes
            .iter()
            .map(|(w, h)| w.max(*h))
            .fold(0.0f32, f32::max);
        let d = (self.radius + max_c * 0.5) * 2.0;
        constraints.clamp(d, d)
    }

    fn arrange(&self, _node: &LayoutNode, rect: Rect, child_sizes: &[(f32, f32)]) -> Vec<Rect> {
        let cx = rect.x + rect.w * 0.5;
        let cy = rect.y + rect.h * 0.5;
        let n = child_sizes.len().max(1);
        child_sizes
            .iter()
            .enumerate()
            .map(|(i, &(cw, ch))| {
                let deg = self.start_deg + (360.0 * i as f32 / n as f32);
                let rad = deg.to_radians();
                let x = cx + self.radius * rad.cos() - cw * 0.5;
                let y = cy + self.radius * rad.sin() - ch * 0.5;
                Rect::new(x, y, cw, ch)
            })
            .collect()
    }
}

/// Custom pluggable Path Layout placing children evenly along a polyline (`LAY-02`).
pub struct PathLayout {
    pub waypoints: Vec<[f32; 2]>,
}

impl CustomLayoutAlgorithm for PathLayout {
    fn measure(
        &self,
        _node: &LayoutNode,
        constraints: Constraints,
        _child_sizes: &[(f32, f32)],
    ) -> (f32, f32) {
        let max_x = self.waypoints.iter().map(|p| p[0]).fold(0.0f32, f32::max);
        let max_y = self.waypoints.iter().map(|p| p[1]).fold(0.0f32, f32::max);
        constraints.clamp(max_x + 40.0, max_y + 40.0)
    }

    fn arrange(&self, _node: &LayoutNode, rect: Rect, child_sizes: &[(f32, f32)]) -> Vec<Rect> {
        if self.waypoints.len() < 2 {
            return child_sizes
                .iter()
                .map(|&(w, h)| Rect::new(rect.x, rect.y, w, h))
                .collect();
        }
        let seg_count = self.waypoints.len() - 1;
        let n = child_sizes.len().max(1);
        child_sizes
            .iter()
            .enumerate()
            .map(|(i, &(cw, ch))| {
                let t = if n == 1 {
                    0.5
                } else {
                    i as f32 / (n - 1) as f32
                };
                let scaled = t * seg_count as f32;
                let seg = (scaled.floor() as usize).min(seg_count - 1);
                let frac = scaled - seg as f32;
                let a = self.waypoints[seg];
                let b = self.waypoints[seg + 1];
                let px = rect.x + a[0] + (b[0] - a[0]) * frac;
                let py = rect.y + a[1] + (b[1] - a[1]) * frac;
                Rect::new(px - cw * 0.5, py - ch * 0.5, cw, ch)
            })
            .collect()
    }
}

#[derive(Debug, Clone)]
pub struct DashboardData {
    pub kpis: Vec<(String, String, String)>,
    pub revenue_series: Vec<f32>,
    pub donut_direct_pct: f32,
    pub transactions: Vec<(String, String, String)>,
}

impl Default for DashboardData {
    fn default() -> Self {
        Self {
            kpis: vec![
                ("Monthly Revenue".into(), "$148,920".into(), "+18.4%".into()),
                ("Active Users".into(), "42,310".into(), "+9.2%".into()),
                ("Conversion".into(), "4.86%".into(), "+0.7%".into()),
            ],
            revenue_series: vec![0.28, 0.35, 0.42, 0.38, 0.56, 0.64, 0.59, 0.78, 0.84, 0.92],
            donut_direct_pct: 0.56,
            transactions: vec![
                ("Northstar Labs".into(), "Settled".into(), "$4,280".into()),
                ("Kurogane Studio".into(), "Settled".into(), "$2,910".into()),
                ("Helios Cloud".into(), "Pending".into(), "$1,640".into()),
            ],
        }
    }
}

/// Build a Responsive Modern CSS-style Dashboard at ANY logical width (320 / 768 / 1440px, `VIS-02`).
/// Returns `(DisplayList, has_overflow_violation)`.
pub fn build_responsive_dashboard(
    data: &DashboardData,
    logical_w: f32,
    logical_h: f32,
    measurer: &dyn TextMeasurer,
) -> (DisplayList, bool) {
    let reg = LayoutRegistry::new();
    let show_sidebar = logical_w >= 1024.0;
    let kpi_cols = if logical_w >= 900.0 {
        3
    } else if logical_w >= 640.0 {
        2
    } else {
        1
    };
    let chart_tracks = if logical_w >= 768.0 {
        vec![Length::Fr(2.0), Length::Fr(1.0)]
    } else {
        vec![Length::Fr(1.0)]
    };

    // Build real LayoutNode tree & solve via `compute_layout`!
    let mut root = LayoutNode::new("root", "flex_row");
    root.style.width = Length::Px(logical_w);
    root.style.height = Length::Px(logical_h);

    if show_sidebar {
        let mut sb = LayoutNode::leaf("sidebar", 200.0, logical_h);
        sb.style.height = Length::Auto;
        root.children.push(sb);
    }

    let mut content = LayoutNode::new("content", "flex_column");
    content.style.flex_grow = 1.0;
    content.style.padding = Insets::all(if logical_w < 480.0 { 12.0 } else { 20.0 });
    content.style.gap = 14.0;

    let mut hdr = LayoutNode::new("header", "block");
    hdr.style.height = Length::Px(40.0);
    let mut kpi_grid = LayoutNode::new("kpi_grid", "grid");
    kpi_grid.style.grid_cols = vec![Length::Fr(1.0); kpi_cols];
    kpi_grid.style.gap = 12.0;
    for i in 0..data.kpis.len() {
        let mut card = LayoutNode::new(format!("kpi_{i}"), "block");
        card.style.height = Length::Px(78.0);
        kpi_grid.children.push(card);
    }

    let mut chart_grid = LayoutNode::new("chart_grid", "grid");
    chart_grid.style.grid_cols = chart_tracks;
    chart_grid.style.gap = 12.0;
    let mut lc = LayoutNode::new("line_chart", "block");
    lc.style.height = Length::Px(175.0);
    let mut dc = LayoutNode::new("donut_chart", "block");
    dc.style.height = Length::Px(175.0);
    chart_grid.children.push(lc);
    chart_grid.children.push(dc);

    let mut table = LayoutNode::new("table", "block");
    table.style.height = Length::Px(130.0);

    content.children = vec![hdr, kpi_grid, chart_grid, table];
    root.children.push(content);

    let lo = compute_layout(
        &root,
        Rect::new(0.0, 0.0, logical_w, logical_h),
        &reg,
        measurer,
    )
    .unwrap();

    // Verify ZERO horizontal overflow on every laid-out box (`VIS-02`)
    let mut overflow = false;
    for rect in lo.rects.values() {
        if rect.x < -0.5 || rect.right() > logical_w + 0.5 {
            overflow = true;
        }
    }

    // Emit DisplayList strictly from solved layout rects
    let mut dl = DisplayList::new(logical_w, logical_h, ColorProfile::SrgbCompatibility);
    let c_bg = Color::parse("#f4f7fb").unwrap();
    let c_card = Color::WHITE;
    let c_side = Color::parse("#172030").unwrap();
    let c_border = Color::parse("#dbe4f0").unwrap();
    let c_text = Color::parse("#1c2b42").unwrap();
    let c_muted = Color::parse("#64748b").unwrap();
    let c_blue = Color::parse("#2f6be5").unwrap();
    let c_green = Color::parse("#159c63").unwrap();

    dl.push(DisplayCmd::DrawGeometry {
        shape: Shape::rect(0.0, 0.0, logical_w, logical_h),
        fill: Some(PaintFill::Solid(c_bg)),
        stroke: None,
        shadow: None,
        antialias: false,
    });

    if let Some(&sb) = lo.rects.get("sidebar") {
        dl.push(DisplayCmd::DrawGeometry {
            shape: Shape::rect(sb.x, sb.y, sb.w, sb.h),
            fill: Some(PaintFill::Solid(c_side)),
            stroke: None,
            shadow: None,
            antialias: false,
        });
        dl.push(DisplayCmd::DrawGlyphRun {
            font_family: "sans-serif".into(),
            text: "Northstar".into(),
            x: sb.x + 18.0,
            y: sb.y + 28.0,
            size: 16.0,
            weight: 700,
            color: Color::WHITE,
            align: TextAlign::Left,
            max_width: None,
            glyphs: vec![],
        });
        for (i, nav) in ["Overview", "Analytics", "Telemetry", "Billing", "Settings"]
            .iter()
            .enumerate()
        {
            let ny = sb.y + 72.0 + i as f32 * 34.0;
            if i == 0 {
                dl.push(DisplayCmd::DrawGeometry {
                    shape: Shape::rounded_rect(sb.x + 10.0, ny - 13.0, sb.w - 20.0, 28.0, 6.0),
                    fill: Some(PaintFill::Solid(c_blue)),
                    stroke: None,
                    shadow: None,
                    antialias: true,
                });
            }
            dl.push(DisplayCmd::DrawGlyphRun {
                font_family: "sans-serif".into(),
                text: (*nav).into(),
                x: sb.x + 22.0,
                y: ny,
                size: 13.0,
                weight: 500,
                color: if i == 0 {
                    Color::WHITE
                } else {
                    Color::parse("#9eb0c9").unwrap()
                },
                align: TextAlign::Left,
                max_width: None,
                glyphs: vec![],
            });
        }
    }

    if let Some(&hr) = lo.rects.get("header") {
        dl.push(DisplayCmd::DrawGlyphRun {
            font_family: "sans-serif".into(),
            text: format!("Overview  ({}px)", logical_w as u32),
            x: hr.x,
            y: hr.y + 14.0,
            size: if logical_w < 480.0 { 16.0 } else { 20.0 },
            weight: 700,
            color: c_text,
            align: TextAlign::Left,
            max_width: Some(hr.w),
            glyphs: vec![],
        });
        dl.push(DisplayCmd::DrawGlyphRun {
            font_family: "sans-serif".into(),
            text: "Responsive Flex + Grid layout".into(),
            x: hr.x,
            y: hr.y + 34.0,
            size: 11.5,
            weight: 400,
            color: c_muted,
            align: TextAlign::Left,
            max_width: Some(hr.w),
            glyphs: vec![],
        });
    }

    // KPI Cards
    for (i, (label, val, delta)) in data.kpis.iter().enumerate() {
        if let Some(&r) = lo.rects.get(&format!("kpi_{i}")) {
            dl.push(DisplayCmd::DrawGeometry {
                shape: Shape::rounded_rect(r.x, r.y, r.w, r.h, 8.0),
                fill: Some(PaintFill::Solid(c_card)),
                stroke: Some(StrokeStyle {
                    color: c_border,
                    width: 1.0,
                }),
                shadow: None,
                antialias: true,
            });
            dl.push(DisplayCmd::DrawGlyphRun {
                font_family: "sans-serif".into(),
                text: label.clone(),
                x: r.x + 14.0,
                y: r.y + 20.0,
                size: 11.5,
                weight: 500,
                color: c_muted,
                align: TextAlign::Left,
                max_width: None,
                glyphs: vec![],
            });
            dl.push(DisplayCmd::DrawGlyphRun {
                font_family: "sans-serif".into(),
                text: val.clone(),
                x: r.x + 14.0,
                y: r.y + 44.0,
                size: 19.0,
                weight: 700,
                color: c_text,
                align: TextAlign::Left,
                max_width: None,
                glyphs: vec![],
            });
            dl.push(DisplayCmd::DrawGlyphRun {
                font_family: "sans-serif".into(),
                text: delta.clone(),
                x: r.right() - 14.0,
                y: r.y + 62.0,
                size: 11.5,
                weight: 600,
                color: c_green,
                align: TextAlign::Right,
                max_width: None,
                glyphs: vec![],
            });
        }
    }

    // Line Chart card
    if let Some(&r) = lo.rects.get("line_chart") {
        dl.push(DisplayCmd::DrawGeometry {
            shape: Shape::rounded_rect(r.x, r.y, r.w, r.h, 8.0),
            fill: Some(PaintFill::Solid(c_card)),
            stroke: Some(StrokeStyle {
                color: c_border,
                width: 1.0,
            }),
            shadow: None,
            antialias: true,
        });
        dl.push(DisplayCmd::DrawGlyphRun {
            font_family: "sans-serif".into(),
            text: "Revenue Trend".into(),
            x: r.x + 14.0,
            y: r.y + 18.0,
            size: 13.0,
            weight: 600,
            color: c_text,
            align: TextAlign::Left,
            max_width: None,
            glyphs: vec![],
        });
        let n = data.revenue_series.len().max(2);
        let plot_x = r.x + 18.0;
        let plot_w = (r.w - 36.0).max(20.0);
        let plot_y = r.y + 38.0;
        let plot_h = (r.h - 56.0).max(20.0);
        for i in 0..n - 1 {
            let x1 = plot_x + plot_w * (i as f32 / (n - 1) as f32);
            let y1 = plot_y + plot_h * (1.0 - data.revenue_series[i]);
            let x2 = plot_x + plot_w * ((i + 1) as f32 / (n - 1) as f32);
            let y2 = plot_y + plot_h * (1.0 - data.revenue_series[i + 1]);
            dl.push(DisplayCmd::DrawLine {
                x1,
                y1,
                x2,
                y2,
                stroke: StrokeStyle {
                    color: c_blue,
                    width: 2.5,
                },
            });
            dl.push(DisplayCmd::DrawGeometry {
                shape: Shape::circle(x2, y2, 3.5),
                fill: Some(PaintFill::Solid(c_blue)),
                stroke: None,
                shadow: None,
                antialias: true,
            });
        }
    }

    // Donut Chart card
    if let Some(&r) = lo.rects.get("donut_chart") {
        dl.push(DisplayCmd::DrawGeometry {
            shape: Shape::rounded_rect(r.x, r.y, r.w, r.h, 8.0),
            fill: Some(PaintFill::Solid(c_card)),
            stroke: Some(StrokeStyle {
                color: c_border,
                width: 1.0,
            }),
            shadow: None,
            antialias: true,
        });
        dl.push(DisplayCmd::DrawGlyphRun {
            font_family: "sans-serif".into(),
            text: "Traffic Sources".into(),
            x: r.x + 14.0,
            y: r.y + 18.0,
            size: 13.0,
            weight: 600,
            color: c_text,
            align: TextAlign::Left,
            max_width: None,
            glyphs: vec![],
        });
        let cx = r.x + r.w * 0.5;
        let cy = r.y + r.h * 0.56;
        let rad = (r.h * 0.27).min(r.w * 0.26).max(20.0);
        let split_deg = -90.0 + 360.0 * data.donut_direct_pct;
        dl.push(DisplayCmd::DrawArc {
            cx,
            cy,
            r: rad,
            start_deg: -90.0,
            end_deg: split_deg,
            stroke: StrokeStyle {
                color: c_blue,
                width: 12.0,
            },
        });
        dl.push(DisplayCmd::DrawArc {
            cx,
            cy,
            r: rad,
            start_deg: split_deg,
            end_deg: 270.0,
            stroke: StrokeStyle {
                color: Color::parse("#c7d8f5").unwrap(),
                width: 12.0,
            },
        });
        dl.push(DisplayCmd::DrawGlyphRun {
            font_family: "sans-serif".into(),
            text: format!("{:.0}%", data.donut_direct_pct * 100.0),
            x: cx,
            y: cy,
            size: 14.0,
            weight: 700,
            color: c_text,
            align: TextAlign::Center,
            max_width: None,
            glyphs: vec![],
        });
    }

    // Transactions table card
    if let Some(&r) = lo.rects.get("table") {
        if r.bottom() <= logical_h + 2.0 {
            dl.push(DisplayCmd::DrawGeometry {
                shape: Shape::rounded_rect(r.x, r.y, r.w, r.h, 8.0),
                fill: Some(PaintFill::Solid(c_card)),
                stroke: Some(StrokeStyle {
                    color: c_border,
                    width: 1.0,
                }),
                shadow: None,
                antialias: true,
            });
            dl.push(DisplayCmd::DrawGlyphRun {
                font_family: "sans-serif".into(),
                text: "Recent Transactions".into(),
                x: r.x + 14.0,
                y: r.y + 18.0,
                size: 13.0,
                weight: 600,
                color: c_text,
                align: TextAlign::Left,
                max_width: None,
                glyphs: vec![],
            });
            for (idx, (cust, st, amt)) in data.transactions.iter().enumerate() {
                let ry = r.y + 44.0 + idx as f32 * 26.0;
                dl.push(DisplayCmd::DrawGlyphRun {
                    font_family: "sans-serif".into(),
                    text: cust.clone(),
                    x: r.x + 14.0,
                    y: ry,
                    size: 12.0,
                    weight: 400,
                    color: c_text,
                    align: TextAlign::Left,
                    max_width: None,
                    glyphs: vec![],
                });
                if r.w >= 380.0 {
                    dl.push(DisplayCmd::DrawGlyphRun {
                        font_family: "sans-serif".into(),
                        text: st.clone(),
                        x: r.x + r.w * 0.56,
                        y: ry,
                        size: 11.5,
                        weight: 600,
                        color: if st == "Settled" { c_green } else { c_muted },
                        align: TextAlign::Left,
                        max_width: None,
                        glyphs: vec![],
                    });
                }
                dl.push(DisplayCmd::DrawGlyphRun {
                    font_family: "monospace".into(),
                    text: amt.clone(),
                    x: r.right() - 14.0,
                    y: ry,
                    size: 12.0,
                    weight: 600,
                    color: c_text,
                    align: TextAlign::Right,
                    max_width: None,
                    glyphs: vec![],
                });
            }
        }
    }

    (dl, overflow)
}

/// AAA Game UI ("Astral Armory") combining ExternalSurface 3D preview, custom WGSL material,
/// alpha mask, slanted non-rectangular buttons, glow shadow, radial wheel & animated transition (`VIS-03`).
pub fn build_aaa_game_ui_display_list(
    selected_weapon: usize,
    transition_t: f32,
    render_tex_handle: ResourceHandle,
    w: f32,
    h: f32,
) -> DisplayList {
    let weapons = [
        ("SOLARIS EDGE", "Mythic Greatsword", "ATK 940 · CRIT 38%"),
        ("AETHER LANCE", "Astral Polearm", "ATK 885 · PIERCE 52%"),
        ("ECLIPSE BOW", "Void Longbow", "ATK 820 · RANGE 65m"),
    ];
    let (wname, wtype, wstat) = weapons[selected_weapon % weapons.len()];
    let mut dl = DisplayList::new(w, h, ColorProfile::SrgbCompatibility);

    // 1. Background 3D RenderTexture ExternalSurface (`REND-09`)
    dl.push(DisplayCmd::DrawExternalSurface {
        surface: render_tex_handle,
        src_rect: Rect::new(0.0, 0.0, 480.0, 270.0),
        dst_rect: Rect::new(0.0, 0.0, w, h),
        color_profile: ColorProfile::SrgbCompatibility,
        sync_fence: 1,
    });

    // 2. Dark atmospheric side vignette
    dl.push(DisplayCmd::DrawGeometry {
        shape: Shape::rect(0.0, 0.0, 390.0, h),
        fill: Some(PaintFill::Solid(Color::rgba(10, 16, 26, 205))),
        stroke: None,
        shadow: None,
        antialias: false,
    });

    // 3. Custom `naga`-validated WGSL holographic header banner (`REND-08`)
    let mut uniforms = IndexMap::new();
    uniforms.insert("time".into(), transition_t * 2.5);
    uniforms.insert("intensity".into(), 0.72);
    dl.push(DisplayCmd::DrawMaterial {
        shape: Shape::polygon(vec![
            [24.0, 28.0],
            [356.0, 28.0],
            [338.0, 62.0],
            [24.0, 62.0],
        ]),
        material_id: "holo_sheen".into(),
        uniforms,
        textures: vec![],
    });
    dl.push(DisplayCmd::DrawGlyphRun {
        font_family: "sans-serif".into(),
        text: "ASTRAL ARMORY  /  AAA GPU UI".into(),
        x: 38.0,
        y: 45.0,
        size: 12.0,
        weight: 700,
        color: Color::parse("#fff2cc").unwrap(),
        align: TextAlign::Left,
        max_width: None,
        glyphs: vec![],
    });

    // 4. Animated Weapon Title Slide-In (`ANIM-01`)
    let slide_x = (1.0 - transition_t.clamp(0.0, 1.0)) * -32.0;
    dl.push(DisplayCmd::DrawGlyphRun {
        font_family: "sans-serif".into(),
        text: wname.into(),
        x: 32.0 + slide_x,
        y: 108.0,
        size: 28.0,
        weight: 700,
        color: Color::WHITE,
        align: TextAlign::Left,
        max_width: None,
        glyphs: vec![],
    });
    dl.push(DisplayCmd::DrawGlyphRun {
        font_family: "sans-serif".into(),
        text: format!("{wtype}  ·  {wstat}"),
        x: 32.0 + slide_x,
        y: 138.0,
        size: 13.0,
        weight: 500,
        color: Color::parse("#e3c882").unwrap(),
        align: TextAlign::Left,
        max_width: None,
        glyphs: vec![],
    });

    // 5. Masked Emblem Layer (`REND-04`, `REND-08`)
    dl.push(DisplayCmd::Layer {
        bounds: None,
        opacity: 0.95,
        blend: BlendMode::SourceOver,
        mask: Some(Shape::circle(68.0, 206.0, 30.0)),
        filters: vec![],
        children: vec![DisplayCmd::DrawGeometry {
            shape: Shape::rect(34.0, 172.0, 70.0, 70.0),
            fill: Some(PaintFill::LinearGradient {
                rect: Rect::new(34.0, 172.0, 70.0, 70.0),
                gradient: LinearGradient {
                    angle_deg: 45.0,
                    stops: vec![
                        GradientStop {
                            offset: 0.0,
                            color: Color::parse("#8a6126").unwrap(),
                        },
                        GradientStop {
                            offset: 1.0,
                            color: Color::parse("#f8dfa0").unwrap(),
                        },
                    ],
                },
            }),
            stroke: None,
            shadow: None,
            antialias: true,
        }],
    });
    dl.push(DisplayCmd::DrawGlyphRun {
        font_family: "sans-serif".into(),
        text: "LV 80".into(),
        x: 68.0,
        y: 206.0,
        size: 13.0,
        weight: 700,
        color: Color::parse("#17202c").unwrap(),
        align: TextAlign::Center,
        max_width: None,
        glyphs: vec![],
    });

    // 6. Slanted Non-Rectangular Gold Equip Button with Glow Shadow (glow never expands hit!)
    let equip_poly = vec![[32.0, 272.0], [228.0, 258.0], [214.0, 310.0], [42.0, 322.0]];
    dl.push(DisplayCmd::DrawGeometry {
        shape: Shape::polygon(equip_poly),
        fill: Some(PaintFill::LinearGradient {
            rect: Rect::new(32.0, 258.0, 196.0, 64.0),
            gradient: LinearGradient {
                angle_deg: 110.0,
                stops: vec![
                    GradientStop {
                        offset: 0.0,
                        color: Color::parse("#9b7336").unwrap(),
                    },
                    GradientStop {
                        offset: 0.5,
                        color: Color::parse("#ebd391").unwrap(),
                    },
                    GradientStop {
                        offset: 1.0,
                        color: Color::parse("#9c7234").unwrap(),
                    },
                ],
            },
        }),
        stroke: Some(StrokeStyle {
            color: Color::parse("#fff1c6").unwrap(),
            width: 2.0,
        }),
        shadow: Some(DropShadow {
            blur: 14.0,
            color: Color::rgba(235, 190, 88, 180),
            offset_x: 0.0,
            offset_y: 0.0,
        }),
        antialias: true,
    });
    dl.push(DisplayCmd::DrawGlyphRun {
        font_family: "sans-serif".into(),
        text: "EQUIP WEAPON".into(),
        x: 130.0,
        y: 290.0,
        size: 14.0,
        weight: 700,
        color: Color::parse("#1a150b").unwrap(),
        align: TextAlign::Center,
        max_width: None,
        glyphs: vec![],
    });

    // 7. Radial Skill Wheel on right side (`VIS-03`)
    let rx = w - 150.0;
    let ry = h - 145.0;
    for i in 0..6 {
        let a0 = -115.0 + i as f32 * 60.0;
        let a1 = a0 + 50.0;
        let active = i == (selected_weapon % 6);
        dl.push(DisplayCmd::DrawGeometry {
            shape: Shape::Sector {
                cx: rx,
                cy: ry,
                outer_r: 92.0,
                inner_r: 44.0,
                start_deg: a0,
                end_deg: a1,
            },
            fill: Some(PaintFill::Solid(if active {
                Color::parse("#c99d4a").unwrap()
            } else {
                Color::rgba(28, 38, 54, 215)
            })),
            stroke: Some(StrokeStyle {
                color: if active {
                    Color::parse("#fff0c4").unwrap()
                } else {
                    Color::parse("#546880").unwrap()
                },
                width: 1.5,
            }),
            shadow: None,
            antialias: true,
        });
    }
    dl.push(DisplayCmd::DrawGeometry {
        shape: Shape::circle(rx, ry, 38.0),
        fill: Some(PaintFill::Solid(Color::rgba(14, 22, 34, 235))),
        stroke: Some(StrokeStyle {
            color: Color::parse("#c6a460").unwrap(),
            width: 1.5,
        }),
        shadow: None,
        antialias: true,
    });
    dl.push(DisplayCmd::DrawGlyphRun {
        font_family: "sans-serif".into(),
        text: format!("SLOT {}", selected_weapon + 1),
        x: rx,
        y: ry,
        size: 12.0,
        weight: 700,
        color: Color::parse("#f8dfa0").unwrap(),
        align: TextAlign::Center,
        max_width: None,
        glyphs: vec![],
    });

    // 8. Gamepad Navigation Hint Strip at Bottom
    dl.push(DisplayCmd::DrawGeometry {
        shape: Shape::rect(24.0, h - 42.0, 340.0, 26.0),
        fill: Some(PaintFill::Solid(Color::rgba(16, 24, 38, 210))),
        stroke: Some(StrokeStyle {
            color: Color::parse("#485b74").unwrap(),
            width: 1.0,
        }),
        shadow: None,
        antialias: false,
    });
    dl.push(DisplayCmd::DrawGlyphRun {
        font_family: "monospace".into(),
        text: "[LB/RB] SWITCH  ·  [A] EQUIP  ·  [B] BACK".into(),
        x: 34.0,
        y: h - 29.0,
        size: 11.0,
        weight: 600,
        color: Color::parse("#d7c598").unwrap(),
        align: TextAlign::Left,
        max_width: None,
        glyphs: vec![],
    });

    dl
}
