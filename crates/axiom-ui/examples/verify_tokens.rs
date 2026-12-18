//! Reproducible Real BPE Token Efficiency Benchmark (`o200k_base` & `cl100k_base` via `tiktoken-rs`).
//!
//! Run with:
//! `cargo run -p axiom-ui --example verify_tokens`
//!
//! Compiles every AUL fixture and applies every AUL patch through the real compiler & `DocumentStore`,
//! then writes exact pinned BPE counts to `docs/evidence/m8/bpe_token_report.json`.

use axiom_ui::{compile_aul, serde_json, AiInspector, Catalog, DocumentStore};
use std::path::PathBuf;
use tiktoken_rs::{cl100k_base, o200k_base, CoreBPE};

struct Counts {
    o200k: usize,
    cl100k: usize,
    bytes: usize,
    lines: usize,
}

fn measure(o200k: &CoreBPE, cl100k: &CoreBPE, src: &str) -> Counts {
    Counts {
        o200k: o200k.encode_ordinary(src).len(),
        cl100k: cl100k.encode_ordinary(src).len(),
        bytes: src.len(),
        lines: src.lines().count(),
    }
}

fn savings_pct(aul: usize, baseline: usize) -> f64 {
    if baseline == 0 {
        0.0
    } else {
        (1.0 - (aul as f64 / baseline as f64)) * 100.0
    }
}

// ---------------------------------------------------------------------------
// Idiomatic, apples-to-apples equivalent UI fixtures (no artificial padding)
// ---------------------------------------------------------------------------

const SETTINGS_AUL: &str = r#"use Studio
Window #root "Settings":
  Column pad=16 gap=10 fill:
    Text "Application Settings" font=18 weight=700
    Input #name placeholder="Station name" <-> settings.name
    Toggle #mon "Enable monitoring" <-> settings.enabled
    Slider #interval min=1 max=60 step=1 <-> settings.interval
    ComboBox #mode options="Normal|Turbo|Safe" <-> settings.mode
    Row gap=8 justify=end:
      Button #cancel "Cancel" -> cancel
      Button #save "Save" bg=$accent color=#ffffff -> save
    StatusBar #status text=@status_text h=26
"#;

const SETTINGS_AUL_M9: &str = r#"use Studio
Window #root "Settings" scope=settings:
  Column pad=16 gap=10 fill:
    Text "Application Settings" font=18 weight=700
    Input "Station name" <-> name
    Toggle "Enable monitoring" <-> enabled
    Slider range=1..60 step=1 <-> interval
    ComboBox "Normal|Turbo|Safe" <-> mode
    Row gap=8 justify=end:
      Button #cancel "Cancel" -> cancel
      Button #save .Primary "Save" -> save
    StatusBar @/status_text
"#;

const SETTINGS_SLINT: &str = r#"import { LineEdit, Switch, Slider, ComboBox, Button, VerticalBox, HorizontalBox } from "std-widgets.slint";
export component SettingsWindow inherits Window {
    title: "Settings";
    in-out property <string> station_name;
    in-out property <bool> monitoring_enabled;
    in-out property <float> interval: 15;
    in-out property <string> mode: "Normal";
    in property <string> status_text;
    callback cancel();
    callback save();
    VerticalBox {
        padding: 16px;
        spacing: 10px;
        Text { text: "Application Settings"; font-size: 18px; font-weight: 700; }
        LineEdit { placeholder-text: "Station name"; text <=> root.station_name; }
        Switch { text: "Enable monitoring"; checked <=> root.monitoring_enabled; }
        Slider { minimum: 1; maximum: 60; value <=> root.interval; }
        ComboBox { model: ["Normal", "Turbo", "Safe"]; current-value <=> root.mode; }
        HorizontalBox {
            alignment: end;
            spacing: 8px;
            Button { text: "Cancel"; clicked => { root.cancel(); } }
            Button { text: "Save"; primary: true; clicked => { root.save(); } }
        }
        Rectangle {
            height: 26px;
            Text { text: root.status_text; vertical-alignment: center; }
        }
    }
}
"#;

