//! One VST3 plugin instance on the UI thread: component, controller,
//! parameters and state.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use sounder_model::PluginParam;
use vst3::Steinberg::Vst::{
    BusDirections_, BusInfo, IAudioProcessor, IAudioProcessorTrait, IComponent, IComponentHandler,
    IComponentTrait, IConnectionPoint, IConnectionPointTrait, IEditController,
    IEditControllerTrait, IMidiMapping, IMidiMappingTrait, IUnitInfo, IUnitInfoTrait, MediaTypes_,
    ParamID, ParameterInfo, ParameterInfo_::ParameterFlags_, ProcessModes_, ProcessSetup,
    RestartFlags_, SpeakerArr, SpeakerArrangement, String128, SymbolicSampleSizes_, UnitID,
    UnitInfo, kRootUnitId,
};
use vst3::Steinberg::{FUnknown, IBStream, IPluginBaseTrait, IPluginFactoryTrait, TUID, kResultOk};
use vst3::{ComPtr, ComWrapper, Interface};

use super::com::{ComponentHandler, HostApplication, MemoryStream, wstring};
use super::link::{ControllerLink, EDIT_QUEUE, EditStep, device_value, normalized, same};
use super::module::Module;
use super::run_loop::HostRunLoop;
use super::runner::{Bus, MIDI_CONTROLLERS, NO_PARAM, RunnerParts, Vst3Runner};
use super::view::{self, Vst3Window};
use super::{LATENCY_FLAG, RESTART_FLAGS, signed};
use crate::PluginError;
use crate::processor::{BLOCK_FRAMES, EchoFilter, KnownValues, ParamChange, Role, Runner as _};
use crate::window::{WindowNews, WindowRequest};

/// The largest number of steps of a parameter whose step names the host reads.
const MAX_STEP_NAMES: i32 = 32;

/// The start of a Sounder VST3 state: the component state length follows.
const STATE_MAGIC: &[u8; 4] = b"SVS3";

/// The time between two looks at the values of the processor for an open window.
const FOLLOW_PERIOD: Duration = Duration::from_millis(30);

/// A VST3 plugin instance. It lives on the UI thread.
pub(crate) struct Vst3Instance {
    component: ComPtr<IComponent>,
    processor: ComPtr<IAudioProcessor>,
    controller: Option<ComPtr<IEditController>>,
    /// Tells if the controller is a separate object (it needs its own terminate).
    separate: bool,
    /// The connection points of a separate controller: (component, controller).
    connection: Option<(ComPtr<IConnectionPoint>, ComPtr<IConnectionPoint>)>,
    handler: ComWrapper<ComponentHandler>,
    host: ComWrapper<HostApplication>,
    active: bool,
    /// The way of the values to the running processor.
    link: Option<ControllerLink>,
    /// The edits of the controller that the project does not have yet.
    changes: Vec<ParamChange>,
    /// The open window. It closes before the plugin ends (see `Drop`).
    window: Option<Vst3Window>,
    /// The time of the last look at the values of the processor.
    followed: Instant,
    /// Keeps the library loaded while the instance lives.
    _module: Arc<Module>,
}

