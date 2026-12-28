//! Plugins, parameters, patches, routes and wavetables.

use super::*;

#[test]
fn reads_plugin_commands() {
    assert_eq!(
        parse("plugins"),
        Ok(Some(ConsoleCommand::Plugins(PluginCommand::Plugins)))
    );
    assert_eq!(
        parse("pluginfolders"),
        Ok(Some(ConsoleCommand::Plugins(PluginCommand::PluginFolders)))
    );
    // An agent has the console too: only the user changes the folders.
    assert!(parse("pluginfolders add clap /tmp").is_err());
    assert_eq!(
        parse("rescan"),
        Ok(Some(ConsoleCommand::Plugins(PluginCommand::Rescan)))
    );
    assert_eq!(
        parse("addplugin 2 org.example.verb"),
        Ok(Some(ConsoleCommand::Plugins(PluginCommand::AddPlugin(
            ChannelTarget::Track(TrackId(2)),
            "org.example.verb".into()
        ))))
    );
    assert_eq!(
        parse("addplugin master 3"),
        Ok(Some(ConsoleCommand::Plugins(PluginCommand::AddPlugin(
            ChannelTarget::Master,
            "3".into()
        ))))
    );
    assert_eq!(
        parse("plugintrack 1"),
        Ok(Some(ConsoleCommand::Plugins(PluginCommand::PluginTrack(
            "1".into(),
            None
        ))))
    );
    assert_eq!(
        parse("window d4"),
        Ok(Some(ConsoleCommand::Plugins(PluginCommand::DeviceWindow(
            DeviceId(4)
        ))))
    );
    assert_eq!(
        parse("window 3"),
        Ok(Some(ConsoleCommand::Plugins(
            PluginCommand::InstrumentWindow(TrackId(3))
        )))
    );
    assert!(parse("addplugin 2").is_err());
    assert!(parse("window").is_err());
    assert_eq!(
        parse("isolate d4 on"),
        Ok(Some(ConsoleCommand::Plugins(PluginCommand::Isolate(
            PluginOwner::Device(DeviceId(4)),
            true
        ))))
    );
    assert_eq!(
        parse("restartplugin 2"),
        Ok(Some(ConsoleCommand::Plugins(PluginCommand::RestartPlugin(
            PluginOwner::Instrument(TrackId(2))
        ))))
    );
    assert_eq!(
        parse("dropouts 3"),
        Ok(Some(ConsoleCommand::Plugins(PluginCommand::Dropouts(
            PluginOwner::Instrument(TrackId(3))
        ))))
    );
    assert_eq!(
        parse("restartplugin d4 defaults"),
        Ok(Some(ConsoleCommand::Plugins(
            PluginCommand::RestartPluginDefaults(PluginOwner::Device(DeviceId(4)))
        )))
    );
    assert!(parse("isolate d4").is_err());
    assert_eq!(
        parse("browse round bass"),
        Ok(Some(ConsoleCommand::Browser(BrowserCommand::Browse(
            "round bass".into(),
            BrowserFolders::Settings
        ))))
    );
    assert_eq!(
        parse("browse"),
        Ok(Some(ConsoleCommand::Browser(BrowserCommand::Browse(
            String::new(),
            BrowserFolders::Settings
        ))))
    );
    assert_eq!(
        parse("additem 4 2"),
        Ok(Some(ConsoleCommand::Browser(BrowserCommand::AddItem(
            4,
            Some(TrackId(2)),
            BrowserFolders::Settings
        ))))
    );
    assert_eq!(
        parse("additem 4 new"),
        Ok(Some(ConsoleCommand::Browser(BrowserCommand::AddItem(
            4,
            None,
            BrowserFolders::Settings
        ))))
    );
    assert!(parse("additem 0 new").is_err());
    assert_eq!(
        parse("previewitem 7"),
        Ok(Some(ConsoleCommand::Browser(BrowserCommand::PreviewItem(
            7,
            BrowserFolders::Settings
        ))))
    );
    assert_eq!(
        parse("stoppreview"),
        Ok(Some(ConsoleCommand::Browser(BrowserCommand::StopPreview)))
    );
    for (text, on) in [("on", true), ("off", false)] {
        assert_eq!(
            parse(&format!("preview loudness {text}")),
            Ok(Some(ConsoleCommand::Browser(
                BrowserCommand::PreviewLoudness(on)
            )))
        );
    }
    assert!(parse("preview loudness").is_err());
    assert_eq!(
        parse("cand"),
        Ok(Some(ConsoleCommand::Browser(BrowserCommand::Candidates)))
    );
    assert_eq!(
        parse("cand add sample:/my  kicks/a.wav"),
        Ok(Some(ConsoleCommand::Browser(BrowserCommand::AddCandidate(
            "sample:/my  kicks/a.wav".into(),
            BrowserFolders::Settings
        ))))
    );
    assert_eq!(
        parse("cand del 2"),
        Ok(Some(ConsoleCommand::Browser(
            BrowserCommand::RemoveCandidate(2)
        )))
    );
    assert_eq!(
        parse("cand clear"),
        Ok(Some(ConsoleCommand::Browser(
            BrowserCommand::ClearCandidates
        )))
    );
    for wrong in ["cand add", "cand del", "cand del 0", "cand x"] {
        assert!(parse(wrong).is_err(), "{wrong}");
    }
    assert_eq!(
        parse("presets d4"),
        Ok(Some(ConsoleCommand::Plugins(PluginCommand::Presets(
            PluginOwner::Device(DeviceId(4))
        ))))
    );
    assert_eq!(
        parse("preset 2 3"),
        Ok(Some(ConsoleCommand::Plugins(PluginCommand::Preset(
            PluginOwner::Instrument(TrackId(2)),
            3
        ))))
    );
    assert_eq!(
        parse("savepreset 2 Warm pad"),
        Ok(Some(ConsoleCommand::Plugins(PluginCommand::SavePreset(
            PluginOwner::Instrument(TrackId(2)),
            "Warm pad".into()
        ))))
    );
    assert!(parse("savepreset 2").is_err());
    assert_eq!(
        parse("importsyx 2 /tmp/my bank.syx"),
        Ok(Some(ConsoleCommand::Plugins(PluginCommand::ImportSysex(
            PluginOwner::Instrument(TrackId(2)),
            PathBuf::from("/tmp/my bank.syx")
        ))))
    );
    assert_eq!(
        parse("exportsyx 2 voice.syx"),
        Ok(Some(ConsoleCommand::Plugins(PluginCommand::ExportSysex(
            PluginOwner::Instrument(TrackId(2)),
            PathBuf::from("voice.syx")
        ))))
    );
    assert!(parse("importsyx 2").is_err());
    assert_eq!(
        parse("vstpreset d3 load /tmp/My Lead.vstpreset"),
        Ok(Some(ConsoleCommand::Plugins(PluginCommand::VstPreset(
            PluginOwner::Device(DeviceId(3)),
            true,
            PathBuf::from("/tmp/My Lead.vstpreset")
        ))))
    );
    assert!(parse("vstpreset 2 copy x.vstpreset").is_err());
    assert!(parse("preset 2 0").is_err());
}

