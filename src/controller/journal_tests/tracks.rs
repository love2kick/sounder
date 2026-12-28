//! Edits of the tracks, the mixer and the routing.

use sounder_engine::ChannelParam;
use sounder_model::{
    AudioInput, ChannelTarget, Crossfade, DeviceKind, ExternalInput, InstrumentKind,
    MidiInputRoute, MidiOutputRoute, Sidechain, Tap,
};

use super::Journal;
use super::test_song::Parts;
use crate::controller::{DeviceChoice, InstrumentChoice, NewTrack, TrackDrop};

pub(super) fn tracks(j: &mut Journal, p: &Parts) {
    let sampler = InstrumentChoice::Builtin(InstrumentKind::Sampler);
    let nova = InstrumentChoice::Plugin(sounder_supernova::ID.into());
    let missing = InstrumentChoice::Plugin("org.example.missing".into());
    j.edit("add_track, audio", |c| c.add_track(NewTrack::Audio, None));
    j.edit("add_track, plugin", |c| {
        c.add_track(NewTrack::Midi(Some(nova)), Some(p.synth))
    });
    j.edit("add_track, missing plugin", |c| {
        c.add_track(NewTrack::Midi(Some(missing.clone())), None)
    });
    j.edit("add_track_at", |c| {
        let place = c.place_next_to(Some(p.drums)).unwrap();
        c.add_track_at(NewTrack::Midi(None), &place)
    });
    j.edit("add_default_midi_track", |c| c.add_default_midi_track(None));
    j.edit("duplicate_track", |c| c.duplicate_track(p.synth));
    j.edit("duplicate_track, plugin", |c| c.duplicate_track(p.nova));
    j.edit("rename_track", |c| c.rename_track(p.synth, "Lead"));
    j.edit("rename_track, empty", |c| c.rename_track(p.synth, " "));
    j.edit("set_track_color", |c| c.set_track_color(p.synth, Some(3)));
    j.edit("set_track_color, one drag", |c| {
        [1, 2, 3].map(|color| c.set_track_color(p.synth, Some(color)))
    });
    j.edit("set_instrument", |c| {
        c.set_instrument(p.synth, Some(sampler.clone()))
    });
    j.edit("set_instrument, none", |c| c.set_instrument(p.synth, None));
    j.edit("set_instrument, missing plugin", |c| {
        c.set_instrument(p.synth, Some(missing))
    });
    j.edit("set_instrument, audio track", |c| {
        c.set_instrument(p.audio, Some(sampler))
    });
    j.edit("copy_instrument", |c| c.copy_instrument(p.synth, p.drums));
    j.edit("convert_synth", |c| c.convert_synth(p.synth));
    j.edit("move_track", |c| c.move_track(p.synth, 2));
    j.edit("move_track, same place", |c| c.move_track(p.synth, 0));
    j.edit("remove_track", |c| c.remove_track(p.synth));
    j.edit("remove_track, gone", |c| {
        c.remove_track(sounder_model::TrackId(99))
    });
    j.edit("group_tracks", |c| c.group_tracks(&[p.synth, p.drums]));
    j.edit("ungroup, no group", |c| c.ungroup(p.synth));
    let group = j.prepare(|c| c.group_tracks(&[p.synth, p.drums]).unwrap());
    j.edit("drop_track", |c| {
        let drop = c.group_drop(p.audio, Some(group));
        c.drop_track(p.audio, drop)
    });
    j.edit("drop_track, into itself", |c| {
        let drop = TrackDrop {
            index: 1,
            group: Some(group),
        };
        c.drop_track(group, drop)
    });
    j.edit("move_track, group", |c| c.move_track(group, 5));
    j.edit("remove_track, group", |c| c.remove_track(group));
    j.edit("ungroup", |c| c.ungroup(group));
    j.prepare(|c| c.undo().unwrap());
}

