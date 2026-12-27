//! The parameter controls of the device panel.
//!
//! Each parameter is a knob (see [`sounder_ui::knob`]): drag up or down to
//! change the value, Shift + drag for fine steps, double-click to set the
//! default value. A single click opens a text field to type a value with its
//! unit. A stepped parameter is a menu. The right-click menu of each control
//! has the value, reset, favorite and MIDI learn items. A parameter that has
//! no effect now (for example the delay time while the delay follows the
//! tempo) is gray. A knob that a modulator moves shows a ring in the color of
//! the modulator, and in the map mode of a modulator a click on a control
//! makes it a target (see [`super::modulators`]). The rings and the card of
//! the modulations of a knob are in [`super::mod_card`].
//!
//! The knobs of a device are in sections, side by side. A built-in device has
//! a hand-made layout (see [`super::layouts`]). A plugin has the sections of
//! its parameter groups ([`ParamInfo::group`]). A plugin with many parameters
//! shows one section at a time, with a tab for each section, and its favorite
//! parameters in a row above the tabs.
//!
//! A section with an attack, a decay, a sustain and a release parameter of
//! one envelope shows the envelope shape above its knobs. A drag on the
//! shape changes the parameters (see [`sounder_ui::graphs::envelope_editor`]).

use eframe::egui::{
    self, Align, AtomExt, ComboBox, Id, Key, Layout, Response, RichText, Sense, TextEdit, Ui,
    UiBuilder,
};
use sounder_dsp::{ParamInfo, Unit};
use sounder_engine::DeviceId;
use sounder_model::{MacroTarget, RackOwner};
use sounder_plugin::Owner;
use sounder_ui::knob::{self, KNOB_CELL, KnobStyle, KnobText};
use sounder_ui::wheel;

use super::actions::Action;
use super::layouts::Layout as HandLayout;
use super::{knob_link, mod_card, mod_colors, mod_steps};
use crate::controller::{Controller, LearnTarget};
use crate::gui::info::Hint;

/// The time in seconds after a click before the text field opens. A second
/// click in this time is a double click (reset) instead.
const TYPE_DELAY: f64 = 0.3;

/// The parameter count above which a device with sections shows one section at a time.
const TAB_LIMIT: usize = 24;

/// The most knob rows of a section before it gets more columns. Two rows
/// keep a device box with its preset row and piano strip in the default
/// device panel height (360 points).
const MAX_ROWS: usize = 2;

/// The section count above which a menu replaces the tabs.
const TAB_LIMIT_SECTIONS: usize = 6;

/// The knob rows of the section that a tab shows.
const TAB_ROWS: usize = 2;

/// The most knob columns of a section.
const MAX_COLUMNS: usize = 4;

/// The size of an envelope graph in points.
const ENVELOPE_SIZE: [f32; 2] = [120.0, 36.0];

/// The last words of the four envelope stage names, in stage order.
const STAGES: [&str; 4] = ["attack", "decay", "sustain", "release"];

/// One section of a device: a name for people and the indices of its parameters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    /// The name, or empty for a section without a header.
    pub name: &'static str,
    /// The parameter indices, in the order of the knobs.
    pub params: Vec<usize>,
}

/// The device of a parameter that a macro of a rack can control.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MacroSource {
    /// A device in a rack chain.
    Device(DeviceId),
    /// The instrument of chain `index` of an instrument rack.
    ChainInstrument(usize),
}

impl MacroSource {
    /// Give the macro target of parameter `index`.
    fn target(self, index: usize) -> MacroTarget {
        match self {
            Self::Device(id) => MacroTarget::Device(id, index),
            Self::ChainInstrument(chain) => MacroTarget::ChainInstrument(chain, index),
        }
    }
}

/// The targets of the controls of one device for [`show_device`].
pub struct ParamTarget<L, A> {
    /// Gives the MIDI learn target of parameter `index`, or `None` if the
    /// parameter cannot be learned.
    pub learn: L,
    /// Gives the action that sets parameter `index` to a value.
    pub action: A,
    /// The plugin whose favorites the controls change, or `None` for a
    /// device without favorites (the built-in devices).
    pub favorites_of: Option<Owner>,
    /// The indices of the favorite parameters.
    pub favorites: Vec<usize>,
    /// The rack whose macros can control the parameters, and the device in
    /// it. `None` for a device outside racks.
    pub mapping: Option<(RackOwner, MacroSource)>,
}

/// Show the knobs of a device in sections.
///
/// `layout` is the hand-made layout of a built-in device, or `None` for the
/// sections of the parameter groups. `values` has the current values (a
/// missing value shows the default). `kit` is the Mod kit of a synth with
/// the kit: its rings and chip drops go on the knobs. `skin` is the look of
/// the knobs of a synth (see [`Knobs::with_skin`]).
#[expect(
    clippy::too_many_arguments,
    reason = "the panel needs the parameters, their values, the layout and the targets of one device"
)]
pub fn show_device<L, A>(
    ui: &mut Ui,
    controller: &Controller,
    id_salt: impl std::hash::Hash + std::fmt::Debug + Copy,
    infos: &[ParamInfo],
    values: &[f32],
    layout: Option<HandLayout>,
    target: &ParamTarget<L, A>,
    kit: Option<&super::mod_kit::KitView<'_>>,
    skin: Option<&super::synth_skin::SynthSkin>,
    actions: &mut Vec<Action>,
) where
    L: Fn(usize) -> Option<LearnTarget>,
    A: Fn(usize, f32) -> Action,
{
    let all: Vec<f32> = (0..infos.len())
        .map(|index| values.get(index).copied().unwrap_or(infos[index].default))
        .collect();
    let knobs = Knobs::new(controller, Id::unique(id_salt), infos, &all, target)
        .with_kit(kit)
        .with_skin(skin);
    let sections = sections(infos, layout);
    if !target.favorites.is_empty() {
        let favorites = Section {
            name: "Favorites",
            params: target.favorites.clone(),
        };
        ui.horizontal_top(|ui| {
            knobs.section(ui, &favorites, target.favorites.len(), true, actions);
        });
        // No separator: a horizontal line takes all the width of the chain.
        ui.add_space(6.0);
    }
    if infos.len() > TAB_LIMIT && sections.len() > 1 {
        let tab_id = ui.scope_id().with((id_salt, "tab"));
        let mut tab = ui.data(|d| d.get_temp::<usize>(tab_id)).unwrap_or(0);
        tab = tab.min(sections.len() - 1);
        if let Some(index) = knob_link::wanted_index(ui.ctx(), infos.len(), &target.learn)
            && let Some(wanted) = sections.iter().position(|s| s.params.contains(&index))
        {
            tab = wanted;
        }
        let name = |n: usize| {
            let name = sections[n].name;
            if name.is_empty() { "Other" } else { name }
        };
        ui.horizontal(|ui| {
            if sections.len() <= TAB_LIMIT_SECTIONS {
                for n in 0..sections.len() {
                    ui.selectable_value(&mut tab, n, name(n));
                }
            } else {
                // Many sections: a menu keeps the box narrow.
                ui.label("Section");
                ComboBox::from_id_salt(tab_id)
                    .selected_text(name(tab))
                    .show_ui(ui, |ui| {
                        for n in 0..sections.len() {
                            ui.selectable_value(&mut tab, n, name(n));
                        }
                    });
                if ui.small_button("◀").hint("Previous section").clicked() {
                    tab = tab.checked_sub(1).unwrap_or(sections.len() - 1);
                }
                if ui.small_button("▶").hint("Next section").clicked() {
                    tab = (tab + 1) % sections.len();
                }
            }
        });
        ui.data_mut(|d| d.insert_temp(tab_id, tab));
        // The tab names the section: no header. Two rows keep the box low.
        let section = &sections[tab];
        let columns = section.params.len().div_ceil(TAB_ROWS).max(MAX_COLUMNS);
        ui.horizontal_top(|ui| knobs.section(ui, section, columns, false, actions));
    } else {
        sounder_ui::widgets::parts_row(ui, |ui, lines| {
            for (n, section) in sections.iter().enumerate() {
                if n > 0 {
                    lines.next(ui);
                }
                let columns = section
                    .params
                    .len()
                    .div_ceil(MAX_ROWS)
                    .clamp(1, MAX_COLUMNS);
                knobs.section(ui, section, columns, true, actions);
            }
        });
    }
}

