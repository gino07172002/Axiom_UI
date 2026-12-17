//! Flagship AUL-Driven Standalone Desktop Application (`M8.3`).
//!
//! Demonstrates launching a real `winit 0.30` + `wgpu 24` desktop window driven purely by
//! `examples/aul/studio_editor.aul` + standard interactive widgets + live measured FPS/DPI.
//!
//! Run interactively: `cargo run -p axiom-ui --example standalone_app`
//! Run headless CI smoke (3 GPU frames): `cargo run -p axiom-ui --example standalone_app -- --smoke 3`

use axiom_ui::App;

fn main() -> anyhow::Result<()> {
    let smoke_frames = std::env::args()
        .skip_while(|a| a != "--smoke")
        .nth(1)
        .and_then(|s| s.parse::<u32>().ok());

    let app = App::new()
        .title("Axiom UI — AUL-Driven Studio Editor")
        .size(1200, 740)
        .load_aul(include_str!("aul/studio_editor.aul"))
        .state("editor.menu", "")
        .state("editor.play_label", "Play")
        .state("editor.playing", false)
        .state("editor.gizmo", "Translate")
        .state("editor.show_grid", true)
        .state("editor.wireframe", false)
        .state("editor.mode_badge", "EDIT")
        .state("editor.left_tab", "Hierarchy")
        .state("editor.center_tab", "Scene 3D")
        .state("editor.bottom_tab", "Console")
        .state("editor.right_tab", "Inspector")
        .state("editor.filter", "")
        .state("editor.selected_entity", "MainCamera")
        .state("editor.selected_log", "")
        .state("editor.selected_prop", "")
        .state("editor.exposure", 1.2)
        .state("editor.sky_tint", "#4286d6")
        .state(
            "editor.hierarchy",
            vec![
                "0:dir:WorldRoot".to_string(),
                "1:cam:MainCamera".to_string(),
                "1:light:SunDirectional".to_string(),
                "1:dir:Environment".to_string(),
                "2:item:CitadelMesh".to_string(),
                "2:item:VolumetricFog".to_string(),
                "1:item:PlayerSpawn".to_string(),
            ],
        )
        .state(
            "editor.console_rows",
            vec![
                "INFO|Render|wgpu 24 hardware pipeline ready".to_string(),
                "INFO|AUL|Compiled studio_editor.aul (0 warnings)".to_string(),
                "OK|Physics|Fixed-step 60Hz deterministic clock active".to_string(),
            ],
        )
        .state(
            "editor.inspector_rows",
            vec![
                "Entity|MainCamera|str".to_string(),
                "Pos X|0.00|float".to_string(),
                "Pos Y|4.20|float".to_string(),
                "FOV|60.0 deg|float".to_string(),
                "HDR Bloom|true|bool".to_string(),
                "Sky Tint|#4286d6|color".to_string(),
            ],
        )
        .state(
            "editor.status_bar",
            "Ready · AUL-driven Studio Editor · 0 errors",
        )
        .command("toggle_play", |ctx| {
            let playing = !ctx.get_bool("editor.playing").unwrap_or(false);
            ctx.set("editor.playing", playing);
            ctx.set("editor.play_label", if playing { "Stop" } else { "Play" });
            ctx.set(
                "editor.mode_badge",
                if playing { "PLAYING" } else { "EDIT" },
            );
            let m = ctx.metrics();
            ctx.set(
                "editor.status_bar",
                format!(
                    "{} · Live {:.0} FPS · DPI {:.0}%",
                    if playing {
                        "Simulation running"
                    } else {
                        "Simulation stopped"
                    },
                    m.fps,
                    m.dpi_scale * 100.0
                ),
            );
        })
        .command("step_frame", |ctx| {
            ctx.set(
                "editor.status_bar",
                "Stepped +1 fixed simulation tick (16.67ms)",
            );
        })
        .command("build_scene", |ctx| {
            ctx.set(
                "editor.status_bar",
                "Scene package validated & built cleanly",
            );
        })
        .command("apply_lighting", |ctx| {
            let exp = ctx.get_f64("editor.exposure").unwrap_or(1.2);
            let tint = ctx
                .get_str("editor.sky_tint")
                .unwrap_or("#4286d6")
                .to_string();
            ctx.set(
                "editor.status_bar",
                format!("Applied lighting: exposure={exp:.1}, sky={tint}"),
            );
        });

    if let Some(n) = smoke_frames {
        app.run_smoke(n)
    } else {
        app.run()
    }
}
