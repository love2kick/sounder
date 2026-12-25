//! The symbol fonts of Windows.
//!
//! `egui` looks for a missing symbol only in the general fonts of the system. On
//! Windows it finds no "⏶" and "☰", and "▶" and "◀" come as color pictures. The
//! symbol fonts of Windows have these symbols as plain glyphs in the text color.

use eframe::egui;

/// The symbol of the power switch of a device. The symbol fonts of Windows have it only
/// at this private place.
pub const POWER: &str = if cfg!(windows) { "\u{E7E8}" } else { "⏻" };

/// The symbol fonts: Segoe UI Symbol, and Segoe MDL2 Assets for [`POWER`].
#[cfg(windows)]
const FILES: [&str; 2] = ["seguisym.ttf", "segmdl2.ttf"];

/// Add the symbol fonts of Windows after the fonts of `egui`. A missing file is no
/// error: `egui` then looks in the other fonts of the system.
#[cfg(windows)]
pub fn add_symbol_fonts(ctx: &egui::Context) {
    use egui::epaint::text::{FontInsert, FontPriority, InsertFontFamily};
    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let folder = std::path::Path::new(&windows).join("Fonts");
    for file in FILES {
        let bytes = match std::fs::read(folder.join(file)) {
            Ok(bytes) => bytes,
            Err(error) => {
                tracing::warn!(%error, file, "Cannot read a symbol font");
                continue;
            }
        };
        let families = [egui::FontFamily::Proportional, egui::FontFamily::Monospace];
        let families = families.map(|family| InsertFontFamily {
            family,
            priority: FontPriority::Lowest,
        });
        ctx.add_font(FontInsert::new(
            file,
            egui::FontData::from_owned(bytes),
            families.to_vec(),
        ));
    }
}

/// Other systems need no more fonts: `egui` finds their symbol fonts.
#[cfg(not(windows))]
pub fn add_symbol_fonts(_: &egui::Context) {}
