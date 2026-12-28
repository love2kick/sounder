//! What is behind a MIDI port: a device, the system or another program.
//!
//! `midir` gives only an ID and a name. The ID tells the rest on ALSA (the number of the client)
//! and on Windows (the name of the device interface). On macOS, CoreMIDI names the driver.
//! A port that these rules do not know is [`PortKind::Unknown`]: Sounder does not connect it by
//! itself.

/// What is behind a MIDI port. The order is the order of the lists: devices first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PortKind {
    /// A device, for example a keyboard.
    Hardware,
    /// The system does not tell what it is.
    Unknown,
    /// A port of another program, or a virtual cable between programs.
    Program,
    /// A port of the system without a device, for example "Midi Through".
    System,
}

/// The kind of a port, and its device: two ports with the same text are parts of one device.
pub(super) type Origin = (PortKind, String);

/// The first client number of the sound cards on ALSA. The numbers below are for the system.
#[cfg(any(target_os = "linux", test))]
const ALSA_FIRST_CARD: u32 = 16;

/// The first client number of the programs on ALSA.
#[cfg(any(target_os = "linux", test))]
const ALSA_FIRST_PROGRAM: u32 = 128;

/// Give the origin of an ALSA port from its ID (`client:port`) and its name.
#[cfg(any(target_os = "linux", test))]
pub(super) fn alsa(id: &str, name: &str) -> Origin {
    let client = id.split(':').next().unwrap_or_default();
    let kind = match client.parse::<u32>() {
        Err(_) => PortKind::Unknown,
        Ok(number) if number >= ALSA_FIRST_PROGRAM => PortKind::Program,
        Ok(number) if number < ALSA_FIRST_CARD => PortKind::System,
        // The module `snd-virmidi` makes a sound card without a device.
        Ok(_) if name.starts_with("Virtual Raw MIDI") || name.starts_with("VirMIDI") => {
            PortKind::System
        }
        Ok(_) => PortKind::Hardware,
    };
    (kind, client.to_owned())
}

/// Give the origin of a Windows port from its device interface, for example
/// `\\?\usb#vid_0763&pid_0192&mi_01#7&2a&0&0001#{6994ad04-…}\global`.
///
/// The Windows MIDI service gives all its ports the same form (`swd#midisrv#…`), also a virtual
/// cable: these ports are unknown.
#[cfg(any(windows, test))]
pub(super) fn windows(id: &str) -> Origin {
    let id = id.to_lowercase();
    let mut parts = id.trim_start_matches(['\\', '?', '.']).split('#');
    let bus = parts.next().unwrap_or_default();
    let kind = match bus {
        "usb" | "pci" | "hdaudio" => PortKind::Hardware,
        // The drivers of virtual cables have no bus.
        "root" => PortKind::Program,
        _ if bus.starts_with("bth") => PortKind::Hardware,
        _ => PortKind::Unknown,
    };
    // Each port of a USB device can have its own interface (`&mi_01`). Two equal devices count
    // as one: the text does not tell them apart safely.
    let model = parts.next().unwrap_or_default();
    let model = model.split("&mi_").next().unwrap_or_default();
    let device = match kind {
        PortKind::Hardware => format!("{bus}#{model}"),
        _ => id.clone(),
    };
    (kind, device)
}

/// Give the kind of a CoreMIDI source from the driver of its device. A source without a
/// device (`None`) is a port of a program.
#[cfg(any(target_os = "macos", test))]
pub(super) fn core_midi(driver: Option<&str>) -> PortKind {
    match driver {
        None => PortKind::Program,
        Some("com.apple.AppleMIDIUSBDriver" | "com.apple.AppleMIDIBluetoothDriver") => {
            PortKind::Hardware
        }
        // The IAC cable and the network session.
        Some("com.apple.AppleMIDIIACDriver" | "com.apple.AppleMIDIRTPDriver") => PortKind::System,
        Some(_) => PortKind::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alsa_client_numbers_tell_devices_from_programs() {
        for (id, name, kind) in [
            (
                "14:0",
                "Midi Through:Midi Through Port-0 14:0",
                PortKind::System,
            ),
            ("24:0", "Keys 49:Keys 49 MIDI 1 24:0", PortKind::Hardware),
            (
                "28:0",
                "Virtual Raw MIDI 3-0:VirMIDI 3-0 28:0",
                PortKind::System,
            ),
            ("128:0", "Player:out 128:0", PortKind::Program),
            ("x", "?", PortKind::Unknown),
        ] {
            assert_eq!(alsa(id, name).0, kind, "{name}");
        }
        assert_eq!(alsa("24:0", "a").1, alsa("24:1", "b").1);
        assert_ne!(alsa("24:0", "a").1, alsa("28:0", "a").1);
    }

    #[test]
    fn windows_interfaces_tell_the_bus() {
        let first = windows(r"\\?\USB#VID_0763&PID_0192&MI_01#7&2a&0&0001#{6994ad04}\global");
        let second = windows(r"\\?\usb#vid_0763&pid_0192&mi_02#7&2a&0&0002#{6994ad04}\global");
        assert_eq!(first.0, PortKind::Hardware);
        assert_eq!(first, second, "two ports of one device");
        let other = windows(r"\\?\usb#vid_1111&pid_0192#7&2a&0&0002#{6994ad04}\global");
        assert_ne!(first.1, other.1);
        let cable = windows(r"\\?\root#media#0000#{6994ad04}\loop");
        assert_eq!(cable.0, PortKind::Program);
        let service = windows(r"\\?\swd#midisrv#midiu_ksa_123#{6994ad04}");
        assert_eq!(service.0, PortKind::Unknown);
        assert_eq!(windows("").0, PortKind::Unknown);
    }

    #[test]
    fn core_midi_drivers_tell_the_kind() {
        assert_eq!(core_midi(None), PortKind::Program);
        for (driver, kind) in [
            ("com.apple.AppleMIDIUSBDriver", PortKind::Hardware),
            ("com.apple.AppleMIDIBluetoothDriver", PortKind::Hardware),
            ("com.apple.AppleMIDIIACDriver", PortKind::System),
            ("com.example.Driver", PortKind::Unknown),
        ] {
            assert_eq!(core_midi(Some(driver)), kind, "{driver}");
        }
    }
}
