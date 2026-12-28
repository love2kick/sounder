//! The check for a new version: the latest published release on GitHub.
//!
//! The answer of GitHub is untrusted data. Sounder takes only the version number and the
//! text of the release from it, and makes the address of the download page itself. It
//! downloads and installs nothing. The window starts the check (`gui::updates`).

mod request;
#[cfg(test)]
mod tests;

use std::fmt;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// The start of the address of a release page. The tag of the release follows.
const RELEASE_PAGE: &str = "https://github.com/love2kick/sounder/releases/tag/";

/// The most characters of the text of a release that Sounder keeps.
const MAX_NOTES: usize = 6_000;

/// The seconds of a day.
const DAY_SECONDS: u64 = 86_400;

/// A version number with three or four parts, for example 0.6.2 or 0.6.1.1.
///
/// The parts compare as numbers: 0.6.10 is newer than 0.6.9. A missing fourth part is 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version([u32; 4]);

impl Version {
    /// The version of this program.
    pub fn current() -> Self {
        let text = env!("CARGO_PKG_VERSION");
        let numbers = text.split(['-', '+']).next().unwrap_or(text);
        Self::parse(numbers).expect("Cargo.toml has a version number")
    }

    /// Read the tag of a release: `v` and the version number.
    fn of_tag(tag: &str) -> Option<Self> {
        Self::parse(tag.strip_prefix('v')?)
    }

    /// Read a version number. It must have the form that [`fmt::Display`] writes, because the
    /// address of the release page has the same text.
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts = [0; 4];
        let mut count = 0;
        for part in text.split('.') {
            *parts.get_mut(count)? = part.parse().ok()?;
            count += 1;
        }
        let version = Self(parts);
        (count >= 3 && version.to_string() == text).then_some(version)
    }

    /// The address of the page of this release, with its downloads.
    pub fn page(self) -> String {
        format!("{RELEASE_PAGE}v{self}")
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [major, minor, patch, fix] = self.0;
        write!(f, "{major}.{minor}.{patch}")?;
        if fix > 0 {
            write!(f, ".{fix}")?;
        }
        Ok(())
    }
}

/// A published release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    /// The version number.
    pub version: Version,
    /// The text of the release, as plain text with at most [`MAX_NOTES`] characters.
    pub notes: String,
}

/// The parts of the answer of GitHub that Sounder reads.
#[derive(Deserialize)]
struct Answer {
    tag_name: String,
    body: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
}

impl Release {
    /// Ask GitHub for the latest published release. This blocks until the answer or the end of
    /// the time limit, so call it on a thread of its own.
    ///
    /// # Errors
    ///
    /// Gives a message in plain words if there is no connection or no usable answer.
    pub fn latest() -> Result<Self, String> {
        Self::from_answer(&request::Source::github().read()?)
    }

    /// Read the answer of GitHub.
    fn from_answer(text: &str) -> Result<Self, String> {
        let answer: Answer = serde_json::from_str(text).map_err(|error| {
            tracing::debug!(%error, "The answer about the latest release is not usable");
            "Sounder cannot read the answer of GitHub.".to_owned()
        })?;
        if answer.draft || answer.prerelease {
            return Err("GitHub shows no published release of Sounder.".into());
        }
        let version = Version::of_tag(&answer.tag_name)
            .ok_or("The latest release on GitHub has no version number that Sounder can read.")?;
        Ok(Self {
            version,
            notes: plain_text(&answer.body.unwrap_or_default()),
        })
    }
}

/// Give `text` without control characters and without the invisible characters that change the
/// direction of a text, cut after [`MAX_NOTES`] characters.
fn plain_text(text: &str) -> String {
    let mut kept = text.trim().chars().filter(|c| {
        let invisible = matches!(
            c,
            '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}'
        );
        !invisible && (*c == '\n' || !c.is_control())
    });
    let mut plain: String = kept.by_ref().take(MAX_NOTES).collect();
    if kept.next().is_some() {
        plain.push('…');
    }
    plain
}

/// The choices of the user about new versions, in the settings file.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdateChoices {
    /// Tells if Sounder checks for a new version at the start. `None`: the user has not
    /// answered the question, and Sounder sends no request.
    pub allowed: Option<bool>,
    /// The day of the last check, as [`today`] gives it.
    pub last_day: u64,
    /// The version that the user skips, or an empty text.
    pub skipped: String,
}

impl UpdateChoices {
    /// Tell if the check of the start is due on `day`: at most one each day.
    pub fn is_due(&self, day: u64) -> bool {
        self.allowed == Some(true) && self.last_day != day
    }
}

/// The number of this day: the days in UTC since 1970.
pub fn today() -> u64 {
    // A clock before 1970 gives the day 0.
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.unwrap_or_default().as_secs() / DAY_SECONDS
}
