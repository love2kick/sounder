//! Control surfaces: a Mackie Control surface and a Launchpad grid drive Sounder.
//!
//! - Each surface has an input port and an output port. The input callback
//!   of `midir` only puts the bytes into a queue and wakes the window. The
//!   controller reads the queue in [`Controller::tick`], on the UI thread,
//!   so the audio thread does not change.
//! - A Mackie surface shows a bank of 8 tracks: faders, V-Pot rings (pan),
//!   the mute, solo, arm and select lights, the track names and volumes on
//!   the display, the meters, and the transport lights.
//! - A Launchpad shows 8 tracks × 8 scenes of the Session view. A pad press
//!   launches its slot, a press on an empty slot stops the track, the right
//!   column launches the scenes, the arrows move the grid.
//! - The feedback caches of `sounder_io::surface` send only changes.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use sounder_engine::{ChannelParam, TrackId};
use sounder_io::midi::{MidiInputDevice, MidiOutputDevice};
use sounder_io::surface::{
    self, GRID, LaunchpadFeedback, LaunchpadInput, LaunchpadState, Light, MackieButton,
    MackieFeedback, MackieInput, MackieState, PadColor, Protocol, STRIPS, palette,
};
use sounder_model::{ChannelTarget, SlotState};

use super::Controller;
use crate::settings::SurfaceSetting;

/// The lowest volume of a fader position above 0, in dB (as MIDI learn).
const FADER_MIN_DB: f32 = -60.0;

/// The volume of the top fader position, in dB.
const FADER_MAX_DB: f32 = 6.0;

/// The pan change of one V-Pot step.
const PAN_STEP: f32 = 0.02;

/// How long the light test of a surface shows.
const TEST_TIME: Duration = Duration::from_secs(2);

/// A queue of incoming MIDI messages that the input callback fills.
type Incoming = Arc<Mutex<Vec<Vec<u8>>>>;

/// Something that takes the MIDI messages for a surface.
type Output = Box<dyn FnMut(&[u8]) -> Result<(), String> + Send>;

/// A function that wakes the window, so the controller reads the surface input soon.
pub type Waker = Arc<dyn Fn() + Send + Sync>;

/// The facts of an open surface for the settings and the agents.
#[derive(Debug, Clone, PartialEq)]
pub struct SurfaceInfo {
    /// The protocol.
    pub protocol: Protocol,
    /// The name of the input port for people.
    pub port: String,
    /// The ID of the input port, as in the settings.
    pub input: String,
    /// The index of the first track that the surface shows.
    pub first_track: usize,
    /// The index of the first scene that a Launchpad shows.
    pub first_scene: usize,
}

/// Give the index of the open surface of a settings row: the same protocol
/// and input port, or `None` if the row did not open (D81).
pub fn open_surface_index(open: &[SurfaceInfo], setting: &SurfaceSetting) -> Option<usize> {
    if setting.input.is_empty() {
        return None;
    }
    open.iter()
        .position(|s| s.protocol == setting.kind.protocol() && s.input == setting.input)
}

/// One open control surface.
struct Surface {
    protocol: Protocol,
    port: String,
    /// The setting that opened the surface, or `None` for a test surface.
    setting: Option<SurfaceSetting>,
    incoming: Incoming,
    /// The input connection. Drop it to close the port.
    _input: Option<MidiInputDevice>,
    output: Output,
    first_track: usize,
    first_scene: usize,
    mackie: MackieFeedback,
    launchpad: LaunchpadFeedback,
    /// The light test shows until this time.
    test_until: Option<Instant>,
}

impl Surface {
    fn new(protocol: Protocol, port: String, incoming: Incoming, output: Output) -> Self {
        let mut surface = Self {
            protocol,
            port,
            setting: None,
            incoming,
            _input: None,
            output,
            first_track: 0,
            first_scene: 0,
            mackie: MackieFeedback::default(),
            launchpad: LaunchpadFeedback::default(),
            test_until: None,
        };
        if let Some(mode) = surface::launchpad_mode(protocol, true) {
            surface.send(&[mode]);
        } else {
            // Some Mackie units keep the meters dark without the meter mode.
            let modes: Vec<_> = (0..8).map(surface::mackie_meter_mode).collect();
            surface.send(&modes);
        }
        surface
    }