/// Give the parameters that a collapsed box shows: the favorites, else the
/// parameters of `names` that exist, else the first parameters. At most
/// [`super::layouts::MAIN_PARAMS`].
pub fn main_indices(infos: &[ParamInfo], names: &[&str], favorites: &[usize]) -> Vec<usize> {
    let max = super::layouts::MAIN_PARAMS;
    let mut list: Vec<usize> = favorites
        .iter()
        .copied()
        .filter(|i| *i < infos.len())
        .collect();
    if list.is_empty() {
        list = names
            .iter()
            .filter_map(|name| infos.iter().position(|info| info.name == *name))
            .collect();
    }
    if list.is_empty() {
        list = (0..infos.len()).collect();
    }
    list.truncate(max);
    list
}

/// Show one row of knobs: the main parameters of a collapsed box (see
/// [`main_indices`]). The other arguments are the same as for [`show_device`].
#[expect(
    clippy::too_many_arguments,
    reason = "the row needs the parameters, their values, the names and the targets of one device"
)]
pub fn show_main<L, A>(
    ui: &mut Ui,
    controller: &Controller,
    id_salt: impl std::hash::Hash + std::fmt::Debug + Copy,
    infos: &[ParamInfo],
    values: &[f32],
    names: &[&str],
    target: &ParamTarget<L, A>,
    actions: &mut Vec<Action>,
) where
    L: Fn(usize) -> Option<LearnTarget>,
    A: Fn(usize, f32) -> Action,
{
    let params = main_indices(infos, names, &target.favorites);
    if params.is_empty() {
        return;
    }
    let all: Vec<f32> = (0..infos.len())
        .map(|index| values.get(index).copied().unwrap_or(infos[index].default))
        .collect();
    let knobs = Knobs::new(
        controller,
        Id::unique((id_salt, "main")),
        infos,
        &all,
        target,
    );
    let section = Section { name: "", params };
    ui.horizontal_top(|ui| {
        knobs.section(ui, &section, section.params.len(), false, actions);
    });
}

/// Give the sections of a device: the hand-made layout, or the runs of the
/// same parameter group. A parameter that the layout does not name goes to
/// a last section "More".
pub fn sections(infos: &[ParamInfo], layout: Option<HandLayout>) -> Vec<Section> {
    let Some(layout) = layout else {
        let mut list: Vec<Section> = Vec::new();
        for (index, info) in infos.iter().enumerate() {
            match list.last_mut() {
                Some(section) if section.name == info.group => section.params.push(index),
                _ => list.push(Section {
                    name: info.group,
                    params: vec![index],
                }),
            }
        }
        return list;
    };
    let mut used = vec![false; infos.len()];
    let mut list: Vec<Section> = layout
        .iter()
        .map(|(name, params)| Section {
            name,
            params: params
                .iter()
                .filter_map(|param| infos.iter().position(|info| info.name == *param))
                .inspect(|index| used[*index] = true)
                .collect(),
        })
        .filter(|section| !section.params.is_empty())
        .collect();
    let rest: Vec<usize> = (0..infos.len()).filter(|index| !used[*index]).collect();
    if !rest.is_empty() {
        list.push(Section {
            name: "More",
            params: rest,
        });
    }
    list
}

/// Find the envelopes in the parameters `params`: the indices of the attack,
/// decay, sustain and release parameters with the same name before the stage
/// word (for example `Amp attack`, ..., `Amp release`, or `Attack`, ..., `Release`).
pub fn envelopes(infos: &[ParamInfo], params: &[usize]) -> Vec<[usize; 4]> {
    let stage_of = |index: usize| {
        let name = infos.get(index)?.name.to_ascii_lowercase();
        let (prefix, last) = name.rsplit_once(' ').unwrap_or(("", name.as_str()));
        let stage = STAGES.iter().position(|s| *s == last)?;
        Some((prefix.to_owned(), stage))
    };
    let mut found: Vec<(String, [Option<usize>; 4])> = Vec::new();
    for &index in params {
        let Some((prefix, stage)) = stage_of(index) else {
            continue;
        };
        match found.iter_mut().find(|(p, _)| *p == prefix) {
            Some((_, stages)) => stages[stage] = Some(index),
            None => {
                let mut stages = [None; 4];
                stages[stage] = Some(index);
                found.push((prefix, stages));
            }
        }
    }
    found
        .into_iter()
        .filter_map(|(_, [a, d, s, r])| Some([a?, d?, s?, r?]))
        .collect()
}

/// Give the knob label of a parameter in a section: the name without the
/// section name in front, for example `Freq` for `Mid 1 freq` in `Mid 1`.
pub fn short_name<'a>(name: &'a str, section: &str) -> std::borrow::Cow<'a, str> {
    let rest = name
        .get(..section.len())
        .filter(|start| !section.is_empty() && start.eq_ignore_ascii_case(section))
        .and_then(|_| name[section.len()..].strip_prefix(' '))
        .filter(|rest| !rest.is_empty());
    match rest {
        Some(rest) => {
            let mut chars = rest.chars();
            let first = chars.next().map(|c| c.to_uppercase().to_string());
            std::borrow::Cow::Owned(first.unwrap_or_default() + chars.as_str())
        }
        None => std::borrow::Cow::Borrowed(name),
    }
}

/// Show more items in the right-click menu of a control: the menu, the
/// parameter index and the actions.
pub type ExtraMenu<'a> = &'a dyn Fn(&mut Ui, usize, &mut Vec<Action>);

/// Gives the reason why the parameter with this index has no effect now, or `None`.
pub type Reasons<'a> = &'a dyn Fn(usize) -> Option<&'static str>;

/// The opacity of a control that has no effect now but still works.
const DIM: f32 = 0.45;

/// The parameters and targets of one device, for the knob sections.
pub struct Knobs<'a, L, A> {
    controller: &'a Controller,
    id_salt: Id,
    infos: &'a [ParamInfo],
    values: &'a [f32],
    target: &'a ParamTarget<L, A>,
    extra_menu: Option<ExtraMenu<'a>>,
    reasons: Option<Reasons<'a>>,
    kit: Option<&'a super::mod_kit::KitView<'a>>,
    /// The names that replace the parameter names (a Sounder Patch names its knobs).
    names: Option<&'a [String]>,
    /// The knob style, the cell scale and the value font of the synth skin.
    look: Look,
}

