//! The panel of a patch: the face of the instrument or effect.
//!
//! A panel is a grid of [`COLUMNS`] × [`ROWS`] cells. Each [`PanelItem`]
//! takes a rectangle of cells: a knob, a slider or a button of one of the 16
//! device parameters, a display of a module output (its value or its wave),
//! or a text. The window shows the panel in the device panel. A patch
//! without items shows a knob for each knob module (see [`auto_panel`]).

use serde::{Deserialize, Serialize};

use crate::library::{KNOBS, ModuleKind};
use crate::model::{EditError, Graph, ModuleId, Patch};

/// The number of columns of the panel grid.
pub const COLUMNS: u8 = 24;

/// The number of rows of the panel grid.
pub const ROWS: u8 = 8;

/// The largest number of items on a panel.
pub const MAX_ITEMS: usize = 64;

/// The largest number of displays (values and scopes) on a panel.
pub const MAX_DISPLAYS: usize = crate::probe::MAX_PROBES;

/// What a panel item is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Control {
    /// A round knob of a device parameter.
    Knob,
    /// A vertical slider of a device parameter.
    Slider,
    /// A button of a device parameter: off is 0, on is 1.
    Button,
    /// The value of a module output, as a number.
    Value,
    /// The wave of a module output.
    Scope,
    /// A text.
    Label,
}

impl Control {
    /// All controls, in the order of the menus.
    pub const ALL: [Self; 6] = [
        Self::Knob,
        Self::Slider,
        Self::Button,
        Self::Value,
        Self::Scope,
        Self::Label,
    ];

    /// The lower-case name for commands.
    pub fn label(self) -> &'static str {
        match self {
            Self::Knob => "knob",
            Self::Slider => "slider",
            Self::Button => "button",
            Self::Value => "value",
            Self::Scope => "scope",
            Self::Label => "label",
        }
    }

    /// Read a lower-case name (see [`Self::label`]).
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|c| c.label().eq_ignore_ascii_case(text))
    }

    /// The name for people.
    pub fn name(self) -> &'static str {
        match self {
            Self::Knob => "Knob",
            Self::Slider => "Slider",
            Self::Button => "Button",
            Self::Value => "Value display",
            Self::Scope => "Scope",
            Self::Label => "Text",
        }
    }

    /// Tell if the item shows a module output.
    pub fn is_display(self) -> bool {
        matches!(self, Self::Value | Self::Scope)
    }

    /// Tell if the item changes a device parameter.
    pub fn is_parameter(self) -> bool {
        matches!(self, Self::Knob | Self::Slider | Self::Button)
    }

    /// The size of a new item in cells: columns and rows.
    pub fn default_size(self) -> (u8, u8) {
        match self {
            Self::Knob => (3, 3),
            Self::Slider => (2, 4),
            Self::Button => (3, 1),
            Self::Value => (5, 1),
            Self::Scope => (6, 3),
            Self::Label => (4, 1),
        }
    }
}

/// A module output that a display shows.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Source {
    /// The module path in the patch, for example `5` or `5/2`.
    pub module: String,
    /// The output port, from 0.
    pub output: u8,
}

/// One item of a panel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PanelItem {
    /// What the item is.
    pub control: Control,
    /// The device parameter of a knob, a slider or a button, from 0.
    #[serde(default)]
    pub knob: u8,
    /// The module output of a display.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Source>,
    /// The text of a label, or the name of a control. Empty: the knob name
    /// of the patch or the module name.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    /// The top left cell: column and row from 0.
    pub cell: (u8, u8),
    /// The size in cells: columns and rows, at least 1.
    pub size: (u8, u8),
}

impl PanelItem {
    /// Make an item of `control` at the top left cell.
    pub fn new(control: Control) -> Self {
        Self {
            control,
            knob: 0,
            source: None,
            text: String::new(),
            cell: (0, 0),
            size: control.default_size(),
        }
    }

    /// Tell if the item covers cell `(column, row)`.
    pub fn covers(&self, column: u8, row: u8) -> bool {
        (self.cell.0..self.cell.0 + self.size.0).contains(&column)
            && (self.cell.1..self.cell.1 + self.size.1).contains(&row)
    }

