//! The gallery window: its state, actions and frame. Each page is drawn by a module in `pages/`.
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant, SystemTime};

use eframe::egui::{self, Align, Layout, RichText, Sense, Vec2};
use serde::Deserialize;
use serde_json::{json, Map, Value};

use super::ui;
use super::worker::{spawn_ipc, spawn_renderer, Done, Ipc, IpcCall, Job, Renderer};
use crate::core::catalog::{self, Types, WidgetType};
use crate::core::i18n::{set_lang, tr, tr_owned};
use crate::core::layout::{read_instances, Instance};
use crate::core::settings::{self, Settings};
use crate::core::{paths, scaffold};
use crate::engine::hostapi::open_url;
use crate::engine::render::Options;
use crate::platform::integration;
use crate::VERSION;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Page {
    Mine,
    Add,
    Prefs,
}

/// The settings of one widget, with the changes that have not reached the service yet.
pub(super) struct WidgetView {
    pub inst: Instance,
    pub wtype: WidgetType,
    pending: Map<String, Value>,
    flush_at: Option<Instant>,
}

pub(super) enum Action {
    Add(String),
    Remove(String),
    OpenSettings(String),
    CloseSettings,
    Call(&'static str),
    Thumbnails,
    About,
    CreateWidget,
    OpenFolder,
    RestartService,
}

/// A connected monitor as the service reports it.
#[derive(Clone, Deserialize)]
pub(super) struct MonitorChoice {
    pub id: String,
    pub label: String,
    pub enabled: bool,
}

pub struct Gallery {
    pub(super) types: Types,
    pub(super) instances: Vec<Instance>,
    layout_stamp: Option<SystemTime>,
    pub(super) settings: Settings,
    page: Page,
    pub(super) only_settings: bool,
    pub(super) textures: HashMap<String, egui::TextureHandle>,
    requested: HashSet<String>,
    renderer: Renderer,
    ipc: Ipc,
    toasts: Vec<(String, Instant)>,
    pub(super) view: Option<WidgetView>,
    pub(super) new_widget: String,
    show_about: bool,
    last_poll: Instant,
    catalog_stamp: Option<SystemTime>,
    settings_apply_at: Option<Instant>,
    lang: String,
    /// Empty until the service has answered.
    pub(super) monitors: Vec<MonitorChoice>,
    /// The running service is another version: an upgrade does not restart it.
    pub(super) outdated: bool,
    pub(super) restarting: bool,
    pub(super) families: Vec<String>,
    pub(super) font_filter: String,
}

pub fn run(configure: Option<&str>, page: Option<&str>) -> i32 {
    let configure = configure.map(str::to_string);
    let page = page.map(str::to_string);
    let only_settings = configure.is_some();
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(if only_settings {
            tr("Налаштування віджета", "Widget settings")
        } else {
            tr("Віджети", "Widgets")
        })
        .with_app_id(paths::GALLERY_ID)
        .with_inner_size(if only_settings { [620.0, 780.0] } else { [1020.0, 820.0] })
        .with_min_inner_size([480.0, 420.0]);
    if let Ok(img) = image::open(paths::icon_png()) {
        let rgba = img.resize(128, 128, image::imageops::FilterType::Lanczos3).to_rgba8();
        viewport = viewport.with_icon(egui::IconData {
            width: rgba.width(),
            height: rgba.height(),
            rgba: rgba.into_raw(),
        });
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    let result = eframe::run_native(
        "DeskWidgets",
        options,
        Box::new(move |cc| Ok(Box::new(Gallery::new(cc, configure.clone(), page.as_deref())))),
    );
    match result {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("deskwidgets: the gallery cannot open a window: {e}");
            1
        }
    }
}

impl Gallery {
    fn new(cc: &eframe::CreationContext<'_>, configure: Option<String>, page: Option<&str>) -> Gallery {
        paths::ensure_dirs();
        let mut settings = settings::load();
        set_lang(&settings::language(&settings));
        first_run(&mut settings);
        ui::style(&cc.egui_ctx);
        let types: Types = std::sync::Arc::new(
            catalog::discover()
                .iter()
                .filter(|(_, t)| t.supported())
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
        );
        let renderer = spawn_renderer(cc.egui_ctx.clone(), settings.font.clone());
        let ipc = spawn_ipc(cc.egui_ctx.clone());
        let mut gallery = Gallery {
            types,
            instances: Vec::new(),
            layout_stamp: None,
            lang: settings::language(&settings),
            settings,
            page: match page {
                Some("add") => Page::Add,
                Some("prefs") => Page::Prefs,
                _ => Page::Mine,
            },
            only_settings: configure.is_some(),
            textures: HashMap::new(),
            requested: HashSet::new(),
            renderer,
            ipc,
            toasts: Vec::new(),
            view: None,
            new_widget: String::new(),
            show_about: false,
            last_poll: Instant::now(),
            catalog_stamp: catalog_stamp(),
            settings_apply_at: None,
            families: Vec::new(),
            font_filter: String::new(),
            monitors: Vec::new(),
            outdated: false,
            restarting: false,
        };
        gallery.reload_layout();
        if let Some(id) = configure {
            gallery.open_settings(&id);
            if gallery.view.is_none() {
                std::process::exit(0); // no such widget on the desktop
            }
        }
        gallery.request_thumbnails(None);
        gallery.ask_service();
        gallery
    }

