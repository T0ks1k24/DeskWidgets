//! The service. One process, one loop: it owns every widget window.
//!
//! * draws each widget instance in its own window and redraws it on its interval
//! * a widget dragged with the mouse (or moved with Super+drag by the window manager) snaps to the
//!   nearest free grid cell when you let go; the grid is shown while you drag
//! * feeds widgets live data (`providers`: media player, calendars, Docker, batteries)
//! * is controlled through `service/ipc.rs` (the commands are in `service/commands.rs`)
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::Duration;

use super::instance::WidgetInstance;
use super::ipc::{ControlServer, Request};
use super::legacy;
use super::overlay::Overlay;
use super::screens::Screens;
use crate::core::catalog::{self, Types};
use crate::core::grid::Cell;
use crate::core::i18n::{set_lang, tr};
use crate::core::layout::Layout;
use crate::core::paths;
use crate::core::settings::{self, Settings};
use crate::core::util::log;
use crate::engine::fonts::FontMap;
use crate::engine::images::ImageCache;
use crate::engine::sysinfo::SysInfo;
use crate::platform::{self, App, Event, Host, TimerId, WinId};
use crate::providers::ServiceHub;
use crate::VERSION;

pub const GALLERY_HOTKEY: &str = "ctrl+alt+w";

#[derive(Clone, Debug, PartialEq)]
pub enum TimerAction {
    Frame(String),
    Settle(String),
    MeasureOffset(String),
    Screen,
    Quit,
}

/// Opens the gallery, or the settings of one widget (its id).
pub type GalleryLauncher = Box<dyn FnMut(Option<&str>)>;

pub struct Daemon {
    pub settings: Settings,
    pub lang: String,
    pub fonts: Arc<FontMap>,
    pub sysinfo: SysInfo,
    pub images: Rc<RefCell<ImageCache>>,
    pub hub: Rc<ServiceHub>,
    pub types: Types,
    pub layout: Layout,
    pub screens: Screens,
    pub instances: BTreeMap<String, WidgetInstance>,
    pub windows: HashMap<WinId, String>,
    pub overlay: Overlay,
    pub tray: bool,
    /// What opens the gallery (tests replace it).
    pub gallery_launcher: GalleryLauncher,
    pub notifications: Rc<RefCell<Vec<(String, String)>>>,
    requests: Receiver<Request>,
    server: Option<ControlServer>,
    timers: HashMap<u64, TimerAction>,
    next_token: u64,
    screen_timer: Option<TimerId>,
    pub quit_flag: Arc<AtomicBool>,
}

impl Daemon {
    /// Loads everything and puts the widgets on the screen.
    pub fn start(host: &mut dyn Host, requests: Receiver<Request>) -> Daemon {
        Daemon::start_with(host, requests, Rc::new(ServiceHub::new()))
    }

    pub fn start_with(host: &mut dyn Host, requests: Receiver<Request>, hub: Rc<ServiceHub>) -> Daemon {
        paths::ensure_dirs();
        let settings = settings::load();
        let lang = settings::language(&settings);
        set_lang(&lang);
        let fonts = Arc::new(FontMap::new(&settings.font)); // before anything is drawn
        let types = catalog::discover();
        let (screens, grids) = Screens::read(host, &settings);
        let mut layout = Layout::new(grids, types.clone(), settings.clone());
        layout.load();
        layout.save();
        let mut daemon = Daemon {
            settings,
            lang,
            fonts,
            sysinfo: SysInfo::new(true),
            images: Rc::new(RefCell::new(ImageCache::new())),
            hub,
            types,
            layout,
            screens,
            instances: BTreeMap::new(),
            windows: HashMap::new(),
            overlay: Overlay::default(),
            tray: false,
            gallery_launcher: Box::new(open_gallery_process),
            notifications: Rc::new(RefCell::new(Vec::new())),
            requests,
            server: None,
            timers: HashMap::new(),
            next_token: 0,
            screen_timer: None,
            quit_flag: Arc::new(AtomicBool::new(false)),
        };
        daemon.sync_services();
        let ids: Vec<String> = daemon.layout.instances.iter().map(|i| i.id.clone()).collect();
        for id in ids {
            daemon.start_instance(host, &id);
        }
        daemon.setup_desktop_integration(host);
        let grids: Vec<String> = daemon.layout.grids.iter().map(|(m, g)| format!("{m} {}×{}", g.cols, g.rows)).collect();
        log(format!(
            "DeskWidgets {VERSION}: {} widgets on {}",
            daemon.instances.len(),
            grids.join(", ")
        ));
        daemon
    }

