//! The controls of one device: their look, their sizes and their rows.

use eframe::egui::{self, Id, Response, RichText, Ui};
use sounder_dsp::ParamInfo;
use sounder_ui::knob::{KNOB_CELL, KnobStyle};

use super::cell::{CELL_GAP, cell_size};
use super::sections::{Section, envelopes};
use super::step_text::step_span;
use super::{Knobs, Look, ParamTarget};
use crate::controller::{Controller, LearnTarget};
use crate::gui::actions::Action;
use crate::gui::info::Hint;

/// The size of an envelope graph in points.
const ENVELOPE_SIZE: [f32; 2] = [120.0, 36.0];

/// Show more items in the right-click menu of a control: the menu, the
/// parameter index and the actions.
pub type ExtraMenu<'a> = &'a dyn Fn(&mut Ui, usize, &mut Vec<Action>);

/// Gives the reason why the parameter with this index has no effect now, or `None`.
pub type Reasons<'a> = &'a dyn Fn(usize) -> Option<&'static str>;

impl<'a, L, A> Knobs<'a, L, A>
where
    L: Fn(usize) -> Option<LearnTarget>,
    A: Fn(usize, f32) -> Action,
{
    /// Make the controls of a device with all its `values` (one for each parameter).
    pub fn new(
        controller: &'a Controller,
        id_salt: Id,
        infos: &'a [ParamInfo],
        values: &'a [f32],
        target: &'a ParamTarget<L, A>,
    ) -> Self {
        Self {
            controller,
            id_salt,
            infos,
            values,
            target,
            extra_menu: None,
            reasons: None,
            kit: None,
            names: None,
            look: Look::default(),
        }
    }

    /// Paint the knobs in the style of `skin` and scale the knob cells by
    /// its density (no change for `None`).
    pub fn with_skin(mut self, skin: Option<&crate::gui::synth_skin::SynthSkin>) -> Self {
        if let Some(skin) = skin {
            self.look = Look {
                style: skin.knob,
                scale: skin.density,
                narrow_steps: skin.tabs == crate::gui::synth_skin::Tabs::None,
                switches: skin.home == Some(crate::gui::synth_skin::Hero::OnePage),
                bare: false,
            };
        }
        self
    }

    /// Give the same knobs in the knob `style` with knob cells of `scale`
    /// (the hero knobs of a synth page).
    pub fn styled(&self, style: KnobStyle, scale: f32) -> Self {
        Self {
            controller: self.controller,
            id_salt: self.id_salt,
            infos: self.infos,
            values: self.values,
            target: self.target,
            extra_menu: self.extra_menu,
            reasons: self.reasons,
            kit: self.kit,
            names: self.names,
            look: Look {
                style,
                scale,
                ..self.look
            },
        }
    }

    /// Dim the controls that have no effect now. They still work, so a person
    /// can set them before, and their tooltip tells the reason.
    pub fn with_reasons(mut self, reasons: Reasons<'a>) -> Self {
        self.reasons = Some(reasons);
        self
    }

    /// Give the same controls with step menus without their names, one text
    /// row high (for a header row).
    pub fn bare(&self) -> Self {
        let mut bare = self.styled(self.look.style, self.look.scale);
        bare.look.bare = true;
        bare
    }

    /// Give the size of the cell of parameter `index`.
    pub fn size(&self, ui: &Ui, index: usize) -> egui::Vec2 {
        let steps = self.infos.get(index).is_some_and(|i| !i.steps.is_empty());
        if !steps {
            return KNOB_CELL * self.look.scale;
        }
        let mut size = cell_size(self.span(ui, index), self.look.scale);
        if self.look.bare {
            size.y = ui.spacing().interact_size.y;
        }
        size
    }

    /// Give the scale of the knob cells (1.0: [`KNOB_CELL`]).
    pub fn scale(&self) -> f32 {
        self.look.scale
    }

    /// Give the number of knob columns of parameter `index` (see [`step_span`]).
    pub fn span(&self, ui: &Ui, index: usize) -> usize {
        match self.infos.get(index) {
            Some(info) if !self.look.narrow_steps => step_span(ui, info, self.look.scale),
            _ => 1,
        }
    }

    /// Give the value of parameter `index` (0 for a parameter that does not exist).
    pub fn value(&self, index: usize) -> f32 {
        self.values.get(index).copied().unwrap_or_default()
    }

    /// Give the knob position (0 to 1) of parameter `index` (0 for a
    /// parameter that does not exist).
    pub fn position(&self, index: usize) -> f32 {
        self.infos
            .get(index)
            .map_or(0.0, |info| info.to_normalized(self.value(index)))
    }

    /// Show `names` (one for each parameter, from the first) instead of the parameter names.
    pub fn with_names(mut self, names: &'a [String]) -> Self {
        self.names = Some(names);
        self
    }

    /// Show the rings of the Mod kit routes on the knobs, take the dropped
    /// and the armed sources of the rail and add the rings to the right-click menus.
    pub fn with_kit(mut self, kit: Option<&'a crate::gui::mod_kit::KitView<'a>>) -> Self {
        self.kit = kit;
        self
    }

    /// Add the items of `menu` to the right-click menu of each control.
    pub fn with_menu(mut self, menu: ExtraMenu<'a>) -> Self {
        self.extra_menu = Some(menu);
        self
    }

    /// Show the envelope graph with handles of the attack, decay, sustain and
    /// release parameters `stages`. A parameter `<name> curve` next to the
    /// attack parameter `<name> attack` gets the curve drag. Give the
    /// response of the graph and the curve value (`None` without a curve).
    pub fn envelope(
        &self,
        ui: &mut Ui,
        size: egui::Vec2,
        stages: [usize; 4],
        actions: &mut Vec<Action>,
    ) -> (Response, Option<f32>) {
        let positions = stages.map(|i| self.infos[i].to_normalized(self.values[i]));
        let attack = self.infos[stages[0]].name;
        let curve = attack
            .strip_suffix("attack")
            .or_else(|| attack.strip_suffix("Attack"))
            .and_then(|prefix| {
                self.infos
                    .iter()
                    .position(|p| p.name.eq_ignore_ascii_case(&format!("{prefix}curve")))
            });
        let curve_value = curve.map(|i| self.values[i]);
        let (response, edit) =
            sounder_ui::graphs::envelope_editor(ui, size, positions, curve_value);
        let response = response.hint(if curve.is_some() {
            "Drag the points: the peak for the attack, the corner for the decay and the sustain, \
             the end for the release. Drag up or down inside the shape for the curve."
        } else {
            "Drag the points: the peak for the attack, the corner for the decay and the sustain, \
             the end for the release."
        });
        match edit {
            Some(sounder_ui::graphs::EnvelopeEdit::Stage(stage, position)) => {
                let index = stages[stage];
                actions.push((self.target.action)(
                    index,
                    self.infos[index].from_normalized(position),
                ));
            }
            Some(sounder_ui::graphs::EnvelopeEdit::Curve(value)) => {
                if let Some(index) = curve {
                    actions.push((self.target.action)(index, value));
                }
            }
            None => {}
        }
        (response, curve_value)
    }

    /// Show one section: the header (if `header`) and a grid of knobs in `columns` columns.
    pub(super) fn section(
        &self,
        ui: &mut Ui,
        section: &Section,
        columns: usize,
        header: bool,
        actions: &mut Vec<Action>,
    ) {
        ui.vertical(|ui| {
            if header && !section.name.is_empty() {
                ui.label(RichText::new(section.name).small().strong());
            }
            for stages in envelopes(self.infos, &section.params) {
                self.envelope(
                    ui,
                    egui::vec2(ENVELOPE_SIZE[0], ENVELOPE_SIZE[1]),
                    stages,
                    actions,
                );
            }
            self.rows(ui, &section.params, columns, 8.0, |ui, index| {
                self.control(ui, index, section.name, actions);
            });
        });
    }

    /// Show the controls `params` in rows of `columns` knob columns, `gap`
    /// points apart. `show` shows one control. A wide step menu takes more
    /// columns (see [`step_span`]): the rows get more columns, so that the
    /// number of rows stays the same.
    pub fn rows(
        &self,
        ui: &mut Ui,
        params: &[usize],
        columns: usize,
        gap: f32,
        mut show: impl FnMut(&mut Ui, usize),
    ) {
        let span = |ui: &Ui, index: usize| self.span(ui, index);
        let rows = params.len().div_ceil(columns.max(1)).max(1);
        let spans: usize = params.iter().map(|&index| span(ui, index)).sum();
        let columns = spans.div_ceil(rows).max(columns).max(1);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = gap;
            let mut rest = params;
            while !rest.is_empty() {
                let mut used = 0;
                let count = rest
                    .iter()
                    .take_while(|&&index| {
                        used += span(ui, index).min(columns);
                        used <= columns
                    })
                    .count()
                    .max(1);
                let (row, next) = rest.split_at(count);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = CELL_GAP;
                    for &index in row {
                        show(ui, index);
                    }
                });
                rest = next;
            }
        });
    }
}
