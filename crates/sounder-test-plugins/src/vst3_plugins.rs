//! VST3 test plugins of Sounder, in the same library file as the CLAP test plugins.
//!
//! - [`VST3_GAIN_CID`]: "Sounder Test VST3 Gain", a stereo gain effect with a
//!   separate controller. Parameter [`VST3_GAIN_PARAM_GAIN`] is the gain
//!   factor `2 × normalized` (default 1), [`VST3_GAIN_PARAM_MODE`] has three
//!   steps: normal, mute and invert. It delays the signal by
//!   [`VST3_GAIN_LATENCY`] frames and reports this latency. Its second input
//!   bus is a side-chain (aux) bus: the effect adds it to the output.
//! - [`VST3_SINE_CID`]: "Sounder Test VST3 Sine", a polyphonic sine
//!   instrument in one object (component and controller). Parameter
//!   [`VST3_SINE_PARAM_VOLUME`] is the volume factor. It maps MIDI CC 7 to
//!   the volume (`IMidiMapping`), and plays the notes of its event input. A
//!   tuning note expression (`kTuningTypeID`) changes the pitch of one note.
//!   It has a window for the volume.
//! - [`VST3_WINDOW_CID`]: "Sounder Test VST3 Window", the gain effect again.
//!   It has a window for the gain.
//!
//! Both save their parameter values in the component state. Sounder finds
//! them when the library is in a bundle `<name>.vst3/Contents/<arch>-linux/<name>.so`.

use std::cell::{Cell, RefCell};
use std::ffi::{c_char, c_void};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::calls::note;
use vst3::Steinberg::Vst::{
    BusDirection, BusDirections_, BusInfo, BusInfo_::BusFlags_, BusTypes_, CtrlNumber, Event,
    Event_::EventTypes_, IAudioProcessor, IAudioProcessorTrait, IComponent, IComponentHandler,
    IComponentTrait, IEditController, IEditControllerTrait, IEventListTrait, IMidiMapping,
    IMidiMappingTrait, IParamValueQueueTrait, IParameterChangesTrait, IUnitInfo, IUnitInfoTrait,
    IoMode, MediaType, MediaTypes, MediaTypes_, NoteExpressionTypeIDs_, ParamID, ParamValue,
    ParameterInfo, ParameterInfo_::ParameterFlags_, ProcessData, ProcessSetup, ProgramListID,
    ProgramListInfo, RoutingInfo, SpeakerArr, SpeakerArrangement, String128, TChar, UnitID,
    UnitInfo, kNoParentUnitId, kRootUnitId,
};
use vst3::Steinberg::{
    FIDString, FUnknown, IBStream, IBStreamTrait, IPlugView, IPluginBaseTrait, IPluginFactory,
    IPluginFactory2, IPluginFactory2Trait, IPluginFactoryTrait, PClassInfo,
    PClassInfo_::ClassCardinality_, PClassInfo2, PFactoryInfo, PFactoryInfo_::FactoryFlags_, TBool,
    TUID, int16, int32, kInvalidArgument, kNotImplemented, kResultFalse, kResultOk, kResultTrue,
    tresult, uint32,
};
use vst3::{Class, ComPtr, ComRef, ComWrapper, uid};

/// The class ID of the VST3 gain effect, as Sounder shows it.
pub const VST3_GAIN_CID: &str = "5D2A1E3F6C9B4A7D8E0F1A2B3C4D5E6F";
/// The class ID of the VST3 sine instrument, as Sounder shows it.
pub const VST3_SINE_CID: &str = "7A1B2C3D4E5F40618293A4B5C6D7E8F9";
/// The class ID of the VST3 gain effect with a window, as Sounder shows it.
pub const VST3_WINDOW_CID: &str = "3B6E8D1C52F04A97B1C3D5E7F9081A2B";
/// The parameter ID of the gain of the VST3 gain effect.
pub const VST3_GAIN_PARAM_GAIN: u32 = 1;
/// The parameter ID of the mode of the VST3 gain effect (0 normal, 1 mute, 2 invert).
pub const VST3_GAIN_PARAM_MODE: u32 = 2;
/// The latency of the VST3 gain effect in frames.
pub const VST3_GAIN_LATENCY: usize = 16;
/// The parameter ID of the volume of the VST3 sine instrument.
pub const VST3_SINE_PARAM_VOLUME: u32 = 1;

/// The type of the enums of the `vst3` crate: `i32` on Windows, `u32` on the
/// other systems.
type EnumValue = MediaTypes;

/// Give an enum value of the `vst3` crate for a signed field. The bits stay the same.
const fn signed(value: EnumValue) -> i32 {
    i32::from_ne_bytes(value.to_ne_bytes())
}

/// Give an enum value of the `vst3` crate for a field with flags. The bits stay the same.
const fn flags(value: EnumValue) -> u32 {
    u32::from_ne_bytes(value.to_ne_bytes())
}

/// The event types with the type of `Event::type`.
const NOTE_ON: u16 = EventTypes_::kNoteOnEvent as u16;
const NOTE_OFF: u16 = EventTypes_::kNoteOffEvent as u16;
const NOTE_EXPRESSION: u16 = EventTypes_::kNoteExpressionValueEvent as u16;

