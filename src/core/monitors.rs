//! Monitors, and which of them show widgets.
//!
//! A backend (`platform/`) reports every connected monitor. `settings.json` names the ones that should carry
//! widgets (`"monitors": ["DP-1", "HDMI-1"]`); an empty list means the primary monitor only.
use super::i18n::tr;

/// One display. `id` is a stable name (the RandR output on Linux, the device name such as `\\.\DISPLAY2` on
/// Windows) that settings.json can refer to. `x`, `y`, `width`, `height` are the usable area in virtual-screen
/// pixels (the primary monitor's top-left is not always 0, 0). `scale` is the DPI scale: 1.0 at 96 dpi.
#[derive(Debug, Clone, PartialEq)]
pub struct Monitor {
    pub id: String,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub primary: bool,
    pub scale: f64,
}

impl Monitor {
    /// "DP-1 · 2560×1440 · primary", for lists in the gallery.
    pub fn label(&self) -> String {
        let text = format!("{} · {}×{}", self.id, self.width, self.height);
        if self.primary {
            format!("{text} · {}", tr("головний", "primary"))
        } else {
            text
        }
    }

    /// Squared distance in pixels from a point to this monitor; 0 when the point is on it.
    fn distance_to(&self, x: i32, y: i32) -> i64 {
        let dx = i64::from((self.x - x).max(x - (self.x + self.width - 1)).max(0));
        let dy = i64::from((self.y - y).max(y - (self.y + self.height - 1)).max(0));
        dx * dx + dy * dy
    }
}

/// Primary first, then left to right, top to bottom.
pub fn ordered(mut monitors: Vec<Monitor>) -> Vec<Monitor> {
    monitors.sort_by(|a, b| (!a.primary, a.x, a.y, &a.id).cmp(&(!b.primary, b.x, b.y, &b.id)));
    monitors
}

/// The monitors that carry widgets: the connected ones named in `wanted`. Nothing named (or none of them
/// plugged in) means the primary one, so the widgets never vanish from the screen.
pub fn select(connected: Vec<Monitor>, wanted: &[String]) -> Vec<Monitor> {
    let connected = ordered(connected);
    let chosen: Vec<Monitor> = connected.iter().filter(|m| wanted.contains(&m.id)).cloned().collect();
    if chosen.is_empty() {
        connected.into_iter().take(1).collect()
    } else {
        chosen
    }
}

/// Index of the monitor a point is on, or of the nearest one.
pub fn at_point<'a>(monitors: impl Iterator<Item = &'a Monitor>, x: i32, y: i32) -> Option<usize> {
    monitors.enumerate().min_by_key(|(_, m)| m.distance_to(x, y)).map(|(i, _)| i)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn monitor(id: &str, x: i32, primary: bool) -> Monitor {
        Monitor {
            id: id.into(),
            x,
            y: 0,
            width: 1000,
            height: 800,
            primary,
            scale: 1.0,
        }
    }

    #[test]
    fn selection_falls_back_to_the_primary_monitor() {
        let all = vec![monitor("B", 1000, false), monitor("A", 0, true)];
        let ids = |m: Vec<Monitor>| m.into_iter().map(|m| m.id).collect::<Vec<_>>();
        assert_eq!(ids(select(all.clone(), &[])), ["A"]);
        assert_eq!(ids(select(all.clone(), &["B".into(), "A".into()])), ["A", "B"]);
        assert_eq!(ids(select(all.clone(), &["B".into()])), ["B"]);
        assert_eq!(ids(select(all, &["unplugged".into()])), ["A"]);
    }

    #[test]
    fn a_point_between_screens_goes_to_the_nearest() {
        let all = [monitor("A", 0, true), monitor("B", 1000, false)];
        assert_eq!(at_point(all.iter(), 1500, 10), Some(1));
        assert_eq!(at_point(all.iter(), -50, 10), Some(0));
        assert_eq!(at_point(all.iter(), 2500, 900), Some(1));
    }
}
