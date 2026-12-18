//! Control surfaces: the Mackie Control protocol and the Launchpad grid.
//!
//! This module only reads and writes the MIDI bytes. It has no ports and no
//! project: the controller opens the ports, gives the incoming messages to
//! [`parse_mackie`] or [`parse_launchpad`], and sends the bytes of the
//! feedback caches.
//!
//! - [`MackieFeedback`] and [`LaunchpadFeedback`] keep the last value that
//!   went to each fader, light and display cell. A value that did not change
//!   makes no message, so the port does not flood.
//! - Meters of a Mackie surface fall by themselves. A meter with a level
//!   goes out again at most every [`METER_INTERVAL`].
//!
//! See the Mackie Control Universal protocol (Logic Control) and the
//! programmer's reference of the Launchpad X, Mini MK3 and Pro MK3.

use std::time::{Duration, Instant};

/// The number of channel strips of a Mackie surface. Strip 8 is the master fader.
pub const STRIPS: usize = 8;

/// The number of characters of one strip in one row of the Mackie display.
pub const LCD_CELL: usize = 7;

/// The largest difference of fader steps (of 16384) that is not a move.
const FADER_SLACK: u16 = 2;

/// The shortest time between two meter messages of one strip.
pub const METER_INTERVAL: Duration = Duration::from_millis(100);

/// The kinds of surfaces that Sounder can drive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Protocol {
    /// A Mackie Control (MCU) surface or a surface in its MCU mode.
    MackieControl,
    /// A Launchpad X in the programmer mode.
    LaunchpadX,
    /// A Launchpad Mini MK3 in the programmer mode.
    LaunchpadMiniMk3,
    /// A Launchpad Pro MK3 in the programmer mode.
    LaunchpadProMk3,
}

impl Protocol {
    /// All protocols, in the order of the settings list.
    pub const ALL: [Protocol; 4] = [
        Protocol::MackieControl,
        Protocol::LaunchpadX,
        Protocol::LaunchpadMiniMk3,
        Protocol::LaunchpadProMk3,
    ];

    /// The name for people.
    pub fn name(self) -> &'static str {
        match self {
            Protocol::MackieControl => "Mackie Control",
            Protocol::LaunchpadX => "Launchpad X",
            Protocol::LaunchpadMiniMk3 => "Launchpad Mini MK3",
            Protocol::LaunchpadProMk3 => "Launchpad Pro MK3",
        }
    }

    /// Tell if the surface is a Launchpad grid.
    pub fn is_launchpad(self) -> bool {
        !matches!(self, Protocol::MackieControl)
    }

    /// The device byte of the Novation SysEx messages, or `None` for Mackie.
    fn launchpad_id(self) -> Option<u8> {
        match self {
            Protocol::MackieControl => None,
            Protocol::LaunchpadX => Some(0x0C),
            Protocol::LaunchpadMiniMk3 => Some(0x0D),
            Protocol::LaunchpadProMk3 => Some(0x0E),
        }
    }
}

// --- Mackie Control ---

/// A button of a Mackie surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MackieButton {
    /// The record arm button of a strip.
    Rec(u8),
    /// The solo button of a strip.
    Solo(u8),
    /// The mute button of a strip.
    Mute(u8),
    /// The select button of a strip.
    Select(u8),
    /// A push on the V-Pot of a strip.
    VPotPush(u8),
    /// Bank left: the strips show the 8 tracks before.
    BankLeft,
    /// Bank right: the strips show the next 8 tracks.
    BankRight,
    /// Channel left: the strips move by one track.
    ChannelLeft,
    /// Channel right: the strips move by one track.
    ChannelRight,
    /// The rewind button.
    Rewind,
    /// The fast forward button.
    Forward,
    /// The stop button.
    Stop,
    /// The play button.
    Play,
    /// The record button.
    Record,
    /// The cycle (loop) button.
    Cycle,
    /// A touch of a fader (strip 8 is the master fader).
    FaderTouch(u8),
}

