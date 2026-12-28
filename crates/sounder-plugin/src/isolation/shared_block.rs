//! The shared memory of Sounder and a plugin process: the ring of block slots with their events.

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::ptr::NonNull;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use memmap2::MmapMut;
use sounder_core::midi::ControlKind;
use sounder_dsp::TransportInfo;

use crate::processor::BLOCK_FRAMES;

/// The number of events that one block can hold. More events wait for the next block.
pub(super) const MAX_EVENTS: usize = 256;

/// The number of block slots in the shared memory. The lag is at most `SLOTS - 1`.
pub const SLOTS: usize = 40;

/// The block states.
pub(super) const IDLE: u32 = 0;
pub(super) const REQUEST: u32 = 1;
pub(super) const DONE: u32 = 2;

/// The event kinds in an [`EventSlot`].
pub(super) const EVENT_PARAM: u32 = 1;
pub(super) const EVENT_NOTE_ON: u32 = 2;
pub(super) const EVENT_NOTE_OFF: u32 = 3;
pub(super) const EVENT_CONTROL: u32 = 4;
pub(super) const EVENT_RESET: u32 = 5;

/// One event of a block in shared memory.
#[repr(C)]
pub(super) struct EventSlot {
    pub(super) kind: AtomicU32,
    pub(super) frame: AtomicU32,
    pub(super) a: AtomicU32,
    pub(super) b: AtomicU32,
}

/// One plugin block in shared memory.
#[repr(C)]
pub(super) struct Slot {
    pub(super) state: AtomicU32,
    pub(super) event_count: AtomicU32,
    has_transport: AtomicU32,
    _reserved: AtomicU32,
    /// Playing, tempo, beats, beats per frame, numerator, denominator.
    transport: [AtomicU64; 6],
    pub(super) input: SharedStereo,
    pub(super) output: SharedStereo,
    pub(super) events: [EventSlot; MAX_EVENTS],
}

/// The samples of both sides of a block.
pub(super) type Stereo = [[f32; BLOCK_FRAMES]; 2];

/// The samples of both sides of a block in shared memory.
type SharedStereo = [[AtomicU32; BLOCK_FRAMES]; 2];

/// Copy `from` into shared memory.
pub(super) fn write_samples(from: &Stereo, to: &SharedStereo) {
    for (from, to) in from.iter().zip(to) {
        for (sample, shared) in from.iter().zip(to) {
            shared.store(sample.to_bits(), Ordering::Relaxed);
        }
    }
}

/// Copy `from` out of shared memory.
pub(super) fn read_samples(from: &SharedStereo, to: &mut Stereo) {
    for (from, to) in from.iter().zip(to) {
        for (shared, sample) in from.iter().zip(to) {
            *sample = f32::from_bits(shared.load(Ordering::Relaxed));
        }
    }
}

impl Block {
    /// Give the slot of the block with the number `number`.
    pub(super) fn slot(&self, number: u64) -> &Slot {
        &self.slots[(number % SLOTS as u64) as usize]
    }
}

impl Slot {
    /// Write the transport of the block, or that it has none.
    pub(super) fn set_transport(&self, transport: Option<&TransportInfo>) {
        let Some(info) = transport else {
            self.has_transport.store(0, Ordering::Relaxed);
            return;
        };
        let values = [
            u64::from(info.playing),
            info.tempo.to_bits(),
            info.beats.to_bits(),
            info.beats_per_frame.to_bits(),
            u64::from(info.numerator),
            u64::from(info.denominator),
        ];
        for (shared, value) in self.transport.iter().zip(values) {
            shared.store(value, Ordering::Relaxed);
        }
        self.has_transport.store(1, Ordering::Relaxed);
    }

    /// Read the transport of the block.
    pub(super) fn transport(&self) -> Option<TransportInfo> {
        (self.has_transport.load(Ordering::Relaxed) == 1).then(|| {
            let value = |i: usize| self.transport[i].load(Ordering::Relaxed);
            TransportInfo {
                playing: value(0) != 0,
                tempo: f64::from_bits(value(1)),
                beats: f64::from_bits(value(2)),
                beats_per_frame: f64::from_bits(value(3)),
                numerator: value(4) as u16,
                denominator: value(5) as u16,
                // The plugin formats have no bar origin.
                ..TransportInfo::default()
            }
        })
    }
}

