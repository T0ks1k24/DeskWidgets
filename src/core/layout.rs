//! What is on the desktop: the widget instances and where they sit on the grid of their monitor.
//!
//! `Layout` is plain data plus rules (no windows, no processes), so everything here is easy to test.
//! layout.json: {"version": 3, "instances": [{id, type, size, style, accent, options, monitor, col, row}]}
//!
//! Every monitor that shows widgets has its own grid (`grids`; the first one is where new widgets go).
//! `col`/`row` count cells on the instance's monitor. A widget whose monitor is gone (unplugged, or switched
//! off in the settings) moves to the first monitor and stays there.
use std::collections::{HashMap, HashSet};

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use super::catalog::{cells_of, is_accent, is_style, Types};
use super::grid::{round_half_even, Cell, Grid};
use super::paths;
use super::settings::Settings;
use super::util::{log, write_atomic};

pub const VERSION: i64 = 3;

/// First-run layout: (type, size, col, row); negative columns count from the right edge.
const DEFAULT_LAYOUT: [(&str, &str, i32, i32); 7] = [
    ("clock", "small", 0, 0),
    ("calendar", "small", 1, 0),
    ("weather", "medium", 0, 1),
    ("system", "medium", 0, 2),
    ("events", "medium", -2, 0),
    ("media", "medium", -2, 1),
    ("anime_quote", "medium", -2, 2),
];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Instance {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub size: String,
    pub style: String,
    pub accent: String,
    #[serde(default)]
    pub options: Map<String, Value>,
    #[serde(default)]
    pub monitor: String,
    pub col: i32,
    pub row: i32,
}

impl Instance {
    pub fn cells(&self) -> HashSet<Cell> {
        Grid::cells(self.col, self.row, &self.size)
    }
}

/// The grid of each monitor that shows widgets, in order: (monitor id, grid). Never empty.
pub type Grids = Vec<(String, Grid)>;

/// The grids of a setup with one screen nobody named.
pub fn one_grid(grid: Grid) -> Grids {
    vec![("screen".to_string(), grid)]
}

/// Cells in use, per monitor.
type Taken = HashMap<String, HashSet<Cell>>;

pub struct Layout {
    pub grids: Grids,
    pub types: Types,
    pub settings: Settings,
    pub instances: Vec<Instance>,
}

fn id_pattern() -> &'static Regex {
    static ID: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    ID.get_or_init(|| Regex::new(r"^[A-Za-z0-9][A-Za-z0-9_-]{0,63}$").unwrap())
}

impl Layout {
    pub fn new(grids: Grids, types: Types, settings: Settings) -> Layout {
        assert!(!grids.is_empty(), "a layout needs at least one grid");
        Layout {
            grids,
            types,
            settings,
            instances: Vec::new(),
        }
    }

    /// The monitor new widgets go to, and the one a widget falls back to.
    pub fn home(&self) -> &str {
        &self.grids[0].0
    }

    /// The grid of the home monitor.
    pub fn grid(&self) -> &Grid {
        &self.grids[0].1
    }

    fn find_grid(&self, monitor: &str) -> Option<&Grid> {
        self.grids.iter().find(|(id, _)| id == monitor).map(|(_, grid)| grid)
    }

    /// The grid of a monitor; the home one for a monitor that shows no widgets.
    pub fn grid_of(&self, monitor: &str) -> &Grid {
        self.find_grid(monitor).unwrap_or_else(|| self.grid())
    }

    /// `monitor` if it shows widgets, else `fallback`.
    fn known<'a>(&self, monitor: Option<&'a str>, fallback: &'a str) -> &'a str {
        monitor.filter(|m| self.find_grid(m).is_some()).unwrap_or(fallback)
    }

    // loading and saving
    pub fn load(&mut self) {
        let mut data = read_json(&paths::layout());
        if data.is_none() && paths::old_layout().exists() {
            data = self.import_v1(read_json(&paths::old_layout()));
        }
        let raw: Vec<Value> = match data.as_ref().and_then(|d| d.get("instances")).and_then(Value::as_array) {
            Some(list) => list.clone(),
            None => self.defaults(),
        };
        self.instances.clear();
        let mut taken = Taken::new();
        for item in &raw {
            let Some(mut inst) = self.normalise(item) else { continue };
            let cell = |key: &str| item.get(key).and_then(Value::as_i64).and_then(|v| i32::try_from(v).ok());
            let (col, row) = (cell("col"), cell("row"));
            let keep = col.is_some() && row.is_some();
            (inst.col, inst.row) = (col.unwrap_or(0), row.unwrap_or(0));
            if !self.fit(&mut inst, &mut taken, keep) {
                log(format!("{}: no room left on the grid, skipped", inst.id));
                continue;
            }
            self.instances.push(inst);
        }
    }