impl MackieButton {
    /// Give the button of a note number.
    pub fn from_note(note: u8) -> Option<Self> {
        let strip = note & 0x07;
        Some(match note {
            0x00..=0x07 => Self::Rec(strip),
            0x08..=0x0F => Self::Solo(strip),
            0x10..=0x17 => Self::Mute(strip),
            0x18..=0x1F => Self::Select(strip),
            0x20..=0x27 => Self::VPotPush(strip),
            0x2E => Self::BankLeft,
            0x2F => Self::BankRight,
            0x30 => Self::ChannelLeft,
            0x31 => Self::ChannelRight,
            0x56 => Self::Cycle,
            0x5B => Self::Rewind,
            0x5C => Self::Forward,
            0x5D => Self::Stop,
            0x5E => Self::Play,
            0x5F => Self::Record,
            0x68..=0x70 => Self::FaderTouch(note - 0x68),
            _ => return None,
        })
    }

    /// The note number of the button (also the number of its light).
    pub fn note(self) -> u8 {
        match self {
            Self::Rec(s) => s & 7,
            Self::Solo(s) => 0x08 + (s & 7),
            Self::Mute(s) => 0x10 + (s & 7),
            Self::Select(s) => 0x18 + (s & 7),
            Self::VPotPush(s) => 0x20 + (s & 7),
            Self::BankLeft => 0x2E,
            Self::BankRight => 0x2F,
            Self::ChannelLeft => 0x30,
            Self::ChannelRight => 0x31,
            Self::Cycle => 0x56,
            Self::Rewind => 0x5B,
            Self::Forward => 0x5C,
            Self::Stop => 0x5D,
            Self::Play => 0x5E,
            Self::Record => 0x5F,
            Self::FaderTouch(s) => 0x68 + s.min(8),
        }
    }
}

/// A message from a Mackie surface.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MackieInput {
    /// A fader moved.
    Fader {
        /// The strip from 0 to 7, or 8 for the master fader.
        strip: u8,
        /// The fader position from 0 to 1.
        position: f32,
    },
    /// A V-Pot turned.
    VPot {
        /// The strip from 0 to 7.
        strip: u8,
        /// The steps of the turn. A negative value is a turn to the left.
        delta: i8,
    },
    /// A button went down or up.
    Button {
        /// The button.
        button: MackieButton,
        /// Tells if the button went down.
        pressed: bool,
    },
}

/// Read one message of a Mackie surface. Give `None` for other messages.
pub fn parse_mackie(bytes: &[u8]) -> Option<MackieInput> {
    let (&status, data) = bytes.split_first()?;
    match (status & 0xF0, data) {
        (0xE0, [lsb, msb, ..]) => Some(MackieInput::Fader {
            strip: (status & 0x0F).min(8),
            position: f32::from(u16::from(*msb & 0x7F) << 7 | u16::from(*lsb & 0x7F)) / 16_383.0,
        }),
        (0xB0, [cc @ 0x10..=0x17, value, ..]) => {
            let steps = (value & 0x3F) as i8;
            Some(MackieInput::VPot {
                strip: cc - 0x10,
                delta: if value & 0x40 == 0 { steps } else { -steps },
            })
        }
        (0x90 | 0x80, [note, velocity, ..]) => Some(MackieInput::Button {
            button: MackieButton::from_note(*note)?,
            pressed: status & 0xF0 == 0x90 && *velocity > 0,
        }),
        _ => None,
    }
}

/// Make the message that moves a motor fader. `strip` 8 is the master fader.
pub fn mackie_fader(strip: u8, position: f32) -> [u8; 3] {
    let value = (position.clamp(0.0, 1.0) * 16_383.0).round() as u16;
    [
        0xE0 | strip.min(8),
        (value & 0x7F) as u8,
        (value >> 7) as u8,
    ]
}