/// The look of the knobs of a [`Knobs`] (see [`super::synth_skin::SynthSkin`]).
#[derive(Debug, Clone, Copy)]
struct Look {
    style: KnobStyle,
    scale: f32,
    /// Each step menu takes one column (a short form of a long step name).
    narrow_steps: bool,
    /// A step parameter with 4 or fewer steps shows its steps as switches.
    switches: bool,
    /// A step menu shows without its name and is one text row high.
    bare: bool,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            style: KnobStyle::Ring,
            scale: 1.0,
            narrow_steps: false,
            switches: false,
            bare: false,
        }
    }
}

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
    pub fn with_skin(mut self, skin: Option<&super::synth_skin::SynthSkin>) -> Self {
        if let Some(skin) = skin {
            self.look = Look {
                style: skin.knob,
                scale: skin.density,
                narrow_steps: skin.tabs == super::synth_skin::Tabs::None,
                switches: skin.home == Some(super::synth_skin::Hero::OnePage),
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
    pub fn with_kit(mut self, kit: Option<&'a super::mod_kit::KitView<'a>>) -> Self {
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
    fn section(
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

    /// Show the control of parameter `index`: a knob, or a menu for steps.
    /// `section` is the name that the label leaves out. Give the response of
    /// the control, or `None` if the parameter does not exist.
    pub fn control(
        &self,
        ui: &mut Ui,
        index: usize,
        section: &str,
        actions: &mut Vec<Action>,
    ) -> Option<Response> {
        self.control_as(ui, index, section, None, actions)
    }

    /// Show the control of parameter `index` with the knob label `label`
    /// (see [`Self::control`]).
    pub fn control_labeled(
        &self,
        ui: &mut Ui,
        index: usize,
        label: &str,
        actions: &mut Vec<Action>,
    ) -> Option<Response> {
        self.control_as(ui, index, "", Some(label), actions)
    }

    /// Show the control of parameter `index` with the label `label`, or
    /// its name without `section`.
    fn control_as(
        &self,
        ui: &mut Ui,
        index: usize,
        section: &str,
        label: Option<&str>,
        actions: &mut Vec<Action>,
    ) -> Option<Response> {
        let info = self.infos.get(index)?;
        let value = self.values[index];
        let id = self.id_salt.with(index);
        // A knob out of view takes its place and its name for the window
        // tools, and skips the texts, the rules and the paint.
        let size = self.size(ui, index);
        let cell = egui::Rect::from_min_size(ui.cursor().min, size);
        let learn = (self.target.learn)(index);
        if !ui.is_rect_visible(cell) && ui.data(|d| d.get_temp::<String>(id.with("text")).is_none())
        {
            let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
            if let Some(learn) = learn {
                knob_link::mark(ui, rect, learn);
            }
            response.widget_info(|| {
                egui::WidgetInfo::slider(true, f64::from(info.to_normalized(value)), info.name)
            });
            return Some(response);
        }
        let action = |value| (self.target.action)(index, value);
        let enabled = !inactive(self.infos, self.values, index);
        let reason = self.reasons.and_then(|reasons| reasons(index));
        let routes = mod_card::routes(ui, self.controller, self.kit, index, learn);
        let is_list = !info.steps.is_empty();
        let name = match (label, self.names.and_then(|names| names.get(index))) {
            (Some(label), _) => std::borrow::Cow::Borrowed(label),
            (None, Some(name)) => std::borrow::Cow::Borrowed(name.as_str()),
            (None, None) => short_name(info.name, section),
        };
        let mut mark = learn.map_or_else(String::new, |learn| learn_mark(self.controller, learn));
        if ceiling_is_true_peak(self.infos, self.values, index) {
            // The limiter in the true-peak mode: the ceiling is a true peak.
            mark = if mark.is_empty() {
                "dBTP".to_owned()
            } else {
                format!("dBTP {mark}")
            };
        }
        let mut response = ui
            .add_enabled_ui(enabled, |ui| {
                // A disabled control is dim already.
                if reason.is_some() && enabled {
                    ui.multiply_opacity(DIM);
                }
                if info.steps.is_empty() {
                    continuous(
                        ui,
                        id,
                        info,
                        (&name, &mark),
                        self.look,
                        value,
                        &routes,
                        &action,
                        actions,
                    )
                } else if self.look.switches && switches_fit(ui, info, size) {
                    switches(ui, info, &name, size, value, &action, actions)
                } else {
                    let name = if self.look.bare { "" } else { &name };
                    stepped(ui, id, info, name, &mark, size, value, &action, actions)
                }
            })
            .inner;
        if !info.steps.is_empty()
            && let Some(step) = turned(ui, &response, id, info, value)
        {
            actions.push(action(step));
        }
        if let Some(reason) = reason {
            // Only under the pointer: the first hover text is the name of a menu.
            response = response.hint_with(|| reason);
            if !enabled {
                response = response.why(reason);
            }
        }
        let favorite = self
            .target
            .favorites_of
            .map(|owner| (owner, self.target.favorites.contains(&index)));
        let bars = is_list.then(|| {
            if !routes.is_empty() {
                response = response
                    .clone()
                    .hint_with(|| mod_steps::hint(info, value, &routes));
            }
            let counts = (routes.len(), info.steps.len());
            mod_steps::Bars::of_list(ui, id, &response, cell.bottom(), counts)
        });
        if is_list {
            if mod_card::takes_drag(ui, id, &routes) || self.is_mapped(learn) {
                response = mod_steps::cover(ui, response, id);
            }
            if let Some(kit) = self.kit {
                mod_steps::refuse_source(ui, kit, &response);
            }
        }
        let spot = mod_card::Spot {
            id,
            info,
            response: &response,
            bars: bars.as_ref(),
            position: info.to_normalized(value),
            style: self.look.style,
        };
        let ring = mod_card::knob(ui, &spot, &routes, self.kit, actions);
        if !is_list {
            let connected = self.kit.is_some_and(|kit| {
                super::mod_kit::take_source(ui, kit, &response, (id, index), actions)
            });
            if ring || connected {
                // The click opened the card: no text field after it.
                ui.data_mut(|d| d.remove::<f64>(id.with("pending click")));
            }
        }
        if let Some(learn) = learn {
            knob_link::mark(ui, response.rect, learn);
        }
        if self.map_modulator(ui, &response, (id, info), learn, actions) {
            return Some(response);
        }
        if let Some(learn) = learn {
            self.map_mode(ui, &response, learn, actions);
        }
        let mapping = self.target.mapping;
        // The menu has its own popup id: the context menu of a response closes
        // `response.id.with("popup")` on a left click, the id of the list of a
        // step menu, so the list would close in the frame that opens it.
        egui::Popup::context_menu(&response)
            .id(id.with("control menu"))
            .show(|ui| {
                control_menu(ui, self.controller, id, info, learn, &action, actions);
                if let Some(menu) = self.extra_menu {
                    menu(ui, index, actions);
                }
                card_item(ui, id, info, &routes);
                if let Some((owner, source)) = mapping {
                    macro_menu(ui, self.controller, owner, source.target(index), actions);
                }
                if let Some((owner, on)) = favorite {
                    let text = if on {
                        "Remove from favorites"
                    } else {
                        "Add to favorites"
                    };
                    if ui.button(text).clicked() {
                        actions.push(Action::ToggleFavorite(owner, index));
                        ui.close();
                    }
                }
            });
        Some(response)
    }

    /// Tell if a click on the control with the MIDI target `learn` makes it a target of
    /// the modulator in the map mode.
    fn is_mapped(&self, learn: Option<LearnTarget>) -> bool {
        learn.is_some_and(|learn| self.controller.mapping_target(learn).is_some())
    }

    /// The map mode of a modulator: a frame in its color, and a click makes the target. Give
    /// `false` if no modulator waits for this control. `place` is the ID of the control.
    fn map_modulator(
        &self,
        ui: &Ui,
        response: &Response,
        (place, info): (Id, &ParamInfo),
        learn: Option<LearnTarget>,
        actions: &mut Vec<Action>,
    ) -> bool {
        let found = learn.and_then(|learn| Some((learn, self.controller.mapping_target(learn)?)));
        let Some((learn, (modulator, target))) = found else {
            return false;
        };
        let color = mod_colors::chain(ui.visuals(), self.controller, modulator);
        knob_link::halo(ui, response.rect, color, response.contains_pointer());
        if response.contains_pointer() {
            let source = self.controller.device_label(modulator);
            let text = format!("{source} → {}", info.name);
            mod_card::target_tag(ui.ctx(), response.rect, text, color);
        }
        if response.clicked() {
            // The click maps: no text field after it.
            ui.data_mut(|d| d.remove::<f64>(place.with("pending click")));
            actions.push(Action::MapModulation(learn));
            let route = mod_card::RouteId::Chain(modulator, target);
            mod_card::open(ui.ctx(), place, route, true);
        }
        true
    }

    /// Map mode: a control with a MIDI target has a frame, and a click starts
    /// its learn. Give `true` in this mode.
    fn map_mode(
        &self,
        ui: &Ui,
        response: &Response,
        learn: LearnTarget,
        actions: &mut Vec<Action>,
    ) -> bool {
        if !self.controller.map_mode() {
            return false;
        }
        let waiting = self.controller.learn_waiting() == Some(learn);
        let color = if waiting {
            super::theme::Palette::of_ui(ui).warning
        } else {
            egui::Color32::from_rgb(90, 150, 255)
        };
        ui.painter().rect_stroke(
            response.rect.expand(1.0),
            3.0,
            egui::Stroke::new(1.5, color),
            egui::StrokeKind::Outside,
        );
        if response.clicked() {
            actions.push(Action::Learn(learn));
        }
        true
    }

    /// Give a button of a panel the parts that the control of the parameter
    /// `index` has: the menu with the modulators, the learn and the automation, the
    /// lines and the card of its modulations, the frames of the map modes, and the mark of
    /// an automation lane. Give `true` if a click on the button does its own work.
    pub fn attach(
        &self,
        ui: &Ui,
        response: &Response,
        index: usize,
        actions: &mut Vec<Action>,
    ) -> bool {
        let info = &self.infos[index];
        let id = self.id_salt.with((index, "button", response.id));
        let learn = (self.target.learn)(index);
        let action = |value| (self.target.action)(index, value);
        let value = self.values[index];
        let routes = mod_card::routes(ui, self.controller, None, index, learn);
        let is_covered = mod_card::takes_drag(ui, id, &routes) || self.is_mapped(learn);
        let covered = is_covered.then(|| mod_steps::cover(ui, response.clone(), id));
        let response = covered.as_ref().unwrap_or(response);
        if !routes.is_empty() {
            let _ = response
                .clone()
                .hint_with(|| mod_steps::hint(info, value, &routes));
        }
        let bars = mod_steps::Bars::of_button(response.rect, routes.len());
        let spot = mod_card::Spot {
            id,
            info,
            response,
            bars: Some(&bars),
            position: info.to_normalized(value),
            style: self.look.style,
        };
        mod_card::knob(ui, &spot, &routes, None, actions);
        egui::Popup::context_menu(response).id(id).show(|ui| {
            control_menu(ui, self.controller, id, info, learn, &action, actions);
            card_item(ui, id, info, &routes);
        });
        let Some(learn) = learn else {
            return true;
        };
        knob_link::mark(ui, response.rect, learn);
        !self.map_modulator(ui, response, (id, info), Some(learn), actions)
            && !self.map_mode(ui, response, learn, actions)
            && !is_covered
    }
}

/// Show the knob of a continuous parameter, or its text field while the user types.
#[expect(
    clippy::too_many_arguments,
    reason = "one knob needs the parameter, its texts, its value and its action"
)]
fn continuous(
    ui: &mut Ui,
    id: Id,
    info: &ParamInfo,
    (name, mark): (&str, &str),
    look: Look,
    value: f32,
    routes: &[mod_card::CardRoute],
    action: &impl Fn(f32) -> Action,
    actions: &mut Vec<Action>,
) -> Response {
    if let Some(mut text) = ui.data(|d| d.get_temp::<String>(id.with("text"))) {
        let size = KNOB_CELL * look.scale;
        return cell(ui, size, name, |ui| {
            let response = ui.add(
                TextEdit::singleline(&mut text)
                    .id(id.with("edit"))
                    .desired_width(size.x - 4.0),
            );
            if !response.has_focus() && !response.lost_focus() {
                response.request_focus();
            }
            if response.lost_focus() {
                ui.data_mut(|d| d.remove::<String>(id.with("text")));
                if ui.input(|i| i.key_pressed(Key::Enter))
                    && let Some(typed) = info.parse(&text)
                {
                    actions.push(action(typed));
                }
            } else {
                ui.data_mut(|d| d.insert_temp(id.with("text"), text));
            }
            response
        });
    }

    let position = info.to_normalized(value);
    let response = knob::knob_scaled(
        ui,
        look.scale,
        position,
        &KnobText {
            name,
            value: &info.format(value),
            mark,
        },
        info.min < 0.0 && (info.min + info.max).abs() < f32::EPSILON,
        &look.style,
    );
    let pending = id.with("pending click");
    let depth = mod_card::takes_drag(ui, id, routes);
    // The depth of a modulation takes the mouse: the value stays.
    let turned = (!depth).then(|| turned(ui, &response, id, info, value));
    let turned = turned.flatten();
    if depth || turned.is_some() {
        ui.data_mut(|d| d.remove::<f64>(pending));
        actions.extend(turned.map(action));
    } else if response.double_clicked() {
        ui.data_mut(|d| d.remove::<f64>(pending));
        actions.push(action(info.default));
    } else if response.dragged() {
        let fine = ui.input(|i| i.modifiers.shift);
        let delta = knob::drag_delta(&response, fine);
        if delta != 0.0 {
            actions.push(action(info.from_normalized(position + delta)));
        }
    } else if response.clicked() {
        let now = ui.input(|i| i.time);
        ui.data_mut(|d| d.insert_temp(pending, now));
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(TYPE_DELAY));
    }
    // A single click without a second click opens the text field.
    if let Some(time) = ui.data(|d| d.get_temp::<f64>(pending)) {
        if ui.input(|i| i.time) - time >= TYPE_DELAY {
            ui.data_mut(|d| {
                d.remove::<f64>(pending);
                d.insert_temp(id.with("text"), info.format(value));
            });
        } else {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64(TYPE_DELAY));
        }
    }
    response.hint_with(|| {
        format!(
            "{}: {}\n{}Drag up or down{}, Shift for fine steps. Click to type a value. \
         Double-click: default value. Right-click: more.",
            info.name,
            info.format(value),
            mod_card::tooltip(routes, position, &|at| info
                .format(info.from_normalized(at))),
            wheel_hint(ui.ctx())
        )
    })
}

