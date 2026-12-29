//! One oscillator: the waves, the scope, the pitch and the envelope.

use eframe::egui::{Rect, Sense, Stroke, Ui, WidgetInfo, pos2, vec2};
use sounder_mdrc::{WavePicture, Waves, index};

use super::scope::{self, Points};
use super::{GAP, MdrcPanel, block, row, row_height, title};
use crate::controller::LearnTarget;
use crate::gui::actions::Action;
use crate::gui::info::Hint;

/// The buttons of the waves: the letter and the name, in the order of the chip bits.
const WAVES: [(&str, &str); 4] = [
    ("T", "Triangle"),
    ("S", "Saw"),
    ("P", "Pulse"),
    ("N", "Noise"),
];

/// The letters of the envelope menus and their places in the parameters of an oscillator.
const STAGES: [(&str, usize); 4] = [
    ("A", index::ATTACK),
    ("D", index::DECAY),
    ("S", index::SUSTAIN),
    ("R", index::RELEASE),
];

/// Give the oscillator (from 0) before `osc`: it gives the ring modulation and the sync.
fn source_of(osc: usize) -> usize {
    (osc + 2) % 3
}

impl<L, A> MdrcPanel<'_, '_, L, A>
where
    L: Fn(usize) -> Option<LearnTarget>,
    A: Fn(usize, f32) -> Action,
{
    /// Give the pitch of oscillator `osc` in semitones from the key.
    fn pitch(&self, osc: usize) -> f32 {
        let first = index::OSC[osc];
        self.synth.value(first + index::SEMITONES) + self.synth.value(first + index::FINE) / 100.0
    }

    /// Give the calculated wave of oscillator `osc` as its knobs set it.
    fn calculated(&self, osc: usize) -> Points {
        let first = index::OSC[osc];
        let picture = WavePicture {
            version: self.version(),
            waves: Waves::from_bits(self.synth.value(first + index::WAVE) as u8),
            width: self.synth.value(first + index::PULSE_WIDTH),
            ring: self.is_on(first + index::RING),
            sync: self.is_on(first + index::SYNC),
            source: ((self.pitch(source_of(osc)) - self.pitch(osc)) / 12.0).exp2(),
        };
        picture.points()
    }

    /// Give the calculated sum of the oscillators, for the scope of the output at rest.
    pub(super) fn calculated_output(&self) -> Points {
        let pitches: [f32; 3] = std::array::from_fn(|osc| self.pitch(osc));
        let waves: [Points; 3] = std::array::from_fn(|osc| self.calculated(osc));
        let playing: Vec<usize> = (0..3)
            .filter(|osc| self.synth.value(index::OSC[*osc] + index::WAVE) > 0.0)
            .collect();
        let lowest = playing
            .iter()
            .fold(f32::MAX, |low, osc| low.min(pitches[*osc]));
        std::array::from_fn(|n| {
            let part = |osc: &usize| {
                let speed = ((pitches[*osc] - lowest) / 12.0).exp2();
                waves[*osc][(n as f32 * speed) as usize % waves[*osc].len()]
            };
            playing.iter().map(part).sum::<f32>() / playing.len().max(1) as f32
        })
    }

    /// Show oscillator `osc` (from 0) in a block of `size`.
    pub(super) fn oscillator(
        &self,
        ui: &mut Ui,
        osc: usize,
        size: eframe::egui::Vec2,
        actions: &mut Vec<Action>,
    ) {
        let first = index::OSC[osc];
        let line = row_height(ui);
        // Two rows of buttons, the knobs and four gaps: the rest is for the two pictures.
        let pictures = size.y - 2.0 * line - self.room.knob().y - 4.0 * GAP;
        let scope = (pictures * 0.52).round();
        block(ui, size, |ui| {
            row(ui, line, |ui| self.wave_row(ui, osc, actions));
            self.scope(ui, osc, vec2(size.x, scope));
            row(ui, self.room.knob().y, |ui| {
                ui.spacing_mut().item_spacing.x = self.knob_gap();
                for (place, name) in [
                    (index::PULSE_WIDTH, "Width"),
                    (index::SEMITONES, "Semi"),
                    (index::FINE, "Fine"),
                ] {
                    self.knob(ui, first + place, name, actions);
                }
                ui.vertical(|ui| self.links(ui, osc, actions));
            });
            self.envelope(ui, osc, vec2(size.x, pictures - scope), actions);
            row(ui, line, |ui| {
                let width = (size.x - 3.0 * GAP) / 4.0;
                for (letter, place) in STAGES {
                    self.steps(ui, (width, letter), first + place, actions);
                }
            });
        });
    }

    /// Show the title, the wave buttons and the two switches of oscillator `osc`.
    fn wave_row(&self, ui: &mut Ui, osc: usize, actions: &mut Vec<Action>) {
        const TITLES: [&str; 3] = ["Osc 1", "Osc 2", "Osc 3"];
        let first = index::OSC[osc];
        let wave = first + index::WAVE;
        let set = self.synth.value(wave) as u8;
        ui.spacing_mut().item_spacing.x = 2.0;
        title(ui, self.room.wide(32.0), TITLES[osc]);
        for (bit, (letter, name)) in WAVES.into_iter().enumerate() {
            let hint = format!(
                "{name} wave of oscillator {}. Two or more waves at the same time: the chip makes a \
                 new, thinner wave from them.",
                osc + 1
            );
            let new = f32::from(set ^ 1 << bit);
            let state = (wave, new, set >> bit & 1 != 0);
            self.button(ui, (self.room.wide(19.0), letter, &hint), state, actions);
        }
        ui.add_space(5.0);
        let filter = "The oscillator goes through the filter";
        let place = first + index::TO_FILTER;
        self.switch(ui, (self.room.wide(34.0), "Filter", filter), place, actions);
        let key = "On: the pitch follows the keys. Off: the oscillator plays the note C3 at each key, \
                   for example for drums and as a source of the ring modulation.";
        let place = first + index::KEY_FOLLOW;
        self.switch(ui, (self.room.wide(26.0), "Key", key), place, actions);
    }

    /// Show the switches of the ring modulation and the sync over each other.
    fn links(&self, ui: &mut Ui, osc: usize, actions: &mut Vec<Action>) {
        let source = source_of(osc) + 1;
        let first = index::OSC[osc];
        ui.add_space(4.0);
        let hint = format!(
            "Ring modulation: oscillator {source} changes the triangle of this oscillator. It needs the \
             wave T."
        );
        let text = format!("Ring {source}");
        let width = self.room.knob().x;
        self.switch(ui, (width, &text, &hint), first + index::RING, actions);
        let hint =
            format!("Hard sync: oscillator {source} starts the wave of this oscillator again.");
        let text = format!("Sync {source}");
        self.switch(ui, (width, &text, &hint), first + index::SYNC, actions);
    }

    /// Show the scope of oscillator `osc`.
    fn scope(&self, ui: &mut Ui, osc: usize, size: eframe::egui::Vec2) {
        let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
        let name = format!("Osc {} scope", osc + 1);
        response.widget_info(|| WidgetInfo::labeled(eframe::egui::Role::Image, true, &name));
        response.hint(
            "Two periods of the wave with the level of its envelope, in the newest note. Without a \
             note: the wave of the knobs, dim.",
        );
        if !ui.is_rect_visible(rect) {
            return;
        }
        match self.live.as_ref().filter(|live| live.sounding[osc]) {
            Some(live) => {
                let points = &live.scopes[osc];
                scope::paint(ui, rect, points, scope::gain(points), true);
            }
            None => scope::paint(ui, rect, &self.calculated(osc), 1.0, false),
        }
    }

    /// Show the envelope of oscillator `osc` with its handles and its level now.
    fn envelope(
        &self,
        ui: &mut Ui,
        osc: usize,
        size: eframe::egui::Vec2,
        actions: &mut Vec<Action>,
    ) {
        let stages = STAGES.map(|(_, place)| index::OSC[osc] + place);
        let (response, _) = self.knobs.envelope(ui, size, stages, actions);
        let level = self.live.as_ref().map_or(0.0, |live| live.envelopes[osc]);
        if level > 0.0 {
            let rect = response.rect;
            let y = rect.bottom() - 2.0 - (rect.height() - 4.0) * level.min(1.0);
            let color = ui.visuals().strong_text_color();
            let painter = ui.painter_at(rect);
            let bar = Rect::from_min_max(pos2(rect.right() - 4.0, y), rect.right_bottom());
            painter.rect_filled(bar, 1.0, color);
            painter.hline(
                rect.x_range(),
                y,
                Stroke::new(1.0, color.gamma_multiply(0.4)),
            );
        }
    }
}
