//! The actions of the measure and the parts of the song that they change.

use sounder_dsp::effects::convolution::{FADE_OUT, LENGTH, STRETCH, WET};
use sounder_dsp::effects::{eq, filter};
use sounder_dsp::wavedit::WaveEdit;
use sounder_dsp::{drums, synth2};
use sounder_engine::{ChannelParam, InstrumentKind, ReturnId};
use sounder_model::{
    AutomationOwner, ChainRef, DeviceKind, MacroTarget, RackOwner, SampleWarp, TimelineContent,
};
use sounder_plugin::Owner;

use super::songs::Song;
use super::*;
use crate::controller::mods::ModOwner;
use crate::controller::{DeviceChoice, InstrumentChoice, RenderMode};

/// The number of actions in the made song.
pub(super) const COUNT: usize = 39;

/// The frames from one click to the next: two clicks each second.
const CLICK: usize = 30;

/// The window with the song and the engine.
pub(super) struct Stage {
    pub(super) harness: Harness<'static, SounderApp>,
    /// The place where each measure starts, in ticks.
    pub(super) position: f64,
    /// The frames of the pause after the work of an action.
    pub(super) pause: usize,
    parts: Parts,
}

/// The parts of the song that the actions change.
#[derive(Clone, Copy)]
struct Parts {
    /// A MIDI track with a clip, a synth and new devices.
    track: TrackId,
    /// The first clip of `track`.
    clip: ClipId,
    /// The devices of `track`.
    filter: DeviceId,
    eq: DeviceId,
    lfo: DeviceId,
    rack: DeviceId,
    /// A convolution reverb on a return track and its track.
    reverb: DeviceId,
    room: ReturnId,
    /// Tracks with these instruments, if the song has them.
    synth2: Option<TrackId>,
    drums: Option<TrackId>,
    sampler: Option<TrackId>,
    supernova: Option<TrackId>,
    /// A track with a Workstation that has zones.
    workstation: Option<TrackId>,
    /// A warped audio clip.
    warped: Option<ClipId>,
    /// Tells if the song has clips in its first two scenes.
    scenes: bool,
}

/// A step of an action. It gets the number of the frame and tells if it did something.
type Step = Box<dyn Fn(&mut Stage, usize) -> bool>;

/// What a person does while the song plays.
pub(super) struct Action {
    pub(super) name: &'static str,
    /// Opens the panels before the play.
    pub(super) prepare: Box<dyn Fn(&mut Stage)>,
    pub(super) step: Step,
}

/// Give a value that goes up and down between `low` and `high`, as a drag does.
fn sway(n: usize, low: f32, high: f32) -> f32 {
    low + (high - low) * (0.5 - 0.5 * (n as f32 * 0.13).cos())
}