const GAIN_CID: TUID = uid(0x5D2A1E3F, 0x6C9B4A7D, 0x8E0F1A2B, 0x3C4D5E6F);
const GAIN_CONTROLLER_CID: TUID = uid(0x0E1D2C3B, 0x4A594867, 0x76859403, 0xA2B1C0D9);
const WINDOW_CID: TUID = uid(0x3B6E8D1C, 0x52F04A97, 0xB1C3D5E7, 0xF9081A2B);
const WINDOW_CONTROLLER_CID: TUID = uid(0x9C7A5B3D, 0x1E2F4061, 0xA8B7C6D5, 0xE4F30211);
const SINE_CID: TUID = uid(0x7A1B2C3D, 0x4E5F4061, 0x8293A4B5, 0xC6D7E8F9);

/// The steps of the mode parameter.
const MODES: [&str; 3] = ["Normal", "Mute", "Invert"];

/// The number of voices of the sine instrument.
const SINE_VOICES: usize = 8;

/// The MIDI controller of the sine volume.
const VOLUME_CC: CtrlNumber = 7;

fn copy_cstring(text: &str, buffer: &mut [c_char]) {
    for (slot, byte) in buffer.iter_mut().zip(text.bytes().chain([0])) {
        *slot = byte as c_char;
    }
    if let Some(last) = buffer.last_mut() {
        *last = 0;
    }
}

fn copy_wstring(text: &str, buffer: &mut [TChar]) {
    for (slot, unit) in buffer.iter_mut().zip(text.encode_utf16().chain([0])) {
        *slot = unit as TChar;
    }
    if let Some(last) = buffer.last_mut() {
        *last = 0;
    }
}

/// Write `values` as little-endian `f64` values to a stream.
///
/// # Safety
///
/// `stream` must be null or a valid stream.
unsafe fn write_values(stream: *mut IBStream, values: &[f64]) -> tresult {
    // SAFETY: the caller gives a valid stream or null.
    let Some(stream) = (unsafe { ComRef::from_raw(stream) }) else {
        return kInvalidArgument;
    };
    for value in values {
        let mut bytes = value.to_le_bytes();
        // SAFETY: a buffer of 8 bytes.
        unsafe { stream.write(bytes.as_mut_ptr().cast(), 8, std::ptr::null_mut()) };
    }
    kResultOk
}

/// Read `N` little-endian `f64` values from a stream.
///
/// # Safety
///
/// `stream` must be null or a valid stream.
unsafe fn read_values<const N: usize>(stream: *mut IBStream) -> Option<[f64; N]> {
    // SAFETY: the caller gives a valid stream or null.
    let stream = unsafe { ComRef::from_raw(stream) }?;
    let mut values = [0.0; N];
    for value in &mut values {
        let mut bytes = [0u8; 8];
        let mut read = 0;
        // SAFETY: a buffer of 8 bytes.
        unsafe { stream.read(bytes.as_mut_ptr().cast(), 8, &mut read) };
        if read != 8 {
            return None;
        }
        *value = f64::from_le_bytes(bytes);
    }
    Some(values)
}

/// Give the main audio bus info.
fn bus_info(media: MediaType, direction: i32, bus: &mut BusInfo, name: &str, channels: i32) {
    bus.mediaType = media;
    bus.direction = direction;
    bus.channelCount = channels;
    copy_wstring(name, &mut bus.name);
    bus.busType = signed(BusTypes_::kMain);
    bus.flags = flags(BusFlags_::kDefaultActive);
}

/// Read the last value of each parameter change of a block.
///
/// # Safety
///
/// `data` must be valid process data.
unsafe fn last_changes(data: &ProcessData, mut apply: impl FnMut(ParamID, ParamValue)) {
    // SAFETY: the host gives valid parameter changes or null.
    unsafe {
        let Some(changes) = ComRef::from_raw(data.inputParameterChanges) else {
            return;
        };
        for index in 0..changes.getParameterCount() {
            let Some(queue) = ComRef::from_raw(changes.getParameterData(index)) else {
                continue;
            };
            let count = queue.getPointCount();
            let (mut offset, mut value) = (0, 0.0);
            if count > 0 && queue.getPoint(count - 1, &mut offset, &mut value) == kResultOk {
                apply(queue.getParameterId(), value);
            }
        }
    }
}

/// Give the stereo channel buffers of bus 0 of `buses`, or `None`.
///
/// # Safety
///
/// `buses` must point at `count` valid buses with `frames` frames.
unsafe fn stereo<'a>(
    buses: *mut vst3::Steinberg::Vst::AudioBusBuffers,
    count: i32,
    frames: usize,
) -> Option<[&'a mut [f32]; 2]> {
    if count < 1 || buses.is_null() {
        return None;
    }
    // SAFETY: the caller gives valid buses with 32-bit buffers.
    unsafe {
        let bus = &*buses;
        if bus.numChannels < 2 {
            return None;
        }
        let channels = bus.__field0.channelBuffers32;
        Some([
            std::slice::from_raw_parts_mut(*channels, frames),
            std::slice::from_raw_parts_mut(*channels.add(1), frames),
        ])
    }
}

// --- Shared parameter ---

/// A parameter that a controller shares with its view.
pub(crate) struct Knob {
    /// Only the view reads the ID.
    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    pub(crate) id: ParamID,
    value: AtomicU64,
    handler: RefCell<Option<ComPtr<IComponentHandler>>>,
}

