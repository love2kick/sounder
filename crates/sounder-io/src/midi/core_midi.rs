//! The device and the driver of a CoreMIDI port.

use std::sync::OnceLock;

use coremidi::{Destinations, Object, Source};
use coremidi_sys::{MIDIEndpointGetEntity, MIDIEntityGetDevice, MIDIObjectFindByUniqueID};
use midir::MidiInput;

use super::CLIENT_NAME;
use super::kind::{Origin, PortKind, core_midi};

/// Keep a MIDI client for the time of the program.
///
/// The system tells a new device to the run loop of the thread that makes the first client.
/// Only the thread of the window has a run loop: call this there before other threads use MIDI.
pub(super) fn prepare() {
    static CLIENT: OnceLock<Option<MidiInput>> = OnceLock::new();
    CLIENT.get_or_init(|| MidiInput::new(CLIENT_NAME).ok());
}

/// Give the origin of the port with the unique ID `id`.
pub(super) fn origin(id: &str) -> Origin {
    let unknown = || (PortKind::Unknown, id.to_owned());
    let Ok(unique) = id.parse::<u32>() else {
        return unknown();
    };
    let Some(device) = device_of(unique) else {
        return (core_midi(None), id.to_owned());
    };
    let driver = with_object(unique, |port| port.get_property_string("driver").ok()).flatten();
    match driver {
        Some(driver) => (core_midi(Some(&driver)), format!("device {device}")),
        None => unknown(),
    }
}

/// Tell if the device of the port with the unique ID `id` is there: the system keeps the ports
/// of a device that a person unplugged.
pub(super) fn is_online(id: &str) -> bool {
    let offline = id.parse().ok().and_then(|unique| {
        with_object(unique, |port| port.get_property_integer("offline").ok()).flatten()
    });
    offline.unwrap_or(0) == 0
}

/// Read the source or the destination with a unique ID.
fn with_object<T>(unique: u32, read: impl FnOnce(&Object) -> T) -> Option<T> {
    if let Some(source) = Source::from_unique_id(unique) {
        return Some(read(source.as_ref()));
    }
    Destinations
        .into_iter()
        .find(|destination| destination.unique_id() == Some(unique))
        .map(|destination| read(destination.as_ref()))
}

/// Give the device of the endpoint with an ID. A port of a program has no device.
fn device_of(unique: u32) -> Option<u32> {
    let (mut endpoint, mut kind, mut entity, mut device) = (0, 0, 0, 0);
    // SAFETY: each call gets a reference that the call before it gave, and writes one value
    // into a local variable.
    let found = unsafe {
        MIDIObjectFindByUniqueID(unique as i32, &mut endpoint, &mut kind) == 0
            && MIDIEndpointGetEntity(endpoint, &mut entity) == 0
            && entity != 0
            && MIDIEntityGetDevice(entity, &mut device) == 0
    };
    (found && device != 0).then_some(device)
}