    pub fn save(&self) {
        let text = serde_json::to_string_pretty(&json!({"version": VERSION, "instances": self.instances})).unwrap_or_default() + "\n";
        if let Err(e) = write_atomic(&paths::layout(), &text) {
            log(format!("cannot save the layout: {e}"));
        }
    }

    /// Imports DeskWidgets 1.x widgets (~/.config/conky/mac), keeping their Ukrainian UI.
    fn import_v1(&self, data: Option<Value>) -> Option<Value> {
        log("importing widgets from ~/.config/conky/mac");
        let known = paths::old_known_devices();
        let new_known = paths::config().join("network_known.txt");
        if known.exists() && !new_known.exists() {
            let _ = std::fs::create_dir_all(paths::config());
            let _ = std::fs::copy(&known, &new_known);
        }
        let mut data = data?;
        if let Some(list) = data.get_mut("instances").and_then(Value::as_array_mut) {
            for inst in list.iter_mut().filter(|i| i.is_object()) {
                let kind = inst.get("type").and_then(Value::as_str).unwrap_or("").to_string();
                let obj = inst.as_object_mut().unwrap();
                let options = obj.entry("options").or_insert_with(|| json!({}));
                if let Some(options) = options.as_object_mut() {
                    if kind == "network" {
                        options.entry("lan").or_insert(json!(true)); // 1.x always watched the LAN
                    }
                    if kind == "weather" {
                        options.entry("city").or_insert(json!("Lutsk")); // 1.x had Lutsk built in
                        options.entry("title").or_insert(json!("Луцьк"));
                    }
                }
            }
        }
        Some(data)
    }

    fn defaults(&self) -> Vec<Value> {
        DEFAULT_LAYOUT
            .iter()
            // "Up next" is Linux only: elsewhere it would be an invisible widget holding its cells
            .filter(|(kind, ..)| self.types.get(*kind).is_some_and(|t| t.supported()))
            .map(|(kind, size, col, row)| {
                json!({"type": kind, "size": size, "row": row, "col": if *col >= 0 { *col } else { self.grid().cols + col }})
            })
            .collect()
    }

    fn normalise(&self, item: &Value) -> Option<Instance> {
        let kind = item.get("type").and_then(Value::as_str).unwrap_or("");
        let Some(t) = self.types.get(kind) else {
            if item.is_object() {
                log(format!(
                    "{}: unknown widget type {:?}, skipped",
                    item.get("id").map(|v| v.to_string()).unwrap_or("None".into()),
                    item.get("type")
                ));
            }
            return None;
        };
        let wanted = item.get("id").and_then(Value::as_str);
        let id = match wanted {
            Some(w) if id_pattern().is_match(w) && !self.instances.iter().any(|i| i.id == w) => w.to_string(),
            _ => self.new_id(&t.id),
        };
        let mut options = Map::new();
        if let Some(stored) = item.get("options").and_then(Value::as_object) {
            for (key, value) in stored {
                if let Some(option) = t.option(key) {
                    match option.coerce(value) {
                        Ok(v) => {
                            options.insert(key.clone(), v);
                        }
                        Err(e) => log(format!("{id}: {e}, using the default")),
                    }
                }
            }
        }
        let size = item
            .get("size")
            .and_then(Value::as_str)
            .filter(|s| t.sizes.iter().any(|x| x == s))
            .unwrap_or(t.size());
        let style = item
            .get("style")
            .and_then(Value::as_str)
            .filter(|s| is_style(s))
            .map(str::to_string)
            .unwrap_or_else(|| self.default_style(&t.style));
        let accent = item
            .get("accent")
            .and_then(Value::as_str)
            .filter(|s| is_accent(s))
            .map(str::to_string)
            .unwrap_or_else(|| self.default_accent(&t.accent));
        let monitor = item.get("monitor").and_then(Value::as_str).unwrap_or("").to_string();
        Some(Instance {
            id,
            kind: t.id.clone(),
            size: size.to_string(),
            style,
            accent,
            options,
            monitor,
            col: 0,
            row: 0,
        })
    }

    pub fn default_style(&self, type_style: &str) -> String {
        let style = self.settings.default_style.as_str();
        if is_style(style) {
            style.into()
        } else {
            type_style.into()
        }
    }

