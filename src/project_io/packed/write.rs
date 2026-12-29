//! Writes a packed project.

use std::fs::File;
use std::io::{self, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};

use sounder_core::file_name;
use sounder_model::PROJECT_EXTENSION;
use sounder_model::project_file::ProjectFile;
use zip::result::ZipError;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use super::facts::{PackSource, PackedFile};
use super::{
    AUDIO_FOLDER, CopyError, MAX_FILES, Meter, PACK_CANCELLED, PackFacts, Temporary,
    with_packed_extension,
};
use crate::project_io::export::ExportProgress;

/// The size from which a file needs the 64-bit form of ZIP. Below it, old programs read the file.
const LARGE: u64 = 4_000_000_000;

/// Where a packed project goes, and what the person agreed to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackRequest {
    /// The new file. It gets the extension of a packed project. Its name is also the name of
    /// the project in it.
    pub path: PathBuf,
    /// Write the file also if audio files are missing.
    pub skip_missing: bool,
    /// Write over a file at `path`.
    pub replace: bool,
}

/// A finished packed project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Packed {
    /// The file.
    pub path: PathBuf,
    /// Its size in bytes.
    pub size: u64,
    /// What is in it.
    pub facts: PackFacts,
    /// The parts of the project that a project file cannot keep.
    pub warnings: Vec<String>,
}

/// Write `source` and its audio files into one file. The file is read again and compared before
/// it gets its name.
///
/// # Errors
///
/// Gives a message if audio files are missing and the request does not allow it, if the file
/// exists or cannot be written, or [`PACK_CANCELLED`].
pub fn pack(
    source: PackSource,
    request: &PackRequest,
    progress: &ExportProgress,
) -> Result<Packed, String> {
    let path = with_packed_extension(&request.path);
    file_name::check_path(&path)?;
    check_free(&path, request.replace)?;
    let files = source.files();
    let facts = source.facts_of(&files);
    if !request.skip_missing && !facts.missing.is_empty() {
        return Err(missing_text(&facts.missing));
    }
    if files.len() >= MAX_FILES {
        let count = files.len();
        return Err(format!(
            "The project has {count} audio files. The limit of a packed project is {MAX_FILES}."
        ));
    }
    let (text, warnings) = source.text(&files)?;
    let plan = Plan {
        name: project_name(&path),
        text,
        files,
    };
    let temporary = Temporary::beside(&path)?;
    let bytes = facts.bytes + plan.text.len() as u64;
    let mut meter = Meter::new(progress, 2 * bytes);
    plan.write(temporary.path(), &mut meter)?;
    let size = plan.check(temporary.path(), &mut meter)?;
    // Another program can have written the file in the meantime.
    check_free(&path, request.replace)?;
    temporary
        .rename(&path)
        .map_err(|e| write_error(&path, &e))?;
    Ok(Packed {
        path,
        size,
        facts,
        warnings,
    })
}

fn check_free(path: &Path, replace: bool) -> Result<(), String> {
    if replace || !path.exists() {
        return Ok(());
    }
    let path = path.display();
    Err(format!("{path} exists already. Give another name."))
}

/// Give the message about files that are not there.
fn missing_text(missing: &[PathBuf]) -> String {
    let names: Vec<String> = (missing.iter())
        .map(|file| file.display().to_string())
        .collect();
    format!(
        "{} audio file(s) are missing: {}. Find them, or pack the project without them.",
        missing.len(),
        names.join(", ")
    )
}

/// Give the name of the project in the file `path`, in a form for each system.
fn project_name(path: &Path) -> String {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    match file_name::safe(&stem, '_') {
        empty if empty.is_empty() => "Project".to_owned(),
        name => name,
    }
}

fn write_error(path: &Path, error: &dyn std::fmt::Display) -> String {
    format!("Cannot write {}: {error}", path.display())
}

/// The content of the file.
struct Plan {
    name: String,
    text: String,
    files: Vec<PackedFile>,
}