    /// Its version and monitors.
    fn ask_service(&self) {
        self.call("status", json!({}));
        self.call("monitors", json!({}));
    }

    // data
    fn reload_layout(&mut self) {
        self.layout_stamp = std::fs::metadata(paths::layout()).and_then(|m| m.modified()).ok();
        self.instances = read_instances();
        if self.view.is_some() && !self.instances.is_empty() {
            let id = self.view.as_ref().unwrap().inst.id.clone();
            if !self.instances.iter().any(|i| i.id == id) && self.view.as_ref().unwrap().pending.is_empty() {
                // removed from elsewhere (the CLI): the page has nothing to show any more
                self.close_view();
            }
        }
    }

    fn poll(&mut self) {
        let stamp = std::fs::metadata(paths::layout()).and_then(|m| m.modified()).ok();
        if stamp != self.layout_stamp {
            self.reload_layout();
        }
        let now = catalog_stamp();
        if now != self.catalog_stamp {
            self.catalog_stamp = now;
            let fresh: Types = std::sync::Arc::new(
                catalog::discover()
                    .iter()
                    .filter(|(_, t)| t.supported())
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect(),
            );
            let changed: Vec<String> = fresh
                .iter()
                .filter(|(k, t)| self.types.get(*k) != Some(t))
                .map(|(k, _)| k.clone())
                .collect();
            self.types = fresh;
            if !changed.is_empty() {
                self.request_thumbnails(Some(&changed));
            }
        }
    }

    pub(super) fn thumb_key(&self, type_id: &str) -> String {
        format!("thumb/{}/{}", self.lang, type_id)
    }

    fn request_thumbnails(&mut self, only: Option<&[String]>) {
        for (id, t) in self.types.iter() {
            if only.map(|o| !o.contains(id)).unwrap_or(false) {
                continue;
            }
            let key = self.thumb_key(id);
            self.requested.insert(key.clone());
            let opts = Options {
                lang: self.lang.clone(),
                ..Options::default()
            };
            let _ = self.renderer.jobs.send(Job::Render {
                key,
                wtype: Box::new(t.clone()),
                opts: Box::new(opts),
                settings: Box::new(self.settings.clone()),
            });
        }
    }

    fn request_preview(&self) {
        let Some(view) = &self.view else { return };
        let opts = Options {
            size: Some(view.inst.size.clone()),
            style: Some(view.inst.style.clone()),
            accent: Some(view.inst.accent.clone()),
            lang: self.lang.clone(),
            options: view.inst.options.clone(),
            ..Options::default()
        };
        let _ = self.renderer.jobs.send(Job::Render {
            key: "preview".into(),
            wtype: Box::new(view.wtype.clone()),
            opts: Box::new(opts),
            settings: Box::new(self.settings.clone()),
        });
    }

    fn receive(&mut self, ctx: &egui::Context) {
        while let Ok(Done { key, image }) = self.renderer.done.try_recv() {
            let handle = ctx.load_texture(key.clone(), image, egui::TextureOptions::LINEAR);
            self.textures.insert(key, handle);
        }
        while let Ok(answer) = self.ipc.answers.try_recv() {
            match (answer.command.as_str(), answer.result) {
                ("restart", result) => {
                    self.restarting = false;
                    match result {
                        Ok(_) => self.ask_service(),
                        Err(e) => self.toast(e),
                    }
                }
                // an old service does not know this one; the banner about its version says what to do
                ("monitors", Err(_)) => self.monitors.clear(),
                (_, Err(e)) => self.toast(e),
                ("monitors", Ok(list)) => self.monitors = serde_json::from_value(list).unwrap_or_default(),
                ("status", Ok(status)) => self.outdated = status.get("version").and_then(Value::as_str) != Some(VERSION),
                ("reload", Ok(_)) => self.catalog_stamp = None, // look at the widget folders again
                (_, Ok(_)) => {}
            }
        }
    }