impl Vst3Instance {
    /// Make an instance of the class `cid` of `module`.
    ///
    /// # Errors
    ///
    /// Gives an error if the plugin cannot make or start the component.
    pub(crate) fn new(module: Arc<Module>, cid: &TUID) -> Result<Self, PluginError> {
        let host = ComWrapper::new(HostApplication {
            run_loop: HostRunLoop::new(),
        });
        let handler = ComWrapper::new(ComponentHandler::default());
        let context = host
            .as_com_ref::<FUnknown>()
            .map_or(std::ptr::null_mut(), |r| r.as_ptr());
        // SAFETY: the factory and the objects it makes are valid COM objects.
        // The class IDs are 16 bytes. Each pointer from the plugin is checked.
        unsafe {
            let component: ComPtr<IComponent> = create(&module, cid)
                .ok_or_else(|| PluginError::Load("the plugin did not make its component".into()))?;
            if component.initialize(context) != kResultOk {
                return Err(PluginError::Load("the component did not start".into()));
            }
            let processor = component.cast::<IAudioProcessor>().ok_or_else(|| {
                component.terminate();
                PluginError::Load("the component has no audio processor".into())
            })?;
            let (controller, separate) = match component.cast::<IEditController>() {
                Some(controller) => (Some(controller), false),
                None => {
                    let mut controller_cid: TUID = [0; 16];
                    let controller = (component.getControllerClassId(&mut controller_cid)
                        == kResultOk)
                        .then(|| create::<IEditController>(&module, &controller_cid))
                        .flatten()
                        .filter(|c| c.initialize(context) == kResultOk);
                    (controller, true)
                }
            };
            let mut instance = Self {
                component,
                processor,
                controller,
                separate,
                connection: None,
                handler,
                host,
                active: false,
                link: None,
                changes: Vec::new(),
                window: None,
                followed: Instant::now(),
                _module: module,
            };
            instance.connect();
            if let Some(controller) = &instance.controller
                && let Some(handler) = instance.handler.as_com_ref::<IComponentHandler>()
            {
                controller.setComponentHandler(handler.as_ptr());
            }
            // The controller starts with the state of the component.
            if let Some(state) = instance.component_state() {
                instance.give_controller_component_state(&state);
            }
            Ok(instance)
        }
    }

    /// Connect a separate controller with the component, both ways.
    fn connect(&mut self) {
        if !self.separate {
            return;
        }
        let (Some(a), Some(b)) = (
            self.component.cast::<IConnectionPoint>(),
            self.controller
                .as_ref()
                .and_then(|c| c.cast::<IConnectionPoint>()),
        ) else {
            return;
        };
        // SAFETY: two valid connection points of the same plugin.
        unsafe {
            a.connect(b.as_ptr());
            b.connect(a.as_ptr());
        }
        self.connection = Some((a, b));
    }

    /// Give the parameters that people can see, in the order of the controller.
    pub(crate) fn params(&self) -> Vec<PluginParam> {
        let Some(controller) = &self.controller else {
            return Vec::new();
        };
        let sections = self.sections();
        // SAFETY: valid controller, the info struct is a plain C struct.
        unsafe {
            (0..controller.getParameterCount())
                .filter_map(|index| {
                    let mut info: ParameterInfo = std::mem::zeroed();
                    if controller.getParameterInfo(index, &mut info) != kResultOk {
                        return None;
                    }
                    let hidden = ParameterFlags_::kIsHidden | ParameterFlags_::kIsReadOnly;
                    if info.flags & hidden != 0 {
                        return None;
                    }
                    let steps = info.stepCount.max(0);
                    let max = if steps > 0 { steps as f32 } else { 1.0 };
                    let step_names = if (1..=MAX_STEP_NAMES).contains(&steps) {
                        (0..=steps)
                            .map(|step| {
                                self.value_text(info.id, f64::from(step) / f64::from(steps))
                            })
                            .collect::<Option<Vec<String>>>()
                            .unwrap_or_default()
                    } else {
                        Vec::new()
                    };
                    let mut unit = wstring(&info.units);
                    if unit.is_empty() && steps == 0 {
                        unit = self
                            .value_text(info.id, info.defaultNormalizedValue)
                            .map(|text| crate::host::unit_of(&text))
                            .unwrap_or_default();
                    }
                    let title = wstring(&info.title);
                    Some(PluginParam {
                        id: info.id,
                        name: if title.is_empty() {
                            wstring(&info.shortTitle)
                        } else {
                            title
                        },
                        min: 0.0,
                        max,
                        default: (info.defaultNormalizedValue as f32 * max),
                        stepped: steps > 0,
                        steps: step_names,
                        unit,
                        module: sections.get(&info.unitId).cloned().unwrap_or_default(),
                    })
                })
                .collect()
        }
    }

