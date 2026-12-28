use sounder_model::PluginParam;

use super::start::keeps_ids;
use super::unit_of;

#[test]
fn unit_is_the_text_after_the_number() {
    assert_eq!(unit_of("440 Hz"), "Hz");
    assert_eq!(unit_of("12.5ms\0\0"), "ms");
    assert_eq!(unit_of("-6.0 dB"), "dB");
    assert_eq!(unit_of("0.25"), "");
    assert_eq!(unit_of("Saw"), "", "no number at the start");
}

#[test]
fn kept_ids_ignore_descriptions_and_allow_new_params() {
    let param = |id, unit: &str| PluginParam {
        id,
        name: "P".into(),
        min: 0.0,
        max: 1.0,
        default: 0.0,
        stepped: false,
        steps: Vec::new(),
        unit: unit.into(),
        module: String::new(),
    };
    assert!(keeps_ids(&[param(1, "Hz")], &[param(1, "")]));
    assert!(!keeps_ids(&[param(1, "")], &[param(2, "")]));
    assert!(!keeps_ids(&[param(1, "")], &[]));
    assert!(keeps_ids(&[param(1, "")], &[param(1, ""), param(2, "")]));
    assert!(!keeps_ids(
        &[param(1, ""), param(2, "")],
        &[param(2, ""), param(1, "")]
    ));
}