    fn call(&self, command: &str, args: Value) {
        let _ = self.ipc.calls.send(IpcCall {
            command: command.to_string(),
            args,
        });
    }

    pub(super) fn toast(&mut self, text: String) {
        self.toasts.push((text, Instant::now()));
    }

    // actions
    fn add(&mut self, type_id: &str) {
        self.call("add", json!({"type": type_id}));
        let title = self.types.get(type_id).map(|t| t.title()).unwrap_or_default();
        self.toast(tr_owned(
            format!("«{title}» додано на робочий стіл"),
            format!("\"{title}\" added to the desktop"),
        ));
    }

    fn open_settings(&mut self, id: &str) {
        let Some(inst) = self.instances.iter().find(|i| i.id == id).cloned() else {
            return;
        };
        let Some(t) = self.types.get(&inst.kind).cloned() else { return };
        self.view = Some(WidgetView {
            inst,
            wtype: t,
            pending: Map::new(),
            flush_at: None,
        });
        self.request_preview();
    }

    fn close_view(&mut self) {
        self.flush_view();
        self.view = None;
        self.textures.remove("preview");
        if self.only_settings {
            std::process::exit(0);
        }
    }

    /// Changes from the settings page: `delay` collects quick edits (typing) into one request.
    pub(super) fn send(&mut self, patch: Value, delay: Duration) {
        let Some(view) = self.view.as_mut() else { return };
        let Some(patch) = patch.as_object() else { return };
        for (key, value) in patch {
            if key == "options" {
                if let Some(options) = value.as_object() {
                    let slot = view.pending.entry("options").or_insert_with(|| json!({}));
                    for (k, v) in options {
                        slot[k] = v.clone();
                        view.inst.options.insert(k.clone(), v.clone());
                    }
                }
            } else {
                view.pending.insert(key.clone(), value.clone());
                match key.as_str() {
                    "size" => view.inst.size = value.as_str().unwrap_or("small").to_string(),
                    "monitor" => view.inst.monitor = value.as_str().unwrap_or("").to_string(),
                    "style" => view.inst.style = value.as_str().unwrap_or("glass").to_string(),
                    "accent" => view.inst.accent = value.as_str().unwrap_or("auto").to_string(),
                    _ => {}
                }
            }
        }
        view.flush_at = Some(Instant::now() + delay);
        self.request_preview();
    }

    fn flush_view(&mut self) {
        let Some(view) = self.view.as_mut() else { return };
        view.flush_at = None;
        if view.pending.is_empty() {
            return;
        }
        let patch = Value::Object(std::mem::take(&mut view.pending));
        let id = view.inst.id.clone();
        self.call("configure", json!({"id": id, "patch": patch}));
    }

    pub(super) fn change_setting(&mut self, apply_after: Option<Duration>) {
        if let Err(e) = settings::save(&self.settings) {
            self.toast(e.to_string());
        }
        self.settings_apply_at = apply_after.map(|d| Instant::now() + d);
    }

    pub(super) fn language_changed(&mut self) {
        let lang = settings::language(&self.settings);
        set_lang(&lang);
        self.lang = lang;
        self.change_setting(Some(Duration::from_millis(50)));
        self.request_thumbnails(None);
        self.request_preview();
    }

