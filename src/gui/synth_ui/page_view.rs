//! One page of a synth plugin: its blocks with their titles, displays and knobs.

use eframe::egui::{self, Id, RichText, Ui, vec2};
use sounder_ui::knob::{KNOB_CELL, KnobStyle};

use super::block_display::BlockDisplay;
use super::tabs::one_page_button;
use crate::controller::LearnTarget;
use crate::gui::actions::Action;
use crate::gui::params::Knobs;
use crate::gui::synth_displays::DISPLAY_HEIGHT;
use crate::gui::synth_layouts::{Block, Display, Page};
use crate::gui::synth_skin::Hero;
use crate::gui::synth_view::SynthView;
use crate::gui::{step_sequencer, synth_hero, synth_skin};

/// The most knob columns of a block: two rows of an FM6 operator.
const MAX_COLUMNS: usize = 11;

/// The parts of a synth plugin panel that its pages need.
pub(super) struct PageView<'a, 'k, L, A> {
    pub(super) synth: SynthView<'a>,
    pub(super) knobs: &'a Knobs<'k, L, A>,
    /// A frame around each block in place of the separator.
    pub(super) frames: bool,
    /// The one-page form: the display of a block goes into a free knob cell.
    pub(super) one_page: bool,
    /// The hero view of the page (the first page of a synth with a hero).
    pub(super) hero: Option<Hero>,
}

/// The knob rows of a block on the one page of Mono.
const ONE_PAGE_ROWS: usize = 3;

/// The height in points that the open sequencer of Mono needs under the knobs.
const SEQUENCER_HEIGHT: f32 = 175.0;

/// A block of the page with its parameters and its place in the grid.
struct ShownBlock<'a> {
    block: &'a Block,
    /// The title with the selected FM6 operator.
    title: String,
    /// The words that all parameter names start with, or the title.
    section: String,
    params: Vec<usize>,
    /// The number of knob columns.
    columns: usize,
    /// Tells if the last row has a cell without a knob.
    has_free_cell: bool,
}