    /// Tell if the item and `other` share a cell.
    pub fn overlaps(&self, other: &PanelItem) -> bool {
        self.cell.0 < other.cell.0 + other.size.0
            && other.cell.0 < self.cell.0 + self.size.0
            && self.cell.1 < other.cell.1 + other.size.1
            && other.cell.1 < self.cell.1 + self.size.1
    }

    /// Give the item with its size and its cell in the grid.
    fn clamped(mut self) -> Self {
        self.size.0 = self.size.0.clamp(1, COLUMNS);
        self.size.1 = self.size.1.clamp(1, ROWS);
        self.cell.0 = self.cell.0.min(COLUMNS - self.size.0);
        self.cell.1 = self.cell.1.min(ROWS - self.size.1);
        self.knob = self.knob.min(KNOBS as u8 - 1);
        self
    }
}

/// Give the first free place for an item of `size` among `items` (row by
/// row), or `None` if the grid is full.
pub fn free_cell(items: &[PanelItem], size: (u8, u8)) -> Option<(u8, u8)> {
    let size = (size.0.clamp(1, COLUMNS), size.1.clamp(1, ROWS));
    (0..=ROWS - size.1).find_map(|row| {
        (0..=COLUMNS - size.0)
            .find(|column| {
                let probe = PanelItem {
                    cell: (*column, row),
                    size,
                    ..PanelItem::new(Control::Label)
                };
                !items.iter().any(|item| item.overlaps(&probe))
            })
            .map(|column| (column, row))
    })
}

/// Give the panel that a patch without items shows: a knob for each panel
/// knob that a knob module uses, in a row.
pub fn auto_panel(patch: &Patch) -> Vec<PanelItem> {
    let used = used_knobs(patch);
    let mut items = Vec::new();
    for (index, _) in used.iter().enumerate().filter(|(_, used)| **used) {
        let mut item = PanelItem::new(Control::Knob);
        item.knob = index as u8;
        match free_cell(&items, item.size) {
            Some(cell) => item.cell = cell,
            None => break,
        }
        items.push(item);
    }
    items
}

/// Give the panel knobs that the knob modules of a patch and its sub-patches use.
pub fn used_knobs(patch: &Patch) -> [bool; KNOBS] {
    let mut used = [false; KNOBS];
    mark_knobs(&patch.graph, &mut used);
    used
}

/// Mark the knobs that the knob modules of `graph` and its sub-patches use.
fn mark_knobs(graph: &Graph, used: &mut [bool; KNOBS]) {
    for module in &graph.modules {
        if module.kind == ModuleKind::Knob {
            used[module.knob()] = true;
        }
        if let Some(sub) = &module.sub {
            mark_knobs(sub, used);
        }
    }
}

impl Patch {
    /// Add a panel item at the first free place, or at `cell` if it is given,
    /// and give its index.
    ///
    /// # Errors
    ///
    /// Gives an error if the panel is full, the place is taken, a display has
    /// no module output or the panel has [`MAX_DISPLAYS`] displays.
    pub fn add_panel_item(
        &mut self,
        item: PanelItem,
        cell: Option<(u8, u8)>,
    ) -> Result<usize, EditError> {
        if self.panel.len() >= MAX_ITEMS {
            return Err(EditError::Invalid(format!(
                "A panel has at most {MAX_ITEMS} items."
            )));
        }
        if item.control.is_display() {
            let source = item
                .source
                .as_ref()
                .ok_or_else(|| EditError::Invalid("A display needs a module output.".into()))?;
            self.check_source(source)?;
            let displays = self.panel.iter().filter(|i| i.control.is_display()).count();
            if displays >= MAX_DISPLAYS {
                return Err(EditError::Invalid(format!(
                    "A panel has at most {MAX_DISPLAYS} displays."
                )));
            }
        }
        let mut item = item.clamped();
        item.cell = match cell {
            Some(cell) => cell,
            None => free_cell(&self.panel, item.size)
                .ok_or_else(|| EditError::Invalid("The panel has no free place.".into()))?,
        };
        let item = item.clamped();
        if self.panel.iter().any(|other| other.overlaps(&item)) {
            return Err(EditError::Invalid(
                "Another item is at this place of the panel.".into(),
            ));
        }
        self.panel.push(item);
        Ok(self.panel.len() - 1)
    }