    /// Give the section path of each unit of the controller (`IUnitInfo`),
    /// for example `Filter/Envelope`. The root unit has no section.
    fn sections(&self) -> HashMap<UnitID, String> {
        let Some(units) = self.controller.as_ref().and_then(|c| c.cast::<IUnitInfo>()) else {
            return HashMap::new();
        };
        // SAFETY: valid unit info, the info struct is a plain C struct.
        let parents: HashMap<UnitID, (UnitID, String)> = unsafe {
            (0..units.getUnitCount())
                .filter_map(|index| {
                    let mut info: UnitInfo = std::mem::zeroed();
                    (units.getUnitInfo(index, &mut info) == kResultOk)
                        .then(|| (info.id, (info.parentUnitId, wstring(&info.name))))
                })
                .collect()
        };
        parents
            .keys()
            .map(|&id| {
                let mut names = Vec::new();
                let mut unit = id;
                // The depth limit stops a plugin with a loop in its unit tree.
                while unit != kRootUnitId && names.len() < parents.len() {
                    let Some((parent, name)) = parents.get(&unit) else {
                        break;
                    };
                    names.push(name.as_str());
                    unit = *parent;
                }
                names.reverse();
                (id, names.join("/"))
            })
            .collect()
    }

    /// Give the display text of the parameter `id` at a normalized value.
    pub(crate) fn value_text(&self, id: ParamID, normalized: f64) -> Option<String> {
        let controller = self.controller.as_ref()?;
        // SAFETY: valid controller, a buffer of 128 characters.
        unsafe {
            let mut text: String128 = [0; 128];
            (controller.getParamStringByValue(id, normalized, &mut text) == kResultOk)
                .then(|| wstring(&text))
        }
    }

    /// Give the current values of `params` (plain values of the device).
    pub(crate) fn values(&self, params: &[PluginParam]) -> Vec<f32> {
        params
            .iter()
            .map(|p| match &self.controller {
                // SAFETY: valid controller.
                Some(c) => device_value(p, unsafe { c.getParamNormalized(p.id) }),
                None => p.default,
            })
            .collect()
    }

    /// Give the controller the new value of `param` (a plain value of the
    /// device) that Sounder sent to the processor, so that the controller
    /// and a plugin window show it. A control that the user holds in the plugin
    /// window keeps its value.
    pub(crate) fn set_controller_value(&mut self, param: &PluginParam, value: f32) {
        let Some(controller) = &self.controller else {
            return;
        };
        let show = |id, value| show_value(controller, &self.handler, id, value);
        match &mut self.link {
            Some(link) => link.show(param, value, show),
            None => {
                show(param.id, normalized(param, value));
            }
        }
    }

    /// Send the edits of the controller to the processor and keep them for the project.
    fn collect_edits(&mut self) {
        let edits = self.handler.take_edits();
        let Some(link) = &mut self.link else {
            return;
        };
        link.flush();
        let now = Instant::now();
        (self.changes).extend(edits.into_iter().filter_map(|edit| link.edit(edit, now)));
    }

    /// Keep the new values of a preset that the plugin loaded in its window.
    fn collect_changed_values(&mut self) {
        // Without a window, the controller has older values than the project.
        if self
            .handler
            .take_restart(RestartFlags_::kParamValuesChanged)
            == 0
            || self.window.is_none()
        {
            return;
        }
        let (Some(controller), Some(link)) = (&self.controller, &mut self.link) else {
            return;
        };
        // SAFETY: valid controller.
        let changed = link.changed(|id| unsafe { controller.getParamNormalized(id) });
        let now = Instant::now();
        (self.changes).extend(changed.into_iter().filter_map(|edit| link.edit(edit, now)));
    }

    /// Give the parameter changes that the plugin made in its controller
    /// since the last call.
    pub(crate) fn take_changes(&mut self) -> Vec<ParamChange> {
        self.collect_edits();
        std::mem::take(&mut self.changes)
    }

    /// Tell if [`Self::take_changes`] has something to give.
    pub(crate) fn has_changes(&self) -> bool {
        !self.changes.is_empty()
    }

    /// Tell if the plugin asked for a new render graph since the last call.
    /// `takes_latency` tells if a report of the given latency needs one.
    pub(crate) fn take_restart(&self, takes_latency: impl FnOnce(u32) -> bool) -> bool {
        let flags = self.handler.take_restart(RESTART_FLAGS | LATENCY_FLAG);
        // SAFETY: valid processor.
        flags & RESTART_FLAGS != 0
            || flags & LATENCY_FLAG != 0
                && takes_latency(unsafe { self.processor.getLatencySamples() })
    }