impl Plan {
    fn project_entry(&self) -> String {
        format!("{0}/{0}.{PROJECT_EXTENSION}", self.name)
    }

    fn audio_entry(&self, file: &PackedFile) -> String {
        format!("{}/{AUDIO_FOLDER}/{}", self.name, file.name)
    }

    /// Give the files that are there.
    fn present(&self) -> impl Iterator<Item = (&PackedFile, u64)> {
        let files = self.files.iter();
        files.filter_map(|file| Some((file, file.size?)))
    }

    fn write(&self, path: &Path, meter: &mut Meter) -> Result<(), String> {
        let tell = |error: &dyn std::fmt::Display| write_error(path, error);
        let file = File::create_new(path).map_err(|e| tell(&e))?;
        let mut zip = ZipWriter::new(BufWriter::new(file));
        let options = SimpleFileOptions::default().unix_permissions(0o644);
        let deflated = options.compression_method(CompressionMethod::Deflated);
        let large = self.text.len() as u64 >= LARGE;
        zip.start_file(self.project_entry(), deflated.large_file(large))
            .map_err(|e| tell(&e))?;
        meter
            .copy(&mut self.text.as_bytes(), &mut zip)
            .map_err(|e| copy_text(e, path, path))?;
        let stored = options.compression_method(CompressionMethod::Stored);
        for (file, size) in self.present() {
            let mut from = File::open(&file.file)
                .map_err(|e| copy_text(CopyError::Read(e), &file.file, path))?;
            zip.start_file(self.audio_entry(file), stored.large_file(size >= LARGE))
                .map_err(|e| tell(&e))?;
            meter
                .copy(&mut from, &mut zip)
                .map_err(|e| copy_text(e, &file.file, path))?;
        }
        let mut file = zip.finish().map_err(|e| tell(&e))?;
        file.flush().map_err(|e| tell(&e))?;
        file.get_ref().sync_all().map_err(|e| tell(&e))
    }

    /// Read the file `path` again: each entry has a checksum. Give the size of the file.
    fn check(&self, path: &Path, meter: &mut Meter) -> Result<u64, String> {
        let tell = |error: &dyn std::fmt::Display| {
            format!(
                "The file does not read back as it was written: {error}. Is the disk of {} full \
                 or damaged?",
                path.parent().unwrap_or(path).display()
            )
        };
        let file = File::open(path).map_err(|e| tell(&e))?;
        let size = file.metadata().map_err(|e| tell(&e))?.len();
        let mut zip = ZipArchive::new(BufReader::new(file)).map_err(|e| tell(&e))?;
        let mut read = |name: &str, mut to: &mut dyn Write| -> Result<(), String> {
            let mut entry = zip.by_name(name).map_err(|e: ZipError| tell(&e))?;
            match meter.copy(&mut entry, &mut to) {
                Ok(_) => Ok(()),
                Err(CopyError::Cancelled) => Err(PACK_CANCELLED.to_owned()),
                Err(CopyError::Read(e) | CopyError::Write(e)) => Err(tell(&e)),
            }
        };
        let mut text = Vec::new();
        read(&self.project_entry(), &mut text)?;
        if text != self.text.as_bytes() {
            return Err(tell(&"the project is different"));
        }
        ProjectFile::from_text(&self.text).map_err(|e| tell(&e))?;
        for (file, _) in self.present() {
            read(&self.audio_entry(file), &mut io::sink())?;
        }
        Ok(size)
    }
}

/// Give the message of a copy of `from` into the packed project `to` that stopped.
fn copy_text(error: CopyError, from: &Path, to: &Path) -> String {
    match error {
        CopyError::Cancelled => PACK_CANCELLED.to_owned(),
        CopyError::Read(error) => format!("Cannot read {}: {error}", from.display()),
        CopyError::Write(error) => write_error(to, &error),
    }
}