/// Make the message that turns a button light on or off.
pub fn mackie_light(button: MackieButton, on: bool) -> [u8; 3] {
    [0x90, button.note(), if on { 0x7F } else { 0x00 }]
}

/// Make the Mackie meter mode message of a strip (0 to 7): the signal LED and
/// the peak hold on. Some units keep the meters dark until they get it.
pub fn mackie_meter_mode(strip: u8) -> Vec<u8> {
    vec![0xF0, 0x00, 0x00, 0x66, 0x14, 0x20, strip & 0x07, 0x03, 0xF7]
}

/// Make the SysEx message that writes `text` into the display at `offset`
/// (0 to 55 is the top row, 56 to 111 the bottom row). Characters out of
/// the ASCII range become spaces.
pub fn mackie_lcd(offset: u8, text: &str) -> Vec<u8> {
    let mut message = vec![0xF0, 0x00, 0x00, 0x66, 0x14, 0x12, offset];
    message.extend(text.chars().map(|c| {
        if (' '..='~').contains(&c) {
            c as u8
        } else {
            b' '
        }
    }));
    message.push(0xF7);
    message
}

/// Make the channel pressure message of a strip meter. `level` is from 0 to 12.
pub fn mackie_meter(strip: u8, level: u8) -> [u8; 2] {
    [0xD0, (strip & 7) << 4 | level.min(12)]
}

/// Make the message of the light ring of a V-Pot. The ring shows a pan
/// position from -1 (left) to 1 (right) as one dot of 11.
pub fn mackie_ring(strip: u8, pan: f32) -> [u8; 3] {
    let dot = (6.0 + pan.clamp(-1.0, 1.0) * 5.0).round() as u8;
    [0xB0, 0x30 + (strip & 7), dot]
}

/// Give the meter level (0 to 12) of a peak value (linear). 12 is 0 dBFS,
/// each step down is 5 dB.
pub fn meter_level(peak: f32) -> u8 {
    if peak <= 0.0 {
        return 0;
    }
    let db = 20.0 * peak.log10();
    (12.0 + db / 5.0).round().clamp(0.0, 12.0) as u8
}

/// Make the display text of one strip cell: at most 6 characters and a space.
pub fn lcd_cell(text: &str) -> String {
    let mut cell: String = text
        .chars()
        .filter(char::is_ascii)
        .take(LCD_CELL - 1)
        .collect();
    while cell.len() < LCD_CELL {
        cell.push(' ');
    }
    cell
}

/// The state that a Mackie surface shows. The controller fills it each tick.
#[derive(Debug, Clone, PartialEq)]
pub struct MackieState {
    /// The fader positions of the 8 strips and the master, from 0 to 1.
    pub faders: [f32; STRIPS + 1],
    /// The pan of each strip for the V-Pot rings.
    pub pans: [f32; STRIPS],
    /// The lights of the buttons that are on.
    pub lights: Vec<MackieButton>,
    /// The top row of the display: one cell for each strip.
    pub top: [String; STRIPS],
    /// The bottom row of the display: one cell for each strip.
    pub bottom: [String; STRIPS],
    /// The peak level of each strip (linear).
    pub peaks: [f32; STRIPS],
}

impl Default for MackieState {
    fn default() -> Self {
        Self {
            faders: [0.0; STRIPS + 1],
            pans: [0.0; STRIPS],
            lights: Vec::new(),
            top: Default::default(),
            bottom: Default::default(),
            peaks: [0.0; STRIPS],
        }
    }
}

/// The buttons with a light that a [`MackieState`] controls.
fn mackie_lit_buttons() -> impl Iterator<Item = MackieButton> {
    (0..STRIPS as u8)
        .flat_map(|s| {
            [
                MackieButton::Rec(s),
                MackieButton::Solo(s),
                MackieButton::Mute(s),
                MackieButton::Select(s),
            ]
        })
        .chain([
            MackieButton::Play,
            MackieButton::Stop,
            MackieButton::Record,
            MackieButton::Cycle,
        ])
}

