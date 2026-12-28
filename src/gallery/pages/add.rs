//! Add: every widget type by category.
use eframe::egui::{self, Align, Layout, RichText, Stroke, Vec2};

use crate::core::catalog::{self, WidgetType, CATEGORIES};
use crate::core::i18n::tr;
use crate::gallery::app::{Action, Gallery};
use crate::gallery::ui;

impl Gallery {
    pub(in crate::gallery) fn page_add(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        ui::column(ui, 1000.0, |ui| {
            ui.label(RichText::new(tr("Додати віджет", "Add a widget")).size(22.0).strong());
            ui.label(
                RichText::new(tr(
                    "Кожен віджет можна додати кілька разів — з різними налаштуваннями.",
                    "Every widget can be added several times, each with its own settings.",
                ))
                .weak(),
            );
            for category in CATEGORIES {
                let mut list: Vec<&WidgetType> = self.types.values().filter(|t| t.category == category).collect();
                if list.is_empty() {
                    continue;
                }
                list.sort_by_key(|t| t.title());
                ui.add_space(18.0);
                ui.label(RichText::new(catalog::category_name(category)).size(16.0).strong());
                ui.add_space(4.0);
                let spacing = 12.0;
                let available = ui.available_width();
                let columns = (((available + spacing) / 250.0).floor() as usize).max(1);
                let tile_width = (available - spacing * (columns - 1) as f32) / columns as f32;
                let inner = tile_width - 26.0;
                for chunk in list.chunks(columns) {
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(spacing, spacing);
                        for t in chunk {
                            egui::Frame::new()
                                .fill(ui::card_fill(ui))
                                .stroke(Stroke::new(1.0_f32, ui::line_color(ui)))
                                .corner_radius(14.0)
                                .inner_margin(12.0)
                                .show(ui, |ui| {
                                    ui.vertical(|ui| {
                                        ui.set_width(inner);
                                        ui.spacing_mut().item_spacing.y = 6.0;
                                        self.preview_tile(ui, &self.thumb_key(&t.id), self.window_px(t.size()), Vec2::new(inner, 126.0), 0.6);
                                        ui.add(egui::Label::new(RichText::new(t.title()).strong().size(15.0)).truncate());
                                        ui.allocate_ui_with_layout(Vec2::new(inner, 34.0), Layout::top_down(Align::Min), |ui| {
                                            ui.set_min_height(34.0);
                                            ui.add(egui::Label::new(RichText::new(clip_text(&t.desc(), inner)).weak().size(12.0)).wrap());
                                        });
                                        ui.horizontal(|ui| {
                                            if ui::primary_button(ui, &format!("+ {}", tr("Додати", "Add"))).clicked() {
                                                actions.push(Action::Add(t.id.clone()));
                                            }
                                            if t.user {
                                                ui.label(RichText::new(tr("мій", "mine")).weak().small());
                                            }
                                        });
                                    });
                                });
                        }
                    });
                    ui.add_space(0.0);
                }
            }
        });
    }
}

/// A description cut to about two lines of a tile of this width.
fn clip_text(text: &str, width: f32) -> String {
    let per_line = (width / 6.4).floor() as usize;
    let max = per_line.saturating_mul(2).saturating_sub(4).max(20);
    if text.chars().count() <= max {
        return text.to_string();
    }
    let cut: String = text.chars().take(max).collect();
    format!("{}…", cut.trim_end())
}