    fn act(&mut self, action: Action) {
        match action {
            Action::Add(id) => self.add(&id),
            Action::Remove(id) => {
                self.call("remove", json!({"id": id}));
                if self.view.as_ref().map(|v| v.inst.id == id).unwrap_or(false) {
                    if let Some(v) = self.view.as_mut() {
                        v.pending.clear();
                    }
                    self.close_view();
                }
            }
            Action::OpenSettings(id) => self.open_settings(&id),
            Action::CloseSettings => self.close_view(),
            Action::Call(command) => self.call(command, json!({})),
            Action::Thumbnails => {
                self.textures.retain(|k, _| !k.starts_with("thumb/"));
                self.request_thumbnails(None);
            }
            Action::About => self.show_about = true,
            Action::CreateWidget => {
                let name = self.new_widget.trim().to_string();
                if name.is_empty() {
                    return;
                }
                match scaffold::create(&name, None) {
                    Ok(folder) => {
                        self.new_widget.clear();
                        self.call("reload", json!({}));
                        self.page = Page::Add;
                        open_url(&folder.to_string_lossy());
                        self.toast(
                            tr(
                                "Створено. Натисніть + у вкладці «Додати», щоб розмістити його на робочому столі.",
                                "Created. Click + in the \"Add\" tab to place it on the desktop.",
                            )
                            .to_string(),
                        );
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                        self.toast(tr("Такий віджет уже є", "That widget already exists").to_string())
                    }
                    Err(e) => self.toast(e.to_string()),
                }
            }
            Action::RestartService => {
                self.restarting = true;
                self.call("restart", json!({}));
            }
            Action::OpenFolder => {
                let _ = std::fs::create_dir_all(paths::user_widgets());
                open_url(&paths::user_widgets().to_string_lossy());
            }
        }
    }

    // pictures
    /// A rounded tile with the picture of a widget centred in it (never enlarged beyond `cap`).
    pub(super) fn preview_tile(&self, ui: &mut egui::Ui, key: &str, size_px: (i32, i32), tile: Vec2, cap: f32) {
        let (rect, _) = ui.allocate_exact_size(tile, Sense::hover());
        ui.painter().rect_filled(rect, 12.0, ui::tile_fill(ui));
        let (w, h) = (size_px.0 as f32, size_px.1 as f32);
        let k = ((tile.x - 20.0) / w).min((tile.y - 20.0) / h).min(cap);
        let image_rect = egui::Rect::from_center_size(rect.center(), Vec2::new(w * k, h * k));
        match self.textures.get(key) {
            Some(texture) => {
                egui::Image::from_texture(egui::load::SizedTexture::new(texture.id(), image_rect.size())).paint_at(ui, image_rect);
            }
            None => {
                egui::Spinner::new().paint_at(ui, egui::Rect::from_center_size(rect.center(), Vec2::splat(22.0)));
            }
        }
    }

    pub(super) fn window_px(&self, size: &str) -> (i32, i32) {
        crate::core::grid::Grid::from_settings(1920, 1080, &self.settings, 1.0).window_px(size)
    }

    fn about(&mut self, ctx: &egui::Context) {
        let mut open = self.show_about;
        egui::Window::new(tr("Про програму", "About"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new("DeskWidgets").size(22.0).strong());
                    ui.label(format!("{VERSION} · MIT"));
                    ui.add_space(6.0);
                    ui.label(tr(
                        "Віджети робочого столу в стилі macOS для Linux і Windows. Легко додати свій віджет.",
                        "macOS-style desktop widgets for Linux and Windows. Easy to add your own.",
                    ));
                    ui.add_space(6.0);
                    if ui.link("https://github.com/T0ks1k24/DeskWidgets").clicked() {
                        open_url("https://github.com/T0ks1k24/DeskWidgets");
                    }
                });
            });
        self.show_about = open;
    }
}

impl eframe::App for Gallery {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.receive(ctx);
        if self.last_poll.elapsed() > Duration::from_millis(400) {
            self.last_poll = Instant::now();
            self.poll();
        }
        let now = Instant::now();
        if let Some(view) = self.view.as_ref() {
            if view.flush_at.map(|t| t <= now).unwrap_or(false) {
                self.flush_view();
            }
        }
        if self.settings_apply_at.map(|t| t <= now).unwrap_or(false) {
            self.settings_apply_at = None;
            let _ = settings::save(&self.settings);
            self.call("settings", json!({}));
            self.ask_service(); // which monitors carry widgets may have changed
            let font = self.settings.font.clone();
            let _ = self.renderer.jobs.send(Job::Fonts(font));
            self.request_thumbnails(None);
            self.request_preview();
        }
        self.toasts.retain(|(_, at)| at.elapsed() < Duration::from_secs(5));