impl Knob {
    /// Make the parameter `id` with a normalized value.
    fn new(id: ParamID, value: f64) -> Rc<Self> {
        #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
        let _ = id;
        Rc::new(Self {
            #[cfg(any(target_os = "linux", target_os = "macos", windows))]
            id,
            value: AtomicU64::new(value.to_bits()),
            handler: RefCell::new(None),
        })
    }

    pub(crate) fn get(&self) -> f64 {
        f64::from_bits(self.value.load(Ordering::Relaxed))
    }

    pub(crate) fn set(&self, value: f64) {
        self.value.store(value.to_bits(), Ordering::Relaxed);
    }

    /// Keep the handler of the host for the edits of the view.
    ///
    /// # Safety
    ///
    /// `handler` must be null or a valid handler.
    unsafe fn set_handler(&self, handler: *mut IComponentHandler) {
        // SAFETY: the caller gives a valid handler or null.
        let handler = unsafe { ComRef::from_raw(handler) }.map(|h| h.to_com_ptr());
        *self.handler.borrow_mut() = handler;
    }

    /// Give a new view for the parameter: a slider window on Linux, Windows and macOS.
    fn view(self: &Rc<Self>) -> *mut IPlugView {
        #[cfg(any(target_os = "linux", target_os = "macos", windows))]
        return crate::vst3_view::new_view(self);
        #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
        std::ptr::null_mut()
    }

    /// Call the handler of the host.
    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    pub(crate) fn tell(&self, call: impl FnOnce(&ComPtr<IComponentHandler>)) {
        if let Some(handler) = &*self.handler.borrow() {
            call(handler);
        }
    }
}

// --- Gain effect ---

/// The audio side of the VST3 gain effect.
struct GainComponent {
    controller: TUID,
    gain: AtomicU64,
    mode: AtomicU64,
    delay: Cell<[[f32; VST3_GAIN_LATENCY]; 2]>,
    at: Cell<usize>,
}

impl Class for GainComponent {
    type Interfaces = (IComponent, IAudioProcessor);
}

impl GainComponent {
    fn new(controller: TUID) -> Self {
        Self {
            controller,
            gain: AtomicU64::new(0.5f64.to_bits()),
            mode: AtomicU64::new(0f64.to_bits()),
            delay: Cell::new([[0.0; VST3_GAIN_LATENCY]; 2]),
            at: Cell::new(0),
        }
    }

    fn values(&self) -> [f64; 2] {
        [
            f64::from_bits(self.gain.load(Ordering::Relaxed)),
            f64::from_bits(self.mode.load(Ordering::Relaxed)),
        ]
    }
}

impl IPluginBaseTrait for GainComponent {
    unsafe fn initialize(&self, _context: *mut FUnknown) -> tresult {
        note("create");
        kResultOk
    }

    unsafe fn terminate(&self) -> tresult {
        note("destroy");
        kResultOk
    }
}

impl IComponentTrait for GainComponent {
    unsafe fn getControllerClassId(&self, class_id: *mut TUID) -> tresult {
        // SAFETY: the host gives a place for 16 bytes.
        unsafe { *class_id = self.controller };
        kResultOk
    }

    unsafe fn setIoMode(&self, _mode: IoMode) -> tresult {
        kResultOk
    }

    unsafe fn getBusCount(&self, media: MediaType, direction: i32) -> int32 {
        match (
            media == signed(MediaTypes_::kAudio),
            direction == signed(BusDirections_::kInput),
        ) {
            (true, true) => 2,
            (true, false) => 1,
            _ => 0,
        }
    }

    unsafe fn getBusInfo(
        &self,
        media: MediaType,
        dir: i32,
        index: int32,
        bus: *mut BusInfo,
    ) -> tresult {
        let input = dir == signed(BusDirections_::kInput);
        let side = input && index == 1;
        if media != signed(MediaTypes_::kAudio) || !(index == 0 || side) || bus.is_null() {
            return kInvalidArgument;
        }
        let name = match (input, side) {
            (true, true) => "Side",
            (true, false) => "Input",
            _ => "Output",
        };
        // SAFETY: a non-null place for the info.
        let bus = unsafe { &mut *bus };
        bus_info(media, dir, bus, name, 2);
        if side {
            bus.busType = signed(BusTypes_::kAux);
            bus.flags = 0;
        }
        kResultOk
    }

    unsafe fn getRoutingInfo(&self, _in: *mut RoutingInfo, _out: *mut RoutingInfo) -> tresult {
        kNotImplemented
    }

    unsafe fn activateBus(&self, _m: MediaType, _d: i32, _i: int32, _s: TBool) -> tresult {
        kResultOk
    }

    unsafe fn setActive(&self, state: TBool) -> tresult {
        note(if state == 0 { "deactivate" } else { "activate" });
        self.delay.set([[0.0; VST3_GAIN_LATENCY]; 2]);
        kResultOk
    }

    unsafe fn setState(&self, state: *mut IBStream) -> tresult {
        note("load state");
        // SAFETY: the host gives a valid stream.
        let Some([gain, mode]) = (unsafe { read_values::<2>(state) }) else {
            return kResultFalse;
        };
        self.gain.store(gain.to_bits(), Ordering::Relaxed);
        self.mode.store(mode.to_bits(), Ordering::Relaxed);
        kResultOk
    }

    unsafe fn getState(&self, state: *mut IBStream) -> tresult {
        note("save state");
        // SAFETY: the host gives a valid stream.
        unsafe { write_values(state, &self.values()) }
    }
}