/// Add the devices of the actions to the song and give its parts.
fn parts(controller: &mut Controller) -> Parts {
    let project = controller.project();
    let playing = |kind: Option<InstrumentKind>, id: &str| {
        let has = |track: &&sounder_model::TrackModel| {
            let instrument = track.instrument.as_ref();
            !track.clips.is_empty()
                && instrument.is_some_and(|i| match &i.plugin {
                    Some(plugin) => plugin.id == id || id == "any",
                    None => Some(i.kind) == kind,
                })
        };
        project.tracks().iter().find(has).map(|track| track.id)
    };
    let track = playing(Some(InstrumentKind::Synth2), "any").expect("the song has a synth");
    let warped = project.tracks().iter().flat_map(|t| &t.clips).find(
        |clip| matches!(&clip.content, TimelineContent::Audio(audio) if audio.warp.is_some()),
    );
    let warped = warped.map(|clip| clip.id);
    let scenes = (0..2).all(|scene| project.slot(track, scene).is_some());
    let clip = project.track(track).expect("the track is there").clips[0].id;
    let synth2 = playing(Some(InstrumentKind::Synth2), "");
    let drums = playing(Some(InstrumentKind::Drums), "");
    let sampler = playing(Some(InstrumentKind::Sampler), "");
    let supernova = playing(None, sounder_supernova::ID);
    let zoned = |track: &TrackId| {
        let zones = controller.zones(ModOwner::Track(*track));
        zones.is_ok_and(|map| !map.zones.is_empty())
    };
    let workstation = playing(None, sounder_workstation::ID).filter(zoned);

    let channel = ChannelTarget::Track(track);
    let mut add = |target, kind| {
        let choice = DeviceChoice::Builtin(kind);
        controller.insert_device(target, None, &choice).unwrap()
    };
    let filter = add(channel, DeviceKind::Filter);
    let eq = add(channel, DeviceKind::Eq);
    let lfo = add(channel, DeviceKind::Lfo);
    let inner = add(channel, DeviceKind::Filter);
    let room = controller.add_return("Spikes");
    let choice = DeviceChoice::Builtin(DeviceKind::Convolution);
    let reverb = controller.insert_device(ChannelTarget::Return(room), None, &choice);
    let reverb = reverb.unwrap();
    controller.set_send(track, room, 0.4, false).unwrap();
    controller
        .set_modulation(
            lfo,
            AutomationTarget::Device(filter, filter::CUTOFF),
            Some(0.2),
        )
        .unwrap();
    let rack = controller.group_into_rack(inner).unwrap();
    let target = MacroTarget::Device(inner, filter::CUTOFF);
    controller
        .map_macro(RackOwner::Device(rack), 0, target)
        .unwrap();
    Parts {
        track,
        clip,
        filter,
        eq,
        lfo,
        rack,
        reverb,
        room,
        synth2,
        drums,
        sampler,
        supernova,
        workstation,
        warped,
        scenes,
    }
}

impl Stage {
    /// Open the window with `song` and the devices of the actions.
    pub(super) fn open(song: &Song) -> Self {
        let mut controller = offline_controller();
        controller.use_text_workers();
        song.open(&mut controller);
        let parts = parts(&mut controller);
        let mut saved = crate::settings::Settings::default();
        whats_new_title().clone_into(&mut saved.whats_new_seen);
        let mut stage = Self {
            harness: open_window(controller, saved, View::Arrangement),
            position: song.position,
            pause: 20,
            parts,
        };
        stage.show(ChannelTarget::Track(parts.track), None);
        stage
    }

    /// The controller of the window.
    pub(super) fn live(&mut self) -> &mut Controller {
        controller_mut(&mut self.harness)
    }

    /// Show the devices of a channel and select `device`.
    fn show(&mut self, channel: ChannelTarget, device: Option<DeviceId>) {
        let app = self.harness.state_mut();
        app.view = View::Arrangement;
        match device {
            Some(device) => app.devices.select_device(channel, device),
            None => app.devices.show_channel(channel),
        }
        app.show_detail(DetailTab::Devices);
        frames(&mut self.harness, 2);
    }