        let mut actions: Vec<Action> = Vec::new();
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            if self.view.is_some() {
                actions.push(Action::CloseSettings);
            } else {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
        if !self.only_settings {
            egui::TopBottomPanel::top("tabs")
                .frame(egui::Frame::side_top_panel(&ctx.style()).inner_margin(egui::Margin::symmetric(20, 10)))
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        for (page, name) in [
                            (Page::Mine, tr("Мої віджети", "My widgets")),
                            (Page::Add, tr("Додати", "Add")),
                            (Page::Prefs, tr("Налаштування", "Settings")),
                        ] {
                            let selected = self.view.is_none() && self.page == page;
                            if ui::tab(ui, name, selected).clicked() {
                                self.page = page;
                                if self.view.is_some() {
                                    actions.push(Action::CloseSettings);
                                }
                            }
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.menu_button(RichText::new("☰").size(17.0), |ui| {
                                if ui.button(tr("Розставити по сітці", "Arrange on the grid")).clicked() {
                                    actions.push(Action::Call("arrange"));
                                    ui.close_menu();
                                }
                                if ui.button(tr("Перезапустити віджети", "Reload widgets")).clicked() {
                                    actions.push(Action::Call("reload"));
                                    ui.close_menu();
                                }
                                if ui.button(tr("Оновити мініатюри", "Refresh thumbnails")).clicked() {
                                    actions.push(Action::Thumbnails);
                                    ui.close_menu();
                                }
                                ui.separator();
                                if ui.button(tr("Про програму", "About")).clicked() {
                                    actions.push(Action::About);
                                    ui.close_menu();
                                }
                            });
                        });
                    });
                });
        }
        let page_frame = egui::Frame::new()
            .fill(ctx.style().visuals.panel_fill)
            .inner_margin(egui::Margin::symmetric(24, 18));
        egui::CentralPanel::default().frame(page_frame).show(ctx, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                if self.view.is_some() {
                    self.page_widget(ui, &mut actions);
                } else {
                    match self.page {
                        Page::Mine => self.page_mine(ui, &mut actions),
                        Page::Add => self.page_add(ui, &mut actions),
                        Page::Prefs => self.page_prefs(ui, &mut actions),
                    }
                }
            });
        });
        // toasts
        if !self.toasts.is_empty() {
            egui::Area::new(egui::Id::new("toasts"))
                .anchor(egui::Align2::CENTER_BOTTOM, [0.0, -16.0])
                .show(ctx, |ui| {
                    for (text, _) in &self.toasts {
                        egui::Frame::popup(ui.style()).corner_radius(10.0).show(ui, |ui| {
                            ui.label(text);
                        });
                    }
                });
            ctx.request_repaint_after(Duration::from_millis(500));
        }
        if self.show_about {
            self.about(ctx);
        }
        for action in actions {
            match action {
                Action::Call("") => self.page = Page::Add,
                other => self.act(other),
            }
        }
        // the service writes layout.json, the widget folders change: look again soon
        ctx.request_repaint_after(Duration::from_millis(400));
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.flush_view();
        if self.settings_apply_at.take().is_some() {
            let _ = settings::save(&self.settings);
            self.call("settings", json!({}));
        }
        // give the IPC thread a moment to deliver the last request
        std::thread::sleep(Duration::from_millis(300));
    }
}

// ---------------------------------------------------------------------------------------------
fn first_run(settings: &mut Settings) {
    if !settings.extra.contains_key("_setup_done") {
        integration::setup(settings.autostart, settings.hotkey);
        settings.extra.insert("_setup_done".into(), Value::Bool(true));
        let _ = settings::save(settings);
    }
}

/// The newest change in the user's widget folders.
fn catalog_stamp() -> Option<SystemTime> {
    fn newest(dir: &std::path::Path, depth: u32) -> Option<SystemTime> {
        let mut best = std::fs::metadata(dir).and_then(|m| m.modified()).ok();
        if depth == 0 {
            return best;
        }
        for entry in std::fs::read_dir(dir).ok()?.filter_map(|e| e.ok()) {
            let path = entry.path();
            let stamp = if path.is_dir() {
                newest(&path, depth - 1)
            } else {
                entry.metadata().ok().and_then(|m| m.modified().ok())
            };
            best = best.max(stamp);
        }
        best
    }
    newest(&paths::user_widgets(), 2)
}

pub(super) fn instance_title(inst: &Instance, t: &WidgetType) -> String {
    let opts = &inst.options;
    let text = |k: &str| opts.get(k).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string);
    let extra = text("title").or_else(|| if inst.kind == "weather" { text("city") } else { None });
    match extra {
        Some(extra) if extra != t.title() => format!("{} — {}", t.title(), extra),
        _ => t.title(),
    }
}