    /// Tell if the plugin has a window that Sounder can open. The plugin makes
    /// its view for it: ask one time for each plugin.
    pub(crate) fn has_window(&self) -> bool {
        self.controller.as_ref().is_some_and(view::has_window)
    }

    /// Tell if the window of the plugin is open.
    pub(crate) fn window_open(&self) -> bool {
        self.window.is_some()
    }

    /// Open the window of the plugin, or bring it to the front.
    ///
    /// # Errors
    ///
    /// Gives an error if the plugin has no window or it does not open.
    pub(crate) fn open_window(&mut self, request: &WindowRequest<'_>) -> Result<(), PluginError> {
        if let Some(window) = &self.window {
            window.activate();
            return Ok(());
        }
        // The first picture shows the values that play now.
        self.follow();
        let controller = self.controller.as_ref().ok_or(PluginError::NoWindow)?;
        self.window = Some(Vst3Window::open(controller, request)?);
        Ok(())
    }

    /// Close the window of the plugin. Give its place on the screen.
    pub(crate) fn close_window(&mut self) -> Option<(i32, i32)> {
        let window = self.window.take()?;
        let place = window.place();
        drop(window);
        // A control under the pointer gets no release any more.
        self.collect_edits();
        for id in self.link.iter().flat_map(ControllerLink::held) {
            self.handler.note(id, EditStep::End);
        }
        self.collect_edits();
        place
    }

    /// Do the main thread work of the plugin: its timers and file descriptors,
    /// its window, and the values between the controller and the processor.
    pub(crate) fn service(&mut self) -> WindowNews {
        self.host.run_loop.service();
        let news = (self.window.as_ref()).map_or_else(WindowNews::default, Vst3Window::service);
        self.collect_edits();
        self.collect_changed_values();
        if self.window.is_some() && self.followed.elapsed() >= FOLLOW_PERIOD {
            self.follow();
        }
        news
    }

    /// Give the controller the new values of the processor.
    fn follow(&mut self) {
        self.followed = Instant::now();
        if let (Some(controller), Some(link)) = (&self.controller, &mut self.link) {
            link.follow(self.followed, |id, value| {
                show_value(controller, &self.handler, id, value)
            });
        }
    }

    fn component_state(&self) -> Option<Vec<u8>> {
        let stream = ComWrapper::new(MemoryStream::default());
        let ptr = stream.as_com_ref::<IBStream>()?.as_ptr();
        // SAFETY: valid component and stream.
        (unsafe { self.component.getState(ptr) } == kResultOk).then(|| stream.bytes())
    }

    fn give_controller_component_state(&self, state: &[u8]) {
        let (Some(controller), true) = (&self.controller, self.separate) else {
            return;
        };
        let stream = ComWrapper::new(MemoryStream::reading(state));
        if let Some(ptr) = stream.as_com_ref::<IBStream>() {
            // SAFETY: valid controller and stream.
            unsafe { controller.setComponentState(ptr.as_ptr()) };
        }
    }

    /// Give the state of the plugin: the component state and the controller state.
    pub(crate) fn save_state(&self) -> Option<Vec<u8>> {
        let component = self.component_state()?;
        let controller = match (&self.controller, self.separate) {
            (Some(controller), true) => {
                let stream = ComWrapper::new(MemoryStream::default());
                let ptr = stream.as_com_ref::<IBStream>()?.as_ptr();
                // SAFETY: valid controller and stream.
                if unsafe { controller.getState(ptr) } == kResultOk {
                    stream.bytes()
                } else {
                    Vec::new()
                }
            }
            _ => Vec::new(),
        };
        Some(pack_state(&component, &controller))
    }

    /// Load a state from [`Self::save_state`].
    ///
    /// # Errors
    ///
    /// Gives an error if the bytes are not a VST3 state or the plugin refuses them.
    pub(crate) fn load_state(&self, bytes: &[u8]) -> Result<(), PluginError> {
        let (component, controller) = unpack_state(bytes)
            .ok_or_else(|| PluginError::Load("the state is not a VST3 state".into()))?;
        self.load_parts(component, controller)
    }