    fn send(&mut self, messages: &[Vec<u8>]) {
        for message in messages {
            if let Err(error) = (self.output)(message) {
                tracing::debug!(error, port = self.port, "A surface message did not go out");
                return;
            }
        }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        // Leave the surface dark and a Launchpad in its own mode.
        let messages = if self.protocol.is_launchpad() {
            let mut out = self.launchpad.update(&LaunchpadState::default());
            out.extend(surface::launchpad_mode(self.protocol, false));
            out
        } else {
            self.mackie.clear()
        };
        self.send(&messages);
    }
}

/// The open control surfaces of the controller.
#[derive(Default)]
pub(super) struct Surfaces {
    list: Vec<Surface>,
    /// The waker of the window. The input callbacks share it, so a surface
    /// that opens before the window also wakes it.
    waker: Arc<Mutex<Option<Waker>>>,
    /// The track that a select button asked for, for the window.
    select: Option<TrackId>,
    /// The track that the window shows as selected.
    selected: Option<TrackId>,
}

/// Give the volume (linear gain) of a fader position from 0 to 1.
fn fader_volume(position: f32) -> f32 {
    if position <= 0.0 {
        return 0.0;
    }
    let db = FADER_MIN_DB + (FADER_MAX_DB - FADER_MIN_DB) * position.min(1.0);
    10.0_f32.powf(db / 20.0)
}

/// Give the fader position (0 to 1) of a volume (linear gain).
fn fader_position(volume: f32) -> f32 {
    if volume <= 10.0_f32.powf(FADER_MIN_DB / 20.0) {
        return 0.0;
    }
    let db = 20.0 * volume.log10();
    ((db - FADER_MIN_DB) / (FADER_MAX_DB - FADER_MIN_DB)).clamp(0.0, 1.0)
}

/// Give the display text of a volume: "-12.0", "+3.5" or "-inf".
fn volume_text(volume: f32) -> String {
    if volume <= 0.0 {
        return "-inf".into();
    }
    format!("{:+.1}", 20.0 * volume.log10())
}

/// Give the Launchpad color of a slot state, with the color of the track for a stopped clip.
fn slot_color(state: SlotState, track_color: Option<u8>) -> PadColor {
    let clip = palette::TRACK[usize::from(track_color.unwrap_or(1)) % palette::TRACK.len()];
    match state {
        SlotState::Empty => PadColor::OFF,
        SlotState::Stopped => PadColor::of(clip),
        SlotState::Queued => PadColor {
            index: palette::GREEN,
            light: Light::Flash,
        },
        SlotState::Playing => PadColor {
            index: palette::GREEN,
            light: Light::Pulse,
        },
        SlotState::Stopping => PadColor {
            index: palette::ORANGE,
            light: Light::Flash,
        },
        SlotState::Recording => PadColor {
            index: palette::RED,
            light: Light::Pulse,
        },
    }
}

impl Controller {
    /// Set the function that wakes the window when a surface sends a message.
    pub fn set_surface_waker(&mut self, waker: Waker) {
        if let Ok(mut slot) = self.surfaces.waker.lock() {
            *slot = Some(waker);
        }
    }

    /// Tell if the window gave a waker (see [`Controller::set_surface_waker`]).
    pub fn has_surface_waker(&self) -> bool {
        self.surfaces.waker.lock().is_ok_and(|w| w.is_some())
    }

    /// Close all surfaces and open the surfaces of the settings. Give one
    /// message for each surface that does not open.
    ///
    /// A surface with the same setting stays open with its bank and its
    /// lights. A surface that did not open is tried again.
    pub fn set_surfaces(&mut self, settings: &[SurfaceSetting]) -> Vec<String> {
        self.keep_surface_inputs(settings);
        self.surfaces
            .list
            .retain(|s| s.setting.as_ref().is_some_and(|s| settings.contains(s)));
        let new: Vec<_> = settings
            .iter()
            .filter(|s| {
                !self
                    .surfaces
                    .list
                    .iter()
                    .any(|o| o.setting.as_ref() == Some(*s))
            })
            .cloned()
            .collect();
        new.iter()
            .filter_map(|s| self.open_surface(s).err())
            .collect()
    }

