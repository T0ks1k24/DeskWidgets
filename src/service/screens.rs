//! The monitors that carry widgets, each with its own grid.
use crate::core::grid::{round_half_even, Grid};
use crate::core::layout::Grids;
use crate::core::monitors::{self, Monitor};
use crate::core::settings::Settings;
use crate::platform::Host;

pub struct Screens {
    /// The monitors in the order of `Layout::grids`; never empty.
    monitors: Vec<Monitor>,
}

impl Screens {
    /// Reads the connected monitors and builds a grid for every one that shows widgets: its area minus the
    /// margins from the settings, at its own DPI.
    pub fn read(host: &mut dyn Host, settings: &Settings) -> (Screens, Grids) {
        let monitors = monitors::select(host.monitors(), &settings.monitors);
        let grids = monitors.iter().map(|m| (m.id.clone(), grid_for(m, settings))).collect();
        (Screens { monitors }, grids)
    }

    pub fn shows(&self, id: &str) -> bool {
        self.monitors.iter().any(|m| m.id == id)
    }

    /// The monitor with this id; the first one for a monitor that shows no widgets.
    pub fn get(&self, id: &str) -> &Monitor {
        self.monitors.iter().find(|m| m.id == id).unwrap_or(&self.monitors[0])
    }

    /// The monitor under a point of the desktop, or the nearest one.
    pub fn at_point(&self, x: i32, y: i32) -> &Monitor {
        &self.monitors[monitors::at_point(self.monitors.iter(), x, y).unwrap_or(0)]
    }
}

fn grid_for(monitor: &Monitor, s: &Settings) -> Grid {
    let px = |v: i32| round_half_even(f64::from(v) * monitor.scale);
    Grid::new(
        monitor.width,
        monitor.height,
        s.scale * monitor.scale,
        px(s.gap),
        px(s.margin_side),
        px(s.margin_top),
        px(s.margin_bottom),
    )
}
