//! The state line of the frame tables.
//!
//! ```text
//! frametables 1 wave:o7,s1,l2,r-:N,TP,P,Pr pitch:o7,s1,l0,r-:k1,k2,k3 cutoff:s1,l-,r-:=900,-60*8
//! ```
//!
//! The number is the version of the line. Each table has its settings and its steps: `o` is the
//! oscillator mask (1 to 7), `s` the speed, `l` the loop step and `r` the release step, both from
//! 0, and `-` is none. A table that is off is not in the line.

use std::fmt::Write as _;

use super::{ALL_OSCILLATORS, FrameTables, MAX_SPEED, MAX_STEPS, Table, TableSettings, TableStep};

/// The first word of the state line of the frame tables.
pub const FRAME_TABLES_WORD: &str = "frametables";

/// The version of the line. A load ignores a line of another version.
const VERSION: &str = "1";

/// Add the part of a table to the line. A table without steps adds nothing.
fn encode_table<T: TableStep>(line: &mut String, name: &str, table: &Table<T>) {
    if table.is_empty() {
        return;
    }
    let settings = table.settings();
    let place = |step: Option<u8>| step.map_or_else(|| "-".to_owned(), |step| step.to_string());
    let mask = if T::HAS_OSCILLATORS {
        format!("o{},", settings.oscillators)
    } else {
        String::new()
    };
    let steps: Vec<String> = table.steps().iter().map(T::to_string).collect();
    // A write into a text does not fail.
    let _ = write!(
        line,
        " {name}:{mask}s{},l{},r{}:{}",
        settings.speed,
        place(settings.loop_step),
        place(settings.release),
        steps.join(",")
    );
}

/// Give the state line of `tables` with its line end, or an empty text if all tables are off.
pub fn encode_frame_tables(tables: &FrameTables) -> String {
    if tables.is_empty() {
        return String::new();
    }
    let mut line = format!("{FRAME_TABLES_WORD} {VERSION}");
    encode_table(&mut line, "wave", &tables.wave);
    encode_table(&mut line, "pitch", &tables.pitch);
    encode_table(&mut line, "pulse", &tables.pulse);
    encode_table(&mut line, "cutoff", &tables.cutoff);
    line.push('\n');
    line
}

/// Read the settings of a table with `count` steps, for example `o7,s1,l2,r-`.
fn decode_settings(text: &str, count: usize) -> Option<TableSettings> {
    let mut settings = TableSettings::default();
    for item in text.split(',') {
        let (key, value) = item.split_at_checked(1)?;
        let step = || match value {
            "-" => Some(None),
            step => step
                .parse()
                .ok()
                .filter(|step: &u8| usize::from(*step) < count)
                .map(Some),
        };
        let within = |lowest: u8, highest: u8| {
            let number: Option<u8> = value.parse().ok();
            number.filter(|number| (lowest..=highest).contains(number))
        };
        match key {
            "o" => settings.oscillators = within(1, ALL_OSCILLATORS)?,
            "s" => settings.speed = within(1, MAX_SPEED)?,
            "l" => settings.loop_step = step()?,
            "r" => settings.release = step()?,
            _ => return None,
        }
    }
    Some(settings)
}

/// Read the settings and the steps of a table. Anything wrong gives `None`.
fn decode_table<T: TableStep>(text: &str) -> Option<Table<T>> {
    let (settings, steps) = text.split_once(':')?;
    let steps: Vec<T> = steps
        .split(',')
        .map(|step| step.parse().ok())
        .collect::<Option<_>>()?;
    if steps.len() > MAX_STEPS {
        return None;
    }
    Some(Table::new(&steps, decode_settings(settings, steps.len())?))
}

/// Read the frame tables of a state text.
///
/// A state without the line and a line of another version give no tables. A table with a wrong step
/// or setting is off, and the others stay.
pub fn decode_frame_tables(state: &str) -> FrameTables {
    let mut tables = FrameTables::default();
    let parts = state.lines().find_map(|line| {
        let rest = line.strip_prefix(FRAME_TABLES_WORD)?.strip_prefix(' ')?;
        let (version, parts) = rest.split_once(' ')?;
        (version == VERSION).then_some(parts)
    });
    for part in parts.unwrap_or_default().split_whitespace() {
        match part.split_once(':') {
            Some(("wave", table)) => tables.wave = decode_table(table).unwrap_or_default(),
            Some(("pitch", table)) => tables.pitch = decode_table(table).unwrap_or_default(),
            Some(("pulse", table)) => tables.pulse = decode_table(table).unwrap_or_default(),
            Some(("cutoff", table)) => tables.cutoff = decode_table(table).unwrap_or_default(),
            _ => {}
        }
    }
    tables
}

/// Give `state` with the line of `tables` in place of its old line.
pub fn replace_frame_tables(state: &str, tables: &FrameTables) -> String {
    let mut text: String = state
        .lines()
        .filter(|line| line.split(' ').next() != Some(FRAME_TABLES_WORD))
        .flat_map(|line| [line, "\n"])
        .collect();
    text.push_str(&encode_frame_tables(tables));
    text
}
