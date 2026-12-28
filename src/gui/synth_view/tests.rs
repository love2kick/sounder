use sounder_dsp::param::Unit;

use super::*;
use crate::controller::offline_controller;

#[test]
fn a_synth_gives_its_parameters_by_name() {
    let infos = [
        ParamInfo::linear("Level", 0.0, 2.0, 1.0, Unit::None),
        ParamInfo::stepped("Wave", &["Saw", "Sine"], 0),
    ];
    let controller = offline_controller();
    let context = eframe::egui::Context::default();
    let mut output = context.run_ui(Default::default(), |ui| {
        let track = TrackId(1);
        let voices = Voices::of(ui, &controller, track);
        let synth = SynthView {
            controller: &controller,
            track,
            infos: &infos,
            values: &[0.5, 1.0],
            voices: &voices,
        };
        assert_eq!(synth.find_all(["Wave", "Level"]), Some([1, 0]));
        assert_eq!(synth.find_all(["Wave", "Pan"]), None);
        assert_eq!(synth.normalized(0), 0.25);
        assert_eq!(synth.step_name(1), "Sine");
        assert_eq!((synth.step_name(0), synth.value(7)), ("", 0.0));
    });
    output.textures_delta.clear();
}