    pub fn default_accent(&self, type_accent: &str) -> String {
        let accent = self.settings.default_accent.as_str();
        if is_accent(accent) && accent != "auto" {
            accent.into()
        } else {
            type_accent.into()
        }
    }

    /// Puts `inst` on a free spot of its monitor, as close as it can to its cell (`keep`: the cell is worth
    /// keeping as it is); on another monitor when its own is full or gone. False when there is no room anywhere.
    fn fit(&self, inst: &mut Instance, taken: &mut Taken, keep: bool) -> bool {
        let own = self.known(Some(&inst.monitor), self.home()).to_string();
        let others = self.grids.iter().filter(|(id, _)| *id != own);
        let first = self.grids.iter().filter(|(id, _)| *id == own);
        for (monitor, grid) in first.chain(others) {
            let used = taken.entry(monitor.clone()).or_default();
            let here =
                keep && *monitor == own && grid.fits(inst.col, inst.row, &inst.size) && Grid::cells(inst.col, inst.row, &inst.size).is_disjoint(used);
            let spot = if here {
                Some((inst.col, inst.row))
            } else {
                grid.free_near(inst.col, inst.row, &inst.size, used)
            };
            if let Some((col, row)) = spot {
                (inst.monitor, inst.col, inst.row) = (monitor.clone(), col, row);
                used.extend(inst.cells());
                return true;
            }
        }
        false
    }

    // queries
    pub fn ids(&self) -> HashSet<&str> {
        self.instances.iter().map(|i| i.id.as_str()).collect()
    }

    pub fn get(&self, id: &str) -> Option<&Instance> {
        self.instances.iter().find(|i| i.id == id)
    }

    pub fn get_mut(&mut self, id: &str) -> Option<&mut Instance> {
        self.instances.iter_mut().find(|i| i.id == id)
    }

    /// The cells in use on a monitor.
    pub fn taken(&self, monitor: &str, exclude: Option<&str>) -> HashSet<Cell> {
        let mut cells = HashSet::new();
        for i in &self.instances {
            if i.monitor == monitor && Some(i.id.as_str()) != exclude {
                cells.extend(i.cells());
            }
        }
        cells
    }

    pub fn new_id(&self, type_id: &str) -> String {
        let used = self.ids();
        if !used.contains(type_id) {
            return type_id.to_string();
        }
        let mut n = 2;
        while used.contains(format!("{type_id}-{n}").as_str()) {
            n += 1;
        }
        format!("{type_id}-{n}")
    }

    // changes; each returns what happened so the caller can react
    /// Puts a new widget on the first free spot (of `monitor`, else of the first monitor that has one).
    /// Returns the instance, or None when it does not fit.
    pub fn add(&mut self, type_id: &str, monitor: Option<&str>) -> Option<Instance> {
        let Some(t) = self.types.get(type_id).cloned() else {
            log(format!("{type_id}: no such widget"));
            return None;
        };
        let monitors: Vec<String> = match monitor.filter(|m| self.find_grid(m).is_some()) {
            Some(m) => vec![m.to_string()],
            None => self.grids.iter().map(|(id, _)| id.clone()).collect(),
        };
        // the default size first, then whatever smaller one the widget has
        let mut sizes = vec![t.size()];
        sizes.extend(
            ["small", "medium"]
                .into_iter()
                .filter(|alt| *alt != t.size() && t.sizes.iter().any(|s| s == alt)),
        );
        for size in sizes {
            for monitor in &monitors {
                let Some((col, row)) = self.grid_of(monitor).first_free(size, &self.taken(monitor, None)) else {
                    continue;
                };
                let inst = Instance {
                    id: self.new_id(type_id),
                    kind: type_id.to_string(),
                    size: size.to_string(),
                    style: self.default_style(&t.style),
                    accent: self.default_accent(&t.accent),
                    options: Map::new(),
                    monitor: monitor.clone(),
                    col,
                    row,
                };
                self.instances.push(inst.clone());
                return Some(inst);
            }
        }
        log(format!("{type_id}: the grid is full"));
        None
    }

    pub fn remove(&mut self, id: &str) -> Option<Instance> {
        let pos = self.instances.iter().position(|i| i.id == id)?;
        Some(self.instances.remove(pos))
    }