/// The last values that went to a Mackie surface.
#[derive(Debug, Default)]
pub struct MackieFeedback {
    faders: [Option<u16>; STRIPS + 1],
    rings: [Option<u8>; STRIPS],
    lights: std::collections::HashMap<u8, bool>,
    cells: [Option<String>; STRIPS * 2],
    meters: [(u8, Option<Instant>); STRIPS],
    /// Tells which faders the user touches: they get no motor moves.
    touched: [bool; STRIPS + 1],
}

impl MackieFeedback {
    /// Forget all sent values, so the next [`MackieFeedback::update`] sends all.
    pub fn reset(&mut self) {
        let touched = self.touched;
        *self = Self::default();
        self.touched = touched;
    }

    /// Note a fader touch. A touched fader gets no motor moves.
    pub fn touch(&mut self, strip: u8, touched: bool) {
        if let Some(t) = self.touched.get_mut(usize::from(strip)) {
            *t = touched;
        }
    }

    /// Note a fader position that came from the surface, so the fader gets no
    /// motor move back to the same place.
    pub fn note_fader(&mut self, strip: u8, position: f32) {
        if let Some(fader) = self.faders.get_mut(usize::from(strip)) {
            *fader = Some((position.clamp(0.0, 1.0) * 16_383.0).round() as u16);
        }
    }

    /// Give the messages that bring the surface to `state`: only the changed values.
    pub fn update(&mut self, state: &MackieState, now: Instant) -> Vec<Vec<u8>> {
        let mut out = Vec::new();
        for (strip, &position) in state.faders.iter().enumerate() {
            let value = (position.clamp(0.0, 1.0) * 16_383.0).round() as u16;
            // A difference of a few steps is the rounding of the volume, not a move.
            let moved = self.faders[strip].is_none_or(|sent| sent.abs_diff(value) > FADER_SLACK);
            if !self.touched[strip] && moved {
                self.faders[strip] = Some(value);
                out.push(mackie_fader(strip as u8, position).to_vec());
            }
        }
        for (strip, &pan) in state.pans.iter().enumerate() {
            let message = mackie_ring(strip as u8, pan);
            if self.rings[strip] != Some(message[2]) {
                self.rings[strip] = Some(message[2]);
                out.push(message.to_vec());
            }
        }
        for button in mackie_lit_buttons() {
            let on = state.lights.contains(&button);
            if self.lights.insert(button.note(), on) != Some(on) {
                out.push(mackie_light(button, on).to_vec());
            }
        }
        for (row, texts) in [&state.top, &state.bottom].into_iter().enumerate() {
            for (strip, text) in texts.iter().enumerate() {
                let cell = lcd_cell(text);
                let index = row * STRIPS + strip;
                if self.cells[index].as_deref() != Some(cell.as_str()) {
                    let offset = (row * 56 + strip * LCD_CELL) as u8;
                    out.push(mackie_lcd(offset, &cell));
                    self.cells[index] = Some(cell);
                }
            }
        }
        for (strip, &peak) in state.peaks.iter().enumerate() {
            let level = meter_level(peak);
            let (last, at) = self.meters[strip];
            let due = at.is_none_or(|at| now.duration_since(at) >= METER_INTERVAL);
            // A level that stays at 0 goes out one time. A level above 0 goes
            // out again after the interval, because the meter falls by itself.
            if due && (level > 0 || last > 0 || at.is_none()) {
                self.meters[strip] = (level, Some(now));
                out.push(mackie_meter(strip as u8, level).to_vec());
            }
        }
        out
    }