    pub fn shutdown(&mut self, host: &mut dyn Host) {
        let ids: Vec<String> = self.instances.keys().cloned().collect();
        for id in ids {
            self.stop_instance(host, &id);
        }
        self.overlay_hide(host);
        self.hub.stop();
        self.sysinfo.stop();
        if let Some(server) = self.server.take() {
            server.stop();
        }
    }

    // timers
    pub fn after(&mut self, host: &mut dyn Host, delay: Duration, action: TimerAction) -> (TimerId, u64) {
        self.next_token += 1;
        let token = self.next_token;
        self.timers.insert(token, action);
        (host.set_timer(delay, token), token)
    }

    pub fn cancel(&mut self, host: &mut dyn Host, timer: Option<(TimerId, u64)>) {
        if let Some((id, token)) = timer {
            self.timers.remove(&token);
            host.cancel_timer(id);
        }
    }

    // settings and geometry
    /// Where the window of a widget on cell (col, row) of `monitor` goes on the desktop.
    pub fn window_xy(&self, monitor: &str, col: i32, row: i32) -> (i32, i32) {
        let screen = self.screens.get(monitor);
        let (x, y) = self.layout.grid_of(&screen.id).window_xy(col, row);
        (x + screen.x, y + screen.y)
    }

    /// (monitor, cell) for the window of widget `id` at `pos`: the monitor under the middle of the window and
    /// the cell there that is nearest to its corner, free or not.
    pub fn nearest_cell(&self, id: &str, pos: (i32, i32)) -> (String, Cell) {
        let home = || (self.layout.home().to_string(), (0, 0));
        let (Some(instance), Some(inst)) = (self.instances.get(id), self.layout.get(id)) else {
            return home();
        };
        let screen = self
            .screens
            .at_point(pos.0 + instance.size_px.0 as i32 / 2, pos.1 + instance.size_px.1 as i32 / 2);
        let (x, y) = instance.window_origin(pos);
        (
            screen.id.clone(),
            self.layout.grid_of(&screen.id).nearest_cell(x - screen.x, y - screen.y, &inst.size),
        )
    }

    pub(super) fn read_screens(&mut self, host: &mut dyn Host) {
        let (screens, grids) = Screens::read(host, &self.settings);
        self.screens = screens;
        self.layout.regrid(grids);
        self.layout.save();
    }

    /// A monitor was plugged in or the resolution changed: lay the widgets out again (debounced).
    fn screen_changed(&mut self, host: &mut dyn Host) {
        let previous = self.screen_timer.take().map(|id| (id, 0));
        if let Some((id, _)) = previous {
            host.cancel_timer(id);
        }
        let (id, _) = self.after(host, Duration::from_millis(800), TimerAction::Screen);
        self.screen_timer = Some(id);
    }

    fn apply_screen(&mut self, host: &mut dyn Host) {
        self.screen_timer = None;
        self.read_screens(host);
        self.restart_all(host);
    }

    // instances
    pub fn start_instance(&mut self, host: &mut dyn Host, id: &str) {
        self.instances.entry(id.to_string()).or_insert_with(|| WidgetInstance::new(id));
        self.instance_start(host, id);
    }

    pub fn stop_instance(&mut self, host: &mut dyn Host, id: &str) {
        if self.instances.contains_key(id) {
            self.instance_stop(host, id);
            self.instances.remove(id);
        }
    }

    pub fn restart_all(&mut self, host: &mut dyn Host) {
        let ids: Vec<String> = self.layout.instances.iter().map(|i| i.id.clone()).collect();
        for id in ids {
            if self.instances.contains_key(&id) {
                self.instance_restart(host, &id);
            } else {
                self.start_instance(host, &id);
            }
        }
        self.sync_services();
    }

    pub fn sync_services(&self) {
        let mut wanted: HashSet<String> = HashSet::new();
        for inst in &self.layout.instances {
            if let Some(t) = self.types.get(&inst.kind) {
                if t.supported() {
                    wanted.extend(t.uses.iter().cloned());
                }
            }
        }
        self.hub.sync(&wanted);
    }

    // desktop
    pub fn open_gallery(&mut self, configure: Option<&str>) {
        (self.gallery_launcher)(configure);
    }