#[test]
fn reads_parameter_and_learn_commands() {
    assert_eq!(
        parse("param 3 4 800"),
        Ok(Some(ConsoleCommand::Instruments(InstrumentCommand::Param(
            TrackId(3),
            3,
            "800".into()
        ))))
    );
    assert!(parse("param 3 0 1").is_err());
    assert_eq!(
        parse("params 3"),
        Ok(Some(ConsoleCommand::Instruments(
            InstrumentCommand::Params(TrackId(3))
        )))
    );
    assert_eq!(
        parse("learn 3 4"),
        Ok(Some(ConsoleCommand::Learn(LearnCommand::Learn(
            TrackId(3),
            3
        ))))
    );
    assert_eq!(
        parse("learn off"),
        Ok(Some(ConsoleCommand::Learn(LearnCommand::LearnOff)))
    );
    assert_eq!(
        parse("learned"),
        Ok(Some(ConsoleCommand::Learn(LearnCommand::Learned)))
    );
    assert_eq!(
        parse("mapkey q slot 2 3"),
        Ok(Some(ConsoleCommand::Learn(LearnCommand::MapKey(
            "Q".into(),
            LearnTarget::LaunchSlot(TrackId(2), 2)
        ))))
    );
    assert_eq!(
        parse("mapkey F5 scene up"),
        Ok(Some(ConsoleCommand::Learn(LearnCommand::MapKey(
            "F5".into(),
            LearnTarget::SceneUp
        ))))
    );
    assert_eq!(
        parse("mapkey 1 mute master"),
        Ok(Some(ConsoleCommand::Learn(LearnCommand::MapKey(
            "1".into(),
            LearnTarget::Mute(ChannelTarget::Master)
        ))))
    );
    let button = LearnTarget::Program(sounder_model::ProgramButton::PlayStop);
    assert_eq!(
        parse("mapkey F9 button playstop"),
        Ok(Some(ConsoleCommand::Learn(LearnCommand::MapKey(
            "F9".into(),
            button
        ))))
    );
    assert!(parse("learnbutton record").is_ok());
    assert!(parse("learnbutton volume").is_err());
    assert!(parse("mapkey notakey scene 1").is_err());
    assert!(parse("mapkey q volume 1").is_err());
    assert_eq!(
        parse("history -2"),
        Ok(Some(ConsoleCommand::History(HistoryCommand::History(
            Some(-2)
        ))))
    );
    assert_eq!(
        parse("savetemplate My set"),
        Ok(Some(ConsoleCommand::Project(ProjectCommand::SaveTemplate(
            "My set".into()
        ))))
    );
    assert_eq!(
        parse("template 2"),
        Ok(Some(ConsoleCommand::Project(ProjectCommand::Template(1))))
    );
    assert!(parse("template 0").is_err());
}