    /// Give the messages of the light test: all lights on, all faders up and
    /// a text on the display. Forget the sent values, so the next update
    /// brings the surface back.
    pub fn test(&mut self) -> Vec<Vec<u8>> {
        self.reset();
        let mut out: Vec<Vec<u8>> = mackie_lit_buttons()
            .map(|b| mackie_light(b, true).to_vec())
            .collect();
        out.extend((0..=STRIPS as u8).map(|s| mackie_fader(s, 1.0).to_vec()));
        out.push(mackie_lcd(0, &format!("{:<56}", "Sounder: light test")));
        out
    }

    /// Give the messages that clear the surface: lights off, faders down, an
    /// empty display.
    pub fn clear(&mut self) -> Vec<Vec<u8>> {
        self.reset();
        let mut out: Vec<Vec<u8>> = mackie_lit_buttons()
            .map(|b| mackie_light(b, false).to_vec())
            .collect();
        out.extend((0..=STRIPS as u8).map(|s| mackie_fader(s, 0.0).to_vec()));
        out.push(mackie_lcd(0, &" ".repeat(112)));
        out
    }
}

// --- Launchpad ---

/// The number of rows and columns of the Launchpad grid.
pub const GRID: usize = 8;

/// A message from a Launchpad in the programmer mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaunchpadInput {
    /// A pad of the 8 × 8 grid.
    Pad {
        /// The row: 0 is the top row.
        row: u8,
        /// The column: 0 is the left column.
        column: u8,
        /// Tells if the pad went down.
        pressed: bool,
    },
    /// A button of the right column.
    Scene {
        /// The row: 0 is the top button.
        row: u8,
        /// Tells if the button went down.
        pressed: bool,
    },
    /// A button of the top row.
    Top {
        /// The index: 0 is the left button (the up arrow).
        index: u8,
        /// Tells if the button went down.
        pressed: bool,
    },
}

/// Read one message of a Launchpad in the programmer mode. Give `None` for other messages.
pub fn parse_launchpad(bytes: &[u8]) -> Option<LaunchpadInput> {
    let (&status, data) = bytes.split_first()?;
    let (number, value) = match data {
        [number, value, ..] => (*number, *value),
        _ => return None,
    };
    let pressed = value > 0 && status & 0xF0 != 0x80;
    let (row, column) = (number / 10, number % 10);
    match status & 0xF0 {
        0x90 | 0x80 if (1..=8).contains(&row) && (1..=8).contains(&column) => {
            Some(LaunchpadInput::Pad {
                row: 8 - row,
                column: column - 1,
                pressed,
            })
        }
        0xB0 if (1..=8).contains(&row) && column == 9 => Some(LaunchpadInput::Scene {
            row: 8 - row,
            pressed,
        }),
        0xB0 if (91..=98).contains(&number) => Some(LaunchpadInput::Top {
            index: number - 91,
            pressed,
        }),
        _ => None,
    }
}

/// How a Launchpad light shows its color.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Light {
    /// The color stays.
    Static,
    /// The color flashes on and off with the clock of the Launchpad.
    Flash,
    /// The color pulses with the clock of the Launchpad.
    Pulse,
}

/// The color of one Launchpad light: an index of the Launchpad palette (0 is off).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PadColor {
    /// The palette index.
    pub index: u8,
    /// The light mode.
    pub light: Light,
}

impl PadColor {
    /// No light.
    pub const OFF: PadColor = PadColor::of(0);

    /// A static color of the palette.
    pub const fn of(index: u8) -> Self {
        Self {
            index,
            light: Light::Static,
        }
    }
}

