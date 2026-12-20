//! The modulator state of one voice: the LFOs, the envelopes and the lanes
//! of the kit, and the note triggers.

use sounder_core::transport::TransportInfo;

use crate::envelope::Dahdsr;
use crate::lfo::LfoState;
use crate::matrix::Matrix;
use crate::patch::Kit;
use crate::performer::LaneState;
use crate::source::{MAX_ENVELOPES, MAX_LANES, MAX_LFOS, Source, SourceValues};

/// What the modulators of a voice need for one control block.
#[derive(Debug, Clone, Copy)]
pub struct VoiceContext<'a> {
    /// The transport at the block start.
    pub transport: &'a TransportInfo,
    /// The length of the control block in seconds.
    pub seconds: f32,
    /// The number of the first kit LFO among the LFOs of the synth (see [`crate::ModPatch`]).
    pub first_lfo: usize,
    /// The number of the first kit envelope among the envelopes of the synth.
    pub first_envelope: usize,
}

/// The modulator state of one voice.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct VoiceMods {
    lfos: [LfoState; MAX_LFOS],
    envelopes: [Dahdsr; MAX_ENVELOPES],
    lanes: [LaneState; MAX_LANES],
    /// Tells if the next block is the first one of a note.
    note_on: bool,
    /// Tells if the next block is the first one after the note end.
    note_off: bool,
}

impl VoiceMods {
    /// Start a note: the LFOs, the envelopes and the lanes start again.
    pub fn start(&mut self, kit: &Kit) {
        for (state, lfo) in self.lfos.iter_mut().zip(kit.lfos()) {
            state.start(&lfo.settings);
        }
        for envelope in &mut self.envelopes {
            envelope.gate_on();
        }
        for (state, lane) in self.lanes.iter_mut().zip(kit.lanes()) {
            state.start(lane);
        }
        self.note_on = true;
        self.note_off = false;
    }

    /// End the note: the envelopes release.
    pub fn release(&mut self) {
        for lfo in &mut self.lfos {
            lfo.release();
        }
        for envelope in &mut self.envelopes {
            envelope.gate_off();
        }
        self.note_off = true;
    }

    /// Write the values of the kit modulators that a route uses into
    /// `sources` and move the modulators one control block on.
    pub fn next_values(
        &mut self,
        kit: &Kit,
        matrix: &Matrix,
        context: &VoiceContext<'_>,
        sources: &mut SourceValues,
    ) {
        sources[Source::NoteOn.index()] = f32::from(u8::from(self.note_on));
        sources[Source::NoteOff.index()] = f32::from(u8::from(self.note_off));
        self.note_on = false;
        self.note_off = false;
        let seconds = context.seconds;
        for (index, (state, lfo)) in self.lfos.iter_mut().zip(kit.lfos()).enumerate() {
            let number = context.first_lfo + index;
            let source = Source::Lfo(number as u8);
            if number < MAX_LFOS && matrix.uses(source) {
                sources[source.index()] =
                    state.next_value(&lfo.settings, &lfo.shape, context.transport, seconds);
            }
        }
        for (index, (state, def)) in self.envelopes.iter_mut().zip(kit.envelopes()).enumerate() {
            let number = context.first_envelope + index;
            let source = Source::Env(number as u8);
            if number < MAX_ENVELOPES && matrix.uses(source) {
                sources[source.index()] = state.next_level(def, seconds);
            }
        }
        for (index, (state, lane)) in self.lanes.iter_mut().zip(kit.lanes()).enumerate() {
            let source = Source::Lane(index as u8);
            if matrix.uses(source) {
                sources[source.index()] = state.next_value(lane, context.transport, seconds);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::envelope::EnvDef;
    use crate::lfo::LfoDef;
    use crate::patch::ModPatch;
    use crate::route::Route;
    use crate::source::SOURCE_COUNT;

    #[test]
    fn values_of_used_modulators_and_triggers() {
        let patch = ModPatch {
            routes: vec![
                Route::new(Source::Lfo(2), 0, 1.0),
                Route::new(Source::Env(3), 1, 1.0),
            ],
            lfos: vec![LfoDef::default()],
            envelopes: vec![EnvDef {
                attack: 0.0,
                decay: 0.0,
                sustain: 0.25,
                ..EnvDef::default()
            }],
            ..ModPatch::default()
        };
        let kit = Kit::new(&patch);
        let mut matrix = Matrix::new();
        matrix.build([], kit.routes(), 8, |_| false);
        let transport = TransportInfo::default();
        let context = VoiceContext {
            transport: &transport,
            seconds: 0.125,
            first_lfo: 2,
            first_envelope: 3,
        };
        let mut voice = VoiceMods::default();
        voice.start(&kit);
        let mut sources = [0.0; SOURCE_COUNT];
        voice.next_values(&kit, &matrix, &context, &mut sources);
        assert_eq!(sources[Source::NoteOn.index()], 1.0);
        voice.next_values(&kit, &matrix, &context, &mut sources);
        assert_eq!(sources[Source::NoteOn.index()], 0.0);
        // The default LFO (2 Hz triangle) is at phase 0.25 after 1/8 s: the top.
        assert_eq!(sources[Source::Lfo(2).index()], 1.0);
        assert_eq!(sources[Source::Env(3).index()], 0.25);
        voice.release();
        voice.next_values(&kit, &matrix, &context, &mut sources);
        assert_eq!(sources[Source::NoteOff.index()], 1.0);
    }
}
