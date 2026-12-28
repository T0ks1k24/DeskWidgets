//! Settings: look, monitors, system integration and your own widgets.
use std::time::Duration;

use eframe::egui;
use eframe::egui::RichText;

use crate::core::catalog;
use crate::core::i18n::tr;
use crate::core::paths;
use crate::core::settings::{SCALE_MAX, SCALE_MIN};
use crate::gallery::app::{Action, Gallery};
use crate::gallery::ui;
use crate::platform::integration;

impl Gallery {
    pub(in crate::gallery) fn page_prefs(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let mut changed_lang = false;
        let mut apply: Option<Duration> = None;
        ui::column(ui, 720.0, |ui| {
            ui.label(RichText::new(tr("Налаштування", "Settings")).size(22.0).strong());
            if self.outdated {
                self.outdated_banner(ui, actions);
            }
            ui::section(ui, tr("Вигляд", "Appearance"), None, |ui, rows| {
                rows.row(ui, tr("Мова", "Language"), "", |ui| {
                    let langs = [("auto", tr("Як у системі", "System")), ("uk", "Українська"), ("en", "English")];
                    let shown = langs.iter().find(|(k, _)| *k == self.settings.language).map(|(_, n)| *n).unwrap_or("");
                    if let Some(key) = ui::dropdown(ui, "language", shown, langs, &self.settings.language) {
                        self.settings.language = key;
                        changed_lang = true;
                    }
                });
                rows.row(
                    ui,
                    tr("Розмір віджетів", "Widget size"),
                    tr("Сітка підлаштовується сама", "The grid adjusts itself"),
                    |ui| {
                        let mut percent = percent_of(self.settings.scale);
                        if ui::full_slider(ui, &mut percent, percent_of(SCALE_MIN)..=percent_of(SCALE_MAX), " %", 5.0).changed() {
                            self.settings.scale = percent as f64 / 100.0;
                            apply = Some(Duration::from_millis(500));
                        }
                    },
                );
                rows.row(
                    ui,
                    tr("Шрифт", "Font"),
                    tr("Іконки вбудовані.", "Icons are built in."),
                    |ui| {
                        let shown = if self.settings.font == "auto" {
                            tr("Шрифт системи", "System font").to_string()
                        } else {
                            self.settings.font.clone()
                        };
                        if self.families.is_empty() {
                            self.families = crate::engine::fonts::list_families();
                        }
                        egui::ComboBox::from_id_salt("font")
                            .width(ui.available_width())
                            .selected_text(shown)
                            .height(360.0)
                            .show_ui(ui, |ui| {
                                ui.add(egui::TextEdit::singleline(&mut self.font_filter).hint_text(tr("пошук", "search")));
                                if ui
                                    .selectable_label(self.settings.font == "auto", tr("Шрифт системи", "System font"))
                                    .clicked()
                                {
                                    self.settings.font = "auto".into();
                                    apply = Some(Duration::from_millis(50));
                                }
                                let filter = self.font_filter.to_lowercase();
                                for family in self.families.iter().filter(|f| filter.is_empty() || f.to_lowercase().contains(&filter)) {
                                    if ui.selectable_label(&self.settings.font == family, family).clicked() {
                                        self.settings.font = family.clone();
                                        apply = Some(Duration::from_millis(50));
                                    }
                                }
                            });
                    },
                );
                rows.row(ui, tr("Стиль нових віджетів", "Style for new widgets"), "", |ui| {
                    let mut list = vec![("auto", tr("Як задумано у віджеті", "Each widget’s own"))];
                    list.extend(catalog::styles());
                    let shown = list
                        .iter()
                        .find(|(k, _)| *k == self.settings.default_style)
                        .map(|(_, n)| *n)
                        .unwrap_or("");
                    if let Some(key) = ui::dropdown(ui, "default_style", shown, list.iter().copied(), &self.settings.default_style) {
                        self.settings.default_style = key;
                        self.change_setting(None);
                    }
                });
            });
            if self.monitors.len() > 1 {
                apply = self.monitor_switches(ui).or(apply);
            }
            ui::section(ui, tr("Система", "System"), None, |ui, rows| {
                rows.row(ui, tr("Запускати під час входу", "Start at login"), "", |ui| {
                    if ui::toggle(ui, &mut self.settings.autostart).changed() {
                        integration::set_autostart(self.settings.autostart);
                        self.change_setting(None);
                    }
                });
                if integration::is_gnome() {
                    rows.row(
                        ui,
                        tr("Гаряча клавіша Super+Alt+W", "Hotkey Super+Alt+W"),
                        tr("Відкриває це вікно", "Opens this window"),
                        |ui| {
                            if ui::toggle(ui, &mut self.settings.hotkey).changed() {
                                integration::set_hotkey(self.settings.hotkey);
                                self.change_setting(None);
                            }
                        },
                    );
                } else if cfg!(windows) {
                    rows.row(
                        ui,
                        tr("Гаряча клавіша Ctrl+Alt+W", "Hotkey Ctrl+Alt+W"),
                        tr("Відкриває це вікно", "Opens this window"),
                        |ui| {
                            if ui::toggle(ui, &mut self.settings.hotkey).changed() {
                                apply = Some(Duration::from_millis(50));
                            }
                        },
                    );
                }
                rows.row(
                    ui,
                    tr("Сітка під час перетягування", "Grid while dragging"),
                    tr("Показувати клітинки, поки тягнете віджет", "Show the cells while a widget is dragged"),
                    |ui| {
                        if ui::toggle(ui, &mut self.settings.show_grid).changed() {
                            apply = Some(Duration::from_millis(50));
                        }
                    },
                );
                rows.row(
                    ui,
                    tr("Заблокувати віджети", "Lock the widgets"),
                    tr("Їх не можна перетягнути мишею", "They cannot be dragged with the mouse"),
                    |ui| {
                        if ui::toggle(ui, &mut self.settings.lock).changed() {
                            apply = Some(Duration::from_millis(50));
                        }
                    },
                );
            });
            ui::section(
                ui,
                tr("Свої віджети", "Your own widgets"),
                Some(tr(
                    "Віджет — це тека з widget.json і widget.lua. Інструкція: docs/creating-widgets.md",
                    "A widget is a folder with widget.json and widget.lua. Guide: docs/creating-widgets.md",
                )),
                |ui, rows| {
                    rows.row(
                        ui,
                        tr("Тека моїх віджетів", "My widgets folder"),
                        &paths::user_widgets().display().to_string(),
                        |ui| {
                            if ui.button(tr("Відкрити теку", "Open the folder")).clicked() {
                                actions.push(Action::OpenFolder);
                            }
                        },
                    );
                    rows.row(
                        ui,
                        tr("Створити віджет", "Create a widget"),
                        tr("Назва латиницею", "A name in latin letters"),
                        |ui| {
                            let width = ui.available_width();
                            ui.spacing_mut().item_spacing.x = 8.0;
                            ui.add(
                                egui::TextEdit::singleline(&mut self.new_widget)
                                    .hint_text("my_widget")
                                    .desired_width(width - 100.0)
                                    .margin(egui::Margin::symmetric(8, 6)),
                            );
                            if ui.button(tr("Створити", "Create")).clicked() {
                                actions.push(Action::CreateWidget);
                            }
                        },
                    );
                },
            );
            ui.add_space(24.0);
        });
        if changed_lang {
            self.language_changed();
        } else if apply.is_some() {
            self.change_setting(apply);
        }
    }

