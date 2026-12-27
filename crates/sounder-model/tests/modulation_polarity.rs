//! The polarity of a modulator target (phase 185) in the model and in the project file.

use sounder_model::project_file::FORMAT_VERSION;
use sounder_model::{
    AutomationTarget, ChannelTarget, DeviceId, DeviceKind, ModulationTarget, Project, ProjectFile,
    Quantization, TransportFile,
};

fn transport() -> TransportFile {
    TransportFile {
        tempo: 120.0,
        numerator: 4,
        denominator: 4,
        loop_start: 0.0,
        loop_end: 3_840.0,
        loop_enabled: false,
        metronome: false,
        launch_quantization: Quantization::Bar,
    }
}

/// Make a project with an LFO on the volume of the master.
fn project() -> (Project, DeviceId) {
    let mut project = Project::new();
    let lfo = project
        .add_device(ChannelTarget::Master, DeviceKind::Lfo, Vec::new())
        .expect("a good project");
    project
        .set_modulation(lfo, AutomationTarget::Volume, Some(0.4))
        .expect("a good project");
    (project, lfo)
}

fn text(project: &Project) -> String {
    ProjectFile::new(project, transport(), None)
        .0
        .to_text()
        .expect("a good project")
}

/// Give the target of `lfo` after a load of `text`.
fn load(text: &str, lfo: DeviceId) -> ModulationTarget {
    let loaded = ProjectFile::from_text(text)
        .expect("a good project")
        .into_project(None);
    loaded
        .project
        .device(lfo)
        .expect("a good project")
        .modulation[0]
}

/// The file has the field only for a target with its own polarity, so a file without it, as
/// every older version writes it, has the polarity of the modulator.
#[test]
fn the_file_keeps_the_polarity_and_an_old_file_has_none() {
    let (mut project, lfo) = project();
    let plain = text(&project);
    assert!(!plain.contains("bipolar"), "{plain}");
    let earlier = plain.replace(&format!("version: {FORMAT_VERSION}"), "version: 48");
    assert_ne!(earlier, plain);
    assert_eq!(load(&earlier, lfo).bipolar, None);
    for bipolar in [true, false] {
        assert!(project.set_modulation_polarity(lfo, AutomationTarget::Volume, Some(bipolar)));
        let loaded = load(&text(&project), lfo);
        assert_eq!((loaded.bipolar, loaded.amount), (Some(bipolar), 0.4));
    }
    assert!(project.set_modulation_polarity(lfo, AutomationTarget::Volume, None));
    assert_eq!(text(&project), plain);
    assert!(!project.set_modulation_polarity(lfo, AutomationTarget::Pan, None));
}

#[test]
fn a_target_changes_the_output_to_its_polarity() {
    let shaped = |bipolar, output, is_bipolar| {
        let target = ModulationTarget {
            bipolar,
            ..ModulationTarget::new(AutomationTarget::Volume, 1.0)
        };
        target.shaped(output, is_bipolar)
    };
    for output in [-1.0, -0.3, 0.7, 1.0] {
        assert_eq!(shaped(None, output, true), output);
        assert_eq!(shaped(Some(true), output, true), output);
    }
    assert_eq!(
        [-1.0, 0.0, 1.0].map(|x| shaped(Some(false), x, true)),
        [0.0, 0.5, 1.0]
    );
    assert_eq!(
        [0.0, 0.5, 1.0].map(|x| shaped(Some(true), x, false)),
        [-1.0, 0.0, 1.0]
    );
    assert_eq!(
        [0.0, 0.3].map(|x| shaped(Some(false), x, false)),
        [0.0, 0.3]
    );
}