impl IAudioProcessorTrait for GainComponent {
    unsafe fn setBusArrangements(
        &self,
        inputs: *mut SpeakerArrangement,
        num_ins: int32,
        outputs: *mut SpeakerArrangement,
        num_outs: int32,
    ) -> tresult {
        // SAFETY: the host gives arrays with the counts.
        let stereo = unsafe {
            (1..=2).contains(&num_ins)
                && num_outs == 1
                && (0..num_ins as usize).all(|i| *inputs.add(i) == SpeakerArr::kStereo)
                && *outputs == SpeakerArr::kStereo
        };
        if stereo { kResultTrue } else { kResultFalse }
    }

    unsafe fn getBusArrangement(
        &self,
        _dir: i32,
        index: int32,
        arr: *mut SpeakerArrangement,
    ) -> tresult {
        if !(0..=1).contains(&index) || arr.is_null() {
            return kInvalidArgument;
        }
        // SAFETY: a non-null place for the arrangement.
        unsafe { *arr = SpeakerArr::kStereo };
        kResultOk
    }

    unsafe fn canProcessSampleSize(&self, size: int32) -> tresult {
        if size == 0 {
            kResultOk
        } else {
            kNotImplemented
        }
    }

    unsafe fn getLatencySamples(&self) -> uint32 {
        VST3_GAIN_LATENCY as uint32
    }

    unsafe fn setupProcessing(&self, _setup: *mut ProcessSetup) -> tresult {
        kResultOk
    }

    unsafe fn setProcessing(&self, state: TBool) -> tresult {
        note(if state == 0 { "stop" } else { "start" });
        kResultOk
    }

    unsafe fn process(&self, data: *mut ProcessData) -> tresult {
        // SAFETY: the host gives valid process data with 32-bit buffers.
        unsafe {
            let data = &*data;
            last_changes(data, |id, value| match id {
                VST3_GAIN_PARAM_GAIN => self.gain.store(value.to_bits(), Ordering::Relaxed),
                VST3_GAIN_PARAM_MODE => self.mode.store(value.to_bits(), Ordering::Relaxed),
                _ => {}
            });
            let frames = data.numSamples.max(0) as usize;
            let (Some(input), Some(output)) = (
                stereo(data.inputs, data.numInputs, frames),
                stereo(data.outputs, data.numOutputs, frames),
            ) else {
                return kResultOk;
            };
            // The side-chain bus is the second input bus, if the host gives it.
            let side = if data.numInputs >= 2 {
                stereo(data.inputs.add(1), 1, frames)
            } else {
                None
            };
            let [gain, mode] = self.values();
            let factor = match (mode * 2.0).round() as i32 {
                1 => 0.0,
                2 => -2.0 * gain,
                _ => 2.0 * gain,
            } as f32;
            let mut delay = self.delay.get();
            let mut at = self.at.get();
            for frame in 0..frames {
                for channel in 0..2 {
                    let old = delay[channel][at];
                    delay[channel][at] = input[channel][frame];
                    output[channel][frame] = old * factor;
                }
                if let Some(side) = &side {
                    output[0][frame] += side[0][frame];
                    output[1][frame] += side[1][frame];
                }
                at = (at + 1) % VST3_GAIN_LATENCY;
            }
            self.delay.set(delay);
            self.at.set(at);
        }
        kResultOk
    }

    unsafe fn getTailSamples(&self) -> uint32 {
        0
    }
}

/// The controller of the VST3 gain effect.
struct GainController {
    gain: Rc<Knob>,
    mode: Cell<f64>,
    /// Tells if the plugin has a window.
    window: bool,
}

impl Class for GainController {
    type Interfaces = (IEditController, IUnitInfo);
}

/// The units of the gain controller: ID, parent and name. The gain is in
/// "Output", the mode in "Output/Character".
const GAIN_UNITS: [(UnitID, UnitID, &str); 3] = [
    (kRootUnitId, kNoParentUnitId, "Root"),
    (1, kRootUnitId, "Output"),
    (2, 1, "Character"),
];

impl IUnitInfoTrait for GainController {
    unsafe fn getUnitCount(&self) -> int32 {
        GAIN_UNITS.len() as int32
    }

    unsafe fn getUnitInfo(&self, index: int32, info: *mut UnitInfo) -> tresult {
        let Some(&(id, parent, name)) = usize::try_from(index).ok().and_then(|i| GAIN_UNITS.get(i))
        else {
            return kInvalidArgument;
        };
        if info.is_null() {
            return kInvalidArgument;
        }
        // SAFETY: a non-null place for the info.
        let info = unsafe { &mut *info };
        info.id = id;
        info.parentUnitId = parent;
        copy_wstring(name, &mut info.name);
        info.programListId = -1;
        kResultOk
    }

    unsafe fn getProgramListCount(&self) -> int32 {
        0
    }

    unsafe fn getProgramListInfo(&self, _index: int32, _info: *mut ProgramListInfo) -> tresult {
        kInvalidArgument
    }

    unsafe fn getProgramName(
        &self,
        _list: ProgramListID,
        _index: int32,
        _name: *mut String128,
    ) -> tresult {
        kInvalidArgument
    }