    /// Load the component state and the controller state.
    ///
    /// # Errors
    ///
    /// Gives an error if the component refuses its state.
    fn load_parts(&self, component: &[u8], controller: &[u8]) -> Result<(), PluginError> {
        let stream = ComWrapper::new(MemoryStream::reading(component));
        let ptr = stream
            .as_com_ref::<IBStream>()
            .map_or(std::ptr::null_mut(), |r| r.as_ptr());
        // SAFETY: valid component and stream.
        if unsafe { self.component.setState(ptr) } != kResultOk {
            return Err(PluginError::Load(
                "the plugin did not load the state".into(),
            ));
        }
        self.give_controller_component_state(component);
        if let (Some(c), true, false) = (&self.controller, self.separate, controller.is_empty()) {
            let stream = ComWrapper::new(MemoryStream::reading(controller));
            if let Some(ptr) = stream.as_com_ref::<IBStream>() {
                // SAFETY: valid controller and stream.
                unsafe { c.setState(ptr.as_ptr()) };
            }
        }
        Ok(())
    }

    /// Activate the plugin for `sample_rate` and give its runner and its latency.
    ///
    /// # Errors
    ///
    /// Gives an error if the plugin refuses the setup.
    pub(crate) fn activate(
        &mut self,
        sample_rate: u32,
        role: Role,
        params: &[PluginParam],
        changes: rtrb::Producer<ParamChange>,
        known: Arc<KnownValues>,
    ) -> Result<(Vst3Runner, u32), PluginError> {
        let inputs = self.buses(signed(MediaTypes_::kAudio), signed(BusDirections_::kInput));
        let outputs = self.buses(signed(MediaTypes_::kAudio), signed(BusDirections_::kOutput));
        if outputs.is_empty() {
            return Err(PluginError::Load("the plugin has no audio output".into()));
        }
        let event_inputs = self.buses(signed(MediaTypes_::kEvent), signed(BusDirections_::kInput));
        // The second input bus of an effect is its side-chain input (an aux bus in VST3).
        let side_bus =
            (role == Role::Effect && inputs.get(1).is_some_and(|b| b.channels > 0)).then_some(1);
        let mut midi_map = [NO_PARAM; MIDI_CONTROLLERS];
        // SAFETY: valid component, processor and controller. The arrays live
        // during the calls.
        unsafe {
            // The main buses and the side-chain bus of an effect are active.
            // The other buses get silence.
            for (direction, buses) in [(0, &inputs), (1, &outputs)] {
                for index in 0..buses.len() {
                    let side = direction == 0 && Some(index) == side_bus;
                    self.component.activateBus(
                        signed(MediaTypes_::kAudio),
                        direction,
                        index as i32,
                        u8::from(index == 0 || side),
                    );
                }
            }
            if !event_inputs.is_empty() {
                self.component
                    .activateBus(signed(MediaTypes_::kEvent), 0, 0, 1);
            }
            let mut in_arr: Vec<SpeakerArrangement> =
                inputs.iter().map(|b| arrangement(b.channels)).collect();
            let mut out_arr: Vec<SpeakerArrangement> =
                outputs.iter().map(|b| arrangement(b.channels)).collect();
            if let (Some(first), Role::Effect) = (in_arr.first_mut(), role) {
                *first = SpeakerArr::kStereo;
            }
            out_arr[0] = SpeakerArr::kStereo;
            // A plugin can refuse stereo: it then keeps its own arrangement.
            self.processor.setBusArrangements(
                in_arr.as_mut_ptr(),
                in_arr.len() as i32,
                out_arr.as_mut_ptr(),
                out_arr.len() as i32,
            );
            let mut setup = ProcessSetup {
                processMode: signed(ProcessModes_::kRealtime),
                symbolicSampleSize: signed(SymbolicSampleSizes_::kSample32),
                maxSamplesPerBlock: BLOCK_FRAMES as i32,
                sampleRate: f64::from(sample_rate),
            };
            if self.processor.setupProcessing(&mut setup) != kResultOk {
                return Err(PluginError::Load(
                    "the plugin refused the process setup".into(),
                ));
            }
            if self.component.setActive(1) != kResultOk {
                return Err(PluginError::Load("the plugin did not activate".into()));
            }
            self.active = true;
            if let Some(mapping) = self
                .controller
                .as_ref()
                .and_then(|c| c.cast::<IMidiMapping>())
            {
                for (number, slot) in midi_map.iter_mut().enumerate() {
                    let mut id: ParamID = NO_PARAM;
                    if mapping.getMidiControllerAssignment(0, 0, number as i16, &mut id)
                        == kResultOk
                    {
                        *slot = id;
                    }
                }
            }
        }
        let in_buses: Vec<Bus> = inputs
            .iter()
            .enumerate()
            .map(|(i, b)| Bus::new(self.bus_channels(0, i, b.channels)))
            .collect();
        let out_buses: Vec<Bus> = outputs
            .iter()
            .enumerate()
            .map(|(i, b)| Bus::new(self.bus_channels(1, i, b.channels)))
            .collect();
        // SAFETY: valid processor.
        let latency = unsafe { self.processor.getLatencySamples() };
        let channels = (
            match role {
                Role::Effect => in_buses.first().map_or(0, |b| b.channels().min(2)),
                Role::Instrument => 0,
            },
            out_buses[0].channels().clamp(1, 2),
        );
        let (edits, edit_queue) = rtrb::RingBuffer::new(EDIT_QUEUE);
        self.link = Some(ControllerLink::new(params, Arc::clone(&known), edits));
        let parts = RunnerParts {
            processor: self.processor.clone(),
            midi_map,
            has_events: !event_inputs.is_empty(),
            inputs: in_buses,
            outputs: out_buses,
            channels,
            side_bus,
            sample_rate,
            changes,
            edits: edit_queue,
            echo: EchoFilter::new(known, params.iter().map(|p| p.max - p.min)),
        };
        let runner = Vst3Runner::new(params, parts);
        Ok((runner, latency))
    }