/// Give the words about the wheel for the hint of a knob, or an empty text while the
/// wheel does not turn knobs.
pub fn wheel_hint(ctx: &egui::Context) -> &'static str {
    if wheel::is_on(ctx) {
        " or turn the wheel"
    } else {
        ""
    }
}

/// Give the new value of a parameter after a turn of the wheel on its control, or
/// `None`. A parameter with whole values moves by at least 1 for each step.
pub fn turned(ui: &Ui, response: &Response, id: Id, info: &ParamInfo, value: f32) -> Option<f32> {
    let whole = matches!(info.unit, Unit::Integer | Unit::Semitones | Unit::Note);
    let new = if whole || !info.steps.is_empty() {
        let step = ((info.max - info.min) * wheel::STEP).round().max(1.0);
        match wheel::turn_steps(ui, response, id) {
            0 => return None,
            steps => info.clamp(value.round() + steps as f32 * step),
        }
    } else {
        match wheel::turn(ui, response, id) {
            0.0 => return None,
            turned => info.from_normalized((info.to_normalized(value) + turned).clamp(0.0, 1.0)),
        }
    };
    (new != value).then_some(new)
}

/// Show the menu of a stepped parameter in a knob cell of `size`.
#[expect(
    clippy::too_many_arguments,
    reason = "one menu needs the parameter, its texts, its value and its action"
)]
fn stepped(
    ui: &mut Ui,
    id: Id,
    info: &ParamInfo,
    name: &str,
    mark: &str,
    size: egui::Vec2,
    value: f32,
    action: &impl Fn(f32) -> Action,
    actions: &mut Vec<Action>,
) -> Response {
    let mut step = value as usize;
    let label = if mark.is_empty() || name.is_empty() {
        name.to_owned()
    } else {
        format!("{name} · {mark}")
    };
    cell(ui, size, &label, |ui| {
        let width = size.x - 4.0;
        // The own area keeps the width: a cut name does not make the menu wider.
        ui.scope(|ui| {
            ui.set_max_width(width);
            let text_width = step_text_width(ui, width);
            let font_size = step_font_size(ui, info.steps, text_width);
            let text = fit_step_text(ui, &info.format(value), text_width, font_size);
            ComboBox::from_id_salt(id)
                .width(width)
                .truncate()
                .selected_text(text.atom_shrink(true))
                .show_ui(ui, |ui| {
                    for (n, step_name) in info.steps.iter().enumerate() {
                        if ui.selectable_value(&mut step, n, *step_name).changed() {
                            actions.push(action(n as f32));
                        }
                    }
                })
                .response
                // The hover text is also the name of the menu for screen readers
                // and the window tools: it must be there in each frame.
                .hint(format!("{}: {}", info.name, info.format(value)))
        })
        .inner
    })
}