    unsafe fn getProgramInfo(
        &self,
        _list: ProgramListID,
        _index: int32,
        _attribute: FIDString,
        _value: *mut String128,
    ) -> tresult {
        kNotImplemented
    }

    unsafe fn hasProgramPitchNames(&self, _list: ProgramListID, _index: int32) -> tresult {
        kResultFalse
    }

    unsafe fn getProgramPitchName(
        &self,
        _list: ProgramListID,
        _index: int32,
        _pitch: int16,
        _name: *mut String128,
    ) -> tresult {
        kNotImplemented
    }

    unsafe fn getSelectedUnit(&self) -> UnitID {
        kRootUnitId
    }

    unsafe fn selectUnit(&self, _unit: UnitID) -> tresult {
        kResultOk
    }

    unsafe fn getUnitByBus(
        &self,
        _media: MediaType,
        _direction: BusDirection,
        _bus: int32,
        _channel: int32,
        _unit: *mut UnitID,
    ) -> tresult {
        kNotImplemented
    }

    unsafe fn setUnitProgramData(
        &self,
        _list_or_unit: int32,
        _index: int32,
        _data: *mut IBStream,
    ) -> tresult {
        kNotImplemented
    }
}

impl IPluginBaseTrait for GainController {
    unsafe fn initialize(&self, _context: *mut FUnknown) -> tresult {
        note("create controller");
        kResultOk
    }

    unsafe fn terminate(&self) -> tresult {
        note("destroy controller");
        kResultOk
    }
}

impl IEditControllerTrait for GainController {
    unsafe fn setComponentState(&self, state: *mut IBStream) -> tresult {
        // SAFETY: the host gives a valid stream.
        let Some([gain, mode]) = (unsafe { read_values::<2>(state) }) else {
            return kResultFalse;
        };
        self.gain.set(gain);
        self.mode.set(mode);
        kResultOk
    }

    unsafe fn setState(&self, _state: *mut IBStream) -> tresult {
        kResultOk
    }

    unsafe fn getState(&self, _state: *mut IBStream) -> tresult {
        kResultOk
    }

    unsafe fn getParameterCount(&self) -> int32 {
        2
    }

    unsafe fn getParameterInfo(&self, index: int32, info: *mut ParameterInfo) -> tresult {
        if info.is_null() {
            return kInvalidArgument;
        }
        // SAFETY: a non-null place for the info.
        let info = unsafe { &mut *info };
        let (id, title, units, steps, default, unit) = match index {
            0 => (VST3_GAIN_PARAM_GAIN, "Gain", "x", 0, 0.5, 1),
            1 => (VST3_GAIN_PARAM_MODE, "Mode", "", 2, 0.0, 2),
            _ => return kInvalidArgument,
        };
        info.id = id;
        copy_wstring(title, &mut info.title);
        copy_wstring(title, &mut info.shortTitle);
        copy_wstring(units, &mut info.units);
        info.stepCount = steps;
        info.defaultNormalizedValue = default;
        info.unitId = unit;
        info.flags = ParameterFlags_::kCanAutomate;
        kResultOk
    }

    unsafe fn getParamStringByValue(
        &self,
        id: ParamID,
        value: ParamValue,
        string: *mut String128,
    ) -> tresult {
        if string.is_null() {
            return kInvalidArgument;
        }
        let text = match id {
            VST3_GAIN_PARAM_GAIN => format!("{:.2}", 2.0 * value),
            VST3_GAIN_PARAM_MODE => MODES[((value * 2.0).round() as usize).min(2)].to_owned(),
            _ => return kInvalidArgument,
        };
        // SAFETY: a non-null buffer of 128 characters.
        copy_wstring(&text, unsafe { &mut *string });
        kResultOk
    }

    unsafe fn getParamValueByString(
        &self,
        _id: ParamID,
        _s: *mut TChar,
        _v: *mut ParamValue,
    ) -> tresult {
        kNotImplemented
    }

    unsafe fn normalizedParamToPlain(&self, _id: ParamID, value: ParamValue) -> ParamValue {
        value
    }

    unsafe fn plainParamToNormalized(&self, _id: ParamID, value: ParamValue) -> ParamValue {
        value
    }

    unsafe fn getParamNormalized(&self, id: ParamID) -> ParamValue {
        match id {
            VST3_GAIN_PARAM_GAIN => self.gain.get(),
            VST3_GAIN_PARAM_MODE => self.mode.get(),
            _ => 0.0,
        }
    }

    unsafe fn setParamNormalized(&self, id: ParamID, value: ParamValue) -> tresult {
        match id {
            VST3_GAIN_PARAM_GAIN => self.gain.set(value),
            VST3_GAIN_PARAM_MODE => self.mode.set(value),
            _ => return kInvalidArgument,
        }
        kResultOk
    }

    unsafe fn setComponentHandler(&self, handler: *mut IComponentHandler) -> tresult {
        // SAFETY: the host gives a valid handler or null.
        unsafe { self.gain.set_handler(handler) };
        kResultOk
    }

    unsafe fn createView(&self, _name: FIDString) -> *mut IPlugView {
        if self.window {
            self.gain.view()
        } else {
            std::ptr::null_mut()
        }
    }
}

// --- Sine instrument ---

/// One voice of the sine instrument.
#[derive(Clone, Copy, Default)]
struct Voice {
    pitch: i16,
    /// The note ID of the note on event.
    id: i32,
    /// The tuning of the note expression in semitones.
    tuning: f32,
    phase: f32,
    on: bool,
}