    /// Give the parameters `values` (index in `params` and value) to this
    /// instance that does not run yet: to the controller, and to the
    /// component with one silent block. The instance is not active after it.
    ///
    /// # Errors
    ///
    /// Gives an error if the plugin does not activate or process.
    pub(crate) fn apply_values(
        &mut self,
        role: Role,
        sample_rate: u32,
        params: &[PluginParam],
        values: &[(usize, f32)],
    ) -> Result<(), PluginError> {
        let (changes, _reports) = rtrb::RingBuffer::new(params.len().max(1));
        let known = KnownValues::new(params.len());
        let (mut runner, _) = self.activate(sample_rate, role, params, changes, known)?;
        for (index, value) in values {
            runner.param(0, *index, *value);
            if let Some(param) = params.get(*index) {
                self.set_controller_value(param, *value);
            }
        }
        let silence = || [vec![0.0; BLOCK_FRAMES], vec![0.0; BLOCK_FRAMES]];
        let done = runner.run(&mut silence(), &mut silence(), None);
        drop(runner);
        self.deactivate();
        if done {
            Ok(())
        } else {
            Err(PluginError::Load("the plugin did not process".into()))
        }
    }

    /// Give the channel count of a bus after the arrangement.
    fn bus_channels(&self, direction: i32, index: usize, fallback: usize) -> usize {
        let mut arr: SpeakerArrangement = 0;
        // SAFETY: valid processor.
        let ok = unsafe {
            self.processor
                .getBusArrangement(direction, index as i32, &mut arr)
        } == kResultOk;
        if ok {
            (arr.count_ones() as usize).max(1)
        } else {
            fallback
        }
    }

    /// Give the buses of a media type and direction.
    fn buses(&self, media: i32, direction: i32) -> Vec<BusDescription> {
        // SAFETY: valid component, the info struct is a plain C struct.
        unsafe {
            (0..self.component.getBusCount(media, direction))
                .map(|index| {
                    let mut info: BusInfo = std::mem::zeroed();
                    let channels = if self
                        .component
                        .getBusInfo(media, direction, index, &mut info)
                        == kResultOk
                    {
                        info.channelCount.max(0) as usize
                    } else {
                        0
                    };
                    BusDescription { channels }
                })
                .collect()
        }
    }