const SETTINGS_HTML_CSS: &str = r#"<style>
.win { display: flex; flex-direction: column; padding: 16px; gap: 10px; height: 100%; background: var(--bg); color: var(--text); }
.title { font-size: 18px; font-weight: 700; margin: 0; }
.actions { display: flex; justify-content: flex-end; gap: 8px; }
.btn-primary { background: var(--accent); color: #ffffff; border: none; padding: 6px 14px; border-radius: 5px; }
.status { height: 26px; display: flex; align-items: center; border-top: 1px solid var(--border); font-size: 12px; }
</style>
<div id="root" class="win">
  <h1 class="title">Application Settings</h1>
  <input id="name" type="text" placeholder="Station name" value="{{settings.name}}" oninput="bind('settings.name', this.value)" />
  <label><input id="mon" type="checkbox" checked="{{settings.enabled}}" onchange="bind('settings.enabled', this.checked)" /> Enable monitoring</label>
  <input id="interval" type="range" min="1" max="60" step="1" value="{{settings.interval}}" oninput="bind('settings.interval', this.value)" />
  <select id="mode" onchange="bind('settings.mode', this.value)">
    <option>Normal</option><option>Turbo</option><option>Safe</option>
  </select>
  <div class="actions">
    <button id="cancel" onclick="emit('cancel')">Cancel</button>
    <button id="save" class="btn-primary" onclick="emit('save')">Save</button>
  </div>
  <footer id="status" class="status">{{status_text}}</footer>
</div>
"#;

const SETTINGS_EGUI: &str = r#"egui::CentralPanel::default().show(ctx, |ui| {
    egui::Frame::none().inner_margin(16.0).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 10.0;
        ui.heading(egui::RichText::new("Application Settings").size(18.0).strong());
        ui.add(egui::TextEdit::singleline(&mut state.name).hint_text("Station name"));
        ui.checkbox(&mut state.enabled, "Enable monitoring");
        ui.add(egui::Slider::new(&mut state.interval, 1.0..=60.0).step_by(1.0));
        egui::ComboBox::from_id_salt("mode")
            .selected_text(&state.mode)
            .show_ui(ui, |ui| {
                for opt in ["Normal", "Turbo", "Safe"] {
                    ui.selectable_value(&mut state.mode, opt.to_string(), opt);
                }
            });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
            let save_btn = egui::Button::new(egui::RichText::new("Save").color(egui::Color32::WHITE))
                .fill(ui.visuals().selection.bg_fill);
            if ui.add(save_btn).clicked() { actions.push("save"); }
            if ui.button("Cancel").clicked() { actions.push("cancel"); }
        });
    });
});
egui::TopBottomPanel::bottom("status").exact_height(26.0).show(ctx, |ui| {
    ui.label(&state.status_text);
});
"#;

const HMI_PANEL_AUL: &str = r#"use Graphic
Window #root "SCADA Cell #04":
  Column bg=$bg fill:
    Toolbar #top h=44 bg=$surface:
      Row pad=8 gap=10 align=center fill:
        Text "PLC-SCADA // ARM-K6" font=15 weight=700 color=$accent w=220
        Badge #state @hmi.state w=120 h=24
        Tabs #mode tabs="AUTO|MANUAL|TEACH" <-> hmi.mode w=240 h=30
        Toggle #servo "Servo Power" <-> hmi.servo w=124 h=26
        Button #estop "E-STOP" w=96 h=30 bg=#d93843 color=#ffffff -> trigger_estop
    Row pad=10 gap=10 fill:
      Column w=270 gap=8:
        Slider #speed min=10 max=100 step=5 <-> hmi.speed h=26
        Slider #torque min=20 max=120 step=5 <-> hmi.torque_limit h=26
        PropertyGrid #joints rows=@hmi.joints <-> hmi.selected_joint fill
      Column gap=10 fill:
        Row gap=10 h=200:
          Chart #j2_chart "Joint J2 Torque (Nm)" series=@hmi.torque_series color=#2ec4b6 min=0 max=120 fill
          Donut #load_gauge "Servo Load" value=@hmi.load_pct color=#34d399 w=170
        TableView #alarms columns="Time|Severity|Code|Message|State" rows=@hmi.alarms <-> hmi.selected_alarm fill
    StatusBar #status text=@hmi.status h=26