/// The most steps that a skin with switches shows as switches.
const MAX_SWITCHES: usize = 4;

/// Give the width of one switch of `info` in a cell of `size`: two steps
/// one above the other, three or four in two columns.
fn switch_width(info: &ParamInfo, size: egui::Vec2) -> (usize, f32) {
    let columns = if info.steps.len() <= 2 { 1 } else { 2 };
    (columns, (size.x - 6.0) / columns as f32 - 1.0)
}

/// Tell if the steps of `info` show as switches in a cell of `size`: 4 or
/// fewer steps whose names fit their switch at the smallest font size.
fn switches_fit(ui: &Ui, info: &ParamInfo, size: egui::Vec2) -> bool {
    let (_, width) = switch_width(info, size);
    let font = egui::FontId::proportional(SMALLEST_STEP_FONT);
    info.steps.len() <= MAX_SWITCHES
        && info.steps.iter().all(|step| {
            let galley =
                ui.painter()
                    .layout_no_wrap((*step).to_owned(), font.clone(), egui::Color32::WHITE);
            galley.size().x <= width - 4.0
        })
}

/// Show a step parameter as switches (see [`switch_width`]). A click
/// selects a step.
fn switches(
    ui: &mut Ui,
    info: &ParamInfo,
    name: &str,
    size: egui::Vec2,
    value: f32,
    action: &impl Fn(f32) -> Action,
    actions: &mut Vec<Action>,
) -> Response {
    let step = value.max(0.0).round() as usize;
    let (columns, width) = switch_width(info, size);
    let font_size = step_font_size(ui, info.steps, width - 2.0);
    let height = step_font_sizes(ui)[0] + 2.0;
    cell(ui, size, name, |ui| {
        let spacing = ui.spacing_mut();
        spacing.item_spacing = egui::vec2(2.0, 1.0);
        spacing.button_padding = egui::vec2(1.0, 0.0);
        spacing.interact_size.y = height;
        let mut all: Option<Response> = None;
        for (row, names) in info.steps.chunks(columns).enumerate() {
            ui.horizontal(|ui| {
                ui.add_space(2.0);
                for (column, step_name) in names.iter().enumerate() {
                    let n = row * columns + column;
                    let text = fit_step_text(ui, step_name, width - 2.0, font_size);
                    let response = ui
                        .add_sized([width, height], egui::Button::selectable(n == step, text))
                        .hint(format!("{}: {step_name}", info.name));
                    if response.clicked() && n != step {
                        actions.push(action(n as f32));
                    }
                    all = Some(match all.take() {
                        Some(all) => all | response,
                        None => response,
                    });
                }
            });
        }
        all.expect("a step parameter has steps")
    })
}

/// Give the width in points for the text of a step menu of `width`: the
/// menu button has its padding, the arrow and the space before the arrow.
fn step_text_width(ui: &Ui, width: f32) -> f32 {
    let spacing = ui.spacing();
    width - 2.0 * spacing.button_padding.x - spacing.icon_width - spacing.icon_spacing
}

/// The space between two knob cells of a row in points.
const CELL_GAP: f32 = 4.0;

/// The most knob columns of a step menu: the longest names (the algorithms of FM6) need three.
const MAX_STEP_SPAN: usize = 3;

/// Give the number of knob columns (1 to [`MAX_STEP_SPAN`]) of the control of `info`
/// in knob cells of `scale`: a step menu takes the columns that its longest step name
/// needs at the smallest size of [`step_font_sizes`].
pub fn step_span(ui: &Ui, info: &ParamInfo, scale: f32) -> usize {
    let [.., smallest] = step_font_sizes(ui);
    (1..MAX_STEP_SPAN)
        .find(|&span| {
            let width = step_text_width(ui, cell_size(span, scale).x - 4.0);
            let fits = |step: &&str| step_fits(ui, step, smallest, width);
            info.steps.iter().all(fits)
        })
        .unwrap_or(MAX_STEP_SPAN)
}

/// Give the size of a knob cell of `scale` that takes `span` knob columns.
fn cell_size(span: usize, scale: f32) -> egui::Vec2 {
    let span = span.max(1) as f32;
    let cell = KNOB_CELL * scale;
    egui::vec2(cell.x * span + CELL_GAP * (span - 1.0), cell.y)
}

/// The smallest font size of a step name, also with "Larger text": a name that fits is
/// better than a larger one with `…`.
const SMALLEST_STEP_FONT: f32 = 10.0;

/// Give the font sizes that a step menu tries, the largest first (12, 11 and 10 points
/// at the default text size). They follow "Larger text".
fn step_font_sizes(ui: &Ui) -> [f32; 3] {
    let small = super::small_font(ui.style()).size;
    [small + 3.0, small + 2.0, small + 1.0]
}

/// Tell if `text` at the font `size` fits into `width` points.
fn step_fits(ui: &Ui, text: &str, size: f32, width: f32) -> bool {
    let galley = ui.painter().layout_no_wrap(
        text.to_owned(),
        egui::FontId::proportional(size),
        egui::Color32::WHITE,
    );
    galley.size().x <= width
}