#[test]
fn patch_load_takes_a_factory_name_with_spaces() {
    // D112: `patch d23 load factory:Spectral smear` failed without quotes.
    use crate::controller::PatchOwner;
    for line in [
        "patch d23 load factory:Spectral smear",
        r#"patch d23 load "factory:Spectral smear""#,
    ] {
        let Ok(Some(ConsoleCommand::Synth(SynthCommand::Patch(
            PatchOwner::Device(_),
            PatchCommand::Load(PatchSource::Factory(name)),
        )))) = parse(line)
        else {
            panic!("{line} must parse");
        };
        assert_eq!(name, "Spectral smear");
    }
    assert!(matches!(
        parse("patch 2 sample 1 /tmp/a word.wav"),
        Ok(Some(ConsoleCommand::Synth(SynthCommand::Patch(_, PatchCommand::Sample(0, path))))) if path == std::path::Path::new("/tmp/a word.wav")
    ));
}

#[test]
fn reads_synth_fx_commands() {
    use super::super::synth_fx::SynthFxCommand;
    use sounder_dsp::synth2::Fx;
    let command = |words| match parse(words) {
        Ok(Some(ConsoleCommand::Synth(SynthCommand::SynthFx(TrackId(2), command)))) => command,
        other => panic!("{words}: {other:?}"),
    };
    assert_eq!(command("synthfx 2"), SynthFxCommand::List);
    assert_eq!(
        command("synthfx 2 order ott Dimension eq"),
        SynthFxCommand::Order(vec![Fx::Compressor, Fx::Hyper, Fx::Eq])
    );
    assert_eq!(
        command("synthfx 2 off reverb"),
        SynthFxCommand::On(Fx::Reverb, false)
    );
    for bad in ["synthfx 2 order", "synthfx 2 on nope", "synthfx 2 up eq"] {
        assert!(parse(bad).is_err(), "{bad}");
    }
}