impl<L, A> PageView<'_, '_, L, A>
where
    L: Fn(usize) -> Option<LearnTarget>,
    A: Fn(usize, f32) -> Action,
{
    /// Show the blocks of page `shown`. With `more`, a one-page synth shows
    /// the button `Mod ▸` after its blocks: give `true` when the user clicks it.
    pub(super) fn show(
        &self,
        ui: &mut Ui,
        shown: &Page,
        more: bool,
        actions: &mut Vec<Action>,
    ) -> bool {
        if self.hero == Some(Hero::OnePage) {
            return self.hardware(ui, shown, more, actions);
        }
        let mut open = false;
        ui.horizontal_top(|ui| {
            self.blocks(ui, shown, actions);
            if more {
                let mut page = 0;
                one_page_button(ui, &mut page, Some(1));
                open = page == 1;
            }
        });
        open
    }

    /// Show the blocks of page `shown` side by side.
    fn blocks(&self, ui: &mut Ui, shown: &Page, actions: &mut Vec<Action>) {
        if self.one_page {
            // One page keeps the blocks close and the step menus narrow.
            let spacing = ui.spacing_mut();
            spacing.item_spacing.x = 4.0;
            spacing.button_padding.x = 2.0;
            spacing.icon_width = 8.0;
            spacing.icon_spacing = 2.0;
        }
        for (n, block) in shown.blocks.iter().enumerate() {
            // A page of MDRC has its own frames.
            let is_page = matches!(block.display, Display::Mdrc(_));
            if self.frames && !is_page {
                egui::Frame::new()
                    .stroke(egui::Stroke::new(1.0, ui.visuals().selection.bg_fill))
                    .corner_radius(3)
                    .inner_margin(3)
                    .show(ui, |ui| self.block(ui, block, actions));
            } else {
                if n > 0 {
                    let gap = if self.one_page { 2.0 } else { 6.0 };
                    ui.add(egui::Separator::default().spacing(gap));
                }
                self.block(ui, block, actions);
            }
        }
    }

    /// Show the one page of Mono: the module frames in the signal order (a
    /// row that scrolls sideways when the panel is narrow) and the note
    /// sequencer under them. A panel that is too low for the open
    /// sequencer folds it into one row; a click on `SEQ` opens it in place
    /// of the modules. Give `true` when the user clicks `Mod ▸`.
    fn hardware(&self, ui: &mut Ui, shown: &Page, more: bool, actions: &mut Vec<Action>) -> bool {
        let id = Id::unique(("mono sequencer open", self.synth.track.0));
        let mut open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
        let rows_height = (KNOB_CELL.y * self.knobs.scale() + 2.0) * ONE_PAGE_ROWS as f32 + 24.0;
        let room = ui.available_height() >= rows_height + SEQUENCER_HEIGHT;
        let mut mod_page = false;
        if room || !open {
            egui::ScrollArea::horizontal()
                .id_salt(("mono modules", self.synth.track.0))
                .max_width(synth_hero::visible_width(ui))
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    // A row that starts low: `horizontal_top` would take
                    // the full height of the scroll area.
                    let row = egui::Layout::left_to_right(egui::Align::Min);
                    ui.allocate_ui_with_layout(vec2(ui.available_width(), 0.0), row, |ui| {
                        self.blocks(ui, shown, actions);
                    });
                });
        }
        ui.horizontal(|ui| {
            if step_sequencer::strip(
                ui,
                self.synth.controller,
                self.synth.track,
                open || room,
                actions,
            ) {
                open = !open;
            }
            if more {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let mut page = 0;
                    one_page_button(ui, &mut page, Some(1));
                    mod_page = page == 1;
                });
            }
        });
        if room || open {
            step_sequencer::show(ui, self.synth.controller, self.synth.track, actions);
        }
        ui.data_mut(|d| d.insert_temp(id, open));
        mod_page
    }

    /// Show one block: its title, its display and its knobs.
    fn block(&self, ui: &mut Ui, block: &Block, actions: &mut Vec<Action>) {
        if let Display::Mdrc(_) = block.display {
            self.display(ui, block, egui::Vec2::ZERO, actions);
            return;
        }
        let shown = self.shown_block(ui, block);
        if let Display::Unison(_) = block.display {
            self.unison_block(ui, &shown, actions);
            return;
        }
        ui.vertical(|ui| {
            self.title(ui, &shown.title);
            self.picture(ui, &shown, actions);
            self.block_knobs(ui, &shown, actions);
        });
    }

    /// Give `block` with its parameters and its columns.
    fn shown_block<'b>(&self, ui: &Ui, block: &'b Block) -> ShownBlock<'b> {
        let infos = self.synth.infos;
        let op = synth_hero::operator(ui.ctx(), self.synth.track);
        let params = block.params_of(infos, op);
        let title = block.title.replace('#', &op.to_string());
        // The table view is tall: its knobs go in one row. The one page of
        // Mono has three rows.
        let rows = match block.display {
            Display::Table { .. } => 1,
            _ if self.hero == Some(Hero::OnePage) => ONE_PAGE_ROWS,
            _ => 2,
        };
        // A wide step menu takes more columns (see `params::step_span`).
        let spans: usize = params.iter().map(|&i| self.knobs.span(ui, i)).sum();
        let columns = spans.div_ceil(rows).clamp(1, MAX_COLUMNS);
        let names: Vec<&str> = params.iter().map(|&i| infos[i].name).collect();
        let prefix = common_words(&names);
        ShownBlock {
            block,
            section: if prefix.is_empty() {
                title.clone()
            } else {
                prefix
            },
            title,
            params,
            columns,
            has_free_cell: spans < rows * columns,
        }
    }

    /// Show the title of a block.
    fn title(&self, ui: &mut Ui, title: &str) {
        let text = if self.hero == Some(Hero::OnePage) {
            RichText::new(title.to_uppercase())
                .small()
                .strong()
                .monospace()
        } else {
            RichText::new(title).small().strong()
        };
        // No wrap: a block right of the view has no width left.
        ui.add(egui::Label::new(text).extend());
    }

    /// Show the display of a block over its knobs. One page has a room only
    /// for a display without knobs.
    fn picture(&self, ui: &mut Ui, shown: &ShownBlock<'_>, actions: &mut Vec<Action>) {
        let cell = KNOB_CELL * self.knobs.scale();
        if let Some(width) = picture_width(&shown.block.display) {
            // The picture is as high as a display and the knobs, or as the knobs.
            let display = if self.one_page { 0.0 } else { DISPLAY_HEIGHT };
            let size = vec2(width, display + cell.y * 2.0 + 2.0);
            self.display(ui, shown.block, size, actions);
        } else if !self.one_page {
            let width = (cell.x + 4.0) * shown.columns.max(2) as f32;
            self.display(ui, shown.block, vec2(width, DISPLAY_HEIGHT), actions);
        }
    }

    /// Show the knobs of a block. One page shows a small display in the free
    /// cell after the knobs.
    fn block_knobs(&self, ui: &mut Ui, shown: &ShownBlock<'_>, actions: &mut Vec<Action>) {
        let cell = KNOB_CELL * self.knobs.scale();
        let is_small = matches!(
            shown.block.display,
            Display::Wave { .. } | Display::Mix { .. } | Display::Lfo(_)
        );
        let mut cells = shown.params.clone();
        if self.one_page && is_small && shown.has_free_cell {
            cells.push(DISPLAY_CELL);
        }
        self.knobs
            .rows(ui, &cells, shown.columns, 2.0, |ui, index| {
                if index == DISPLAY_CELL {
                    ui.allocate_ui(cell, |ui| {
                        ui.add_space(cell.y * 0.2);
                        let size = vec2(cell.x, cell.y * 0.6);
                        self.display(ui, shown.block, size, actions);
                    });
                } else {
                    self.knobs.control(ui, index, &shown.section, actions);
                }
            });
    }

    /// Show the hero block of Supernova: its title, the unison display and
    /// the hero knobs at the right of it.
    fn unison_block(&self, ui: &mut Ui, shown: &ShownBlock<'_>, actions: &mut Vec<Action>) {
        let hero = self.knobs.styled(KnobStyle::Ring, synth_skin::HERO_DENSITY);
        let cell = KNOB_CELL * synth_skin::HERO_DENSITY;
        let columns = shown.params.len().div_ceil(2).max(1);
        let title = format!("{} · UNISON", shown.title.to_uppercase());
        ui.vertical(|ui| {
            ui.label(RichText::new(title).small().strong());
            ui.horizontal_top(|ui| {
                let size = vec2(UNISON_WIDTH, cell.y * 2.0 + 2.0);
                self.display(ui, shown.block, size, actions);
                hero.rows(ui, &shown.params, columns, 2.0, |ui, index| {
                    hero.control(ui, index, &shown.section, actions);
                });
            });
        });
    }

    /// Show the display of `block` in `size`.
    fn display(&self, ui: &mut Ui, block: &Block, size: egui::Vec2, actions: &mut Vec<Action>) {
        let display = BlockDisplay {
            synth: self.synth,
            knobs: self.knobs,
            block,
            size,
        };
        display.show(ui, actions);
    }
}