"#;

const HMI_PANEL_AUL_M9: &str = r#"use Graphic
Window #root "SCADA Cell #04" scope=hmi:
  Column bg=$bg fill:
    Toolbar h=44 bg=$surface:
      Row pad=8 gap=10 align=center fill:
        Text "PLC-SCADA // ARM-K6" font=15 weight=700 color=$accent w=220
        Badge @state w=120 h=24
        Tabs "AUTO|MANUAL|TEACH" <-> mode w=240 h=30
        Toggle "Servo Power" <-> servo w=124
        Button #estop .Danger "E-STOP" w=96 -> trigger_estop
    Row pad=10 gap=10 fill:
      Column w=270 gap=8:
        Slider range=10..100 step=5 <-> speed
        Slider range=20..120 step=5 <-> torque_limit
        PropertyGrid @joints <-> selected_joint fill
      Column gap=10 fill:
        Row gap=10 h=200:
          Chart "Joint J2 Torque (Nm)" series=@torque_series color=#2ec4b6 range=0..120 fill
          Donut "Servo Load" value=@load_pct color=#34d399 w=170
        TableView "Time|Severity|Code|Message|State" rows=@alarms <-> selected_alarm fill
    StatusBar @status
"#;

const HMI_PANEL_HTML_CSS: &str = r#"<style>
.root { display: flex; flex-direction: column; height: 100vh; background: var(--bg); color: var(--text); }
.toolbar { height: 44px; display: flex; align-items: center; gap: 10px; padding: 0 8px; background: var(--surface); border-bottom: 1px solid var(--border); }
.brand { width: 220px; font-size: 15px; font-weight: 700; color: var(--accent); }
.badge { width: 120px; height: 24px; border-radius: 12px; display: grid; place-items: center; }
.tabs { display: flex; width: 240px; height: 30px; border: 1px solid var(--border); border-radius: 4px; }
.estop { width: 96px; height: 30px; background: #d93843; color: #fff; border: none; border-radius: 4px; font-weight: 700; }
.main { display: flex; flex: 1; padding: 10px; gap: 10px; }
.left { width: 270px; display: flex; flex-direction: column; gap: 8px; }
.right { flex: 1; display: flex; flex-direction: column; gap: 10px; }
.charts { display: flex; height: 200px; gap: 10px; }
.chart-box { flex: 1; border: 1px solid var(--border); border-radius: 6px; padding: 10px; }
.donut-box { width: 170px; border: 1px solid var(--border); border-radius: 6px; padding: 10px; }
.alarms { flex: 1; width: 100%; border-collapse: collapse; }
.status { height: 26px; border-top: 1px solid var(--border); padding: 0 10px; display: flex; align-items: center; }
</style>
<div id="root" class="root">
  <header id="top" class="toolbar">
    <span class="brand">PLC-SCADA // ARM-K6</span>
    <span id="state" class="badge">{{hmi.state}}</span>
    <div id="mode" class="tabs" role="tablist">
      <button onclick="bind('hmi.mode','AUTO')">AUTO</button>
      <button onclick="bind('hmi.mode','MANUAL')">MANUAL</button>
      <button onclick="bind('hmi.mode','TEACH')">TEACH</button>
    </div>
    <label><input id="servo" type="checkbox" checked="{{hmi.servo}}" onchange="bind('hmi.servo',this.checked)" /> Servo Power</label>
    <button id="estop" class="estop" onclick="emit('trigger_estop')">E-STOP</button>
  </header>
  <main class="main">
    <aside class="left">
      <input id="speed" type="range" min="10" max="100" step="5" value="{{hmi.speed}}" oninput="bind('hmi.speed',this.value)" />
      <input id="torque" type="range" min="20" max="120" step="5" value="{{hmi.torque_limit}}" oninput="bind('hmi.torque_limit',this.value)" />
      <div id="joints" class="prop-grid" data-rows="{{hmi.joints}}"></div>
    </aside>
    <section class="right">
      <div class="charts">
        <canvas id="j2_chart" class="chart-box" data-title="Joint J2 Torque (Nm)" data-series="{{hmi.torque_series}}" data-min="0" data-max="120"></canvas>
        <svg id="load_gauge" class="donut-box" data-label="Servo Load" data-value="{{hmi.load_pct}}"></svg>
      </div>
      <table id="alarms" class="alarms">
        <thead><tr><th>Time</th><th>Severity</th><th>Code</th><th>Message</th><th>State</th></tr></thead>
        <tbody><!-- bound hmi.alarms rows --></tbody>
      </table>
    </section>
  </main>
  <footer id="status" class="status">{{hmi.status}}</footer>
</div>
"#;

const HMI_PANEL_EGUI: &str = r#"egui::TopBottomPanel::top("top").exact_height(44.0).show(ctx, |ui| {
    ui.horizontal_centered(|ui| {
        ui.add_sized([220.0, 24.0], egui::Label::new(egui::RichText::new("PLC-SCADA // ARM-K6").size(15.0).strong().color(accent)));
        ui.add_sized([120.0, 24.0], egui::Label::new(&state.state_badge));
        for mode in ["AUTO", "MANUAL", "TEACH"] {
            ui.selectable_value(&mut state.mode, mode.to_string(), mode);
        }
        ui.checkbox(&mut state.servo, "Servo Power");
        let estop = egui::Button::new(egui::RichText::new("E-STOP").color(egui::Color32::WHITE))
            .fill(egui::Color32::from_rgb(217, 56, 67))
            .min_size(egui::vec2(96.0, 30.0));
        if ui.add(estop).clicked() { actions.push("trigger_estop"); }
    });
});
egui::SidePanel::left("left").exact_width(270.0).show(ctx, |ui| {
    ui.add(egui::Slider::new(&mut state.speed, 10.0..=100.0).step_by(5.0));
    ui.add(egui::Slider::new(&mut state.torque_limit, 20.0..=120.0).step_by(5.0));
    egui::Grid::new("joints").num_columns(2).striped(true).show(ui, |ui| {
        for (k, v) in &state.joints {
            ui.label(k);
            ui.monospace(v);
            ui.end_row();
        }
    });
});
egui::CentralPanel::default().show(ctx, |ui| {
    ui.horizontal(|ui| {
        egui_plot::Plot::new("j2_chart").height(200.0).include_y(0.0).include_y(120.0).show(ui, |plot_ui| {
            let pts: egui_plot::PlotPoints = state.torque_series.iter().enumerate().map(|(i, v)| [i as f64, *v as f64]).collect();
            plot_ui.line(egui_plot::Line::new(pts).name("Joint J2 Torque (Nm)").color(teal));
        });
        draw_donut_gauge(ui, 170.0, 200.0, "Servo Load", state.load_pct, green);
    });
    egui_extras::TableBuilder::new(ui)
        .striped(true)
        .columns(egui_extras::Column::remainder(), 5)
        .header(26.0, |mut h| {
            for col in ["Time", "Severity", "Code", "Message", "State"] {
                h.col(|ui| { ui.strong(col); });
            }
        })
        .body(|body| {
            body.rows(24.0, state.alarms.len(), |mut row| {
                let item = &state.alarms[row.index()];
                for cell in item.split('|') { row.col(|ui| { ui.label(cell); }); }
            });
        });
});
egui::TopBottomPanel::bottom("status").exact_height(26.0).show(ctx, |ui| {
    ui.label(&state.status);
});
"#;