/// The palette indices of the Launchpad colors that Sounder uses.
pub mod palette {
    /// Dark grey.
    pub const DIM: u8 = 1;
    /// White.
    pub const WHITE: u8 = 3;
    /// Red.
    pub const RED: u8 = 5;
    /// Orange.
    pub const ORANGE: u8 = 9;
    /// Yellow.
    pub const YELLOW: u8 = 13;
    /// Green.
    pub const GREEN: u8 = 21;
    /// Cyan.
    pub const CYAN: u8 = 37;
    /// Blue.
    pub const BLUE: u8 = 45;
    /// Purple.
    pub const PURPLE: u8 = 49;
    /// Pink.
    pub const PINK: u8 = 53;
    /// The colors for the track colors of Sounder, in order.
    pub const TRACK: [u8; 8] = [RED, ORANGE, YELLOW, GREEN, CYAN, BLUE, PURPLE, PINK];
}

/// Make the SysEx message that puts a Launchpad into the programmer mode
/// (`true`) or back into its live mode (`false`).
pub fn launchpad_mode(protocol: Protocol, programmer: bool) -> Option<Vec<u8>> {
    let id = protocol.launchpad_id()?;
    Some(vec![
        0xF0,
        0x00,
        0x20,
        0x29,
        0x02,
        id,
        0x0E,
        u8::from(programmer),
        0xF7,
    ])
}

/// The note or controller number of a pad. Row 0 is the top row.
fn pad_number(row: u8, column: u8) -> u8 {
    (8 - row) * 10 + column + 1
}

/// The controller number of a scene button. Row 0 is the top button.
fn scene_number(row: u8) -> u8 {
    (8 - row) * 10 + 9
}

/// Make the messages that give one light its color. A pad light uses notes,
/// a button light uses controllers. The flash mode first sets the static
/// color "off", because the Launchpad flashes between the two colors.
fn launchpad_light(number: u8, button: bool, color: PadColor) -> Vec<Vec<u8>> {
    let status = if button { 0xB0 } else { 0x90 };
    match color.light {
        Light::Static => vec![vec![status, number, color.index]],
        Light::Flash => vec![
            vec![status, number, 0],
            vec![status | 1, number, color.index],
        ],
        Light::Pulse => vec![vec![status | 2, number, color.index]],
    }
}

/// The colors that a Launchpad shows. The controller fills it each tick.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchpadState {
    /// The pad colors: `pads[row][column]`, row 0 at the top.
    pub pads: [[PadColor; GRID]; GRID],
    /// The colors of the scene buttons at the right, row 0 at the top.
    pub scenes: [PadColor; GRID],
    /// The colors of the top row buttons, index 0 at the left.
    pub top: [PadColor; GRID],
}

impl Default for LaunchpadState {
    fn default() -> Self {
        Self {
            pads: [[PadColor::OFF; GRID]; GRID],
            scenes: [PadColor::OFF; GRID],
            top: [PadColor::OFF; GRID],
        }
    }
}

/// The last colors that went to a Launchpad.
#[derive(Debug, Default)]
pub struct LaunchpadFeedback {
    /// The sent colors by note or controller number (11 to 98).
    sent: std::collections::HashMap<u8, PadColor>,
}

impl LaunchpadFeedback {
    /// Forget all sent colors, so the next [`LaunchpadFeedback::update`] sends all.
    pub fn reset(&mut self) {
        self.sent.clear();
    }

    fn light(&mut self, number: u8, button: bool, color: PadColor, out: &mut Vec<Vec<u8>>) {
        if self.sent.insert(number, color) != Some(color) {
            out.extend(launchpad_light(number, button, color));
        }
    }

    /// Give the messages that bring the Launchpad to `state`: only the changed lights.
    pub fn update(&mut self, state: &LaunchpadState) -> Vec<Vec<u8>> {
        let mut out = Vec::new();
        for (row, colors) in state.pads.iter().enumerate() {
            for (column, &color) in colors.iter().enumerate() {
                self.light(pad_number(row as u8, column as u8), false, color, &mut out);
            }
        }
        for (row, &color) in state.scenes.iter().enumerate() {
            self.light(scene_number(row as u8), true, color, &mut out);
        }
        for (index, &color) in state.top.iter().enumerate() {
            self.light(91 + index as u8, true, color, &mut out);
        }
        out
    }