    /// Applies size/style/accent/options from the gallery or the CLI. Invalid values are ignored.
    /// Returns the instance (None if there is no such one).
    pub fn configure(&mut self, id: &str, patch: &Value) -> Option<Instance> {
        let pos = self.instances.iter().position(|i| i.id == id)?;
        let patch = patch.as_object()?;
        let t = self.types.get(&self.instances[pos].kind)?.clone();
        let old_size = self.instances[pos].size.clone();
        {
            let inst = &mut self.instances[pos];
            if let Some(size) = patch.get("size").and_then(Value::as_str).filter(|s| t.sizes.iter().any(|x| x == s)) {
                inst.size = size.to_string();
            }
            if let Some(style) = patch.get("style").and_then(Value::as_str).filter(|s| is_style(s)) {
                inst.style = style.to_string();
            }
            if let Some(accent) = patch.get("accent").and_then(Value::as_str).filter(|s| is_accent(s)) {
                inst.accent = accent.to_string();
            }
            if let Some(options) = patch.get("options").and_then(Value::as_object) {
                for (key, value) in options {
                    let Some(option) = t.option(key) else { continue };
                    match option.coerce(value) {
                        Ok(v) => {
                            inst.options.insert(key.clone(), v);
                        }
                        Err(e) => log(format!("{id}: {e}")),
                    }
                }
            }
        }
        if let Some(target) = patch.get("monitor").and_then(Value::as_str).filter(|m| self.find_grid(m).is_some()) {
            if target != self.instances[pos].monitor {
                let size = self.instances[pos].size.clone();
                match self.grid_of(target).first_free(&size, &self.taken(target, None)) {
                    Some((col, row)) => {
                        let inst = &mut self.instances[pos];
                        (inst.monitor, inst.col, inst.row) = (target.to_string(), col, row);
                    }
                    None => log(format!("{id}: no room on {target}, staying on {}", self.instances[pos].monitor)),
                }
            }
        }
        if self.instances[pos].size != old_size {
            let inst = &self.instances[pos];
            let (grid, taken) = (self.grid_of(&inst.monitor), self.taken(&inst.monitor, Some(id)));
            let here = grid.fits(inst.col, inst.row, &inst.size) && inst.cells().is_disjoint(&taken);
            let spot = if here {
                Some((inst.col, inst.row))
            } else {
                grid.free_near(inst.col, inst.row, &inst.size, &taken)
            };
            match spot {
                None => {
                    log(format!("{id}: no room for {}, size unchanged", inst.size));
                    self.instances[pos].size = old_size;
                }
                Some(spot) => (self.instances[pos].col, self.instances[pos].row) = spot,
            }
        }
        Some(self.instances[pos].clone())
    }

    /// Snaps a widget to the free spot nearest to (col, row) of `monitor` (its own by default).
    /// Returns the cell, or None; the instance's monitor is updated.
    pub fn move_to(&mut self, id: &str, col: i32, row: i32, monitor: Option<&str>) -> Option<Cell> {
        let inst = self.get(id)?;
        let monitor = self.known(monitor, &inst.monitor).to_string();
        let spot = self.grid_of(&monitor).free_near(col, row, &inst.size, &self.taken(&monitor, Some(id)))?;
        let inst = self.get_mut(id)?;
        (inst.monitor, inst.col, inst.row) = (monitor, spot.0, spot.1);
        Some(spot)
    }

    /// Packs every widget onto the grid of its monitor again, outer columns first. Returns the ids of moved
    /// instances.
    pub fn arrange(&mut self) -> Vec<String> {
        let mut moved = Vec::new();
        for (monitor, grid) in &self.grids {
            let mut taken: HashSet<Cell> = HashSet::new();
            let half = grid.cols / 2;
            let mut order: Vec<usize> = (0..self.instances.len()).filter(|&i| self.instances[i].monitor == *monitor).collect();
            order.sort_by_key(|&i| {
                let inst = &self.instances[i];
                (inst.col > half, inst.row, inst.col)
            });
            for i in order {
                let inst = &mut self.instances[i];
                let current = (inst.col, inst.row);
                let spot = grid.first_free(&inst.size, &taken).unwrap_or(current);
                if spot != current {
                    moved.push(inst.id.clone());
                }
                (inst.col, inst.row) = spot;
                taken.extend(inst.cells());
            }
        }
        moved
    }

