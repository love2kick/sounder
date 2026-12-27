//! The signals of a track for a block, and the part that the track makes now.

use super::MAX_BLOCK;

/// The part of the block that a track makes now.
#[derive(Default)]
pub(super) struct PartState {
    /// The first frame of the part of the block that the track makes now.
    pub(super) start: usize,
    /// Tells if the instrument of the current part renders in slices between
    /// its events: then `chain` keeps the clips of a frame until the slice
    /// of the frame renders.
    pub(super) slicing: bool,
    /// The first frame of the part that the instrument did not render yet.
    pub(super) instrument_from: usize,
}

/// The signals of a track for each frame of a block.
pub(super) struct Buffers {
    /// The signal of the members and of the audio input for each frame of the block.
    /// Empty if the track gets no signal from other tracks.
    pub(super) input: Box<[(f32, f32)]>,
    /// The input of the device chain for each frame of the block, then its output.
    pub(super) chain: Box<[(f32, f32)]>,
    /// The chain before the instrument of a part adds its block, for the
    /// meter and the scope of an instrument that renders in blocks.
    pub(super) before: Box<[(f32, f32)]>,
    /// The instrument output of each frame of a part that renders the
    /// instrument in slices (see [`TrackNode::slices_instrument`](super::TrackNode::slices_instrument)).
    pub(super) instrument: Box<[(f32, f32)]>,
    /// The direct output (to the master) of each frame of the block.
    pub(super) direct: Box<[(f32, f32)]>,
    /// The send outputs of the block: frame-major, one value for each return track.
    pub(super) sends: Box<[(f32, f32)]>,
    /// The separate outputs of the instrument for each frame of the block:
    /// frame-major, one value for each return track. Empty if the instrument
    /// has no separate outputs.
    pub(super) aux: Box<[(f32, f32)]>,
    /// The signal at each [`Tap`](sounder_model::Tap) (in the order of [`Tap::ALL`](sounder_model::Tap::ALL)) for each
    /// frame of the block. Empty if no other track reads the tap.
    pub(super) taps: [Box<[(f32, f32)]>; 3],
}

impl Buffers {
    /// Make the buffers of a track with `sends` sends and `aux` separate outputs. `input` tells
    /// if it gets a signal from other tracks, `taps` which taps other tracks read.
    pub(super) fn new(sends: usize, aux: usize, input: bool, taps: [bool; 3]) -> Self {
        let block = |count: usize| vec![(0.0, 0.0); MAX_BLOCK * count].into_boxed_slice();
        Self {
            input: block(usize::from(input)),
            chain: block(1),
            before: block(1),
            instrument: block(1),
            direct: block(1),
            sends: block(sends),
            aux: block(aux),
            taps: taps.map(|used| block(usize::from(used))),
        }
    }
}