    /// Open a surface with its input and output ports.
    ///
    /// # Errors
    ///
    /// Gives a message if a port does not open.
    fn open_surface(&mut self, setting: &SurfaceSetting) -> Result<(), String> {
        let protocol = setting.kind.protocol();
        let incoming = Incoming::default();
        let queue = Arc::clone(&incoming);
        let waker = Arc::clone(&self.surfaces.waker);
        let input = MidiInputDevice::open(&setting.input, move |bytes| {
            if let Ok(mut queue) = queue.lock() {
                queue.push(bytes.to_vec());
            }
            if let Some(wake) = waker.lock().ok().and_then(|w| w.clone()) {
                wake();
            }
        })
        .map_err(|e| {
            format!(
                "{}: the input does not open ({e}). Check the port.",
                protocol.name()
            )
        })?;
        let mut output = MidiOutputDevice::open(&setting.output).map_err(|e| {
            format!(
                "{}: the output does not open ({e}). Check the port.",
                protocol.name()
            )
        })?;
        let port = input.port().name.clone();
        let mut surface = Surface::new(
            protocol,
            port,
            incoming,
            Box::new(move |bytes| output.send(bytes).map_err(|e| e.to_string())),
        );
        surface._input = Some(input);
        surface.setting = Some(setting.clone());
        self.surfaces.list.push(surface);
        Ok(())
    }

    /// The open surfaces.
    pub fn surfaces(&self) -> Vec<SurfaceInfo> {
        self.surfaces
            .list
            .iter()
            .map(|s| SurfaceInfo {
                protocol: s.protocol,
                port: s.port.clone(),
                input: s
                    .setting
                    .as_ref()
                    .map(|s| s.input.clone())
                    .unwrap_or_default(),
                first_track: s.first_track,
                first_scene: s.first_scene,
            })
            .collect()
    }

    /// Show the light test on the open surface `index` for two seconds.
    pub fn test_surface(&mut self, index: usize) {
        if let Some(s) = self.surfaces.list.get_mut(index) {
            let messages = if s.protocol.is_launchpad() {
                s.launchpad.test()
            } else {
                s.mackie.test()
            };
            s.send(&messages);
            s.test_until = Some(Instant::now() + TEST_TIME);
        }
    }

    /// Note the track that the window shows as selected, for the select lights.
    pub fn note_selected_track(&mut self, track: Option<TrackId>) {
        self.surfaces.selected = track;
    }

    /// Give the track that a select button of a surface asked for, one time.
    pub fn take_surface_select(&mut self) -> Option<TrackId> {
        self.surfaces.select.take()
    }

    /// Read the surface messages, use them, and send the changes of the
    /// project to the surfaces.
    pub(super) fn surfaces_tick(&mut self) {
        if self.surfaces.list.is_empty() {
            return;
        }
        // A delete, an undo or another project can leave a bank past the end (D82).
        let (tracks, scenes) = (self.project.tracks().len(), self.project.scenes().len());
        for surface in &mut self.surfaces.list {
            surface.first_track = surface.first_track.min(tracks.saturating_sub(1));
            surface.first_scene = surface.first_scene.min(scenes.saturating_sub(1));
        }
        let now = Instant::now();
        for index in 0..self.surfaces.list.len() {
            let messages = {
                let surface = &self.surfaces.list[index];
                surface
                    .incoming
                    .lock()
                    .map(|mut queue| std::mem::take(&mut *queue))
                    .unwrap_or_default()
            };
            for message in messages {
                self.use_surface_message(index, &message);
            }
            let surface = &self.surfaces.list[index];
            if surface.test_until.is_some_and(|until| now < until) {
                continue;
            }
            let out = if surface.protocol.is_launchpad() {
                let state = self.launchpad_state(surface.first_track, surface.first_scene);
                self.surfaces.list[index].launchpad.update(&state)
            } else {
                let state = self.mackie_state(surface.first_track);
                self.surfaces.list[index].mackie.update(&state, now)
            };
            let surface = &mut self.surfaces.list[index];
            surface.test_until = None;
            surface.send(&out);
        }
    }

    /// Use one message of the surface `index`.
    fn use_surface_message(&mut self, index: usize, bytes: &[u8]) {
        let protocol = self.surfaces.list[index].protocol;
        if protocol.is_launchpad() {
            if let Some(input) = surface::parse_launchpad(bytes) {
                self.use_launchpad(index, input);
            }
        } else if let Some(input) = surface::parse_mackie(bytes) {
            self.use_mackie(index, input);
        }
    }

    /// The track at a strip or a column of a surface.
    fn surface_track(&self, first: usize, offset: usize) -> Option<TrackId> {
        self.project.tracks().get(first + offset).map(|t| t.id)
    }

