use super::*;

/// Make a port `name` with the ID `id` (`device:port`).
fn port(id: &str, name: &str, kind: PortKind) -> MidiPort {
    MidiPort {
        id: id.into(),
        name: format!("{name} {id}"),
        kind,
        device: id.split(':').next().unwrap().into(),
    }
}

fn keys() -> MidiPort {
    port("24:0", "Keys", PortKind::Hardware)
}

/// Give the IDs that `choices` opens with nothing open.
fn opens(choices: &MidiChoices, ports: &[MidiPort]) -> Vec<String> {
    opens_beside(choices, ports, [&[], &[], &[]])
}

/// Give the IDs that `choices` opens beside the ports `[busy, resting, surfaces]`.
fn opens_beside(choices: &MidiChoices, ports: &[MidiPort], ids: [&[&str]; 3]) -> Vec<String> {
    let [busy, resting, surfaces] =
        ids.map(|ids| ids.iter().map(|id| (*id).to_owned()).collect::<Vec<_>>());
    let state = PortState {
        ports,
        busy: &busy,
        resting: &resting,
        surfaces: &surfaces,
    };
    let open = choices.to_open(&state);
    open.into_iter().map(|p| p.id.clone()).collect()
}

#[test]
fn only_a_device_connects_by_itself() {
    let ports = [
        keys(),
        port("30:0", "New bus", PortKind::Unknown),
        port("128:0", "Player", PortKind::Program),
        port("14:0", "Midi Through", PortKind::System),
    ];
    let mut choices = MidiChoices::default();
    assert_eq!(opens(&choices, &ports), ["24:0"]);
    choices.connect_new = false;
    assert!(opens(&choices, &ports).is_empty());
}

#[test]
fn a_device_gets_one_connection() {
    let second = port("24:1", "Keys B", PortKind::Hardware);
    let ports = [keys(), second.clone()];
    let mut choices = MidiChoices::default();
    assert_eq!(opens(&choices, &ports), ["24:0"]);
    for ids in [
        [&["24:1"][..], &[], &[]],
        [&[], &["24:1"][..], &[]],
        [&[], &[], &["24:1"][..]],
    ] {
        assert!(opens_beside(&choices, &ports, ids).is_empty(), "{ids:?}");
    }
    // The person can open both.
    choices.choose(&keys(), true);
    choices.choose(&second, true);
    assert_eq!(opens(&choices, &ports), ["24:0", "24:1"]);
    assert_eq!(
        opens_beside(&choices, &ports, [&["24:0"], &[], &[]]),
        ["24:1"]
    );
}

#[test]
fn the_extra_ports_of_windows_come_after_the_first() {
    let mut extra = port("24:1", "Keys", PortKind::Hardware);
    extra.name = "MIDIIN2 (Keys)".into();
    let choices = MidiChoices::default();
    assert_eq!(opens(&choices, &[extra, keys()]), ["24:0"]);
}

#[test]
fn a_closed_port_stays_closed_with_another_number() {
    let mut choices = MidiChoices::default();
    choices.choose(&keys(), false);
    let back = port("28:0", "Keys", PortKind::Hardware);
    let part = port("28:1", "Keys B", PortKind::Hardware);
    assert!(opens(&choices, &[back.clone(), part]).is_empty());
    choices.choose(&back, true);
    assert_eq!(opens(&choices, &[keys()]), ["24:0"]);
    assert!(choices.closed.is_empty());
}

#[test]
fn an_opened_port_comes_back_also_without_the_switch() {
    let through = port("14:0", "Midi Through", PortKind::System);
    let mut choices = MidiChoices {
        connect_new: false,
        ..MidiChoices::default()
    };
    choices.choose(&through, true);
    assert_eq!(opens(&choices, &[keys(), through]), ["14:0"]);
}

#[test]
fn an_old_file_with_one_device_keeps_the_other_closed() {
    let other = port("28:0", "Pads", PortKind::Hardware);
    let through = port("14:0", "Midi Through", PortKind::System);
    let ports = [keys(), other, through];

    let mut choices = MidiChoices::default();
    choices.adopt(&["24:0".into()], &ports);
    assert_eq!(choices.closed, ["Pads"]);
    assert_eq!(opens(&choices, &ports), ["24:0"]);
    // Only the first list counts.
    choices.adopt(&["28:0".into()], &ports);
    assert_eq!(choices.opened, ["Keys"]);

    // The system port was the wrong choice of the tester: the devices still connect.
    let mut choices = MidiChoices::default();
    choices.adopt(&["14:0".into()], &ports);
    assert_eq!(opens(&choices, &ports), ["14:0", "24:0", "28:0"]);

    let mut choices = MidiChoices::default();
    choices.adopt(&[], &ports);
    assert_eq!(opens(&choices, &ports), ["24:0", "28:0"]);
}
