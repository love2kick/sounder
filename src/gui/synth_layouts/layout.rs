//! The types of a layout: the pages of a synth panel, their blocks and the displays of the blocks.
//!
//! The tables of [`super`] are values of these types, and [`crate::gui::synth_ui`] draws them.

use sounder_dsp::ParamInfo;

/// The layout of the panel of a synth plugin: its pages.
pub struct SynthLayout {
    /// The pages in the order of the tabs.
    pub pages: &'static [Page],
}

/// One page of a synth layout: blocks side by side.
pub struct Page {
    /// The name of the tab.
    pub name: &'static str,
    /// The blocks of the page, from the left.
    pub blocks: &'static [Block],
}

/// One block of a page: a title, a display and a grid of knobs.
pub struct Block {
    /// The title above the block.
    pub title: &'static str,
    /// The display between the title and the knobs.
    pub display: Display,
    /// The parameter names of the knobs. A name that ends with ` *` stands
    /// for all parameters that start with the text before it (for example
    /// `Op 1 *`). A name that the synth does not have is left out.
    pub params: &'static [&'static str],
}

/// The display of a block. The parameters are names.
pub enum Display {
    /// No display.
    None,
    /// The cycle of an oscillator: the parameter of the wave (steps with
    /// wave names) and the parameter of the pulse width, if any.
    Wave {
        wave: &'static str,
        width: Option<&'static str>,
    },
    /// The cycle of a mixer of waves: the level parameter and the wave name
    /// of each source, and the parameter of the pulse width, if any.
    Mix {
        levels: &'static [(&'static str, &'static str)],
        width: Option<&'static str>,
    },
    /// The filter curve: the type (steps with "low", "band", "high" or
    /// "notch" in the names), the slope (a step name with "24" is steep),
    /// the cutoff in Hz, the resonance (0 to 1), and the envelope amount in
    /// octaves with the attack, decay, sustain and release of its envelope.
    Filter {
        kind: &'static str,
        slope: Option<&'static str>,
        cutoff: &'static str,
        resonance: &'static str,
        envelope: Option<(&'static str, [&'static str; 4])>,
    },
    /// An envelope: the attack, decay, sustain and release parameters.
    Envelope([&'static str; 4]),
    /// An LFO: the shape (the LFO shapes of Sounder, `None` for a sine),
    /// the free rate in Hz and the sync step parameter (the sync names of Sounder).
    Lfo {
        shape: Option<&'static str>,
        rate: &'static str,
        sync: Option<&'static str>,
    },
    /// The wavetable of a synth plugin with a user table (Supernova): the
    /// 3D view of the table of the step parameter `table` (the built-in
    /// tables, then "User") with the position parameter `position`, and the
    /// buttons of the user table.
    Table {
        table: &'static str,
        position: &'static str,
    },
    /// The routing page of FM6 (see [`crate::gui::fm_routing`]): the operator
    /// graph, the matrix and the output levels of the operators as `Bar`
    /// knobs. It shows the parameters of [`Display::params`].
    FmRouting,
    /// The note sequencer of Mono (see [`crate::gui::step_sequencer`]): the steps
    /// of its note lane in the Mod kit.
    Sequencer,
    /// The unison spread of Supernova (see [`crate::gui::synth_hero::unison`]),
    /// the hero of its first page: the wave, the detune and the mix of the
    /// side saws, the unison voices and their detune. The knobs of the
    /// block are the hero knobs: larger and at the right of the display.
    Unison {
        wave: &'static str,
        detune: &'static str,
        mix: &'static str,
        unison: &'static str,
        spread: &'static str,
    },
    /// The operator buttons of FM6 and the ratio and level of the selected
    /// operator (see [`crate::gui::synth_hero::operator_header`]).
    FmOperator,
    /// The envelopes of the operators of FM6 (see [`crate::gui::fm_envelopes`]).
    FmEnvelopes,
    /// The filter curve of Sketch (see [`crate::gui::sketch_filter`]), on its one page.
    SketchFilter,
    /// The home page of Workstation: the program list, the zone map and
    /// the part strips (see [`crate::gui::synth_hero::rompler`]).
    Rompler,
}

#[cfg(test)]
impl Display {
    /// Give the parameter names (as in [`Block::params`]) that the display
    /// shows and changes in place of knobs.
    pub fn params(&self) -> &'static [&'static str] {
        match self {
            Self::FmRouting => &[
                "FM *",
                "Out 1",
                "Out 2",
                "Out 3",
                "Out 4",
                "Out 5",
                "Out 6",
                "Out 7",
                "Out 8",
                "Op 1 output level",
                "Op 2 output level",
                "Op 3 output level",
                "Op 4 output level",
                "Op 5 output level",
                "Op 6 output level",
                "Op 7 output level",
                "Op 8 output level",
            ],
            _ => &[],
        }
    }
}

/// Give the parameter indices of the knobs of `block` (see
/// [`Block::params`]) with the selected FM6 operator `op` in place of `#`.
pub fn block_params_of(block: &Block, infos: &[ParamInfo], op: usize) -> Vec<usize> {
    block
        .params
        .iter()
        .map(|pattern| pattern.replace('#', &op.to_string()))
        .flat_map(|pattern| {
            (0..infos.len())
                .filter(|&i| matches(&pattern, infos[i].name))
                .collect::<Vec<_>>()
        })
        .collect()
}

/// Tell if a parameter `name` matches a name `pattern` of a block (see [`Block::params`]).
pub fn matches(pattern: &str, name: &str) -> bool {
    match pattern.strip_suffix(" *") {
        Some(prefix) => name.starts_with(prefix),
        None => name == pattern,
    }
}
