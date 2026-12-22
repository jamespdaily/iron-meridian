//! The developer panel (F1): performance, simulation controls, camera and GPU.

use crate::camera::RtsCamera;
use crate::clock::{SPEEDS, SimClock};
use im_render::{PassTime, egui};

/// Frame-time history kept for the graph.
pub const HISTORY: usize = 240;

/// What the panel shows; gathered by the client each frame.
pub struct DebugInfo<'a> {
    pub fps: f32,
    /// Most recent last, in milliseconds.
    pub frame_times: &'a [f32],
    pub tick_ms: f32,
    pub ui_ms: f32,
    pub tick: u64,
    pub units: usize,
    pub particles: usize,
    pub selected: usize,
    pub state_hash: u64,
    pub gpu: &'a str,
    /// Each render pass and its milliseconds on the GPU; empty if unknown.
    pub gpu_times: &'a [PassTime],
    /// `None` when validation is off.
    pub validation_errors: Option<u32>,
    pub resolution: (u32, u32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DebugAction {
    TogglePause,
    Step,
    SetSpeed(f32),
    ResetCamera,
}

pub struct DebugPanel {
    pub open: bool,
}

impl DebugPanel {
    pub fn new(open: bool) -> DebugPanel {
        DebugPanel { open }
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        info: &DebugInfo,
        clock: &SimClock,
        camera: &RtsCamera,
    ) -> Vec<DebugAction> {
        let mut actions = Vec::new();
        if !self.open {
            return actions;
        }
        egui::Window::new("Debug  (F1)")
            .open(&mut self.open)
            .default_pos(egui::pos2(12.0, 12.0))
            .default_width(300.0)
            .resizable(false)
            .show(ctx, |ui| {
                egui::CollapsingHeader::new("Performance").default_open(true).show(ui, |ui| {
                    let last = info.frame_times.last().copied().unwrap_or(0.0);
                    ui.monospace(format!("{:6.0} fps   {last:6.2} ms/frame", info.fps));
                    ui.monospace(format!("sim tick  {:6.3} ms", info.tick_ms));
                    ui.monospace(format!("game ui   {:6.3} ms", info.ui_ms));
                    frame_time_graph(ui, info.frame_times);
                    for (pass, ms) in info.gpu_times {
                        ui.monospace(format!("gpu {pass:<10} {ms:6.2} ms"));
                    }
                });
                egui::CollapsingHeader::new("Simulation").default_open(true).show(ui, |ui| {
                    ui.monospace(format!("tick {}   units {}   selected {}", info.tick, info.units, info.selected));
                    ui.monospace(format!("particles {}", info.particles));
                    ui.monospace(format!("state hash {:016x}", info.state_hash));
                    ui.horizontal(|ui| {
                        if ui.button(if clock.paused { "Resume" } else { "Pause" }).clicked() {
                            actions.push(DebugAction::TogglePause);
                        }
                        if ui.add_enabled(clock.paused, egui::Button::new("Step")).clicked() {
                            actions.push(DebugAction::Step);
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("Speed");
                        for s in SPEEDS {
                            if ui.selectable_label(clock.speed == s, format!("{s}×")).clicked() {
                                actions.push(DebugAction::SetSpeed(s));
                            }
                        }
                    });
                });
                egui::CollapsingHeader::new("Camera").show(ui, |ui| {
                    ui.monospace(format!("focus ({:.1}, {:.1})", camera.focus.x, camera.focus.y));
                    ui.monospace(format!(
                        "yaw {:.0}°  pitch {:.0}°  distance {:.0} m",
                        camera.yaw.to_degrees(),
                        camera.pitch().to_degrees(),
                        camera.distance
                    ));
                    if ui.button("Reset").clicked() {
                        actions.push(DebugAction::ResetCamera);
                    }
                });
                egui::CollapsingHeader::new("Renderer").show(ui, |ui| {
                    ui.monospace(info.gpu);
                    ui.monospace(format!("{} × {}", info.resolution.0, info.resolution.1));
                    match info.validation_errors {
                        None => ui.monospace("validation off"),
                        Some(0) => ui.monospace("validation on, no errors"),
                        Some(n) => ui.colored_label(egui::Color32::LIGHT_RED, format!("validation: {n} errors")),
                    };
                });
            });
        actions
    }
}

/// Frame times as a line, with guides at 144 fps and 60 fps.
fn frame_time_graph(ui: &mut egui::Ui, times: &[f32]) {
    const TOP_MS: f32 = 33.3;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 60.0), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 2.0, egui::Color32::from_black_alpha(90));
    let y = |ms: f32| rect.bottom() - (ms / TOP_MS).clamp(0.0, 1.0) * rect.height();
    for (ms, label) in [(1000.0 / 144.0, "144"), (1000.0 / 60.0, "60")] {
        let stroke = egui::Stroke::new(1.0, egui::Color32::from_white_alpha(40));
        painter.hline(rect.x_range(), y(ms), stroke);
        painter.text(
            egui::pos2(rect.right() - 2.0, y(ms)),
            egui::Align2::RIGHT_BOTTOM,
            label,
            egui::FontId::monospace(9.0),
            egui::Color32::from_white_alpha(90),
        );
    }
    if times.len() >= 2 {
        let step = rect.width() / (HISTORY - 1) as f32;
        let start = rect.right() - step * (times.len() - 1) as f32;
        let points: Vec<egui::Pos2> =
            times.iter().enumerate().map(|(i, ms)| egui::pos2(start + step * i as f32, y(*ms))).collect();
        painter.add(egui::Shape::line(points, egui::Stroke::new(1.5, egui::Color32::from_rgb(230, 170, 60))));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec2;

    fn info(times: &[f32]) -> DebugInfo<'_> {
        DebugInfo {
            fps: 144.0,
            frame_times: times,
            tick_ms: 0.3,
            ui_ms: 0.1,
            tick: 10,
            units: 1000,
            particles: 5000,
            selected: 0,
            state_hash: 0xdead_beef,
            gpu: "test GPU",
            gpu_times: &[("shadows", 0.4)],
            validation_errors: Some(0),
            resolution: (1280, 720),
        }
    }

    fn run(panel: &mut DebugPanel) -> (egui::FullOutput, Vec<DebugAction>) {
        let ctx = egui::Context::default();
        let camera = RtsCamera::new((Vec2::ZERO, Vec2::splat(100.0)));
        let times: Vec<f32> = (0..HISTORY).map(|i| 5.0 + (i % 7) as f32).collect();
        let mut actions = Vec::new();
        let mut out = ctx.run_ui(egui::RawInput::default(), |root| {
            actions = panel.show(root.ctx(), &info(&times), &SimClock::new(), &camera);
        });
        out.textures_delta.clear();
        (out, actions)
    }

    #[test]
    fn open_panel_draws_and_asks_for_nothing_without_input() {
        let (out, actions) = run(&mut DebugPanel::new(true));
        assert!(!out.shapes.is_empty());
        assert!(actions.is_empty());
    }

    #[test]
    fn closed_panel_draws_nothing() {
        let (out, _) = run(&mut DebugPanel::new(false));
        assert!(out.shapes.is_empty());
    }
}