    pub fn notify(&mut self, host: &mut dyn Host, title: &str, body: &str) {
        if !(self.tray && host.tray_notify(title, body)) {
            crate::platform::integration::notify(title, body);
        }
    }

    pub fn flush_notifications(&mut self, host: &mut dyn Host) {
        let pending: Vec<(String, String)> = self.notifications.borrow_mut().drain(..).collect();
        for (title, body) in pending {
            self.notify(host, &title, &body);
        }
    }

    /// The tray icon and the gallery hotkey where the backend can provide them (Windows).
    fn setup_desktop_integration(&mut self, host: &mut dyn Host) {
        let items = vec![
            Some(tr("Відкрити галерею", "Open the gallery").to_string()),
            Some(tr("Розставити по сітці", "Arrange on the grid").to_string()),
            None,
            Some(tr("Вийти", "Quit").to_string()),
        ];
        self.tray = host.create_tray("DeskWidgets", &paths::icon_png(), items);
        if cfg!(windows) && self.settings.hotkey && !host.register_hotkey(GALLERY_HOTKEY) {
            log(format!("the hotkey {GALLERY_HOTKEY} is taken by another program"));
        }
    }

    fn drain_requests(&mut self, host: &mut dyn Host) {
        while let Ok(request) = self.requests.try_recv() {
            let result = self.handle(host, &request.command, &request.args);
            let _ = request.reply.send(result);
        }
    }
}

impl App for Daemon {
    fn event(&mut self, host: &mut dyn Host, event: Event) {
        match event {
            Event::Button {
                win,
                button,
                pressed,
                x,
                y,
                root_x,
                root_y,
            } => self.on_button(host, win, button, pressed, (x, y), (root_x, root_y)),
            Event::Motion { win, root_x, root_y, .. } => self.on_motion(host, win, (root_x, root_y)),
            Event::Moved { win, .. } => self.on_moved(host, win),
            Event::Closed { win } => self.on_closed(host, win),
            Event::ScreenChanged => self.screen_changed(host),
            Event::Timer(token) => match self.timers.remove(&token) {
                Some(TimerAction::Frame(id)) => self.frame(host, &id),
                Some(TimerAction::Settle(id)) => self.settled(host, &id),
                Some(TimerAction::MeasureOffset(id)) => self.measure_offset(host, &id),
                Some(TimerAction::Screen) => self.apply_screen(host),
                Some(TimerAction::Quit) => host.quit(),
                None => {}
            },
            Event::Wake => {
                if self.quit_flag.load(Ordering::SeqCst) {
                    host.quit();
                }
                self.drain_requests(host);
            }
            Event::Hotkey => self.open_gallery(None),
            Event::TrayItem(index) => match index {
                0 => self.open_gallery(None),
                1 => self.cmd_arrange(host),
                3 => host.quit(),
                _ => {}
            },
        }
    }
}

/// Starts `deskwidgets gallery` as a separate process. Its errors go to gallery.log next to service.log:
/// nobody sees the output of a process started from here.
pub fn open_gallery_process(configure: Option<&str>) {
    let mut args = vec!["gallery"];
    if let Some(id) = configure {
        args.extend(["--configure", id]);
    }
    let mut command = crate::core::util::command(paths::exe());
    command.args(args);
    if let Err(e) = crate::core::util::spawn_detached(command, Some(&paths::gallery_log())) {
        log(format!("cannot open the gallery: {e}"));
    }
}

/// Runs until `quit`. Returns the process exit code.
pub fn run() -> i32 {
    paths::ensure_dirs();
    legacy::stop_old_versions();
    platform::integration::repair(); // after an upgrade, autostart may still point at the old installation
    let mut backend = match platform::create_backend() {
        Ok(b) => b,
        Err(e) => {
            log(format!("cannot start: {e}"));
            return 1;
        }
    };
    let (tx, rx) = channel();
    let server = match ControlServer::start(tx, backend.waker()) {
        Ok(server) => server,
        Err(Ok(_already)) => {
            log("DeskWidgets is already running");
            return 0;
        }
        Err(Err(e)) => {
            log(format!("cannot start: {e}"));
            return 1;
        }
    };
    let mut daemon = Daemon::start(&mut *backend, rx);
    daemon.server = Some(server);
    let (flag, waker) = (daemon.quit_flag.clone(), backend.waker());
    let _ = ctrlc::set_handler(move || {
        flag.store(true, Ordering::SeqCst);
        waker.wake();
    });
    backend.run(&mut daemon);
    daemon.shutdown(&mut *backend);
    0
}
