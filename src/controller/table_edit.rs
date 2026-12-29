//! A change of one frame table in words and numbers, as the console and the MCP tools give it.
//!
//! The numbers of steps and oscillators count from 1.

use sounder_mdrc::{FrameTables, MAX_SPEED, MAX_STEPS, Table, TableSettings, TableStep};

/// One of the four frame tables.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TableName {
    /// The waves of the oscillators.
    Wave,
    /// The pitches of the oscillators.
    Pitch,
    /// The pulse widths of the oscillators.
    Pulse,
    /// The cutoff of the filter.
    Cutoff,
}

impl TableName {
    /// All tables in their order.
    pub const ALL: [Self; 4] = [Self::Wave, Self::Pitch, Self::Pulse, Self::Cutoff];

    /// Give the name in the console and in the MCP tools.
    pub fn name(self) -> &'static str {
        match self {
            Self::Wave => "wave",
            Self::Pitch => "pitch",
            Self::Pulse => "pulse",
            Self::Cutoff => "cutoff",
        }
    }

    /// Give the table with this name.
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|table| table.name() == name)
    }

    /// Give the table in `tables` in words and numbers. Each field has a value, but a cutoff table
    /// has no oscillators.
    pub fn read(self, tables: &FrameTables) -> TableEdit {
        match self {
            Self::Wave => read(&tables.wave),
            Self::Pitch => read(&tables.pitch),
            Self::Pulse => read(&tables.pulse),
            Self::Cutoff => read(&tables.cutoff),
        }
    }
}

/// What to change in a frame table. A field without a value stays as it is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TableEdit {
    /// The texts of all steps. No steps: the table is off.
    pub steps: Option<Vec<String>>,
    /// The frames of one move.
    pub speed: Option<usize>,
    /// The step after the last one, or `Some(None)` for none.
    pub loop_step: Option<Option<usize>>,
    /// The step of the note end, or `Some(None)` for none.
    pub release: Option<Option<usize>>,
    /// The oscillators that follow the table.
    pub oscillators: Option<Vec<usize>>,
}

/// An error of a [`TableEdit`]: the field (`steps[2]`, `speed`, ...) and the message.
pub type FieldError = (String, String);

impl TableEdit {
    /// Change the table `name` of `tables`. With an error, nothing changes.
    ///
    /// # Errors
    ///
    /// Gives each wrong field with a message.
    pub fn apply(&self, name: TableName, tables: &mut FrameTables) -> Result<(), Vec<FieldError>> {
        match name {
            TableName::Wave => self.change(&mut tables.wave),
            TableName::Pitch => self.change(&mut tables.pitch),
            TableName::Pulse => self.change(&mut tables.pulse),
            TableName::Cutoff => self.change(&mut tables.cutoff),
        }
    }

    fn change<T: TableStep>(&self, table: &mut Table<T>) -> Result<(), Vec<FieldError>> {
        let mut errors = Vec::new();
        let steps = self.new_steps(table, &mut errors);
        let settings = self.new_settings::<T>(table.settings(), steps.len(), &mut errors);
        // Without steps a table has no settings: a change of them would be lost.
        if self.steps.is_none() && steps.is_empty() && settings != TableSettings::default() {
            errors.push((
                "steps".into(),
                "the table is off: give its steps too.".into(),
            ));
        }
        if errors.is_empty() {
            *table = Table::new(&steps, settings);
            Ok(())
        } else {
            Err(errors)
        }
    }

    fn new_steps<T: TableStep>(&self, old: &Table<T>, errors: &mut Vec<FieldError>) -> Vec<T> {
        let Some(texts) = &self.steps else {
            return old.steps().to_vec();
        };
        if texts.len() > MAX_STEPS {
            let message = format!(
                "{} steps, but a table has at most {MAX_STEPS}.",
                texts.len()
            );
            errors.push(("steps".into(), message));
            return Vec::new();
        }
        let mut steps = Vec::with_capacity(texts.len());
        for (i, text) in texts.iter().enumerate() {
            match text.parse() {
                Ok(step) => steps.push(step),
                Err(message) => {
                    errors.push((format!("steps[{i}]"), message));
                    // The place counts for the loop and the release.
                    steps.push(T::default());
                }
            }
        }
        steps
    }