    /// Move the first track (and the first scene) of a surface, inside the project.
    fn move_surface(&mut self, index: usize, tracks: isize, scenes: isize) {
        let track_count = self.project.tracks().len();
        let scene_count = self.project.scenes().len();
        let surface = &mut self.surfaces.list[index];
        let step = |value: usize, by: isize, count: usize| {
            value.saturating_add_signed(by).min(count.saturating_sub(1))
        };
        surface.first_track = step(surface.first_track, tracks, track_count);
        surface.first_scene = step(surface.first_scene, scenes, scene_count);
    }

    fn use_mackie(&mut self, index: usize, input: MackieInput) {
        let first = self.surfaces.list[index].first_track;
        let result = match input {
            MackieInput::Fader { strip, position } => {
                // The fader is at this place already: no motor move back.
                self.surfaces.list[index].mackie.note_fader(strip, position);
                let volume = ChannelParam::Volume(fader_volume(position));
                if usize::from(strip) == STRIPS {
                    self.set_channel(ChannelTarget::Master, volume)
                } else if let Some(track) = self.surface_track(first, usize::from(strip)) {
                    self.set_channel(ChannelTarget::Track(track), volume)
                } else {
                    Ok(())
                }
            }
            MackieInput::VPot { strip, delta } => {
                match self.surface_track(first, usize::from(strip)) {
                    Some(track) => {
                        let pan = self.project.track(track).map_or(0.0, |t| t.channel.pan);
                        let pan = (pan + f32::from(delta) * PAN_STEP).clamp(-1.0, 1.0);
                        self.set_channel(ChannelTarget::Track(track), ChannelParam::Pan(pan))
                    }
                    None => Ok(()),
                }
            }
            MackieInput::Button {
                button: MackieButton::FaderTouch(strip),
                pressed,
            } => {
                self.surfaces.list[index].mackie.touch(strip, pressed);
                Ok(())
            }
            MackieInput::Button { pressed: false, .. } => Ok(()),
            MackieInput::Button { button, .. } => self.use_mackie_button(index, first, button),
        };
        if let Err(text) = result {
            tracing::debug!(text, "A surface control has no target");
        }
    }

    fn use_mackie_button(
        &mut self,
        index: usize,
        first: usize,
        button: MackieButton,
    ) -> Result<(), String> {
        let strip_track = |c: &Self, strip: u8| c.surface_track(first, usize::from(strip));
        match button {
            MackieButton::Mute(s) | MackieButton::Solo(s) => {
                let Some(track) = strip_track(self, s) else {
                    return Ok(());
                };
                let channel = self
                    .project
                    .track(track)
                    .map(|t| t.channel)
                    .unwrap_or_default();
                let param = if matches!(button, MackieButton::Mute(_)) {
                    ChannelParam::Mute(!channel.mute)
                } else {
                    ChannelParam::Solo(!channel.solo)
                };
                self.set_channel(ChannelTarget::Track(track), param)
            }
            MackieButton::Rec(s) => match strip_track(self, s) {
                Some(track) => {
                    let armed = self.project.track(track).is_some_and(|t| t.armed);
                    self.set_armed(track, !armed)
                }
                None => Ok(()),
            },
            MackieButton::Select(s) => {
                self.surfaces.select = strip_track(self, s);
                Ok(())
            }
            MackieButton::VPotPush(s) => match strip_track(self, s) {
                Some(track) => {
                    self.set_channel(ChannelTarget::Track(track), ChannelParam::Pan(0.0))
                }
                None => Ok(()),
            },
            MackieButton::BankLeft => {
                self.move_surface(index, -(STRIPS as isize), 0);
                Ok(())
            }
            MackieButton::BankRight => {
                self.move_surface(index, STRIPS as isize, 0);
                Ok(())
            }
            MackieButton::ChannelLeft => {
                self.move_surface(index, -1, 0);
                Ok(())
            }
            MackieButton::ChannelRight => {
                self.move_surface(index, 1, 0);
                Ok(())
            }
            MackieButton::Play => {
                self.play_last_source();
                Ok(())
            }
            MackieButton::Stop => {
                self.stop();
                Ok(())
            }
            MackieButton::Record => {
                let on = !self.is_arrangement_recording();
                self.set_arrangement_record(on)
            }
            MackieButton::Cycle => {
                let on = !self.settings.loop_enabled;
                self.set_loop_enabled(on);
                Ok(())
            }
            MackieButton::Rewind | MackieButton::Forward => {
                let bar = f64::from(self.settings.time_signature.ticks_per_bar());
                let step = if button == MackieButton::Rewind {
                    -bar
                } else {
                    bar
                };
                self.locate(self.settings.position + step);
                Ok(())
            }
            MackieButton::FaderTouch(_) => Ok(()),
        }
    }