/// The VST3 sine instrument: component and controller in one object.
struct Sine {
    volume: Rc<Knob>,
    sample_rate: Cell<f64>,
    voices: Cell<[Voice; SINE_VOICES]>,
}

impl Class for Sine {
    type Interfaces = (IComponent, IAudioProcessor, IEditController, IMidiMapping);
}

impl Sine {
    fn new() -> Self {
        Self {
            volume: Knob::new(VST3_SINE_PARAM_VOLUME, 0.5),
            sample_rate: Cell::new(48_000.0),
            voices: Cell::new([Voice::default(); SINE_VOICES]),
        }
    }
}

impl IPluginBaseTrait for Sine {
    unsafe fn initialize(&self, _context: *mut FUnknown) -> tresult {
        kResultOk
    }

    unsafe fn terminate(&self) -> tresult {
        kResultOk
    }
}

impl IComponentTrait for Sine {
    unsafe fn getControllerClassId(&self, _class_id: *mut TUID) -> tresult {
        kNotImplemented
    }

    unsafe fn setIoMode(&self, _mode: IoMode) -> tresult {
        kResultOk
    }

    unsafe fn getBusCount(&self, media: MediaType, direction: i32) -> int32 {
        let output = direction == signed(BusDirections_::kOutput);
        let audio = media == signed(MediaTypes_::kAudio);
        i32::from(audio == output)
    }

    unsafe fn getBusInfo(
        &self,
        media: MediaType,
        dir: i32,
        index: int32,
        bus: *mut BusInfo,
    ) -> tresult {
        if index != 0 || bus.is_null() {
            return kInvalidArgument;
        }
        let (name, channels) = if media == signed(MediaTypes_::kAudio) {
            ("Output", 2)
        } else {
            ("Notes", 1)
        };
        // SAFETY: a non-null place for the info.
        bus_info(media, dir, unsafe { &mut *bus }, name, channels);
        kResultOk
    }

    unsafe fn getRoutingInfo(&self, _in: *mut RoutingInfo, _out: *mut RoutingInfo) -> tresult {
        kNotImplemented
    }

    unsafe fn activateBus(&self, _m: MediaType, _d: i32, _i: int32, _s: TBool) -> tresult {
        kResultOk
    }

    unsafe fn setActive(&self, _state: TBool) -> tresult {
        self.voices.set([Voice::default(); SINE_VOICES]);
        kResultOk
    }

    unsafe fn setState(&self, state: *mut IBStream) -> tresult {
        // SAFETY: the host gives a valid stream.
        let Some([volume]) = (unsafe { read_values::<1>(state) }) else {
            return kResultFalse;
        };
        self.volume.set(volume);
        kResultOk
    }

    unsafe fn getState(&self, state: *mut IBStream) -> tresult {
        // SAFETY: the host gives a valid stream.
        unsafe { write_values(state, &[self.volume.get()]) }
    }
}

impl IAudioProcessorTrait for Sine {
    unsafe fn setBusArrangements(
        &self,
        _inputs: *mut SpeakerArrangement,
        num_ins: int32,
        outputs: *mut SpeakerArrangement,
        num_outs: int32,
    ) -> tresult {
        // SAFETY: the host gives an array with the count.
        let stereo = unsafe { num_ins == 0 && num_outs == 1 && *outputs == SpeakerArr::kStereo };
        if stereo { kResultTrue } else { kResultFalse }
    }

    unsafe fn getBusArrangement(
        &self,
        dir: i32,
        index: int32,
        arr: *mut SpeakerArrangement,
    ) -> tresult {
        if dir != signed(BusDirections_::kOutput) || index != 0 || arr.is_null() {
            return kInvalidArgument;
        }
        // SAFETY: a non-null place for the arrangement.
        unsafe { *arr = SpeakerArr::kStereo };
        kResultOk
    }

    unsafe fn canProcessSampleSize(&self, size: int32) -> tresult {
        if size == 0 {
            kResultOk
        } else {
            kNotImplemented
        }
    }

    unsafe fn getLatencySamples(&self) -> uint32 {
        0
    }

    unsafe fn setupProcessing(&self, setup: *mut ProcessSetup) -> tresult {
        // SAFETY: the host gives a valid setup.
        if let Some(setup) = unsafe { setup.as_ref() } {
            self.sample_rate.set(setup.sampleRate);
        }
        kResultOk
    }

    unsafe fn setProcessing(&self, _state: TBool) -> tresult {
        kResultOk
    }