    fn new_settings<T: TableStep>(
        &self,
        old: TableSettings,
        count: usize,
        errors: &mut Vec<FieldError>,
    ) -> TableSettings {
        let mut settings = old;
        match self.speed {
            Some(speed) if (1..=usize::from(MAX_SPEED)).contains(&speed) => {
                settings.speed = speed as u8;
            }
            Some(speed) => errors.push((
                "speed".into(),
                format!("{speed} is not a speed. Use 1 to {MAX_SPEED} frames."),
            )),
            None => {}
        }
        let mut place = |field: &str, new: Option<Option<usize>>, old: Option<u8>| match new {
            Some(Some(step)) if step == 0 || step > count => {
                let message = format!("no step {step}: the table has {count} steps.");
                errors.push((field.into(), message));
                old
            }
            // The table has at most 64 steps.
            Some(step) => step.map(|step| step as u8 - 1),
            None => old,
        };
        settings.loop_step = place("loop", self.loop_step, old.loop_step);
        settings.release = place("release", self.release, old.release);
        if let Some(list) = &self.oscillators {
            let known = list.iter().all(|osc| (1..=3).contains(osc));
            if !T::HAS_OSCILLATORS {
                let message = "the cutoff table acts on the filter, not on oscillators.";
                errors.push(("oscillators".into(), message.into()));
            } else if known && !list.is_empty() {
                settings.oscillators = list.iter().fold(0, |mask, osc| mask | 1 << (osc - 1));
            } else {
                let message = "give one or more of the oscillators 1, 2 and 3.";
                errors.push(("oscillators".into(), message.into()));
            }
        }
        settings
    }
}

fn read<T: TableStep>(table: &Table<T>) -> TableEdit {
    let settings = table.settings();
    let place = |step: Option<u8>| Some(step.map(|step| usize::from(step) + 1));
    TableEdit {
        steps: Some(table.steps().iter().map(ToString::to_string).collect()),
        speed: Some(settings.speed.into()),
        loop_step: place(settings.loop_step),
        release: place(settings.release),
        oscillators: T::HAS_OSCILLATORS.then(|| {
            let follows = |osc: &usize| table.has_oscillator(osc - 1);
            (1..=3).filter(follows).collect()
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(steps: &[&str]) -> Option<Vec<String>> {
        Some(steps.iter().map(ToString::to_string).collect())
    }

    #[test]
    fn a_table_reads_and_writes_back() {
        let mut tables = FrameTables::default();
        let edit = TableEdit {
            steps: texts(&["+0", "k2", "=36"]),
            speed: Some(2),
            loop_step: Some(Some(1)),
            release: Some(Some(3)),
            oscillators: Some(vec![1, 3]),
        };
        edit.apply(TableName::Pitch, &mut tables).unwrap();
        assert_eq!(TableName::Pitch.read(&tables), edit);
        for name in TableName::ALL {
            let mut copy = FrameTables::default();
            name.read(&tables).apply(name, &mut copy).unwrap();
            assert_eq!(name.read(&copy), name.read(&tables), "{name:?}");
            assert_eq!(TableName::parse(name.name()), Some(name));
        }
        // Only the named fields change. A loop after the new last step goes away.
        let edit = TableEdit {
            steps: texts(&["+0", "+7"]),
            ..TableEdit::default()
        };
        edit.apply(TableName::Pitch, &mut tables).unwrap();
        let settings = tables.pitch.settings();
        assert_eq!((settings.speed, settings.loop_step), (2, Some(0)));
        assert_eq!((settings.release, settings.oscillators), (None, 5));
    }

    #[test]
    fn each_wrong_field_gives_its_error_and_nothing_changes() {
        let mut tables = FrameTables::default();
        let edit = TableEdit {
            steps: texts(&["=1", "x", "=9999"]),
            speed: Some(17),
            loop_step: Some(Some(4)),
            release: Some(Some(0)),
            oscillators: Some(vec![1]),
        };
        let errors = edit.apply(TableName::Cutoff, &mut tables).unwrap_err();
        let fields: Vec<&str> = errors.iter().map(|(field, _)| field.as_str()).collect();
        assert_eq!(
            fields,
            [
                "steps[1]",
                "steps[2]",
                "speed",
                "loop",
                "release",
                "oscillators"
            ]
        );
        assert!(tables.is_empty());
        for (edit, field) in [
            (
                TableEdit {
                    speed: Some(2),
                    ..TableEdit::default()
                },
                "steps",
            ),
            (
                TableEdit {
                    steps: texts(&["N"; 65]),
                    ..TableEdit::default()
                },
                "steps",
            ),
            (
                TableEdit {
                    steps: texts(&["N"]),
                    oscillators: Some(vec![4]),
                    ..TableEdit::default()
                },
                "oscillators",
            ),
        ] {
            let errors = edit.apply(TableName::Wave, &mut tables).unwrap_err();
            assert_eq!(errors.len(), 1, "{errors:?}");
            assert_eq!(errors[0].0, field);
        }
    }
}
