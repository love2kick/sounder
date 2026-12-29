//! The font with the symbols of the buttons and the lists.
//!
//! The fonts of `egui` do not have most of these symbols. `egui` then looks in the fonts of
//! the system: some systems have none (an empty box), and Windows gives color pictures for
//! "▶" and "◀". With this font the symbols are the same on each system.
//! `scripts/make-symbol-font.py` makes the file.

use eframe::egui;
use egui::epaint::text::{FontInsert, FontPriority, InsertFontFamily};

/// The symbol of the power switch of a device.
pub const POWER: &str = "⏻";

/// The font file: shapes of the Noto fonts (SIL Open Font License 1.1).
const SYMBOLS: &[u8] = include_bytes!("../../assets/fonts/SounderSymbols.ttf");

/// Add the symbol font after the fonts of `egui` and before the fonts of the system.
pub fn add_symbol_font(ctx: &egui::Context) {
    let families = [egui::FontFamily::Proportional, egui::FontFamily::Monospace];
    let families = families.map(|family| InsertFontFamily {
        family,
        priority: FontPriority::Lowest,
    });
    ctx.add_font(FontInsert::new(
        "Sounder Symbols",
        egui::FontData::from_static(SYMBOLS),
        families.to_vec(),
    ));
}