    unsafe fn process(&self, data: *mut ProcessData) -> tresult {
        // SAFETY: the host gives valid process data, events and 32-bit buffers.
        unsafe {
            let data = &*data;
            last_changes(data, |id, value| {
                if id == VST3_SINE_PARAM_VOLUME {
                    self.volume.set(value);
                }
            });
            let mut voices = self.voices.get();
            if let Some(events) = ComRef::from_raw(data.inputEvents) {
                for index in 0..events.getEventCount() {
                    let mut event: Event = std::mem::zeroed();
                    if events.getEvent(index, &mut event) != kResultOk {
                        continue;
                    }
                    match event.r#type {
                        NOTE_ON => {
                            let note = event.__field0.noteOn;
                            if let Some(voice) = voices.iter_mut().find(|v| !v.on) {
                                *voice = Voice {
                                    pitch: note.pitch,
                                    id: note.noteId,
                                    tuning: 0.0,
                                    phase: 0.0,
                                    on: true,
                                };
                            }
                        }
                        NOTE_EXPRESSION => {
                            let expression = event.__field0.noteExpressionValue;
                            // The tuning range is -120 to 120 semitones, 0.5 is no change.
                            if expression.typeId == NoteExpressionTypeIDs_::kTuningTypeID {
                                for voice in voices
                                    .iter_mut()
                                    .filter(|v| v.on && v.id == expression.noteId)
                                {
                                    voice.tuning = ((expression.value - 0.5) * 240.0) as f32;
                                }
                            }
                        }
                        NOTE_OFF => {
                            let pitch = event.__field0.noteOff.pitch;
                            for voice in voices.iter_mut().filter(|v| v.pitch == pitch) {
                                voice.on = false;
                            }
                        }
                        _ => {}
                    }
                }
            }
            let frames = data.numSamples.max(0) as usize;
            let Some(output) = stereo(data.outputs, data.numOutputs, frames) else {
                return kResultOk;
            };
            let [left, right] = output;
            let volume = 0.25 * self.volume.get() as f32;
            let rate = self.sample_rate.get() as f32;
            for frame in 0..frames {
                let mut value = 0.0;
                for voice in voices.iter_mut().filter(|v| v.on) {
                    let pitch = f32::from(voice.pitch) + voice.tuning;
                    let frequency = 440.0 * 2f32.powf((pitch - 69.0) / 12.0);
                    value += (voice.phase * std::f32::consts::TAU).sin();
                    voice.phase = (voice.phase + frequency / rate).fract();
                }
                left[frame] = value * volume;
                right[frame] = value * volume;
            }
            self.voices.set(voices);
        }
        kResultOk
    }

    unsafe fn getTailSamples(&self) -> uint32 {
        0
    }
}

impl IEditControllerTrait for Sine {
    unsafe fn setComponentState(&self, _state: *mut IBStream) -> tresult {
        kResultOk
    }

    unsafe fn setState(&self, _state: *mut IBStream) -> tresult {
        kResultOk
    }

    unsafe fn getState(&self, _state: *mut IBStream) -> tresult {
        kResultOk
    }

    unsafe fn getParameterCount(&self) -> int32 {
        1
    }

    unsafe fn getParameterInfo(&self, index: int32, info: *mut ParameterInfo) -> tresult {
        if index != 0 || info.is_null() {
            return kInvalidArgument;
        }
        // SAFETY: a non-null place for the info.
        let info = unsafe { &mut *info };
        info.id = VST3_SINE_PARAM_VOLUME;
        copy_wstring("Volume", &mut info.title);
        copy_wstring("Vol", &mut info.shortTitle);
        copy_wstring("", &mut info.units);
        info.stepCount = 0;
        info.defaultNormalizedValue = 0.5;
        info.unitId = 0;
        info.flags = ParameterFlags_::kCanAutomate;
        kResultOk
    }

    unsafe fn getParamStringByValue(
        &self,
        _id: ParamID,
        value: ParamValue,
        string: *mut String128,
    ) -> tresult {
        if string.is_null() {
            return kInvalidArgument;
        }
        // SAFETY: a non-null buffer of 128 characters.
        copy_wstring(&format!("{:.0} %", value * 100.0), unsafe { &mut *string });
        kResultOk
    }

    unsafe fn getParamValueByString(
        &self,
        _id: ParamID,
        _s: *mut TChar,
        _v: *mut ParamValue,
    ) -> tresult {
        kNotImplemented
    }

    unsafe fn normalizedParamToPlain(&self, _id: ParamID, value: ParamValue) -> ParamValue {
        value
    }

    unsafe fn plainParamToNormalized(&self, _id: ParamID, value: ParamValue) -> ParamValue {
        value
    }

    unsafe fn getParamNormalized(&self, _id: ParamID) -> ParamValue {
        self.volume.get()
    }

    unsafe fn setParamNormalized(&self, _id: ParamID, value: ParamValue) -> tresult {
        self.volume.set(value);
        kResultOk
    }

    unsafe fn setComponentHandler(&self, handler: *mut IComponentHandler) -> tresult {
        // SAFETY: the host gives a valid handler or null.
        unsafe { self.volume.set_handler(handler) };
        kResultOk
    }

    unsafe fn createView(&self, _name: FIDString) -> *mut IPlugView {
        self.volume.view()
    }
}

impl IMidiMappingTrait for Sine {
    unsafe fn getMidiControllerAssignment(
        &self,
        _bus: int32,
        _channel: int16,
        number: CtrlNumber,
        id: *mut ParamID,
    ) -> tresult {
        if number != VOLUME_CC || id.is_null() {
            return kResultFalse;
        }
        // SAFETY: a non-null place for the ID.
        unsafe { *id = VST3_SINE_PARAM_VOLUME };
        kResultOk
    }
}

// --- Factory ---

/// The plugin factory of the VST3 test plugins.
struct Factory;

impl Class for Factory {
    type Interfaces = (IPluginFactory2,);
}