const HMI_PANEL_SLINT: &str = r#"import { Slider, Switch, Button, StandardTableView, HorizontalBox, VerticalBox } from "std-widgets.slint";
export component HmiWindow inherits Window {
    title: "SCADA Cell #04";
    in property <string> hmi_state;
    in-out property <string> hmi_mode: "AUTO";
    in-out property <bool> hmi_servo: true;
    in-out property <float> hmi_speed: 75;
    in-out property <float> hmi_torque_limit: 85;
    in property <float> hmi_load_pct;
    in property <[[StandardListViewItem]]> hmi_alarms;
    in property <string> hmi_status;
    callback trigger_estop();
    VerticalBox {
        HorizontalBox {
            height: 44px;
            Text { text: "PLC-SCADA // ARM-K6"; font-size: 15px; font-weight: 700; width: 220px; }
            Text { text: root.hmi_state; width: 120px; }
            HorizontalBox {
                width: 240px;
                Button { text: "AUTO"; clicked => { root.hmi_mode = "AUTO"; } }
                Button { text: "MANUAL"; clicked => { root.hmi_mode = "MANUAL"; } }
                Button { text: "TEACH"; clicked => { root.hmi_mode = "TEACH"; } }
            }
            Switch { text: "Servo Power"; checked <=> root.hmi_servo; }
            Button { text: "E-STOP"; width: 96px; clicked => { root.trigger_estop(); } }
        }
        HorizontalBox {
            padding: 10px;
            spacing: 10px;
            VerticalBox {
                width: 270px;
                Slider { minimum: 10; maximum: 100; value <=> root.hmi_speed; }
                Slider { minimum: 20; maximum: 120; value <=> root.hmi_torque_limit; }
                Rectangle { border-width: 1px; vertical-stretch: 1; }
            }
            VerticalBox {
                HorizontalBox {
                    height: 200px;
                    Rectangle { border-width: 1px; horizontal-stretch: 1; Text { text: "Joint J2 Torque (Nm)"; } }
                    Rectangle { border-width: 1px; width: 170px; Text { text: "Servo Load"; } }
                }
                StandardTableView {
                    columns: [{ title: "Time" }, { title: "Severity" }, { title: "Code" }, { title: "Message" }, { title: "State" }];
                    rows: root.hmi_alarms;
                }
            }
        }
        Rectangle { height: 26px; Text { text: root.hmi_status; } }
    }
}
"#;