    /// Run frames until the imports and the renders end, and a little longer for the other
    /// threads.
    pub(super) fn rest(&mut self) {
        let end = Instant::now() + Duration::from_secs(120);
        loop {
            let live = self.live();
            let works = live.is_rendering()
                || live.pending_imports() > 0
                || live.warp_renders_pending() > 0;
            if !works {
                break;
            }
            assert!(Instant::now() < end, "the work of the song does not end");
            frames(&mut self.harness, 1);
            std::thread::sleep(Duration::from_millis(5));
        }
        for _ in 0..self.pause {
            frames(&mut self.harness, 1);
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

/// The list of actions while it grows.
struct List {
    actions: Vec<Action>,
    /// The panel of the next actions.
    panel: (ChannelTarget, Option<DeviceId>),
}

impl List {
    /// Add an action that does `step` in each frame.
    fn each_frame(&mut self, name: &'static str, step: impl Fn(&mut Controller, usize) + 'static) {
        self.add(name, 1, move |stage, n| step(stage.live(), n));
    }

    /// Add an action that does `step` two times each second. It gets the number of the click.
    fn click(&mut self, name: &'static str, step: impl Fn(&mut Controller, usize) + 'static) {
        self.add(name, CLICK, move |stage, n| step(stage.live(), n));
    }

    /// Add an action that does `step` in each frame with a number that `every` divides.
    fn add(
        &mut self,
        name: &'static str,
        every: usize,
        step: impl Fn(&mut Stage, usize) + 'static,
    ) {
        let (channel, device) = self.panel;
        self.actions.push(Action {
            name,
            prepare: Box::new(move |stage| stage.show(channel, device)),
            step: Box::new(move |stage, n| {
                let is_time = n.is_multiple_of(every);
                if is_time {
                    step(stage, n / every);
                }
                is_time
            }),
        });
    }
}

/// Give the actions for the song of `stage`.
pub(super) fn all(stage: &Stage) -> Vec<Action> {
    let parts = stage.parts;
    let mut list = List {
        actions: Vec::new(),
        panel: (ChannelTarget::Track(parts.track), None),
    };
    let play = |name| Action {
        name,
        prepare: Box::new(move |stage| stage.show(ChannelTarget::Track(parts.track), None)),
        step: Box::new(|_, _| false),
    };
    list.actions.push(play("play"));
    add_values(&mut list, parts);
    add_reverb(&mut list, parts);
    add_slow_reverb(&mut list, parts);
    add_synths(&mut list, parts);
    add_devices(&mut list, parts);
    add_clips(&mut list, parts);
    add_files(&mut list, parts);
    list.actions.push(play("play-again"));
    list.actions
}

/// The drags of plain values.
fn add_values(list: &mut List, parts: Parts) {
    let channel = ChannelTarget::Track(parts.track);
    list.panel = (channel, Some(parts.filter));
    list.each_frame("device-value", move |c, n| {
        let hz = sway(n, 300.0, 9_000.0);
        c.set_device_param(parts.filter, filter::CUTOFF, hz)
            .unwrap();
    });
    list.each_frame("volume", move |c, n| {
        let volume = ChannelParam::Volume(sway(n, 0.3, 0.8));
        c.set_channel(channel, volume).unwrap();
    });
    list.each_frame("send", move |c, n| {
        c.set_send(parts.track, parts.room, sway(n, 0.1, 0.9), false)
            .unwrap();
    });
    list.panel.1 = Some(parts.rack);
    list.each_frame("macro", move |c, n| {
        c.set_device_param(parts.rack, 0, sway(n, 0.1, 0.9))
            .unwrap();
    });
    list.panel.1 = Some(parts.lfo);
    list.each_frame("modulation-depth", move |c, n| {
        let target = AutomationTarget::Device(parts.filter, filter::CUTOFF);
        c.set_modulation(parts.lfo, target, Some(sway(n, 0.05, 0.6)))
            .unwrap();
    });
    list.panel.1 = Some(parts.eq);
    list.each_frame("eq-point", move |c, n| {
        let point = eq::POINT[1];
        let changes = [
            (point.freq, sway(n, 200.0, 4_000.0)),
            (point.gain, sway(3 * n, -9.0, 9.0)),
        ];
        c.set_device_params(parts.eq, &changes).unwrap();
    });
    list.each_frame("tempo", move |c, n| {
        c.set_tempo(f64::from(sway(n, 120.0, 132.0).round()))
    });
}

/// The drags of the convolution reverb.
fn add_reverb(list: &mut List, parts: Parts) {
    list.panel = (ChannelTarget::Return(parts.room), Some(parts.reverb));
    for (name, index, low, high) in [
        ("reverb-wet", WET, 0.1, 0.9),
        ("reverb-fade", FADE_OUT, 0.1, 0.9),
        ("reverb-length", LENGTH, 0.4, 1.0),
        ("reverb-stretch", STRETCH, 0.7, 1.8),
    ] {
        list.each_frame(name, move |c, n| {
            c.set_device_param(parts.reverb, index, sway(n, low, high))
                .unwrap();
        });
    }
}

/// The steps of a slow drag of the reverb and the undo of its value.
fn add_slow_reverb(list: &mut List, parts: Parts) {
    // Each value stays long enough for its impulse: the engine gets each one.
    list.add("reverb-slow-drag", 12, move |stage, n| {
        let value = 1.0 + 0.02 * n as f32;
        let live = stage.live();
        live.set_device_param(parts.reverb, STRETCH, value).unwrap();
    });
    list.click("reverb-undo", move |c, n| {
        if n.is_multiple_of(2) {
            c.set_device_param(parts.reverb, STRETCH, 1.5).unwrap();
            c.end_edit();
        } else {
            c.undo().unwrap();
        }
    });
}

/// The values, the tables, the zones and the presets of the instruments.
fn add_synths(list: &mut List, parts: Parts) {
    list.panel = (ChannelTarget::Track(parts.track), None);
    list.each_frame("synth-value", move |c, n| {
        c.set_instrument_param(parts.track, 5, sway(n, 0.0, 1.0))
            .unwrap();
    });
    list.click("synth-preset", move |c, _| {
        c.step_preset(Owner::Instrument(parts.track), 1).unwrap();
    });
    if let Some(track) = parts.synth2 {
        let owner = ModOwner::Track(track);
        list.panel.0 = ChannelTarget::Track(track);
        list.click("synth2-preset", move |c, _| {
            c.step_preset(Owner::Instrument(track), 1).unwrap();
        });
        list.click("synth2-table", move |c, n| {
            let table = synth2::osc_param(0, synth2::TABLE);
            c.set_instrument_param(track, table, (n % 8) as f32)
                .unwrap();
        });
        list.click("wave-edit", move |c, n| draw_wave(c, owner, n));
    }
    if let Some(track) = parts.supernova {
        list.panel.0 = ChannelTarget::Track(track);
        let owner = ModOwner::Track(track);
        list.click("supernova-wave-edit", move |c, n| draw_wave(c, owner, n));
    }
    if let Some(track) = parts.drums {
        list.panel.0 = ChannelTarget::Track(track);
        list.each_frame("sample-start", move |c, n| {
            let start = drums::pad_param(0, drums::START);
            c.set_instrument_param(track, start, sway(n, 0.0, 0.5))
                .unwrap();
        });
    }
    if let Some(track) = parts.sampler {
        list.panel.0 = ChannelTarget::Track(track);
        list.click("sampler-warp", move |c, n| {
            let warp = SampleWarp {
                tempo: 118.0 + n as f64,
                mode: Default::default(),
            };
            c.set_sample_warp(track, 0, Some(warp)).unwrap();
        });
    }
    if let Some(track) = parts.workstation {
        list.panel.0 = ChannelTarget::Track(track);
        let owner = ModOwner::Track(track);
        list.each_frame("sample-loop", move |c, n| {
            let mut map = c.zones(owner).unwrap();
            map.zones[0].looped = Some((100 * n as u32, 20_000));
            c.drag_zones(owner, map, "loop start").unwrap();
        });
    }
}

/// Put another wave into the first frame of the table of a synth.
fn draw_wave(controller: &mut Controller, owner: ModOwner, n: usize) {
    let size = sounder_core::wave::FRAME_SIZE;
    let turn = std::f32::consts::TAU * (n + 1) as f32 / size as f32;
    let samples = (0..size).map(|i| (turn * i as f32).sin()).collect();
    let edit = WaveEdit::SetFrame { frame: 0, samples };
    controller.edit_wavetable(owner, 0, &edit).unwrap();
}

/// The changes of the device chain and the steps through the history.
fn add_devices(list: &mut List, parts: Parts) {
    let channel = ChannelTarget::Track(parts.track);
    list.panel = (channel, None);
    list.click("device-add-remove", move |c, n| {
        if n.is_multiple_of(2) {
            let choice = DeviceChoice::Builtin(DeviceKind::Reverb);
            c.insert_device(channel, None, &choice).unwrap();
        } else {
            let last = c.project().devices(channel).unwrap().last().unwrap().id;
            c.remove_device(last).unwrap();
        }
    });
    list.click("device-bypass", move |c, n| {
        c.set_device_bypass(parts.eq, n.is_multiple_of(2)).unwrap();
    });
    list.click("device-move", move |c, n| {
        c.move_device(parts.eq, n % 2).unwrap();
    });
    list.click("synth-add", move |c, _| {
        let choice = InstrumentChoice::Builtin(InstrumentKind::Synth2);
        c.add_track(NewTrack::Midi(Some(choice)), None).unwrap();
    });
    list.click("undo-redo", move |c, n| {
        if n == 0 {
            c.set_device_param(parts.filter, filter::CUTOFF, 500.0)
                .unwrap();
        } else if n.is_multiple_of(2) {
            c.redo().unwrap();
        } else {
            c.undo().unwrap();
        }
    });
    list.add("panel-open", CLICK, move |stage, n| {
        let tracks = stage.live().project().tracks();
        let track = tracks[n % tracks.len()].id;
        stage.show(ChannelTarget::Track(track), None);
    });
    list.add("view-change", CLICK, move |stage, n| {
        let views = [View::Mixer, View::Session, View::Arrangement];
        stage.harness.state_mut().view = views[n % views.len()];
    });
}

/// The launches and the edits of clips, notes and automation.
fn add_clips(list: &mut List, parts: Parts) {
    let Parts { track, clip, .. } = parts;
    if parts.scenes {
        list.click("clip-launch", move |c, n| {
            c.launch_slot(track, n % 2);
        });
        list.click("scene-launch", move |c, n| c.launch_scene(n % 2).unwrap());
    }
    list.click("draw-note", move |c, n| {
        let clip = ClipRef::Timeline(clip);
        let note = sounder_model::Note::new(480.0 * n as f64, 240.0, 90, 100);
        let notes = c.midi_clip(clip).unwrap().1;
        let notes = notes.notes().iter().copied().chain([note]).collect();
        c.set_notes(clip, notes, "Add note").unwrap();
    });
    list.click("draw-automation", move |c, n| {
        let points = (0..32).map(|i| (i as f64 * 120.0, sway(i + n, 0.2, 0.8)));
        let points: Vec<(f64, f32)> = points.collect();
        let owner = AutomationOwner::Track(track);
        c.draw_automation(owner, AutomationTarget::Volume, &points, false)
            .unwrap();
    });
    if let Some(clip) = parts.warped {
        list.click("warp-mode", move |c, n| {
            let modes = sounder_core::warp::WarpMode::ALL;
            c.set_warp_mode(clip, modes[(n + 1) % modes.len()]).unwrap();
        });
    }
}

/// The work with files.
fn add_files(list: &mut List, parts: Parts) {
    list.click("autosave", move |c, n| {
        c.set_device_param(parts.filter, filter::CUTOFF, 400.0 + n as f32)
            .unwrap();
        c.autosave_soon();
    });
    let audio = crate::demo::find_dir().unwrap().join("audio");
    list.click("import", move |c, n| {
        let file = ["beat_funky_120.wav", "fx_alien_shot.wav"][n % 2];
        let track = c.add_track(NewTrack::Audio, None).unwrap();
        c.add_clip_from_file(track, audio.join(file), 0.0).unwrap();
    });
    let track = parts.track;
    list.add("freeze", usize::MAX, move |stage, _| {
        stage
            .live()
            .render_track(track, RenderMode::Freeze)
            .unwrap();
    });
}

/// The chain of a rack takes the devices of the song: its macro moves one of them.
#[test]
fn the_macro_moves_a_device_of_the_rack() {
    let dir = sounder_test_dir::TestDir::new("spikes-parts");
    let mut stage = Stage::open(&songs::made(&dir));
    let parts = stage.parts;
    let live = stage.live();
    live.set_device_param(parts.rack, 0, 0.9).unwrap();
    let chain = ChainRef::Rack(parts.rack, 0);
    let device = live.project().chain(chain).unwrap()[0].id;
    let high = live.device_param_values(device).unwrap()[filter::CUTOFF];
    live.set_device_param(parts.rack, 0, 0.1).unwrap();
    let low = live.device_param_values(device).unwrap()[filter::CUTOFF];
    assert!(low < high, "{low} {high}");
}