    fn use_launchpad(&mut self, index: usize, input: LaunchpadInput) {
        let (first_track, first_scene) = {
            let s = &self.surfaces.list[index];
            (s.first_track, s.first_scene)
        };
        match input {
            LaunchpadInput::Pad {
                row,
                column,
                pressed,
            } => {
                let Some(track) = self.surface_track(first_track, usize::from(column)) else {
                    return;
                };
                let scene = first_scene + usize::from(row);
                if scene >= self.project.scenes().len() {
                    return;
                }
                let has_clip = self.project.slot(track, scene).is_some();
                match (has_clip, pressed) {
                    (true, true) => self.press_slot(track, scene),
                    (true, false) => self.release_slot(track, scene),
                    // A press on an empty slot stops the clip of the track.
                    (false, true) => self.stop_clips(Some(track)),
                    (false, false) => {}
                }
            }
            LaunchpadInput::Scene { row, pressed: true } => {
                let scene = first_scene + usize::from(row);
                if scene < self.project.scenes().len()
                    && let Err(text) = self.launch_scene(scene)
                {
                    tracing::debug!(text, "A surface scene launch failed");
                }
            }
            LaunchpadInput::Top {
                index: arrow,
                pressed: true,
            } => match arrow {
                0 => self.move_surface(index, 0, -1),
                1 => self.move_surface(index, 0, 1),
                2 => self.move_surface(index, -1, 0),
                3 => self.move_surface(index, 1, 0),
                7 => self.stop_clips(None),
                _ => {}
            },
            LaunchpadInput::Scene { .. } | LaunchpadInput::Top { .. } => {}
        }
    }

    /// The state that a Mackie surface shows from the track `first` on.
    fn mackie_state(&self, first: usize) -> MackieState {
        let mut state = MackieState::default();
        let tracks = self.project.tracks();
        for strip in 0..STRIPS {
            let Some(track) = tracks.get(first + strip) else {
                continue;
            };
            let s = strip as u8;
            state.faders[strip] = fader_position(track.channel.volume);
            state.pans[strip] = track.channel.pan;
            state.top[strip] = track.name.clone();
            state.bottom[strip] = volume_text(track.channel.volume);
            for (on, button) in [
                (track.channel.mute, MackieButton::Mute(s)),
                (track.channel.solo, MackieButton::Solo(s)),
                (track.armed, MackieButton::Rec(s)),
                (
                    self.surfaces.selected == Some(track.id),
                    MackieButton::Select(s),
                ),
            ] {
                if on {
                    state.lights.push(button);
                }
            }
            state.peaks[strip] = self
                .meters()
                .levels
                .get(&ChannelTarget::Track(track.id))
                .map_or(0.0, |l| l.peak[0].max(l.peak[1]));
        }
        state.faders[STRIPS] = fader_position(self.project.master().volume);
        let transport = [
            (self.settings.playing, MackieButton::Play),
            (!self.settings.playing, MackieButton::Stop),
            (self.is_arrangement_recording(), MackieButton::Record),
            (self.settings.loop_enabled, MackieButton::Cycle),
        ];
        state
            .lights
            .extend(transport.into_iter().filter(|(on, _)| *on).map(|(_, b)| b));
        state
    }