    /// Move panel item `index` to `cell` and give it `size`. The item stays in the grid.
    ///
    /// # Errors
    ///
    /// Gives an error if the item does not exist or another item is at the new place.
    pub fn place_panel_item(
        &mut self,
        index: usize,
        cell: (u8, u8),
        size: (u8, u8),
    ) -> Result<(), EditError> {
        let item = self
            .panel
            .get(index)
            .ok_or_else(|| EditError::Invalid(format!("The panel has no item {}.", index + 1)))?;
        let moved = PanelItem {
            cell,
            size,
            ..item.clone()
        }
        .clamped();
        let taken = self
            .panel
            .iter()
            .enumerate()
            .any(|(other, item)| other != index && item.overlaps(&moved));
        if taken {
            return Err(EditError::Invalid(
                "Another item is at this place of the panel.".into(),
            ));
        }
        self.panel[index] = moved;
        Ok(())
    }

    /// Remove panel item `index`.
    ///
    /// # Errors
    ///
    /// Gives an error if the item does not exist.
    pub fn remove_panel_item(&mut self, index: usize) -> Result<(), EditError> {
        if index >= self.panel.len() {
            return Err(EditError::Invalid(format!(
                "The panel has no item {}.",
                index + 1
            )));
        }
        self.panel.remove(index);
        Ok(())
    }

    /// Check that a display source is an output of a module of the patch.
    fn check_source(&self, source: &Source) -> Result<(), EditError> {
        let mut path = crate::model::parse_path(&source.module)?;
        let id: ModuleId = path
            .pop()
            .ok_or_else(|| EditError::NoModule(source.module.clone()))?;
        let module = self
            .graph
            .graph_at(&path)
            .and_then(|graph| graph.module(id))
            .ok_or_else(|| EditError::NoModule(source.module.clone()))?;
        if usize::from(source.output) >= module.outputs().len() {
            return Err(EditError::NoPort {
                module: source.module.clone(),
                what: "output",
                name: (source.output + 1).to_string(),
            });
        }
        Ok(())
    }

    /// Give the module outputs of the displays of the panel, in order. The
    /// engine sends their values to the window (see [`crate::probe`]).
    pub fn display_sources(&self) -> Vec<Source> {
        self.panel
            .iter()
            .filter(|item| item.control.is_display())
            .filter_map(|item| item.source.clone())
            .take(MAX_DISPLAYS)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::PatchKind;

    #[test]
    fn items_take_free_places_and_do_not_overlap() {
        let mut patch = crate::factory::init_instrument();
        patch.panel.clear();
        let first = patch
            .add_panel_item(PanelItem::new(Control::Knob), None)
            .unwrap();
        let second = patch
            .add_panel_item(PanelItem::new(Control::Knob), None)
            .unwrap();
        assert_eq!(patch.panel[first].cell, (0, 0));
        assert_eq!(patch.panel[second].cell, (3, 0));
        assert!(patch.place_panel_item(second, (1, 1), (3, 3)).is_err());
        patch.place_panel_item(second, (30, 30), (3, 3)).unwrap();
        assert_eq!(patch.panel[second].cell, (COLUMNS - 3, ROWS - 3));
        assert!(
            patch
                .add_panel_item(PanelItem::new(Control::Label), Some((0, 0)))
                .is_err()
        );
        // A display needs an output of a module of the patch.
        let mut scope = PanelItem::new(Control::Scope);
        assert!(patch.add_panel_item(scope.clone(), None).is_err());
        scope.source = Some(Source {
            module: "2".into(),
            output: 0,
        });
        patch.add_panel_item(scope.clone(), None).unwrap();
        scope.source = Some(Source {
            module: "2".into(),
            output: 5,
        });
        assert!(patch.add_panel_item(scope, None).is_err());
        assert_eq!(patch.display_sources().len(), 1);
        patch.remove_panel_item(0).unwrap();
        assert!(patch.remove_panel_item(9).is_err());
    }

    #[test]
    fn the_auto_panel_has_a_knob_for_each_knob_module() {
        let patch = crate::factory::subtractive();
        let auto = auto_panel(&patch);
        assert_eq!(auto.len(), 4);
        assert!(auto.iter().all(|i| i.control == Control::Knob));
        assert!(auto_panel(&Patch::new(PatchKind::Effect, "x")).is_empty());
    }
}