    /// Give the messages of the light test: each pad gets a color of the
    /// track palette. Forget the sent colors, so the next update brings the
    /// Launchpad back.
    pub fn test(&mut self) -> Vec<Vec<u8>> {
        self.reset();
        let mut state = LaunchpadState::default();
        for (row, colors) in state.pads.iter_mut().enumerate() {
            for (column, color) in colors.iter_mut().enumerate() {
                *color = PadColor::of(palette::TRACK[(row + column) % palette::TRACK.len()]);
            }
        }
        state.scenes = [PadColor::of(palette::WHITE); GRID];
        state.top = [PadColor::of(palette::WHITE); GRID];
        let out = self.update(&state);
        self.reset();
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mackie_fader_reads_and_writes_14_bits() {
        assert_eq!(mackie_fader(2, 1.0), [0xE2, 0x7F, 0x7F]);
        assert_eq!(mackie_fader(8, 0.0), [0xE8, 0x00, 0x00]);
        assert_eq!(mackie_fader(0, 0.5), [0xE0, 0x00, 0x40]);
        let Some(MackieInput::Fader { strip, position }) = parse_mackie(&[0xE3, 0x00, 0x40]) else {
            panic!("not a fader");
        };
        assert_eq!(strip, 3);
        assert!((position - 0.5).abs() < 0.001);
    }

    #[test]
    fn mackie_buttons_vpots_and_touches_are_read() {
        assert_eq!(
            parse_mackie(&[0x90, 0x10, 0x7F]),
            Some(MackieInput::Button {
                button: MackieButton::Mute(0),
                pressed: true
            })
        );
        assert_eq!(
            parse_mackie(&[0x90, 0x2F, 0x00]),
            Some(MackieInput::Button {
                button: MackieButton::BankRight,
                pressed: false
            })
        );
        assert_eq!(
            parse_mackie(&[0x90, 0x70, 0x7F]),
            Some(MackieInput::Button {
                button: MackieButton::FaderTouch(8),
                pressed: true
            })
        );
        assert_eq!(
            parse_mackie(&[0xB0, 0x12, 0x41]),
            Some(MackieInput::VPot {
                strip: 2,
                delta: -1
            })
        );
        assert_eq!(
            parse_mackie(&[0xB0, 0x10, 0x03]),
            Some(MackieInput::VPot { strip: 0, delta: 3 })
        );
        assert_eq!(parse_mackie(&[0xF8]), None);
        for note in 0..=0x70 {
            if let Some(button) = MackieButton::from_note(note) {
                assert_eq!(button.note(), note);
            }
        }
    }

    #[test]
    fn mackie_display_meter_and_ring_bytes() {
        assert_eq!(
            mackie_lcd(56, "Ab\u{e9}"),
            vec![
                0xF0, 0x00, 0x00, 0x66, 0x14, 0x12, 56, b'A', b'b', b' ', 0xF7
            ]
        );
        assert_eq!(mackie_meter(3, 12), [0xD0, 0x3C]);
        assert_eq!(mackie_meter(0, 40), [0xD0, 0x0C]);
        assert_eq!(mackie_ring(1, 0.0), [0xB0, 0x31, 6]);
        assert_eq!(mackie_ring(1, -1.0), [0xB0, 0x31, 1]);
        assert_eq!(meter_level(1.0), 12);
        assert_eq!(meter_level(0.0), 0);
        assert_eq!(meter_level(0.1), 8);
        assert_eq!(lcd_cell("Drums long"), "Drums  ");
    }

    #[test]
    fn mackie_feedback_sends_only_changes() {
        let mut feedback = MackieFeedback::default();
        let now = Instant::now();
        let mut state = MackieState::default();
        state.faders[0] = 0.5;
        state.top[0] = "Bass".into();
        let first = feedback.update(&state, now);
        assert!(first.contains(&vec![0xE0, 0x00, 0x40]));
        assert!(first.contains(&mackie_lcd(0, "Bass   ")));
        assert!(feedback.update(&state, now).is_empty());
        state.faders[0] = 1.0;
        state.lights.push(MackieButton::Mute(0));
        assert_eq!(
            feedback.update(&state, now),
            vec![vec![0xE0, 0x7F, 0x7F], vec![0x90, 0x10, 0x7F]]
        );
        // A touched fader does not move.
        feedback.touch(0, true);
        state.faders[0] = 0.0;
        assert!(feedback.update(&state, now).is_empty());
    }

    #[test]
    fn mackie_meters_are_rate_limited() {
        let mut feedback = MackieFeedback::default();
        let start = Instant::now();
        let mut state = MackieState::default();
        feedback.update(&state, start);
        state.peaks[1] = 1.0;
        let meters = |out: Vec<Vec<u8>>| out.into_iter().filter(|m| m[0] == 0xD0).count();
        assert_eq!(meters(feedback.update(&state, start + METER_INTERVAL)), 1);
        assert_eq!(meters(feedback.update(&state, start + METER_INTERVAL)), 0);
        let later = start + METER_INTERVAL * 2;
        assert_eq!(meters(feedback.update(&state, later)), 1);
        // Silence goes out one time.
        state.peaks[1] = 0.0;
        assert_eq!(meters(feedback.update(&state, later + METER_INTERVAL)), 1);
        assert_eq!(
            meters(feedback.update(&state, later + METER_INTERVAL * 3)),
            0
        );
    }

    #[test]
    fn launchpad_pads_scenes_and_top_buttons_are_read() {
        assert_eq!(
            parse_launchpad(&[0x90, 81, 127]),
            Some(LaunchpadInput::Pad {
                row: 0,
                column: 0,
                pressed: true
            })
        );
        assert_eq!(
            parse_launchpad(&[0x90, 18, 0]),
            Some(LaunchpadInput::Pad {
                row: 7,
                column: 7,
                pressed: false
            })
        );
        assert_eq!(
            parse_launchpad(&[0xB0, 89, 127]),
            Some(LaunchpadInput::Scene {
                row: 0,
                pressed: true
            })
        );
        assert_eq!(
            parse_launchpad(&[0xB0, 94, 127]),
            Some(LaunchpadInput::Top {
                index: 3,
                pressed: true
            })
        );
        assert_eq!(parse_launchpad(&[0x90, 19, 127]), None);
    }

    #[test]
    fn launchpad_mode_and_lights_bytes() {
        assert_eq!(
            launchpad_mode(Protocol::LaunchpadX, true),
            Some(vec![0xF0, 0x00, 0x20, 0x29, 0x02, 0x0C, 0x0E, 0x01, 0xF7])
        );
        assert_eq!(
            launchpad_mode(Protocol::LaunchpadMiniMk3, false),
            Some(vec![0xF0, 0x00, 0x20, 0x29, 0x02, 0x0D, 0x0E, 0x00, 0xF7])
        );
        assert_eq!(launchpad_mode(Protocol::MackieControl, true), None);
        let mut feedback = LaunchpadFeedback::default();
        let mut state = LaunchpadState::default();
        feedback.update(&state);
        state.pads[0][1] = PadColor {
            index: palette::GREEN,
            light: Light::Pulse,
        };
        state.pads[7][0] = PadColor {
            index: palette::GREEN,
            light: Light::Flash,
        };
        state.scenes[0] = PadColor::of(palette::WHITE);
        assert_eq!(
            feedback.update(&state),
            vec![
                vec![0x92, 82, 21],
                vec![0x90, 11, 0],
                vec![0x91, 11, 21],
                vec![0xB0, 89, 3],
            ]
        );
        assert!(feedback.update(&state).is_empty());
        assert_eq!(feedback.test().len(), 64 + 16);
    }
}