    /// The state that a Launchpad shows from the track `first` and the scene `scene` on.
    fn launchpad_state(&self, first: usize, scene: usize) -> LaunchpadState {
        let mut state = LaunchpadState::default();
        let tracks = self.project.tracks();
        let scenes = self.project.scenes().len();
        let mut playing = false;
        for row in 0..GRID {
            let slot = scene + row;
            if slot >= scenes {
                continue;
            }
            state.scenes[row] = PadColor::of(palette::DIM);
            for (column, pad) in state.pads[row].iter_mut().enumerate() {
                let Some(track) = tracks.get(first + column) else {
                    continue;
                };
                let slot_state = self.slot_state(track.id, slot);
                playing |= matches!(slot_state, SlotState::Playing | SlotState::Queued);
                *pad = slot_color(slot_state, track.color);
            }
        }
        let lit = |on: bool| PadColor::of(if on { palette::WHITE } else { 0 });
        state.top[0] = lit(scene > 0);
        state.top[1] = lit(scene + 1 < scenes);
        state.top[2] = lit(first > 0);
        state.top[3] = lit(first + 1 < tracks.len());
        state.top[7] = PadColor::of(if playing { palette::RED } else { palette::DIM });
        state
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use sounder_engine::Command;

    use super::*;
    use crate::controller::{NewTrack, offline_controller};

    /// The incoming and outgoing messages of a fake surface.
    pub(crate) struct FakePort {
        pub incoming: Incoming,
        pub outgoing: Arc<Mutex<Vec<Vec<u8>>>>,
    }

    impl FakePort {
        fn receive(&self, bytes: &[u8]) {
            self.incoming.lock().unwrap().push(bytes.to_vec());
        }

        fn take(&self) -> Vec<Vec<u8>> {
            std::mem::take(&mut *self.outgoing.lock().unwrap())
        }
    }

    impl Controller {
        /// Add a surface with a fake port for the tests.
        pub(crate) fn add_fake_surface(&mut self, protocol: Protocol) -> FakePort {
            let incoming = Incoming::default();
            let outgoing = Arc::new(Mutex::new(Vec::new()));
            let sink = Arc::clone(&outgoing);
            self.surfaces.list.push(Surface::new(
                protocol,
                "fake".into(),
                Arc::clone(&incoming),
                Box::new(move |bytes| {
                    sink.lock().unwrap().push(bytes.to_vec());
                    Ok(())
                }),
            ));
            FakePort { incoming, outgoing }
        }
    }

    fn controller_with_tracks(count: usize) -> Controller {
        let mut c = offline_controller();
        for _ in 0..count {
            c.add_track(NewTrack::Midi(None), None).unwrap();
        }
        c
    }

    fn track(c: &Controller, index: usize) -> TrackId {
        c.project.tracks()[index].id
    }

    #[test]
    fn fader_positions_and_volumes_meet() {
        assert_eq!(fader_volume(0.0), 0.0);
        assert!((fader_volume(1.0) - 10.0_f32.powf(0.3)).abs() < 1e-4);
        for position in [0.1, 0.5, 0.9, 1.0] {
            assert!((fader_position(fader_volume(position)) - position).abs() < 1e-4);
        }
        assert_eq!(fader_position(0.0), 0.0);
        assert_eq!(volume_text(1.0), "+0.0");
    }

    #[test]
    fn a_mackie_fader_sets_the_volume_and_a_volume_moves_the_fader() {
        let mut c = controller_with_tracks(2);
        let port = c.add_fake_surface(Protocol::MackieControl);
        c.surfaces_tick();
        let first = port.take();
        assert!(
            first.iter().any(|m| m[0] == 0xF0),
            "the display gets the names"
        );
        // Fader 2 at the top position: +6 dB on the second track.
        port.receive(&[0xE1, 0x7F, 0x7F]);
        c.surfaces_tick();
        let volume = c.project.tracks()[1].channel.volume;
        assert!((volume - fader_volume(1.0)).abs() < 1e-4);
        // The value came from the fader: the display shows it, the fader does not move.
        let out = port.take();
        assert!(out.contains(&surface::mackie_lcd(63, "+6.0   ")));
        assert!(out.iter().all(|m| m[0] != 0xE1));
        // A change in the window moves the motor fader.
        c.set_channel(
            ChannelTarget::Track(track(&c, 0)),
            ChannelParam::Volume(fader_volume(0.5)),
        )
        .unwrap();
        c.surfaces_tick();
        assert!(
            port.take()
                .contains(&surface::mackie_fader(0, 0.5).to_vec())
        );
        c.surfaces_tick();
        assert!(port.take().is_empty(), "no change, no message");
    }

    #[test]
    fn mackie_buttons_mute_arm_and_bank_shift() {
        let mut c = controller_with_tracks(10);
        let port = c.add_fake_surface(Protocol::MackieControl);
        c.surfaces_tick();
        port.take();
        port.receive(&[0x90, 0x10, 0x7F]);
        port.receive(&[0x90, 0x10, 0x00]);
        port.receive(&[0x90, 0x01, 0x7F]);
        c.surfaces_tick();
        assert!(c.project.tracks()[0].channel.mute);
        assert!(c.project.tracks()[1].armed);
        let out = port.take();
        assert!(out.contains(&vec![0x90, 0x10, 0x7F]), "the mute light");
        assert!(out.contains(&vec![0x90, 0x01, 0x7F]), "the arm light");
        // Bank right: strip 1 is track 9, strip 2 has no track.
        port.receive(&[0x90, 0x2F, 0x7F]);
        c.surfaces_tick();
        assert_eq!(c.surfaces()[0].first_track, 8);
        let name = c.project.tracks()[8].name.clone();
        let out = port.take();
        assert!(out.contains(&surface::mackie_lcd(0, &surface::lcd_cell(&name))));
        assert!(out.contains(&surface::mackie_lcd(14, "       ")));
        port.receive(&[0x90, 0x10, 0x7F]);
        c.surfaces_tick();
        assert!(c.project.tracks()[8].channel.mute);
        // Bank left goes back, not below 0.
        port.receive(&[0x90, 0x2E, 0x7F]);
        port.receive(&[0x90, 0x2E, 0x7F]);
        c.surfaces_tick();
        assert_eq!(c.surfaces()[0].first_track, 0);
    }

    /// D82: the bank of a surface stays inside the project when tracks go away.
    #[test]
    fn the_bank_clamps_after_a_track_delete() {
        let mut c = controller_with_tracks(10);
        let port = c.add_fake_surface(Protocol::MackieControl);
        c.surfaces_tick();
        port.receive(&[0x90, 0x2F, 0x7F]);
        c.surfaces_tick();
        assert_eq!(c.surfaces()[0].first_track, 8);
        for _ in 0..3 {
            let last = c.project.tracks().last().unwrap().id;
            c.remove_track(last).unwrap();
        }
        c.surfaces_tick();
        assert_eq!(c.surfaces()[0].first_track, 6);
    }

    /// The Mackie meter mode goes out at the connect.
    #[test]
    fn a_mackie_surface_turns_its_meters_on_at_the_connect() {
        let mut c = controller_with_tracks(1);
        let port = c.add_fake_surface(Protocol::MackieControl);
        let out = port.take();
        assert!(out.contains(&surface::mackie_meter_mode(0)), "{out:?}");
        assert!(out.contains(&surface::mackie_meter_mode(7)), "{out:?}");
    }

    /// D81: the settings find an open surface by its protocol and input port,
    /// not by the row number.
    #[test]
    fn the_settings_find_an_open_surface_by_its_port() {
        let open = [SurfaceInfo {
            protocol: Protocol::MackieControl,
            port: "X-Touch".into(),
            input: "in-2".into(),
            first_track: 0,
            first_scene: 0,
        }];
        let row = |input: &str| SurfaceSetting {
            kind: crate::settings::SurfaceKind::MackieControl,
            input: input.into(),
            output: "out".into(),
        };
        assert_eq!(open_surface_index(&open, &row("")), None);
        assert_eq!(open_surface_index(&open, &row("in-2")), Some(0));
    }

    #[test]
    fn mackie_transport_buttons_and_lights() {
        let mut c = controller_with_tracks(1);
        let port = c.add_fake_surface(Protocol::MackieControl);
        c.surfaces_tick();
        assert!(port.take().contains(&vec![0x90, 0x5D, 0x7F]), "stop is lit");
        port.receive(&[0x90, 0x5E, 0x7F]);
        port.receive(&[0x90, 0x56, 0x7F]);
        c.surfaces_tick();
        assert!(c.sent.iter().any(|s| s == &format!("{:?}", Command::Play)));
        assert!(c.settings.loop_enabled);
        assert!(
            port.take().contains(&vec![0x90, 0x56, 0x7F]),
            "cycle is lit"
        );
        port.receive(&[0x90, 0x5D, 0x7F]);
        c.surfaces_tick();
        assert!(c.sent.iter().any(|s| s == &format!("{:?}", Command::Stop)));
    }

    #[test]
    fn mackie_vpot_pans_and_select_asks_the_window() {
        let mut c = controller_with_tracks(1);
        let port = c.add_fake_surface(Protocol::MackieControl);
        port.receive(&[0xB0, 0x10, 0x05]);
        port.receive(&[0x90, 0x18, 0x7F]);
        c.surfaces_tick();
        assert!((c.project.tracks()[0].channel.pan - 0.1).abs() < 1e-4);
        assert_eq!(c.take_surface_select(), Some(track(&c, 0)));
        assert!(port.take().contains(&surface::mackie_ring(0, 0.1).to_vec()));
    }

    #[test]
    fn launchpad_shows_slots_launches_clips_and_scenes() {
        let mut c = controller_with_tracks(2);
        let t1 = track(&c, 1);
        c.add_scene("");
        c.insert_midi_clip(t1, 0, Some(1)).unwrap();
        let port = c.add_fake_surface(Protocol::LaunchpadX);
        // The programmer mode goes out first.
        let mut out = port.take();
        assert_eq!(
            out.remove(0),
            vec![0xF0, 0x00, 0x20, 0x29, 0x02, 0x0C, 0x0E, 0x01, 0xF7]
        );
        c.surfaces_tick();
        let out = port.take();
        let color = palette::TRACK
            [usize::from(c.project.tracks()[1].color.unwrap_or(1)) % palette::TRACK.len()];
        assert!(
            out.contains(&vec![0x90, 82, color]),
            "the clip at the top row, column 2"
        );
        assert!(out.contains(&vec![0x90, 81, 0]), "the empty slot is dark");
        assert!(out.contains(&vec![0xB0, 89, palette::DIM]), "scene 1");
        // A press and a release of the pad launch the slot.
        port.receive(&[0x90, 82, 100]);
        port.receive(&[0x90, 82, 0]);
        // The scene button launches the scene.
        port.receive(&[0xB0, 89, 127]);
        // An empty slot stops the track.
        port.receive(&[0x90, 81, 100]);
        c.surfaces_tick();
        let sent = c.sent.join("\n");
        assert!(sent.contains(&format!("{:?}", Command::PressSlot(t1, 0))));
        assert!(sent.contains(&format!("{:?}", Command::ReleaseSlot(t1, 0))));
        assert!(sent.contains("LaunchScene"), "{sent}");
        assert!(sent.contains(&format!("{:?}", Command::StopClips(Some(track(&c, 0))))));
    }

    #[test]
    fn launchpad_colors_follow_the_slot_states_and_the_arrows_move() {
        assert_eq!(slot_color(SlotState::Empty, Some(3)), PadColor::OFF);
        assert_eq!(
            slot_color(SlotState::Playing, None),
            PadColor {
                index: palette::GREEN,
                light: Light::Pulse
            }
        );
        assert_eq!(slot_color(SlotState::Queued, None).light, Light::Flash);
        assert_eq!(slot_color(SlotState::Recording, None).index, palette::RED);
        let mut c = controller_with_tracks(3);
        while c.project.scenes().len() < 10 {
            c.add_scene("");
        }
        let port = c.add_fake_surface(Protocol::LaunchpadMiniMk3);
        c.surfaces_tick();
        let out = port.take();
        assert!(
            out.contains(&vec![0xB0, 91, 0]),
            "up is dark at the first scene"
        );
        assert!(out.contains(&vec![0xB0, 92, palette::WHITE]), "down is lit");
        port.receive(&[0xB0, 92, 127]);
        port.receive(&[0xB0, 94, 127]);
        c.surfaces_tick();
        let info = &c.surfaces()[0];
        assert_eq!((info.first_scene, info.first_track), (1, 1));
        assert!(port.take().contains(&vec![0xB0, 91, palette::WHITE]));
    }

    #[test]
    fn the_light_test_shows_then_the_state_comes_back() {
        let mut c = controller_with_tracks(1);
        let port = c.add_fake_surface(Protocol::MackieControl);
        c.surfaces_tick();
        port.take();
        c.test_surface(0);
        let test = port.take();
        assert!(test.contains(&vec![0x90, 0x10, 0x7F]));
        c.surfaces_tick();
        assert!(port.take().is_empty(), "the test shows");
        c.surfaces.list[0].test_until = Some(Instant::now());
        c.surfaces_tick();
        assert!(
            port.take().contains(&vec![0x90, 0x10, 0x00]),
            "the state comes back"
        );
    }

    #[test]
    fn a_closed_surface_goes_dark() {
        let mut c = controller_with_tracks(1);
        let port = c.add_fake_surface(Protocol::LaunchpadProMk3);
        c.surfaces_tick();
        port.take();
        c.set_surfaces(&[]);
        let out = port.take();
        assert_eq!(
            out.last().unwrap(),
            &vec![0xF0, 0x00, 0x20, 0x29, 0x02, 0x0E, 0x0E, 0x00, 0xF7]
        );
    }
}