pub(super) fn mixer(j: &mut Journal, p: &Parts) {
    let synth = ChannelTarget::Track(p.synth);
    let echo = ChannelTarget::Return(p.fx);
    for (name, param) in [
        ("volume", ChannelParam::Volume(0.5)),
        ("pan", ChannelParam::Pan(-0.25)),
        ("mute", ChannelParam::Mute(true)),
        ("solo", ChannelParam::Solo(true)),
    ] {
        j.edit(&format!("set_channel, {name}"), |c| {
            c.set_channel(synth, param)
        });
    }
    j.edit("set_channel, one drag", |c| {
        [0.9, 0.8, 0.7].map(|volume| c.set_channel(synth, ChannelParam::Volume(volume)))
    });
    j.edit("set_channel, two faders", |c| {
        [synth, echo, synth].map(|channel| c.set_channel(channel, ChannelParam::Volume(0.7)))
    });
    j.edit("set_channel, two drags", |c| {
        [0.9, 0.8].map(|volume| {
            c.end_edit();
            c.set_channel(synth, ChannelParam::Volume(volume))
        })
    });
    j.edit("set_channel, solo of the master", |c| {
        c.set_channel(ChannelTarget::Master, ChannelParam::Solo(true))
    });
    j.edit("solo_exclusive", |c| c.solo_exclusive(synth));
    j.edit("solo_exclusive, two times", |c| {
        [c.solo_exclusive(synth), c.solo_exclusive(synth)]
    });
    j.edit("solo_exclusive, master", |c| {
        c.solo_exclusive(ChannelTarget::Master)
    });
    j.edit("set_solo_safe", |c| c.set_solo_safe(p.fx, true));
    j.edit("set_solo_safe, no change", |c| c.set_solo_safe(p.fx, false));
    j.edit("add_return", |c| c.add_return(""));
    j.edit("remove_return", |c| c.remove_return(p.fx));
    j.edit("remove_return, gone", |c| {
        c.remove_return(sounder_model::ReturnId(9))
    });
    j.edit("set_send", |c| c.set_send(p.synth, p.fx, 0.5, false));
    j.edit("set_send, one drag", |c| {
        [0.1, 0.2, 0.3].map(|level| c.set_send(p.synth, p.fx, level, true))
    });
    j.edit("set_send, gone", |c| {
        c.set_send(p.synth, sounder_model::ReturnId(9), 0.5, false)
    });
    j.edit("set_track_output", |c| {
        c.set_track_output(p.synth, Some(p.audio))
    });
    j.edit("set_track_output, to itself", |c| {
        c.set_track_output(p.synth, Some(p.synth))
    });
    let input = AudioInput {
        track: p.synth,
        tap: Tap::PreFx,
    };
    j.edit("set_audio_input", |c| {
        c.set_audio_input(p.audio, Some(input))
    });
    j.edit("set_resample", |c| c.set_resample(p.audio, true));
    j.edit("set_external_input", |c| {
        let input = ExternalInput {
            first: 2,
            stereo: false,
        };
        c.set_external_input(p.audio, input)
    });
    let compressor = j.prepare(|c| {
        let choice = DeviceChoice::Builtin(DeviceKind::Compressor);
        c.insert_device(ChannelTarget::Track(p.audio), None, &choice)
            .unwrap()
    });
    j.edit("set_sidechain", |c| {
        let from = Sidechain {
            track: p.drums,
            tap: Tap::PostFx,
        };
        c.set_sidechain(compressor, Some(from))
    });
    j.edit("set_sidechain, no side-chain input", |c| {
        let from = Sidechain {
            track: p.drums,
            tap: Tap::PostFx,
        };
        c.set_sidechain(p.lfo, Some(from))
    });
    j.edit("set_track_delay", |c| c.set_track_delay(p.synth, 12.5));
    j.edit("set_track_delay, one drag", |c| {
        [5.0, 6.0].map(|ms| c.set_track_delay(p.synth, ms))
    });
    j.edit("set_crossfade", |c| c.set_crossfade(p.synth, Crossfade::A));
    j.edit("set_crossfader", |c| c.set_crossfader(0.25));
    j.edit("set_crossfader, one drag", |c| {
        [0.1, 0.2].map(|place| c.set_crossfader(place))
    });
    j.edit("set_midi_input", |c| {
        let route = MidiInputRoute {
            channel: Some(3),
            ..MidiInputRoute::default()
        };
        c.set_midi_input(p.synth, route)
    });
    j.edit("set_midi_output", |c| {
        let route = MidiOutputRoute {
            port: None,
            channel: 2,
            mpe: false,
        };
        c.set_midi_output(p.synth, Some(route))
    });
}