/// The classes: ID, category, name, sub-categories.
const CLASSES: [(TUID, &str, &str, &str); 5] = [
    (
        GAIN_CID,
        "Audio Module Class",
        "Sounder Test VST3 Gain",
        "Fx",
    ),
    (
        GAIN_CONTROLLER_CID,
        "Component Controller Class",
        "Sounder Test VST3 Gain",
        "",
    ),
    (
        SINE_CID,
        "Audio Module Class",
        "Sounder Test VST3 Sine",
        "Instrument|Synth",
    ),
    (
        WINDOW_CID,
        "Audio Module Class",
        "Sounder Test VST3 Window",
        "Fx",
    ),
    (
        WINDOW_CONTROLLER_CID,
        "Component Controller Class",
        "Sounder Test VST3 Window",
        "",
    ),
];

impl IPluginFactoryTrait for Factory {
    unsafe fn getFactoryInfo(&self, info: *mut PFactoryInfo) -> tresult {
        // SAFETY: the host gives a valid place for the info or null.
        let Some(info) = (unsafe { info.as_mut() }) else {
            return kInvalidArgument;
        };
        copy_cstring("Sounder", &mut info.vendor);
        copy_cstring("", &mut info.url);
        copy_cstring("", &mut info.email);
        info.flags = FactoryFlags_::kUnicode as int32;
        kResultOk
    }

    unsafe fn countClasses(&self) -> int32 {
        CLASSES.len() as int32
    }

    unsafe fn getClassInfo(&self, index: int32, info: *mut PClassInfo) -> tresult {
        // SAFETY: the host gives a valid place for the info or null.
        let (Some(info), Some((cid, category, name, _))) =
            (unsafe { info.as_mut() }, CLASSES.get(index as usize))
        else {
            return kInvalidArgument;
        };
        info.cid = *cid;
        info.cardinality = ClassCardinality_::kManyInstances as int32;
        copy_cstring(category, &mut info.category);
        copy_cstring(name, &mut info.name);
        kResultOk
    }

    unsafe fn createInstance(
        &self,
        cid: FIDString,
        iid: FIDString,
        obj: *mut *mut c_void,
    ) -> tresult {
        // SAFETY: the host gives a 16-byte class ID.
        let object =
            match unsafe { *cid.cast::<TUID>() } {
                GAIN_CID => ComWrapper::new(GainComponent::new(GAIN_CONTROLLER_CID))
                    .to_com_ptr::<FUnknown>(),
                WINDOW_CID => ComWrapper::new(GainComponent::new(WINDOW_CONTROLLER_CID))
                    .to_com_ptr::<FUnknown>(),
                class @ (GAIN_CONTROLLER_CID | WINDOW_CONTROLLER_CID) => {
                    ComWrapper::new(GainController {
                        gain: Knob::new(VST3_GAIN_PARAM_GAIN, 0.5),
                        mode: Cell::new(0.0),
                        window: class == WINDOW_CONTROLLER_CID,
                    })
                    .to_com_ptr::<FUnknown>()
                }
                SINE_CID => ComWrapper::new(Sine::new()).to_com_ptr::<FUnknown>(),
                _ => None,
            };
        let Some(object) = object else {
            return kInvalidArgument;
        };
        let ptr = object.as_ptr();
        // SAFETY: a valid object. The query gives the host its own reference.
        unsafe { ((*(*ptr).vtbl).queryInterface)(ptr, iid.cast::<TUID>(), obj) }
    }
}

impl IPluginFactory2Trait for Factory {
    unsafe fn getClassInfo2(&self, index: int32, info: *mut PClassInfo2) -> tresult {
        // SAFETY: the host gives a valid place for the info or null.
        let (Some(info), Some((cid, category, name, sub))) =
            (unsafe { info.as_mut() }, CLASSES.get(index as usize))
        else {
            return kInvalidArgument;
        };
        info.cid = *cid;
        info.cardinality = ClassCardinality_::kManyInstances as int32;
        copy_cstring(category, &mut info.category);
        copy_cstring(name, &mut info.name);
        info.classFlags = 0;
        copy_cstring(sub, &mut info.subCategories);
        copy_cstring("Sounder", &mut info.vendor);
        copy_cstring("1.0.0", &mut info.version);
        copy_cstring("VST 3.7", &mut info.sdkVersion);
        kResultOk
    }
}

/// The VST3 entry of the library: the plugin factory.
#[unsafe(no_mangle)]
extern "system" fn GetPluginFactory() -> *mut IPluginFactory {
    note("load library");
    ComWrapper::new(Factory)
        .to_com_ptr::<IPluginFactory>()
        .map_or(std::ptr::null_mut(), |p| p.into_raw())
}

/// The Linux module entry of VST3. Like real plugins, it needs the handle of the library.
#[cfg(target_os = "linux")]
#[unsafe(no_mangle)]
extern "system" fn ModuleEntry(handle: *mut c_void) -> bool {
    !handle.is_null()
}

/// The macOS module entry of VST3. Like real plugins, it needs the bundle.
#[cfg(target_os = "macos")]
#[unsafe(no_mangle)]
extern "system" fn bundleEntry(bundle: *mut c_void) -> bool {
    !bundle.is_null()
}

/// The macOS module exit of VST3.
#[cfg(target_os = "macos")]
#[unsafe(no_mangle)]
extern "system" fn bundleExit() -> bool {
    note("unload library");
    true
}

/// The Linux module exit of VST3.
#[cfg(target_os = "linux")]
#[unsafe(no_mangle)]
extern "system" fn ModuleExit() -> bool {
    note("unload library");
    true
}
