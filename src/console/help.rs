//! The help text of the console, from the parts of the subjects.

use super::{
    automation, browser, devices, drums, edit, export, frame_table, history, instruments, learn,
    listening, midi, mixer, modulation, notes, patch, plugins, program, project, racks, recording,
    route, routing, scenes, session, slots, song, synth_fx, text_notes, timeline, tracks,
    transport, wavetable,
};

/// The parts in the order of the text. A subject can have more than one part.
const PARTS: &[&str] = &[
    transport::HELP,
    tracks::HELP,
    routing::HELP,
    timeline::HELP,
    edit::HELP,
    song::HELP,
    history::HELP,
    recording::HELP,
    notes::HELP,
    recording::HELP_SLOTS,
    drums::HELP,
    automation::HELP,
    session::HELP,
    scenes::HELP,
    instruments::HELP_WARP,
    listening::HELP_CUE,
    scenes::HELP_SETTINGS,
    slots::HELP,
    learn::HELP_SCENE,
    slots::HELP_LAUNCH,
    mixer::HELP,
    devices::HELP,
    learn::HELP_DEVICE,
    racks::HELP,
    drums::HELP_PADS,
    listening::HELP,
    browser::HELP,
    plugins::HELP,
    midi::HELP,
    instruments::HELP,
    midi::HELP_PORTS,
    recording::HELP_MIDI,
    instruments::HELP_PARAMS,
    modulation::HELP,
    wavetable::HELP,
    route::HELP,
    frame_table::HELP,
    patch::HELP,
    synth_fx::HELP,
    modulation::HELP_MODULATORS,
    instruments::HELP_SAMPLE,
    slots::HELP_TIMELINE,
    learn::HELP,
    transport::HELP_TAP,
    history::HELP_LIST,
    project::HELP_TEMPLATES,
    program::HELP_TONE,
    project::HELP_FILE,
    text_notes::HELP,
    project::HELP,
    export::HELP,
    project::HELP_MISSING,
    program::HELP,
];

/// The length of the help text in bytes.
const LENGTH: usize = {
    let (mut length, mut part) = (0, 0);
    while part < PARTS.len() {
        length += PARTS[part].len();
        part += 1;
    }
    length
};

/// The bytes of the help text.
static BYTES: [u8; LENGTH] = {
    let mut bytes = [0; LENGTH];
    let (mut at, mut part) = (0, 0);
    while part < PARTS.len() {
        let text = PARTS[part].as_bytes();
        let mut index = 0;
        while index < text.len() {
            bytes[at] = text[index];
            at += 1;
            index += 1;
        }
        part += 1;
    }
    bytes
};

/// The help text for the console commands.
pub const HELP: &str = match std::str::from_utf8(&BYTES) {
    Ok(text) => text,
    Err(_) => panic!("the help parts are text"),
};
