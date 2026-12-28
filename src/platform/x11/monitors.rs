//! The monitors of the X screen (XRandR) and the DPI the desktop asks for (`Xft.dpi`).
use regex::Regex;
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _};

use super::X11Backend;
use crate::core::monitors::{ordered, Monitor};

/// The `Xft.dpi` value from an X resource database string (the root window's RESOURCE_MANAGER), or None.
pub fn parse_xft_dpi(resources: &str) -> Option<f64> {
    let re = Regex::new(r"(?m)^Xft\.dpi:\s*([0-9]+(?:\.[0-9]+)?)\s*$").ok()?;
    re.captures(resources)?.get(1)?.as_str().parse().ok()
}

type Area = (i32, i32, i32, i32);

/// True when the rectangle `outer` covers `inner` and is bigger than it.
fn contains(outer: Area, inner: Area) -> bool {
    let (ox, oy, ow, oh) = outer;
    let (ix, iy, iw, ih) = inner;
    outer != inner && ox <= ix && oy <= iy && ox + ow >= ix + iw && oy + oh >= iy + ih
}

impl X11Backend {
    /// The XRandR monitors, the primary one first (the one at the origin when none is marked, else the first).
    /// Without XRandR 1.5 the whole X screen is the one monitor. Panels and docks are deliberately not
    /// subtracted: the service applies its own margins from the settings.
    pub(super) fn connected_monitors(&self) -> Vec<Monitor> {
        let scale = self.dpi_scale();
        let mut found = self.randr_areas();
        if found.is_empty() {
            let (width, height) = self.screen_size();
            return vec![Monitor {
                id: "screen".into(),
                x: 0,
                y: 0,
                width,
                height,
                primary: true,
                scale,
            }];
        }
        if !found.iter().any(|(_, primary, _)| *primary) {
            let origin = found.iter().position(|(_, _, area)| (area.0, area.1) == (0, 0)).unwrap_or(0);
            found[origin].1 = true;
        }
        ordered(
            found
                .into_iter()
                .map(|(id, primary, (x, y, width, height))| Monitor {
                    id,
                    x,
                    y,
                    width,
                    height,
                    primary,
                    scale,
                })
                .collect(),
        )
    }

    /// (output name, primary, area) of every XRandR monitor; empty when it cannot say.
    fn randr_areas(&self) -> Vec<(String, bool, Area)> {
        if !self.randr_monitors {
            return Vec::new();
        }
        let Some(reply) = self.conn.randr_get_monitors(self.root, true).ok().and_then(|c| c.reply().ok()) else {
            return Vec::new();
        };
        let mut found: Vec<(String, bool, Area)> = Vec::new();
        for m in reply.monitors.iter().filter(|m| m.width > 0 && m.height > 0) {
            let mut name = self.atom_name(m.name).unwrap_or_else(|| format!("monitor{}", found.len() + 1));
            while found.iter().any(|(other, ..)| *other == name) {
                name.push('+'); // ids must be unique to be settings
            }
            found.push((name, m.primary, (m.x.into(), m.y.into(), m.width.into(), m.height.into())));
        }
        // a monitor that covers other monitors is a span over them (a user-defined "whole screen"), not a display
        let areas: Vec<Area> = found.iter().map(|(_, _, area)| *area).collect();
        found.retain(|(_, _, area)| !areas.iter().any(|other| contains(*area, *other)));
        found
    }

    fn atom_name(&self, atom: u32) -> Option<String> {
        let reply = self.conn.get_atom_name(atom).ok()?.reply().ok()?;
        let name = String::from_utf8_lossy(&reply.name).into_owned();
        (!name.is_empty()).then_some(name)
    }

    fn screen_size(&self) -> (i32, i32) {
        self.conn
            .get_geometry(self.root)
            .ok()
            .and_then(|c| c.reply().ok())
            .map(|g| (g.width.into(), g.height.into()))
            .unwrap_or((1920, 1080))
    }

    fn resource_manager(&self) -> Option<String> {
        let reply = self
            .conn
            .get_property(false, self.root, self.atoms.resource_manager, AtomEnum::STRING, 0, 1 << 16)
            .ok()?
            .reply()
            .ok()?;
        (reply.format == 8).then(|| String::from_utf8_lossy(&reply.value).into_owned())
    }

    /// `Xft.dpi` / 96 when the desktop sets it (1.0 below 96 dpi, at most 3.0). X reports a physical screen
    /// size that is often wrong, so it is not used.
    fn dpi_scale(&self) -> f64 {
        match self.resource_manager().as_deref().and_then(parse_xft_dpi) {
            Some(dpi) if dpi >= 96.0 => (dpi / 96.0).min(3.0),
            _ => 1.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_span_over_other_monitors_is_not_a_display() {
        assert!(contains((0, 0, 3000, 1000), (0, 0, 1000, 1000)));
        assert!(!contains((0, 0, 1000, 1000), (0, 0, 1000, 1000)), "a mirrored pair stays");
        assert!(!contains((0, 0, 1000, 1000), (1000, 0, 1000, 1000)));
    }
}