    /// The screens or the grid settings changed. A widget stays on its monitor and where it was on the screen
    /// (another widget size means another cell size: a widget at the right or bottom edge stays at that edge,
    /// the others keep their distance from the top-left corner); if that cell is taken it goes to the nearest
    /// free one. A widget whose monitor is gone moves to the first monitor.
    pub fn regrid(&mut self, grids: Grids) {
        assert!(!grids.is_empty(), "a layout needs at least one grid");
        let old = std::mem::replace(&mut self.grids, grids);
        let mut instances = std::mem::take(&mut self.instances);
        let mut order: Vec<usize> = (0..instances.len()).collect();
        order.sort_by_key(|&i| (instances[i].row, instances[i].col));
        let mut taken = Taken::new();
        for i in order {
            let inst = &mut instances[i];
            let before = old.iter().find(|(id, _)| *id == inst.monitor).map(|(_, g)| g);
            if let (Some(before), Some(after)) = (before, self.find_grid(&inst.monitor)) {
                (inst.col, inst.row) = rescale(before, after, inst);
            }
            if !self.fit(inst, &mut taken, true) {
                // nowhere to go: stay in the layout on top of others rather than be deleted from layout.json
                // by a screen that was only too small for a moment
                log(format!("{}: no room left on the grid", inst.id));
                (inst.monitor, inst.col, inst.row) = (self.home().to_string(), 0, 0);
            }
        }
        self.instances = instances;
    }

    /// New or edited widget folders. Instances of a type that is gone stay in layout.json
    /// (a typo in widget.json must not delete them), the service just does not run them.
    pub fn reload_types(&mut self, types: Types) {
        self.types = types;
    }
}

/// The cell of a widget on `after` that is where it was on `before` (the same cell if the cells did not
/// change size).
fn rescale(before: &Grid, after: &Grid, inst: &Instance) -> Cell {
    if before.pitch == after.pitch {
        return (inst.col, inst.row);
    }
    let (width, height) = cells_of(&inst.size);
    let moved = |v: i32| round_half_even(f64::from(v) * f64::from(before.pitch) / f64::from(after.pitch));
    let col = if inst.col + width >= before.cols {
        after.cols - width
    } else {
        moved(inst.col)
    };
    let row = if inst.row + height >= before.rows {
        after.rows - height
    } else {
        moved(inst.row)
    };
    (col.max(0), row.max(0))
}

fn read_json(path: &std::path::Path) -> Option<Value> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