    /// Stop the processing. Call this after the runner is dropped.
    pub(crate) fn deactivate(&mut self) {
        if self.active {
            // SAFETY: valid component.
            unsafe { self.component.setActive(0) };
            self.active = false;
        }
    }
}

/// The description of one bus.
struct BusDescription {
    channels: usize,
}

/// Give the speaker arrangement for a channel count.
fn arrangement(channels: usize) -> SpeakerArrangement {
    match channels {
        1 => SpeakerArr::kMono,
        2 => SpeakerArr::kStereo,
        n => (1u64 << n.min(63)) - 1,
    }
}

impl Drop for Vst3Instance {
    fn drop(&mut self) {
        self.close_window();
        self.deactivate();
        // SAFETY: valid objects. The order follows the VST3 SDK host code:
        // disconnect, then terminate the controller, then the component.
        unsafe {
            if let Some((a, b)) = self.connection.take() {
                a.disconnect(b.as_ptr());
                b.disconnect(a.as_ptr());
            }
            if let Some(controller) = &self.controller {
                controller.setComponentHandler(std::ptr::null_mut());
                if self.separate {
                    controller.terminate();
                }
            }
            self.component.terminate();
        }
        // The host context lives until the plugin is terminated. The plugin can keep
        // it longer: the handlers must go before the library does.
        self.host.run_loop.close();
    }
}

/// Give the controller the normalized value of a parameter. Give the value that
/// the controller has then: a plugin can round it.
fn show_value(
    controller: &ComPtr<IEditController>,
    handler: &ComponentHandler,
    id: ParamID,
    value: f64,
) -> f64 {
    // SAFETY: valid controller. The call is on the UI thread, like all controller calls.
    unsafe {
        // A second set of the same value can disturb a text field of the window.
        if !same(controller.getParamNormalized(id), value) {
            handler.muted(|| {
                controller.setParamNormalized(id, value);
            });
        }
        controller.getParamNormalized(id)
    }
}

/// Make an object of the class `cid` with the interface `I`.
///
/// # Safety
///
/// `module` must be a loaded VST3 module.
unsafe fn create<I: Interface>(module: &Module, cid: &TUID) -> Option<ComPtr<I>> {
    let mut object = std::ptr::null_mut();
    // SAFETY: the factory is valid, the IDs are 16 bytes, and the plugin
    // writes an object of interface `I` or null.
    unsafe {
        let result =
            module
                .factory()
                .createInstance(cid.as_ptr(), I::IID.as_ptr().cast(), &mut object);
        if result != kResultOk {
            return None;
        }
        ComPtr::from_raw(object.cast::<I>())
    }
}

/// Put the component state and the controller state into one byte list.
pub(crate) fn pack_state(component: &[u8], controller: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(8 + component.len() + controller.len());
    bytes.extend_from_slice(STATE_MAGIC);
    bytes.extend_from_slice(&(component.len() as u32).to_le_bytes());
    bytes.extend_from_slice(component);
    bytes.extend_from_slice(controller);
    bytes
}

/// Split the bytes of [`pack_state`] into the component state and the controller state.
pub(crate) fn unpack_state(bytes: &[u8]) -> Option<(&[u8], &[u8])> {
    let rest = bytes.strip_prefix(STATE_MAGIC)?;
    let length = u32::from_le_bytes(rest.get(..4)?.try_into().ok()?) as usize;
    let rest = &rest[4..];
    (rest.len() >= length).then(|| rest.split_at(length))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_packs_and_unpacks() {
        let bytes = pack_state(b"abc", b"de");
        assert_eq!(unpack_state(&bytes), Some((&b"abc"[..], &b"de"[..])));
        assert_eq!(unpack_state(b"CLAP"), None);
        assert_eq!(unpack_state(&bytes[..9]), None, "a short state is refused");
    }
}