/// Give the font size of the step names of a parameter in `width` points:
/// the largest of [`step_font_sizes`] at which each name, or its short form,
/// fits, else [`SMALLEST_STEP_FONT`]. One size for all values: the text does not
/// change its size when the value changes. The window keeps the result for each list,
/// width and text size.
fn step_font_size(ui: &Ui, steps: &'static [&'static str], width: f32) -> f32 {
    let sizes = step_font_sizes(ui);
    let id = Id::unique((
        "step font size",
        steps.as_ptr() as usize,
        width.to_bits(),
        sizes[0].to_bits(),
    ));
    if let Some(size) = ui.data(|d| d.get_temp::<f32>(id)) {
        return size;
    }
    let size = sizes
        .into_iter()
        .find(|&size| {
            steps.iter().all(|step| {
                step_fits(ui, step, size, width)
                    || step_fits(ui, &abbreviate_step(step), size, width)
            })
        })
        .unwrap_or(SMALLEST_STEP_FONT);
    ui.data_mut(|d| d.insert_temp(id, size));
    size
}

/// Give the text of a step menu at the font `size` (see [`step_font_size`]):
/// the full name if it fits into `width` points, else a short form (see
/// [`abbreviate_step`]). The menu shows the full names, and the tooltip too.
fn fit_step_text(ui: &Ui, text: &str, width: f32, size: f32) -> RichText {
    if step_fits(ui, text, size, width) {
        RichText::new(text)
    } else {
        RichText::new(abbreviate_step(text))
    }
    .size(size)
}

/// Give a short form of a step name: note values lose their spaces and long
/// words (`1/8 dotted` gives `1/8d`, `1/4 triplet` gives `1/4t`), other words
/// after the first one become their first three letters (`Sample and hold`
/// gives `Sample and hol`).
fn abbreviate_step(text: &str) -> String {
    let mut words = text.split_whitespace();
    let Some(first) = words.next() else {
        return String::new();
    };
    let mut short = first.to_owned();
    for word in words {
        match word {
            "dotted" => short.push('d'),
            "triplet" => short.push('t'),
            _ => {
                // Only a word is clear without its end: "6>5>4" is not "6>5".
                let word_only = word.chars().all(char::is_alphabetic);
                let length = if word_only { 3 } else { word.len() };
                short.push(' ');
                short.extend(word.chars().take(length));
            }
        }
    }
    short
}

/// Show a knob cell of `size` with a name (if not empty) and the contents
/// below it. Give the response of the contents.
fn cell(
    ui: &mut Ui,
    size: egui::Vec2,
    name: &str,
    contents: impl FnOnce(&mut Ui) -> Response,
) -> Response {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::top_down(Align::Center)),
        |ui| {
            if !name.is_empty() {
                let font = knob::name_font(ui, name, size.x);
                ui.add(egui::Label::new(RichText::new(name).font(font)).truncate());
                ui.add_space(6.0);
            }
            contents(ui)
        },
    )
    .inner
}

/// Show the menu item that opens the card of a control with `routes`.
fn card_item(ui: &mut Ui, id: Id, info: &ParamInfo, routes: &[mod_card::CardRoute]) {
    if let Some(newest) = routes.last()
        && ui
            .button("Modulation…")
            .hint_with(|| {
                let word = mod_steps::word(info);
                format!("Show the card with the depth of each modulation of this {word}")
            })
            .clicked()
    {
        mod_card::open(ui.ctx(), id, newest.id, false);
        ui.close();
    }
}

/// Show the menu items that move the control `id` with a modulator of the device
/// chain: "Modulate with" lists the modulators of the channel, and "New LFO on
/// this knob" adds one. Both open the depth mode of the control, like a drop.
fn modulation_items(
    ui: &mut Ui,
    controller: &Controller,
    id: Id,
    info: &ParamInfo,
    learn: Option<LearnTarget>,
    actions: &mut Vec<Action>,
) {
    let found = match learn {
        Some(learn) => controller
            .modulation_target(learn)
            .map(|(channel, target)| (learn, channel, target)),
        None => Err(
            "The modulators of the track do not reach an instrument in a rack chain. Map the \
             knob to a macro of the rack, then modulate the macro."
                .to_owned(),
        ),
    };
    let modulators: Vec<DeviceId> = found.as_ref().map_or_else(
        |_| Vec::new(),
        |(_, channel, _)| controller.modulators(*channel).collect(),
    );
    if let Ok((learn, channel, target)) = found
        && !modulators.is_empty()
    {
        ui.menu_button("Modulate with", |ui| {
            let routes = controller.modulations_on(learn);
            for device in modulators {
                let color = mod_colors::chain(ui.visuals(), controller, device);
                let moves = routes.iter().any(|route| route.source == device);
                let item = egui::Button::selectable(moves, controller.device_label(device))
                    .stroke(egui::Stroke::new(1.0, color));
                let hint = if moves {
                    "The modulator moves this control: show its depth"
                } else {
                    "Move this control with the modulator, then drag it up or down to set the depth"
                };
                if ui.add(item).hint(hint).clicked() {
                    if !moves {
                        let amount = controller.start_amount(channel, target);
                        actions.push(Action::Modulation(device, target, Some(amount)));
                    }
                    let route = mod_card::RouteId::Chain(device, target);
                    mod_card::open(ui.ctx(), id, route, true);
                    ui.close();
                }
            }
        })
        .response
        .hint("The modulators in the device chain of this track");
    }
    let new = egui::Button::new(mod_steps::new_lfo_text(info));
    let new = ui.add_enabled(found.is_ok(), new);
    let clicked = new.clicked();
    let new = new.hint(
        "Add an LFO to the device chain that moves this control, then drag it up or down to set \
         the depth",
    );
    match found {
        Ok((learn, _, target)) if clicked => {
            // The action of this frame makes the device with this ID.
            let device = controller.project().next_device_id();
            actions.push(Action::AddLfoOn(learn));
            let route = mod_card::RouteId::Chain(device, target);
            mod_card::open(ui.ctx(), id, route, true);
            ui.close();
        }
        Ok(_) => {}
        Err(reason) => {
            new.why(reason);
        }
    }
}

/// Show the right-click menu of a control: type a value, reset, the modulators
/// of the chain, automation, MIDI learn.
fn control_menu(
    ui: &mut Ui,
    controller: &Controller,
    id: Id,
    info: &ParamInfo,
    learn: Option<LearnTarget>,
    action: &impl Fn(f32) -> Action,
    actions: &mut Vec<Action>,
) {
    ui.label(RichText::new(info.name).strong());
    if info.steps.is_empty() && ui.button("Type a value…").clicked() {
        ui.data_mut(|d| d.insert_temp(id.with("text"), String::new()));
        ui.close();
    }
    if ui
        .button(format!("Default value ({})", info.format(info.default)))
        .clicked()
    {
        actions.push(action(info.default));
        ui.close();
    }
    ui.separator();
    modulation_items(ui, controller, id, info, learn, actions);
    ui.separator();
    super::automation_chooser::menu_item(ui, controller, learn, actions);
    let Some(learn) = learn else {
        return;
    };
    if controller.learn_waiting() == Some(learn) {
        if ui.button("Cancel MIDI learn").clicked() {
            actions.push(Action::CancelLearn);
            ui.close();
        }
    } else if ui
        .button("MIDI learn")
        .hint("Then move a controller on your MIDI device")
        .clicked()
    {
        actions.push(Action::Learn(learn));
        ui.close();
    }
    if let Some(cc) = learned_cc(controller, learn)
        && ui
            .button(format!("Remove MIDI connection (CC {cc})"))
            .clicked()
    {
        actions.push(Action::ForgetLearn(learn));
        ui.close();
    }
    key_items(ui, controller, learn, actions);
}