#[test]
fn reads_route_commands() {
    use super::super::route::RouteCommand;
    use crate::controller::RoutePreset;
    use sounder_core::route::Node;
    let command = |words| match parse(words) {
        Ok(Some(ConsoleCommand::Synth(SynthCommand::Route(TrackId(3), command)))) => command,
        other => panic!("{words}: {other:?}"),
    };
    assert_eq!(command("route 3"), RouteCommand::List);
    assert_eq!(
        command("route 3 preset fx"),
        RouteCommand::Preset(RoutePreset::FilterIntoFx)
    );
    assert_eq!(
        command("route 3 link osc1 filter1"),
        RouteCommand::Link(Node::Osc(0), Node::Filter(0), 1.0)
    );
    assert_eq!(
        command("route 3 link fx2 \"Osc 3\" -0.5"),
        RouteCommand::Link(Node::Insert(1), Node::Osc(2), -0.5)
    );
    assert_eq!(
        command("route 3 unlink filter2 out"),
        RouteCommand::Unlink(Node::Filter(1), Node::Out)
    );
    assert_eq!(
        command("route 3 response 2 0:0.5,1:0.2"),
        RouteCommand::Response(1, vec![[0.0, 0.5], [1.0, 0.2]])
    );
    assert_eq!(
        command("route 3 response 1 off"),
        RouteCommand::Response(0, Vec::new())
    );
    for bad in [
        "route 3 link osc4 out",
        "route 3 preset nope",
        "route 3 response 3 off",
        "route 3 link osc1",
        "route 3 response 1 0.5",
    ] {
        assert!(parse(bad).is_err(), "{bad}");
    }
}

#[test]
fn reads_wavetable_commands() {
    use super::super::wavetable::WavetableCommand;
    use sounder_dsp::wavebank::TableForm;
    let command = |words| match parse(words) {
        Ok(Some(ConsoleCommand::Synth(SynthCommand::Wavetable(TrackId(2), command)))) => command,
        other => panic!("{words}: {other:?}"),
    };
    assert_eq!(command("wavetable 2"), WavetableCommand::List);
    assert_eq!(
        command("wavetable 2 1 import \"/tmp/my table.wav\""),
        WavetableCommand::Import(0, PathBuf::from("/tmp/my table.wav"), TableForm::Auto)
    );
    assert_eq!(
        command("wavetable 2 3 import a.wav frames=600"),
        WavetableCommand::Import(2, PathBuf::from("a.wav"), TableForm::Frames(600))
    );
    assert_eq!(
        command("wavetable 2 2 clip c4 cut=16"),
        WavetableCommand::Clip(1, ClipId(4), TableForm::Cut(16))
    );
    assert_eq!(command("wavetable 2 2 clear"), WavetableCommand::Clear(1));
    assert_eq!(
        command("wavetable 2 1 remap 0:0,0.4:0.9,1:1"),
        WavetableCommand::Remap(0, vec![[0.0, 0.0], [0.4, 0.9], [1.0, 1.0]])
    );
    assert_eq!(
        command("wavetable 2 1 remap off"),
        WavetableCommand::Remap(0, Vec::new())
    );
    use sounder_dsp::wavedit::{FormulaFrames, MorphMode, WaveEdit};
    assert_eq!(
        command("wavetable 2 1 factory Basic Shapes"),
        WavetableCommand::Factory(0, Some("Basic Shapes".into()))
    );
    assert_eq!(
        command("wavetable 2 1 factory"),
        WavetableCommand::Factory(0, None)
    );
    assert_eq!(
        command("wavetable 2 2 formula \"sin(2*pi*x) * y\""),
        WavetableCommand::Edit(
            1,
            WaveEdit::Formula {
                text: "sin(2*pi*x) * y".into(),
                frames: FormulaFrames::Table(64)
            }
        )
    );
    assert_eq!(
        command("wavetable 2 2 formula x frame=3"),
        WavetableCommand::Edit(
            1,
            WaveEdit::Formula {
                text: "x".into(),
                frames: FormulaFrames::One(2)
            }
        )
    );
    assert_eq!(
        command("wavetable 2 1 morph spectral keys=1,8 frames=32"),
        WavetableCommand::Morph(0, Some(vec![0, 7]), Some(32), MorphMode::Spectral)
    );
    assert_eq!(
        command("wavetable 2 1 frame copy 2"),
        WavetableCommand::Edit(0, WaveEdit::DuplicateFrame(1))
    );
    assert_eq!(
        command("wavetable 2 1 stretch 0.5"),
        WavetableCommand::Edit(0, WaveEdit::Stretch(0.5))
    );
    assert_eq!(
        command("wavetable 2 1 dc"),
        WavetableCommand::Edit(0, WaveEdit::RemoveDc)
    );
    for wrong in [
        "wavetable 2 1 formula \"sin(\"",
        "wavetable 2 1 morph blend",
        "wavetable 2 1 frame remove 0",
        "wavetable 2 4 clear",
        "wavetable 2 1 import a.wav size=3",
        "wavetable 2 1 remap 0.5",
        "wavetable 2 1 play",
    ] {
        assert!(parse(wrong).is_err(), "{wrong}");
    }
}

