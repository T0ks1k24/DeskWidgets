//! My widgets: what is on the desktop.
use eframe::egui::{self, Align, Layout, RichText, Stroke, Vec2};

use crate::core::catalog;
use crate::core::i18n::tr;
use crate::gallery::app::{instance_title, Action, Gallery};
use crate::gallery::ui;

impl Gallery {
    pub(in crate::gallery) fn page_mine(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        ui::column(ui, 900.0, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new(tr("Мої віджети", "My widgets")).size(22.0).strong());
                    ui.label(RichText::new(plural_widgets(self.instances.len())).weak());
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui::primary_button(ui, &format!("+ {}", tr("Додати віджет", "Add a widget"))).clicked() {
                        actions.push(Action::Call("")); // switched to the Add page by the caller
                    }
                });
            });
            ui.add_space(12.0);
            if self.instances.is_empty() {
                ui.add_space(60.0);
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new(tr("Тут поки порожньо", "Nothing here yet")).size(20.0).strong());
                    ui.label(RichText::new(tr("Додайте перший віджет на робочий стіл.", "Add your first widget to the desktop.")).weak());
                });
                return;
            }
            for inst in &self.instances {
                let Some(t) = self.types.get(&inst.kind) else { continue };
                egui::Frame::new()
                    .fill(ui::card_fill(ui))
                    .stroke(Stroke::new(1.0_f32, ui::line_color(ui)))
                    .corner_radius(14.0)
                    .inner_margin(12.0)
                    .show(ui, |ui| {
                        let width = ui.available_width();
                        let (tile, gap, buttons) = (156.0, 16.0, 210.0);
                        ui.allocate_ui_with_layout(Vec2::new(width, 104.0), Layout::left_to_right(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = gap;
                            self.preview_tile(ui, &self.thumb_key(&inst.kind), self.window_px(&inst.size), Vec2::new(tile, 104.0), 0.62);
                            let text_width = (width - tile - buttons - 2.0 * gap).max(80.0);
                            ui.allocate_ui_with_layout(Vec2::new(text_width, 42.0), Layout::top_down(Align::Min), |ui| {
                                ui.set_width(text_width);
                                ui.spacing_mut().item_spacing.y = 3.0;
                                ui.add(egui::Label::new(RichText::new(instance_title(inst, t)).strong().size(16.0)).truncate());
                                ui.add(egui::Label::new(RichText::new(catalog::describe(inst)).weak()).truncate());
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                if ui::danger_button(ui, tr("Прибрати", "Remove")).clicked() {
                                    actions.push(Action::Remove(inst.id.clone()));
                                }
                                if ui.button(tr("Налаштування", "Settings")).clicked() {
                                    actions.push(Action::OpenSettings(inst.id.clone()));
                                }
                            });
                        });
                    });
                ui.add_space(8.0);
            }
        });
    }
}

fn plural_widgets(n: usize) -> String {
    if crate::core::i18n::lang() == "en" {
        return format!("{n} widget{}", if n == 1 { "" } else { "s" });
    }
    let (n10, n100) = (n % 10, n % 100);
    if n10 == 1 && n100 != 11 {
        format!("{n} віджет")
    } else if (2..=4).contains(&n10) && !(12..=14).contains(&n100) {
        format!("{n} віджети")
    } else {
        format!("{n} віджетів")
    }
}