/// Show the key mapping items of a target: map a computer key, and remove the mapping.
pub(super) fn key_items(
    ui: &mut Ui,
    controller: &Controller,
    target: LearnTarget,
    actions: &mut Vec<Action>,
) {
    if controller.key_learn_waiting() == Some(target) {
        if ui.button("Cancel key mapping").clicked() {
            actions.push(Action::CancelLearn);
            ui.close();
        }
    } else if ui
        .button("Map computer key")
        .hint("Then press a key. The key works when no text field has the focus.")
        .clicked()
    {
        actions.push(Action::LearnKey(target));
        ui.close();
    }
    if let Some(key) = controller.mapped_key(target)
        && ui.button(format!("Remove key mapping ({key})")).clicked()
    {
        actions.push(Action::ForgetKey(target));
        ui.close();
    }
}

/// Show the "Map to macro" submenu of a parameter in a rack.
fn macro_menu(
    ui: &mut Ui,
    controller: &Controller,
    owner: RackOwner,
    target: MacroTarget,
    actions: &mut Vec<Action>,
) {
    let Some(rack) = controller.project().rack(owner) else {
        return;
    };
    ui.separator();
    ui.menu_button("Map to macro", |ui| {
        for index in 0..sounder_model::rack::MACROS {
            let mapped = rack
                .maps
                .iter()
                .any(|map| map.index == index && map.target == target);
            if ui
                .selectable_label(mapped, rack.macro_name(index))
                .clicked()
            {
                actions.push(Action::MapMacro(owner, index, target));
                ui.close();
            }
        }
    });
    if let Some(map) = rack.maps.iter().position(|map| map.target == target)
        && ui.button("Remove macro mapping").clicked()
    {
        actions.push(Action::UnmapMacro(owner, map));
        ui.close();
    }
}

/// Give the controller number of the MIDI learn connection of `target`, if one exists.
fn learned_cc(controller: &Controller, target: LearnTarget) -> Option<u8> {
    controller
        .learned()
        .iter()
        .find(|(_, t)| *t == target)
        .map(|((_, cc), _)| *cc)
}

/// Give the mapping mark of a control: `CC 74` for a MIDI connection,
/// `Key Q` for a key mapping, `…` while learn waits, else empty.
fn learn_mark(controller: &Controller, target: LearnTarget) -> String {
    if controller.learn_waiting() == Some(target) || controller.key_learn_waiting() == Some(target)
    {
        return "…".to_owned();
    }
    let cc = learned_cc(controller, target).map(|cc| format!("CC {cc}"));
    let key = controller
        .mapped_key(target)
        .map(|key| format!("Key {key}"));
    match (cc, key) {
        (Some(cc), Some(key)) => format!("{cc} · {key}"),
        (cc, key) => cc.or(key).unwrap_or_default(),
    }
}

/// Tell if the parameter `index` is the ceiling of a device with a "True
/// peak" switch that is on (the limiter in the true-peak mode).
fn ceiling_is_true_peak(infos: &[ParamInfo], values: &[f32], index: usize) -> bool {
    infos.get(index).is_some_and(|i| i.name == "Ceiling")
        && infos
            .iter()
            .position(|i| i.name == "True peak")
            .and_then(|t| values.get(t))
            .is_some_and(|v| *v >= 0.5)
}

