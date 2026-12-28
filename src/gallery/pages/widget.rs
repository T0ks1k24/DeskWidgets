//! The settings of one widget, built from its widget.json.
use std::time::Duration;

use eframe::egui::{self, RichText, Stroke, Vec2};
use serde_json::{json, Value};

use crate::core::catalog;
use crate::core::i18n::tr;
use crate::gallery::app::{instance_title, Action, Gallery};
use crate::gallery::ui;

impl Gallery {
    pub(in crate::gallery) fn page_widget(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let Some(view) = self.view.as_ref() else { return };
        let (inst, t) = (view.inst.clone(), view.wtype.clone());
        let mut patches: Vec<(Value, Duration)> = Vec::new();
        let px = self.window_px(&inst.size);
        ui::column(ui, 720.0, |ui| {
            ui.horizontal(|ui| {
                if !self.only_settings && ui.button(format!("←  {}", tr("Назад", "Back"))).clicked() {
                    actions.push(Action::CloseSettings);
                }
                ui.add(egui::Label::new(RichText::new(instance_title(&inst, &t)).size(22.0).strong()).truncate());
            });
            ui.add_space(10.0);
            let cap = if inst.size == "large" { 0.7 } else { 0.85 };
            let tile_height = (px.1 as f32 * cap + 44.0).max(150.0);
            self.preview_tile(ui, "preview", px, Vec2::new(ui.available_width(), tile_height), cap);
            ui.add_space(4.0);
            let monitors: Vec<(&str, &str)> = self
                .monitors
                .iter()
                .filter(|m| m.enabled)
                .map(|m| (m.id.as_str(), m.label.as_str()))
                .collect();
            ui::section(
                ui,
                tr("Вигляд", "Look"),
                Some(tr("Зміни одразу видно на робочому столі.", "Changes show on the desktop right away.")),
                |ui, rows| {
                    if t.sizes.len() > 1 {
                        rows.row(ui, tr("Розмір", "Size"), "", |ui| {
                            let names: Vec<(String, String)> = t.sizes.iter().map(|k| (k.clone(), catalog::size_name(k))).collect();
                            let shown = catalog::size_name(&inst.size);
                            if let Some(size) = ui::dropdown(ui, "size", &shown, names.iter().map(|(a, b)| (a.as_str(), b.as_str())), &inst.size) {
                                patches.push((json!({"size": size}), Duration::ZERO));
                            }
                        });
                    }
                    if monitors.len() > 1 {
                        rows.row(ui, tr("Монітор", "Monitor"), "", |ui| {
                            let current = monitors.iter().find(|(id, _)| *id == inst.monitor).unwrap_or(&monitors[0]);
                            if let Some(monitor) = ui::dropdown(ui, "monitor", current.1, monitors.iter().copied(), current.0) {
                                patches.push((json!({"monitor": monitor}), Duration::ZERO));
                            }
                        });
                    }
                    rows.row(ui, tr("Стиль", "Style"), "", |ui| {
                        let styles = catalog::styles();
                        let shown = styles.iter().find(|(k, _)| *k == inst.style).map(|(_, n)| *n).unwrap_or("");
                        if let Some(style) = ui::dropdown(ui, "style", shown, styles.iter().copied(), &inst.style) {
                            patches.push((json!({"style": style}), Duration::ZERO));
                        }
                    });
                    rows.row(ui, tr("Колір", "Colour"), "", |ui| {
                        let current = if inst.accent.is_empty() { "auto" } else { inst.accent.as_str() };
                        if let Some(key) = ui::accent_picker(ui, current) {
                            patches.push((json!({"accent": key}), Duration::ZERO));
                        }
                    });
                },
            );
            if !t.options.is_empty() {
                let values = catalog::option_values(&inst, &t, None);
                ui::section(ui, tr("Параметри", "Options"), None, |ui, rows| {
                    for opt in &t.options {
                        let value = values.get(&opt.key).cloned().unwrap_or_else(|| opt.default_value(None));
                        if let Some(patch) = ui::option_row(ui, rows, opt, &value) {
                            patches.push(patch);
                        }
                    }
                });
            }
            ui.add_space(18.0);
            let remove = egui::Button::new(RichText::new(tr("Прибрати з робочого столу", "Remove from the desktop")).color(ui::DANGER))
                .fill(ui::DANGER.gamma_multiply(0.12))
                .stroke(Stroke::new(1.0_f32, ui::DANGER.gamma_multiply(0.5)));
            if ui.add_sized([ui.available_width(), 38.0], remove).clicked() {
                actions.push(Action::Remove(inst.id.clone()));
            }
            ui.add_space(24.0);
        });
        for (patch, delay) in patches {
            self.send(patch, delay);
        }
    }
}