/// The instances stored in layout.json, for programs that do not own a `Layout` (the CLI, the gallery).
pub fn read_instances() -> Vec<Instance> {
    let Some(data) = read_json(&paths::layout()) else { return Vec::new() };
    data.get("instances")
        .and_then(Value::as_array)
        .map(|list| list.iter().filter_map(|v| serde_json::from_value(v.clone()).ok()).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::catalog::{OptionDef, WidgetType};
    use std::collections::BTreeMap;
    use std::sync::Arc;

    fn types() -> Types {
        let mut map = BTreeMap::new();
        for (id, sizes) in [("clock", vec!["small", "medium"]), ("weather", vec!["medium", "small", "large"])] {
            map.insert(
                id.to_string(),
                WidgetType {
                    id: id.into(),
                    dir: ".".into(),
                    name: json!(id),
                    description: json!(""),
                    category: "other".into(),
                    sizes: sizes.into_iter().map(String::from).collect(),
                    interval: 5.0,
                    fast_if: String::new(),
                    style: "glass".into(),
                    accent: "auto".into(),
                    color_accent: "indigo".into(),
                    options: vec![OptionDef {
                        key: "city".into(),
                        kind: "text".into(),
                        default: json!("Kyiv"),
                        label: json!("City"),
                        hint: json!(""),
                        choices: vec![],
                        limit: 0,
                        min: 0.0,
                        max: 100.0,
                        step: 1.0,
                    }],
                    uses: vec![],
                    platforms: vec![],
                    author: String::new(),
                    version: String::new(),
                    user: false,
                },
            );
        }
        Arc::new(map)
    }

    fn layout() -> Layout {
        Layout::new(one_grid(Grid::new(1920, 1080, 1.0, 16, 24, 44, 88)), types(), Settings::default())
    }

    #[test]
    fn add_remove_and_unique_ids() {
        let mut l = layout();
        let a = l.add("clock", None).unwrap();
        let b = l.add("clock", None).unwrap();
        assert_eq!((a.id.as_str(), b.id.as_str()), ("clock", "clock-2"));
        assert_ne!((a.col, a.row), (b.col, b.row));
        assert!(l.remove("clock").is_some());
        assert_eq!(l.new_id("clock"), "clock");
        assert!(l.add("nothing", None).is_none());
    }

    #[test]
    fn configure_validates_and_resizes() {
        let mut l = layout();
        l.add("weather", None).unwrap();
        let inst = l
            .configure(
                "weather",
                &json!({"size": "large", "style": "neon", "options": {"city": "Lviv", "nope": 1}}),
            )
            .unwrap();
        assert_eq!((inst.size.as_str(), inst.style.as_str()), ("large", "neon"));
        assert_eq!(inst.options.get("city"), Some(&json!("Lviv")));
        assert!(!inst.options.contains_key("nope"));
        let inst = l.configure("weather", &json!({"size": "huge", "style": "bogus"})).unwrap();
        assert_eq!((inst.size.as_str(), inst.style.as_str()), ("large", "neon"));
    }

    #[test]
    fn move_snaps_to_a_free_cell_and_arrange_packs() {
        let mut l = layout();
        let a = l.add("clock", None).unwrap();
        l.add("clock", None).unwrap();
        let spot = l.move_to(&a.id, 0, 1, None).unwrap();
        assert_ne!(spot, (l.get("clock-2").unwrap().col, l.get("clock-2").unwrap().row));
        l.move_to("clock", 5, 3, None).unwrap();
        l.arrange();
        let mut cells: Vec<_> = l.instances.iter().map(|i| (i.col, i.row)).collect();
        cells.sort();
        assert_eq!(cells, vec![(0, 0), (0, 1)]);
    }

    #[test]
    fn regrid_keeps_everything_on_a_smaller_screen() {
        let mut l = layout();
        for _ in 0..4 {
            l.add("weather", None).unwrap();
        }
        l.regrid(one_grid(Grid::new(800, 600, 1.0, 16, 24, 44, 88)));
        let mut seen = HashSet::new();
        for i in &l.instances {
            assert!(l.grid().fits(i.col, i.row, &i.size));
            assert!(seen.is_disjoint(&i.cells()));
            seen.extend(i.cells());
        }
    }

    fn two_monitors() -> Layout {
        let grid = || Grid::new(1920, 1080, 1.0, 16, 24, 44, 88);
        Layout::new(vec![("A".into(), grid()), ("B".into(), grid())], types(), Settings::default())
    }

    #[test]
    fn every_monitor_has_its_own_cells() {
        let mut l = two_monitors();
        let a = l.add("clock", None).unwrap();
        let b = l.add("clock", Some("B")).unwrap();
        assert_eq!((a.monitor.as_str(), b.monitor.as_str()), ("A", "B"));
        assert_eq!((a.col, a.row), (b.col, b.row), "the same cell is free on the other monitor");
        assert!(l.move_to(&a.id, b.col, b.row, Some("B")).is_some());
        assert_eq!(l.get(&a.id).unwrap().monitor, "B");
        assert_ne!((l.get(&a.id).unwrap().col, l.get(&a.id).unwrap().row), (b.col, b.row));
        let moved = l.configure(&a.id, &json!({"monitor": "A"})).unwrap();
        assert_eq!(moved.monitor, "A");
        assert_eq!(l.configure(&a.id, &json!({"monitor": "nowhere"})).unwrap().monitor, "A");
    }

    #[test]
    fn an_unplugged_monitor_hands_its_widgets_to_the_first_one() {
        let mut l = two_monitors();
        l.add("clock", Some("A")).unwrap();
        l.add("clock", Some("B")).unwrap();
        l.regrid(vec![("A".into(), l.grid().clone())]);
        assert!(l.instances.iter().all(|i| i.monitor == "A"));
        assert_ne!((l.instances[0].col, l.instances[0].row), (l.instances[1].col, l.instances[1].row));
    }

    #[test]
    fn a_new_widget_size_keeps_widgets_where_they_are_on_the_screen() {
        let grid = |scale| one_grid(Grid::new(1920, 1080, scale, 16, 24, 44, 88));
        let mut l = Layout::new(grid(1.0), types(), Settings::default());
        l.add("clock", None).unwrap();
        l.add("clock", None).unwrap(); // second widget, left edge
        let right = l.grid().cols - 1;
        l.move_to("clock-2", right, 0, None).unwrap();
        l.move_to("clock", 4, 2, None).unwrap();
        l.regrid(grid(0.5));
        let at = |id| (l.get(id).unwrap().col, l.get(id).unwrap().row);
        assert_eq!(at("clock-2"), (l.grid().cols - 1, 0), "stays at the right edge");
        assert_eq!(at("clock"), (7, 4), "keeps its distance from the top-left corner");
    }
}