    fn outdated_banner(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        ui::section(
            ui,
            tr("Сервіс працює з іншою версією", "The service is running another version"),
            None,
            |ui, rows| {
                let note = tr("Щоб усе працювало, перезапустіть його", "Restart it so that everything works");
                rows.row(ui, tr("Потрібен перезапуск", "Restart needed"), note, |ui| {
                    let text = if self.restarting {
                        tr("Перезапуск…", "Restarting…")
                    } else {
                        tr("Перезапустити", "Restart")
                    };
                    if ui.add_enabled(!self.restarting, egui::Button::new(text)).clicked() {
                        actions.push(Action::RestartService);
                    }
                });
            },
        );
    }

    /// One switch per connected monitor. Returns when to apply a change.
    fn monitor_switches(&mut self, ui: &mut egui::Ui) -> Option<Duration> {
        let mut changed = None;
        let note = tr(
            "Віджети показуються на ввімкнених моніторах. Перетягніть віджет на інший монітор або виберіть монітор у його налаштуваннях.",
            "Widgets are shown on the monitors that are on. Drag a widget to another monitor or pick one in its settings.",
        );
        let mut monitors = self.monitors.clone();
        ui::section(ui, tr("Монітори", "Monitors"), Some(note), |ui, rows| {
            for i in 0..monitors.len() {
                let label = monitors[i].label.clone();
                rows.row(ui, &label, "", |ui| {
                    let mut on = monitors[i].enabled;
                    if ui::toggle(ui, &mut on).changed() {
                        monitors[i].enabled = on;
                        changed = Some(i);
                    }
                });
            }
        });
        let changed = changed?;
        if !monitors.iter().any(|m| m.enabled) {
            // the widgets would have nowhere to be
            self.toast(tr("Хоча б один монітор має лишитися", "At least one monitor has to stay on").to_string());
            monitors[changed].enabled = true;
            return None;
        }
        self.settings.monitors = monitors.iter().filter(|m| m.enabled).map(|m| m.id.clone()).collect();
        self.monitors = monitors;
        Some(Duration::from_millis(400))
    }
}

fn percent_of(scale: f64) -> i32 {
    (scale * 100.0).round() as i32
}