/// Tell if parameter `index` has no effect with the current `values`.
///
/// The rules use the parameter names, so they work for the built-in devices
/// and for plugins with the same names:
/// - `<x> time` or `<x> rate` while `<x> sync` follows the tempo (not step 0).
/// - A detune while `Unison` is 1 voice (`<x> detune`: while `<x> unison` is
///   1 voice, if the synth has it).
/// - `<x> …` while `<x> mode` is `Off`.
/// - `<x> depth <n>` while `<x> warp <n>` is `Off` (a warp of Synth v2).
/// - `Delay` and `Fade in` while `Retrigger` is `Off` (an LFO).
/// - `Time` while `Unit` is `Note`, and `Length` and `Gate` while it is `Time` (the note length).
/// - `Osc 2 …` while `Oscillators` is `Single`.
pub fn inactive(infos: &[ParamInfo], values: &[f32], index: usize) -> bool {
    let name = infos[index].name.to_ascii_lowercase();
    let find = |wanted: &str| {
        infos
            .iter()
            .position(|p| p.name.eq_ignore_ascii_case(wanted))
            .map(|i| {
                (
                    &infos[i],
                    values.get(i).copied().unwrap_or(infos[i].default),
                )
            })
    };
    for suffix in ["time", "rate"] {
        if let Some(prefix) = name.strip_suffix(suffix)
            && let Some((sync, value)) = find(&format!("{prefix}sync"))
            && !sync.steps.is_empty()
            && value >= 1.0
        {
            return true;
        }
    }
    if matches!(name.as_str(), "delay" | "fade in")
        && find("retrigger").is_some_and(|(_, value)| value < 1.0)
    {
        return true;
    }
    if let Some((_, unit)) = find("unit").filter(|(info, _)| info.steps == ["Note", "Time"])
        && (unit < 0.5 && name == "time"
            || unit >= 0.5 && matches!(name.as_str(), "length" | "gate"))
    {
        return true;
    }
    // `Table detune` follows `Table unison`, the other detunes follow `Unison`.
    let own_unison = name
        .strip_suffix("detune")
        .and_then(|prefix| find(&format!("{prefix}unison")));
    if name.contains("detune")
        && let Some((unison, value)) = own_unison.or_else(|| find("unison"))
        && unison
            .format(value)
            .parse::<f32>()
            .is_ok_and(|voices| voices <= 1.0)
    {
        return true;
    }
    let has_modes = infos.iter().any(|p| {
        let bytes = p.name.as_bytes();
        bytes.len() > 5 && bytes[bytes.len() - 5..].eq_ignore_ascii_case(b" mode")
    });
    let words: Vec<&str> = if has_modes {
        name.split(' ').collect()
    } else {
        Vec::new()
    };
    for end in 1..words.len() {
        let prefix = words[..end].join(" ");
        if let Some((mode, value)) = find(&format!("{prefix} mode"))
            && name != format!("{prefix} mode")
            && mode.steps.first() == Some(&"Off")
            && value < 0.5
        {
            return true;
        }
    }
    if name.contains(" depth ")
        && let Some((warp, value)) = find(&name.replace(" depth ", " warp "))
        && warp.steps.first() == Some(&"Off")
        && value < 0.5
    {
        return true;
    }
    if name.starts_with("osc 2")
        && let Some((oscillators, value)) = find("oscillators")
        && oscillators.format(value) == "Single"
    {
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use sounder_dsp::Unit;

    use super::*;

    const SYNC: ParamInfo = ParamInfo::stepped("Sync", &["Off", "1/8", "1/4"], 0);
    const TIME: ParamInfo = ParamInfo::log("Time", 0.001, 2.0, 0.25, Unit::Seconds);
    const LFO_RATE: ParamInfo = ParamInfo::log("LFO 1 rate", 0.05, 30.0, 2.0, Unit::Hertz);
    const LFO_SYNC: ParamInfo = ParamInfo::stepped("LFO 1 sync", &["Free", "1 bar", "1/4"], 0);
    const UNISON: ParamInfo = ParamInfo::stepped("Unison", &["1", "2", "3", "4"], 0);
    const DETUNE: ParamInfo = ParamInfo::linear("Unison detune", 0.0, 1.0, 0.2, Unit::None);
    const ARP_MODE: ParamInfo = ParamInfo::stepped("Arp mode", &["Off", "Up", "Down"], 0);
    const ARP_RATE: ParamInfo = ParamInfo::stepped("Arp rate", &["1/8", "1/16"], 0);
    const OSCILLATORS: ParamInfo = ParamInfo::stepped("Oscillators", &["Single", "Double"], 0);
    const OSC2_LEVEL: ParamInfo = ParamInfo::linear("Osc 2 level", -48.0, 0.0, 0.0, Unit::Decibels);

    #[test]
    fn a_short_step_name_keeps_its_meaning() {
        assert_eq!(abbreviate_step("1/8 dotted"), "1/8d");
        assert_eq!(abbreviate_step("Sample and hold"), "Sample and hol");
        let algorithm = "10: 3>2>1 5>4 6>4 fb3";
        assert_eq!(abbreviate_step(algorithm), algorithm);
    }

    #[test]
    fn a_step_menu_has_one_font_size_for_all_values() {
        const SHORT: &[&str] = &["Saw", "Square"];
        const MIXED: &[&str] = &["Saw", "Square", "Supersaw"];
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            // "Supersaw" fits at 10 points only (and its short form is the same).
            let width = (10..=200)
                .map(|w| w as f32)
                .find(|&w| step_fits(ui, "Supersaw", step_font_sizes(ui)[2], w))
                .unwrap();
            assert_eq!(step_font_size(ui, SHORT, width), step_font_sizes(ui)[0]);
            // A long name sets a smaller size for each value of its parameter.
            assert_eq!(step_font_size(ui, MIXED, width), step_font_sizes(ui)[2]);
        });
        output.textures_delta.clear();
    }

    #[test]
    fn main_knobs_take_favorites_then_names_then_the_first() {
        let infos = [SYNC, TIME, LFO_RATE, LFO_SYNC, UNISON, DETUNE];
        assert_eq!(main_indices(&infos, &["Time"], &[5, 0]), [5, 0]);
        assert_eq!(
            main_indices(&infos, &["Time", "Nothing", "Unison"], &[]),
            [1, 4]
        );
        assert_eq!(main_indices(&infos, &[], &[]), [0, 1, 2]);
        assert_eq!(
            main_indices(&infos, &[], &[9]),
            [0, 1, 2],
            "no such favorite"
        );
        assert!(main_indices(&[], &["Time"], &[]).is_empty());
    }

    #[test]
    fn time_is_inactive_while_sync_follows_the_tempo() {
        let infos = [SYNC, TIME, LFO_RATE, LFO_SYNC];
        assert!(!inactive(&infos, &[0.0, 0.25, 2.0, 0.0], 1));
        assert!(inactive(&infos, &[2.0, 0.25, 2.0, 0.0], 1));
        assert!(!inactive(&infos, &[2.0, 0.25, 2.0, 0.0], 2));
        assert!(inactive(&infos, &[0.0, 0.25, 2.0, 1.0], 2));
        assert!(
            !inactive(&infos, &[2.0, 0.25, 2.0, 1.0], 0),
            "the sync itself"
        );
    }

    #[test]
    fn detune_needs_more_than_one_unison_voice() {
        let infos = [UNISON, DETUNE];
        assert!(inactive(&infos, &[0.0, 0.2], 1));
        assert!(!inactive(&infos, &[1.0, 0.2], 1));
        // A detune with its own unison (the table of Supernova) follows it.
        let table_unison = ParamInfo::stepped("Table unison", &["1", "2"], 0);
        let table_detune = ParamInfo::linear("Table detune", 0.0, 100.0, 20.0, Unit::Cents);
        let infos = [UNISON, table_unison, table_detune];
        assert!(!inactive(&infos, &[0.0, 1.0, 20.0], 2));
        assert!(inactive(&infos, &[1.0, 0.0, 20.0], 2));
    }

    #[test]
    fn a_note_length_has_a_note_value_or_a_time() {
        use sounder_engine::midi_effects::length::{GATE, KEY_UP, LENGTH, PARAMS, TIME, UNIT};
        let mut values = sounder_dsp::param::defaults(&PARAMS);
        for (unit, off) in [(0.0, vec![TIME]), (1.0, vec![LENGTH, GATE])] {
            values[UNIT] = unit;
            let is_off = |n: &usize| inactive(&PARAMS, &values, *n);
            assert_eq!((LENGTH..=KEY_UP).filter(is_off).collect::<Vec<_>>(), off);
        }
    }

    #[test]
    fn the_start_of_an_lfo_needs_the_retrigger() {
        use sounder_dsp::modulator::lfo::{DELAY, FADE, PARAMS, RETRIGGER, SOFTEN};
        let mut values = sounder_dsp::param::defaults(&PARAMS);
        for index in [DELAY, FADE] {
            values[RETRIGGER] = 0.0;
            assert!(inactive(&PARAMS, &values, index));
            values[RETRIGGER] = 2.0;
            assert!(!inactive(&PARAMS, &values, index));
        }
        assert!(!inactive(&PARAMS, &values, SOFTEN));
    }

    #[test]
    fn mode_off_and_single_oscillator_gray_their_parameters() {
        let infos = [ARP_MODE, ARP_RATE, OSCILLATORS, OSC2_LEVEL];
        assert!(inactive(&infos, &[0.0, 0.0, 0.0, 0.0], 1));
        assert!(!inactive(&infos, &[1.0, 0.0, 0.0, 0.0], 1));
        assert!(
            !inactive(&infos, &[0.0, 0.0, 0.0, 0.0], 0),
            "the mode itself"
        );
        assert!(inactive(&infos, &[0.0, 0.0, 0.0, 0.0], 3));
        assert!(!inactive(&infos, &[0.0, 0.0, 1.0, 0.0], 3));
    }

    #[test]
    fn sections_follow_the_groups_or_the_layout() {
        let infos = [
            TIME.in_group("Delay"),
            SYNC.in_group("Delay"),
            DETUNE.in_group("Voices"),
            TIME,
        ];
        let names: Vec<_> = sections(&infos, None)
            .into_iter()
            .map(|s| (s.name, s.params))
            .collect();
        assert_eq!(
            names,
            [("Delay", vec![0, 1]), ("Voices", vec![2]), ("", vec![3])]
        );
        assert!(sections(&[], None).is_empty());

        let layout: HandLayout = &[("Sync", &["Sync", "Nothing"]), ("Main", &["Time"])];
        let names: Vec<_> = sections(&[TIME, SYNC, DETUNE], Some(layout))
            .into_iter()
            .map(|s| (s.name, s.params))
            .collect();
        assert_eq!(
            names,
            [("Sync", vec![1]), ("Main", vec![0]), ("More", vec![2])]
        );
    }

    #[test]
    fn envelopes_need_all_four_stages_with_one_prefix() {
        use sounder_dsp::Unit;
        let p = |name| ParamInfo::linear(name, 0.0, 1.0, 0.5, Unit::None);
        let infos = [
            p("Amp attack"),
            p("Amp decay"),
            p("Amp sustain"),
            p("Amp release"),
            p("Filter decay"),
            p("Filter sustain"),
            p("Attack"),
            p("Decay"),
            p("Sustain"),
            p("Release"),
            p("Pitch env release level"),
        ];
        let all: Vec<usize> = (0..infos.len()).collect();
        assert_eq!(envelopes(&infos, &all), vec![[0, 1, 2, 3], [6, 7, 8, 9]]);
        assert!(envelopes(&infos, &[4, 5, 10]).is_empty());
    }

    #[test]
    fn short_names_drop_the_section_name() {
        assert_eq!(short_name("Mid 1 freq", "Mid 1"), "Freq");
        assert_eq!(short_name("Osc 1 wave", "osc 1"), "Wave");
        assert_eq!(short_name("Low", "Low"), "Low");
        assert_eq!(short_name("Lowpass", "Low"), "Lowpass");
        assert_eq!(short_name("Cutoff", ""), "Cutoff");
    }
}
