//! The mouse on a widget: clicks, dragging it to another cell, and moves made by the window manager.
use std::time::Duration;

use super::daemon::{Daemon, TimerAction};
use crate::platform::{Button, Host, WinId};

const DRAG_THRESHOLD: i32 = 6; // pixels the pointer must travel before a click becomes a drag
const SETTLE_DELAY: Duration = Duration::from_millis(400); // without movement before a window moved by the WM snaps to the grid

impl Daemon {
    fn window_position(&self, host: &mut dyn Host, id: &str) -> (i32, i32) {
        let Some(i) = self.instances.get(id) else { return (0, 0) };
        i.window.and_then(|w| host.position(w)).unwrap_or(i.requested)
    }

    // mouse
    pub(super) fn on_button(&mut self, host: &mut dyn Host, win: WinId, button: Button, pressed: bool, pos: (i32, i32), root: (i32, i32)) {
        let Some(id) = self.windows.get(&win).cloned() else { return };
        match button {
            Button::Right => {
                if !pressed {
                    self.open_gallery(Some(&id));
                }
            }
            Button::Left => {
                if pressed {
                    let at = self.window_position(host, &id);
                    if let Some(i) = self.instances.get_mut(&id) {
                        i.press = Some((root.0, root.1, at));
                        i.dragging = false;
                    }
                } else {
                    self.release(host, &id, pos);
                }
            }
            Button::Middle => {}
        }
    }

    pub(super) fn on_motion(&mut self, host: &mut dyn Host, win: WinId, root: (i32, i32)) {
        let Some(id) = self.windows.get(&win).cloned() else { return };
        if self.settings.lock {
            return;
        }
        let Some(i) = self.instances.get_mut(&id) else { return };
        let Some((sx, sy, (wx, wy))) = i.press else { return };
        let (dx, dy) = (root.0 - sx, root.1 - sy);
        let mut started = false;
        if !i.dragging {
            if dx * dx + dy * dy < DRAG_THRESHOLD * DRAG_THRESHOLD {
                return;
            }
            i.dragging = true;
            started = true;
        }
        let pos = (wx + dx, wy + dy);
        host.move_window(win, pos.0, pos.1);
        if started {
            self.overlay_show(host, &id);
        }
        self.overlay_update(host, &id, pos);
    }

    fn release(&mut self, host: &mut dyn Host, id: &str, pos: (i32, i32)) {
        let Some(i) = self.instances.get_mut(id) else { return };
        let dragging = std::mem::replace(&mut i.dragging, false);
        i.press = None;
        if dragging {
            let at = self.window_position(host, id);
            self.drop_widget(host, id, at);
        } else if let Some(runtime) = i.runtime.as_ref() {
            if runtime.click(pos.0 as f64, pos.1 as f64) {
                self.flush_notifications(host);
                self.redraw_soon(host, id);
            }
        }
    }

    /// The window manager moved the window (Super+drag on Linux): snap once it stops.
    pub(super) fn on_moved(&mut self, host: &mut dyn Host, win: WinId) {
        let Some(id) = self.windows.get(&win).cloned() else { return };
        if self.instances.get(&id).map(|i| i.press.is_some()).unwrap_or(true) {
            return;
        }
        let old = self.instances.get_mut(&id).and_then(|i| i.settle.take());
        self.cancel(host, old);
        let timer = self.after(host, SETTLE_DELAY, TimerAction::Settle(id.clone()));
        if let Some(i) = self.instances.get_mut(&id) {
            i.settle = Some(timer);
        }
    }

    pub(super) fn settled(&mut self, host: &mut dyn Host, id: &str) {
        let Some(i) = self.instances.get_mut(id) else { return };
        i.settle = None;
        if i.press.is_some() {
            return;
        }
        let Some(win) = i.window else { return };
        let expected = (i.requested.0 + i.offset.0, i.requested.1 + i.offset.1);
        if let Some(pos) = host.position(win) {
            if pos != expected {
                self.drop_widget(host, id, pos);
            }
        }
    }

    /// The widget was let go at window position `pos`: snap it to the nearest free cell, on whichever monitor
    /// it was dropped.
    pub fn drop_widget(&mut self, host: &mut dyn Host, id: &str, pos: (i32, i32)) {
        self.overlay_hide(host);
        if self.layout.get(id).is_none() {
            return;
        }
        let (monitor, (col, row)) = self.nearest_cell(id, pos);
        self.layout.move_to(id, col, row, Some(&monitor)); // no room there: back to where it was
        self.relocate(host, id);
        self.layout.save();
    }

}