/// Give the width in points of a display that is a block of its own without
/// knobs, or `None` for the other displays.
fn picture_width(display: &Display) -> Option<f32> {
    match display {
        Display::FmEnvelopes => Some(200.0),
        Display::SketchFilter => Some(190.0),
        _ => None,
    }
}

/// The width of the unison display of Supernova in points.
const UNISON_WIDTH: f32 = 250.0;

/// The parameter index that stands for the small display of a one-page
/// block in [`Knobs::rows`] (no parameter has it).
const DISPLAY_CELL: usize = usize::MAX;

/// Give the words that all `names` start with (more than one name), for
/// short knob labels: `Filter` for `Filter attack` and `Filter decay`.
fn common_words(names: &[&str]) -> String {
    let [first, rest @ ..] = names else {
        return String::new();
    };
    if rest.is_empty() {
        return String::new();
    }
    let mut words: Vec<&str> = first.split(' ').collect();
    words.pop();
    for name in rest {
        let theirs: Vec<&str> = name.split(' ').collect();
        let same = words
            .iter()
            .zip(&theirs)
            .take_while(|(a, b)| a == b)
            .count();
        words.truncate(same.min(theirs.len().saturating_sub(1)));
    }
    words.join(" ")
}

#[cfg(test)]
mod tests;