fn main() -> anyhow::Result<()> {
    let o200k = o200k_base()?;
    let cl100k = cl100k_base()?;
    let catalog = Catalog::standard();

    // Verify both M8.5 and M9 AUL comparison fixtures actually compile cleanly!
    let (_, settings_ir) = compile_aul("settings", SETTINGS_AUL, &catalog)?;
    let _ = compile_aul("settings_m9", SETTINGS_AUL_M9, &catalog)?;
    let settings_json = serde_json::to_string(&settings_ir.root)?;
    let (_, hmi_ir) = compile_aul("hmi", HMI_PANEL_AUL, &catalog)?;
    let _ = compile_aul("hmi_m9", HMI_PANEL_AUL_M9, &catalog)?;
    let hmi_json = serde_json::to_string(&hmi_ir.root)?;

    println!("=== 1. Cross-Format Real BPE Token Comparison (o200k_base / cl100k_base) ===");
    let mut cross_rows = Vec::new();
    for (scenario, aul_m8, aul_m9, slint, html, egui, ir_json) in [
        (
            "Settings Dialog",
            SETTINGS_AUL,
            SETTINGS_AUL_M9,
            SETTINGS_SLINT,
            SETTINGS_HTML_CSS,
            SETTINGS_EGUI,
            settings_json.as_str(),
        ),
        (
            "SCADA HMI Panel",
            HMI_PANEL_AUL,
            HMI_PANEL_AUL_M9,
            HMI_PANEL_SLINT,
            HMI_PANEL_HTML_CSS,
            HMI_PANEL_EGUI,
            hmi_json.as_str(),
        ),
    ] {
        let c_m8 = measure(&o200k, &cl100k, aul_m8);
        let c_aul = measure(&o200k, &cl100k, aul_m9);
        let c_sl = measure(&o200k, &cl100k, slint);
        let c_ht = measure(&o200k, &cl100k, html);
        let c_eg = measure(&o200k, &cl100k, egui);
        let c_js = measure(&o200k, &cl100k, ir_json);
        println!(
            "{scenario:16} | AUL M9: {:3}/{:3} (M8.5: {:3}, -{:.1}%) | Slint: {:4}/{:4} (-{:.1}%) | HTML+CSS: {:4}/{:4} (-{:.1}%) | egui: {:4}/{:4} (-{:.1}%) | IR JSON: {:4}/{:4} (-{:.1}%)",
            c_aul.o200k, c_aul.cl100k,
            c_m8.o200k, savings_pct(c_aul.o200k, c_m8.o200k),
            c_sl.o200k, c_sl.cl100k, savings_pct(c_aul.o200k, c_sl.o200k),
            c_ht.o200k, c_ht.cl100k, savings_pct(c_aul.o200k, c_ht.o200k),
            c_eg.o200k, c_eg.cl100k, savings_pct(c_aul.o200k, c_eg.o200k),
            c_js.o200k, c_js.cl100k, savings_pct(c_aul.o200k, c_js.o200k),
        );
        cross_rows.push(serde_json::json!({
            "scenario": scenario,
            "aul_m85": { "o200k": c_m8.o200k, "cl100k": c_m8.cl100k, "bytes": c_m8.bytes, "lines": c_m8.lines },
            "aul": { "o200k": c_aul.o200k, "cl100k": c_aul.cl100k, "bytes": c_aul.bytes, "lines": c_aul.lines, "savings_vs_m85_o200k_pct": (savings_pct(c_aul.o200k, c_m8.o200k) * 10.0).round() / 10.0 },
            "slint": { "o200k": c_sl.o200k, "cl100k": c_sl.cl100k, "bytes": c_sl.bytes, "aul_savings_o200k_pct": (savings_pct(c_aul.o200k, c_sl.o200k) * 10.0).round() / 10.0 },
            "html_css": { "o200k": c_ht.o200k, "cl100k": c_ht.cl100k, "bytes": c_ht.bytes, "aul_savings_o200k_pct": (savings_pct(c_aul.o200k, c_ht.o200k) * 10.0).round() / 10.0 },
            "egui_rust": { "o200k": c_eg.o200k, "cl100k": c_eg.cl100k, "bytes": c_eg.bytes, "aul_savings_o200k_pct": (savings_pct(c_aul.o200k, c_eg.o200k) * 10.0).round() / 10.0 },
            "canonical_ir_json": { "o200k": c_js.o200k, "cl100k": c_js.cl100k, "bytes": c_js.bytes, "aul_savings_o200k_pct": (savings_pct(c_aul.o200k, c_js.o200k) * 10.0).round() / 10.0 },
        }));
    }

    println!(
        "\n=== 2. Real M8.3 Showcases & M8.4 External Apps (AUL vs Compiled Canonical IR JSON) ==="
    );
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let samples_root = manifest_dir
        .join("..")
        .join("..")
        .join("..")
        .join("Axiom_UI_Samples")
        .join("apps");
    let aul_files: Vec<(&str, PathBuf)> = vec![
        (
            "M8.3 studio_editor.aul",
            manifest_dir.join("examples/aul/studio_editor.aul"),
        ),
        (
            "M8.3 file_explorer.aul",
            manifest_dir.join("examples/aul/file_explorer.aul"),
        ),
        (
            "M8.3 responsive_dashboard.aul",
            manifest_dir.join("examples/aul/responsive_dashboard.aul"),
        ),
        (
            "M8.3 aaa_game_ui.aul",
            manifest_dir.join("examples/aul/aaa_game_ui.aul"),
        ),
        (
            "M8.4 external/file-explorer",
            samples_root.join("file-explorer/ui.aul"),
        ),
        (
            "M8.4 external/text-editor",
            samples_root.join("text-editor/ui.aul"),
        ),
        (
            "M8.4 external/hmi-monitor",
            samples_root.join("hmi-monitor/ui.aul"),
        ),
        (
            "M8.4 external/node-editor",
            samples_root.join("node-editor/ui.aul"),
        ),
        (
            "M8.4 external/game-character-menu",
            samples_root.join("game-character-menu/ui.aul"),
        ),
    ];

    let mut cat_with_canvas = Catalog::standard();
    cat_with_canvas.register_node_kind(axiom_ui::NodeKindSpec {
        kind: "NodeCanvas".into(),
        positional_prop: None,
        default_role: Some("region".into()),
        is_container: false,
        supports_text: false,
        layout_algorithm: None,
    });

    let mut real_app_rows = Vec::new();
    for (label, path) in &aul_files {
        if !path.exists() {
            continue;
        }
        let src = std::fs::read_to_string(path)?;
        let (_, compiled) = compile_aul(*label, &src, &cat_with_canvas)?;
        let ir_json = serde_json::to_string(&compiled.root)?;
        let ca = measure(&o200k, &cl100k, &src);
        let cj = measure(&o200k, &cl100k, &ir_json);
        let save = savings_pct(ca.o200k, cj.o200k);
        println!(
            "{label:34} | {:2} lines | AUL: {:4} o200k / {:4} cl100k | IR JSON: {:5} o200k (-{:.1}%)",
            ca.lines, ca.o200k, ca.cl100k, cj.o200k, save
        );
        real_app_rows.push(serde_json::json!({
            "app": label,
            "lines": ca.lines,
            "aul_bytes": ca.bytes,
            "aul_o200k": ca.o200k,
            "aul_cl100k": ca.cl100k,
            "ir_json_o200k": cj.o200k,
            "ir_json_cl100k": cj.cl100k,
            "savings_vs_json_o200k_pct": (save * 10.0).round() / 10.0,
        }));
    }

    println!("\n=== 3. O(1) Local Atomic Patch vs Full-Tree Rewrite (10..10,000 Nodes) ===");
    let mut scaling_rows = Vec::new();
    for n in [10usize, 100, 1_000, 10_000] {
        let mut aul = String::from("use Studio\nWindow #root:\n");
        for i in 0..n {
            aul.push_str(&format!("  Text #n{i} \"Item {i}\" w=120\n"));
        }
        let patch = format!("patch document rev=0:\n  set #n{} w=240\n", n / 2);
        let mut store = DocumentStore::from_aul(format!("scale_{n}"), &aul, catalog.clone())?;
        store.apply_patch_aul(&patch)?;
        let ir_json = serde_json::to_string(&store.compiled().root)?;

        let cp = measure(&o200k, &cl100k, &patch);
        let ca = measure(&o200k, &cl100k, &aul);
        let cj = measure(&o200k, &cl100k, &ir_json);
        let vs_full_aul = savings_pct(cp.o200k, ca.o200k);
        println!(
            "N={n:5} | Patch: {:2} o200k / {:2} cl100k | Full AUL: {:6} o200k (-{:.2}%) | Full IR JSON: {:7} o200k",
            cp.o200k, cp.cl100k, ca.o200k, vs_full_aul, cj.o200k
        );
        scaling_rows.push(serde_json::json!({
            "nodes": n,
            "patch_o200k": cp.o200k,
            "patch_cl100k": cp.cl100k,
            "patch_bytes": cp.bytes,
            "full_aul_o200k": ca.o200k,
            "full_aul_cl100k": ca.cl100k,
            "full_ir_json_o200k": cj.o200k,
            "patch_savings_vs_full_aul_o200k_pct": (vs_full_aul * 100.0).round() / 100.0,
        }));
    }

    println!("\n=== 4. Bounded AI Agent Read+Edit Round-Trip (1,000-Node UI) ===");
    let mut big_aul = String::from("use Studio\nWindow #root:\n");
    for i in 0..1_000 {
        big_aul.push_str(&format!("  Text #n{i} \"Node {i}\" w=120\n"));
    }
    let mut store1k = DocumentStore::from_aul("agent_1k", &big_aul, catalog.clone())?;
    let insp = AiInspector::new(&store1k);
    let tree_page = serde_json::to_string(&insp.tree(2, 16, 0))?;
    let node_detail = serde_json::to_string(&insp.inspect("n500")?)?;
    let edit_patch = "patch document rev=0:\n  set #n500 w=280\n";
    store1k.apply_patch_aul(edit_patch)?;
    let bounded_roundtrip_o200k = measure(&o200k, &cl100k, &tree_page).o200k
        + measure(&o200k, &cl100k, &node_detail).o200k
        + measure(&o200k, &cl100k, edit_patch).o200k;
    let full_roundtrip_o200k = measure(&o200k, &cl100k, &big_aul).o200k * 2; // read full + rewrite full
    let rt_save = savings_pct(bounded_roundtrip_o200k, full_roundtrip_o200k);
    println!(
        "1,000-node AI round-trip | Bounded (tree[16] + inspect + patch): {} o200k | Full Read+Rewrite AUL: {} o200k (-{:.2}%)",
        bounded_roundtrip_o200k, full_roundtrip_o200k, rt_save
    );

    // 5. M9 Relative Numeric Patch & Semantic vs Character Compression Proof
    println!("\n=== 5. M9 Semantic Compression & Relative Patch Proof ===");
    let rel_patch = "patch rev=0:\n  #n500 w+=40\n";
    let mut store_rel = DocumentStore::from_aul("rel_1k", &big_aul, catalog.clone())?;
    store_rel.apply_patch_aul(rel_patch)?;
    let c_rel = measure(&o200k, &cl100k, rel_patch);
    println!(
        "Relative patch (`#n500 w+=40`) | {:2} o200k / {:2} cl100k ({} B) vs 1,000-node AUL ({:.2}% saved)",
        c_rel.o200k,
        c_rel.cl100k,
        c_rel.bytes,
        savings_pct(c_rel.o200k, measure(&o200k, &cl100k, &big_aul).o200k)
    );

    let report = serde_json::json!({
        "tokenizer_library": "tiktoken-rs 0.12.1",
        "encodings": ["o200k_base", "cl100k_base"],
        "milestone": "M9 Semantic Compression",
        "note": "Exact pinned OpenAI BPE token counts measured on compiled M9 AUL (scope, built-in theme semantic styles, schema positional args, offset/range, relative +=/-= patches), real applied patches, and idiomatic equivalent UI definitions. Live multi-model LLM pass@1/retry trials remain tracked separately under AI-02.",
        "cross_format_comparison": cross_rows,
        "real_m8_apps": real_app_rows,
        "local_patch_scaling": scaling_rows,
        "relative_patch_1000_nodes": {
            "patch_o200k": c_rel.o200k,
            "patch_cl100k": c_rel.cl100k,
            "patch_bytes": c_rel.bytes,
        },
        "ai_roundtrip_1000_nodes": {
            "bounded_tree16_inspect_patch_o200k": bounded_roundtrip_o200k,
            "full_read_and_rewrite_aul_o200k": full_roundtrip_o200k,
            "savings_pct": (rt_save * 100.0).round() / 100.0,
        }
    });

    let out_path = manifest_dir
        .join("..")
        .join("..")
        .join("docs")
        .join("evidence")
        .join("m8")
        .join("bpe_token_report.json");
    std::fs::write(&out_path, serde_json::to_string_pretty(&report)?)?;
    println!("\nSaved exact BPE report -> {}", out_path.display());
    Ok(())
}