#[test]
fn reads_mod_routes() {
    use super::super::modulation::{ModCommand, RouteOption};
    assert_eq!(
        parse("mod 3"),
        Ok(Some(ConsoleCommand::Synth(SynthCommand::Mod(
            TrackId(3),
            ModCommand::List
        ))))
    );
    assert_eq!(
        parse(r#"mod 3 add "LFO 1" "Filter 1 cutoff" 0.4 bipolar aux="Mod wheel""#),
        Ok(Some(ConsoleCommand::Synth(SynthCommand::Mod(
            TrackId(3),
            ModCommand::Add(
                "LFO 1".into(),
                "Filter 1 cutoff".into(),
                vec![
                    RouteOption::Amount(0.4),
                    RouteOption::Bipolar(true),
                    RouteOption::Aux(Some("Mod wheel".into())),
                ]
            )
        ))))
    );
    assert_eq!(
        parse("mod 2 set 1 amount=-0.5 curve=0.3 aux=off off"),
        Ok(Some(ConsoleCommand::Synth(SynthCommand::Mod(
            TrackId(2),
            ModCommand::Set(
                0,
                vec![
                    RouteOption::Amount(-0.5),
                    RouteOption::Curve(0.3),
                    RouteOption::Aux(None),
                    RouteOption::On(false),
                ]
            )
        ))))
    );
    assert_eq!(
        parse("mod 2 remove 4"),
        Ok(Some(ConsoleCommand::Synth(SynthCommand::Mod(
            TrackId(2),
            ModCommand::Remove(3)
        ))))
    );
    assert_eq!(
        parse("mod 2 lfo 3 rate=4 shape=square"),
        Ok(Some(ConsoleCommand::Synth(SynthCommand::Mod(
            TrackId(2),
            ModCommand::Modulator(
                crate::controller::mods::Modulator::Lfo,
                3,
                vec![
                    ("rate".into(), "4".into()),
                    ("shape".into(), "square".into())
                ]
            )
        ))))
    );
    assert!(parse("mod 2 env 4 attack").is_err());
    assert!(parse("mod 2 remove 0").is_err());
    assert!(parse("mod 2 set 1 loud").is_err());
    assert!(parse(r#"mod 2 add "LFO 1 cutoff 0.4"#).is_err());
}