/// The shared memory of one plugin.
///
/// All fields are atomics, so both processes can read and write them. All
/// zero bytes are a valid start: each slot is [`IDLE`].
#[repr(C)]
pub(crate) struct Block {
    pub(super) quit: AtomicU32,
    /// The step that the sequencer of a Sounder synth plays now (see
    /// [`sounder_synths::live_step::encode_step`]).
    pub(super) live_step: AtomicU32,
    /// The number of blocks that the audio thread sent.
    pub(super) sent: AtomicU64,
    /// The number of blocks that the child processed.
    pub(super) done: AtomicU64,
    /// The number of blocks without a result in time.
    pub(super) dropouts: AtomicU64,
    pub(super) slots: [Slot; SLOTS],
}

/// A memory map of a [`Block`].
pub(crate) struct SharedBlock {
    _map: MmapMut,
    block: NonNull<Block>,
    /// The file of the map in the process that made it. The field is after the
    /// map: Windows does not remove a file with an open map.
    file: Option<SharedFile>,
}

/// The file of a shared block. It goes with this value.
struct SharedFile(PathBuf);

impl Drop for SharedFile {
    fn drop(&mut self) {
        // The file can be gone already (it is removed after the start on Unix).
        let _ = fs::remove_file(&self.0);
    }
}

// SAFETY: `Block` has only atomic fields, so shared access from many threads
// is safe. The map lives as long as the `SharedBlock`.
unsafe impl Send for SharedBlock {}

// SAFETY: see `Send`.
unsafe impl Sync for SharedBlock {}

impl SharedBlock {
    /// Make a new shared block in the file `path`. The file goes when the block is dropped.
    pub(super) fn create(path: &Path) -> std::io::Result<Self> {
        let file = File::options()
            .read(true)
            .write(true)
            .create_new(true)
            .open(path)?;
        file.set_len(size_of::<Block>() as u64)?;
        let mut shared = Self::map(&file)?;
        shared.file = Some(SharedFile(path.to_owned()));
        Ok(shared)
    }

    /// Open the shared block of the file `path`, in the child.
    pub(super) fn open(path: &Path) -> std::io::Result<Self> {
        let file = File::options().read(true).write(true).open(path)?;
        Self::map(&file)
    }

    fn map(file: &File) -> std::io::Result<Self> {
        // SAFETY: the file is a private temporary file of Sounder and its
        // child. Both processes change the memory only through the atomic
        // fields of `Block`, so changes by the other process are expected.
        let mut map = unsafe { MmapMut::map_mut(file)? };
        let pointer = map.as_mut_ptr();
        if map.len() < size_of::<Block>() || pointer.align_offset(align_of::<Block>()) != 0 {
            return Err(std::io::Error::other("the shared memory has a wrong size"));
        }
        let block = NonNull::new(pointer.cast::<Block>())
            .ok_or_else(|| std::io::Error::other("the shared memory has no address"))?;
        Ok(Self {
            _map: map,
            block,
            file: None,
        })
    }

    /// The shared block.
    pub(super) fn get(&self) -> &Block {
        // SAFETY: `map` checked the size and the alignment, all bit patterns
        // are valid for atomics, and the map lives as long as `self`.
        unsafe { self.block.as_ref() }
    }
}

/// Give the code of a control kind in an event.
pub(super) fn control_code(kind: ControlKind) -> u32 {
    match kind {
        ControlKind::PitchBend => 0,
        ControlKind::Cc(controller) => 0x100 | u32::from(controller),
        ControlKind::ChannelPressure => 0x200,
        ControlKind::PolyPressure(pitch) => 0x300 | u32::from(pitch),
        ControlKind::NoteBend(pitch) => 0x400 | u32::from(pitch),
        ControlKind::NoteSlide(pitch) => 0x500 | u32::from(pitch),
    }
}

/// Give the control kind of an event code.
pub(super) fn control_kind(code: u32) -> ControlKind {
    let low = (code & 0xff) as u8;
    match code >> 8 {
        1 => ControlKind::Cc(low),
        2 => ControlKind::ChannelPressure,
        3 => ControlKind::PolyPressure(low),
        4 => ControlKind::NoteBend(low),
        5 => ControlKind::NoteSlide(low),
        _ => ControlKind::PitchBend,
    }
}
