//! The control interface (`ipc.rs`): add, remove, configure, move, arrange, reload, settings, monitors,
//! gallery, notify, list, status, quit. Every handler returns something JSON-able.
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};

use super::daemon::{Daemon, TimerAction};
use crate::core::catalog;
use crate::core::i18n::{set_lang, tr, tr_owned};
use crate::core::monitors;
use crate::core::settings;
use crate::core::util::log;
use crate::engine::fonts::FontMap;
use crate::platform::Host;
use crate::VERSION;

impl Daemon {
    pub fn handle(&mut self, host: &mut dyn Host, command: &str, args: &Value) -> Result<Value, String> {
        let text = |key: &str| args.get(key).and_then(Value::as_str).map(str::to_string);
        let need = |key: &str| text(key).ok_or_else(|| format!("missing argument: {key}"));
        match command {
            "ping" => Ok(json!("pong")),
            "status" => {
                let running: Vec<&String> = self.instances.iter().filter(|(_, w)| w.running()).map(|(id, _)| id).collect();
                Ok(json!({"version": VERSION, "pid": std::process::id(), "widgets": self.instances.len(), "running": running}))
            }
            "list" => Ok(serde_json::to_value(&self.layout.instances).unwrap_or(Value::Null)),
            "add" => self.cmd_add(host, &need("type")?, text("monitor").as_deref()),
            "monitors" => Ok(self.cmd_monitors(host)),
            "remove" => self.cmd_remove(host, &need("id")?),
            "configure" => self.cmd_configure(host, &need("id")?, args.get("patch").unwrap_or(&Value::Null)),
            "move" => {
                let (col, row) = (args.get("col").and_then(Value::as_i64), args.get("row").and_then(Value::as_i64));
                let (Some(col), Some(row)) = (col, row) else {
                    return Err("missing argument: col, row".into());
                };
                self.cmd_move(host, &need("id")?, col as i32, row as i32, text("monitor").as_deref())
            }
            "arrange" => {
                self.cmd_arrange(host);
                Ok(Value::Null)
            }
            "reload" => {
                self.cmd_reload(host);
                Ok(Value::Null)
            }
            "settings" => {
                self.cmd_settings(host);
                Ok(Value::Null)
            }
            "gallery" => {
                self.open_gallery(text("configure").as_deref());
                Ok(Value::Null)
            }
            "notify" => {
                self.notify(host, &need("title")?, &text("body").unwrap_or_default());
                Ok(Value::Null)
            }
            "quit" => {
                self.after(host, Duration::from_millis(50), TimerAction::Quit);
                Ok(Value::Null)
            }
            other => Err(format!("unknown command: {other}")),
        }
    }

    fn cmd_add(&mut self, host: &mut dyn Host, type_id: &str, monitor: Option<&str>) -> Result<Value, String> {
        if !self.types.contains_key(type_id) {
            self.types = catalog::discover();
            self.layout.reload_types(self.types.clone());
        }
        let Some(t) = self.types.get(type_id).cloned() else {
            return Err(tr_owned(format!("Немає такого віджета: {type_id}"), format!("No such widget: {type_id}")));
        };
        if !t.supported() {
            return Err(tr_owned(
                format!("«{}» не працює в цій системі", t.title()),
                format!("\"{}\" does not work on this system", t.title()),
            ));
        }
        let Some(inst) = self.layout.add(type_id, monitor) else {
            return Err(tr("На сітці немає місця", "The grid is full").to_string());
        };
        self.layout.save();
        self.start_instance(host, &inst.id);
        self.sync_services();
        log(format!("{}: added at ({}, {}) on {}", inst.id, inst.col, inst.row, inst.monitor));
        Ok(json!(inst.id))
    }

    fn cmd_remove(&mut self, host: &mut dyn Host, id: &str) -> Result<Value, String> {
        if self.layout.remove(id).is_none() {
            return Err(format!("no such widget: {id}"));
        }
        self.stop_instance(host, id);
        self.layout.save();
        self.sync_services();
        log(format!("{id}: removed"));
        Ok(Value::Null)
    }

    fn cmd_configure(&mut self, host: &mut dyn Host, id: &str, patch: &Value) -> Result<Value, String> {
        let Some(inst) = self.layout.configure(id, patch) else {
            return Err(format!("no such widget: {id}"));
        };
        self.layout.save();
        if self.instances.contains_key(id) {
            self.instance_restart(host, &inst.id);
        } else {
            self.start_instance(host, id);
        }
        Ok(Value::Null)
    }

    fn cmd_move(&mut self, host: &mut dyn Host, id: &str, col: i32, row: i32, monitor: Option<&str>) -> Result<Value, String> {
        if self.layout.get(id).is_none() {
            return Err(format!("no such widget: {id}"));
        }
        let Some((c, r)) = self.layout.move_to(id, col, row, monitor) else {
            return Err(tr("Тут немає місця", "No room there").to_string());
        };
        self.relocate(host, id);
        self.layout.save();
        Ok(json!([c, r]))
    }

    /// Packs every widget onto the grid again, outer columns first.
    pub(super) fn cmd_arrange(&mut self, host: &mut dyn Host) {
        for id in self.layout.arrange() {
            self.relocate(host, &id);
        }
        self.layout.save();
        log("widgets arranged");
    }

    /// Every connected monitor, for the settings in the gallery.
    fn cmd_monitors(&self, host: &mut dyn Host) -> Value {
        let list: Vec<Value> = monitors::ordered(host.monitors())
            .iter()
            .map(|m| json!({"id": m.id, "label": m.label(), "width": m.width, "height": m.height, "primary": m.primary, "enabled": self.screens.shows(&m.id)}))
            .collect();
        Value::Array(list)
    }

    /// Re-reads the widget folders (new or edited widgets) and restarts every widget.
    fn cmd_reload(&mut self, host: &mut dyn Host) {
        self.types = catalog::discover();
        self.layout.reload_types(self.types.clone());
        let gone: Vec<String> = self
            .instances
            .keys()
            .filter(|id| self.layout.get(id).map(|i| !self.types.contains_key(&i.kind)).unwrap_or(true))
            .cloned()
            .collect();
        for id in gone {
            self.stop_instance(host, &id);
        }
        self.restart_all(host);
        log("widgets reloaded");
    }

    /// Settings were changed in the gallery: apply them.
    fn cmd_settings(&mut self, host: &mut dyn Host) {
        let old_font = self.settings.font.clone();
        self.settings = settings::load();
        self.lang = settings::language(&self.settings);
        set_lang(&self.lang);
        if self.settings.font != old_font {
            self.fonts = Arc::new(FontMap::new(&self.settings.font));
        }
        self.layout.settings = self.settings.clone();
        self.read_screens(host);
        self.restart_all(host);
        log("settings applied");
    }
}
