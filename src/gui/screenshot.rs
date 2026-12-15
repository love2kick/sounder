//! Screenshots of the window for checks without an X11 capture.
//!
//! Set `SOUNDER_SCREENSHOT=<file.png>` to save the window content as a PNG
//! file. The window takes the picture `SOUNDER_SCREENSHOT_DELAY` seconds after
//! the start (default 3). With `SOUNDER_SCREENSHOT_EXIT=1` the window closes
//! after the file is written. egui reads the pixels of its own frame, so other
//! windows that cover Sounder are never in the picture.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use eframe::egui::{self, ColorImage};

/// The default time from the start to the screenshot.
const DEFAULT_DELAY: Duration = Duration::from_secs(3);

/// A screenshot that waits for its time.
pub struct Screenshot {
    path: PathBuf,
    at: Instant,
    exit: bool,
    requested: bool,
    /// Set by the screenshot callback when the file is written.
    done: Arc<AtomicBool>,
}

impl Screenshot {
    /// Read the environment variables. Give `None` if no screenshot is asked for.
    pub fn from_env() -> Option<Self> {
        let path = PathBuf::from(std::env::var_os("SOUNDER_SCREENSHOT")?);
        let delay = std::env::var("SOUNDER_SCREENSHOT_DELAY")
            .ok()
            .and_then(|text| text.parse::<f64>().ok())
            .filter(|seconds| seconds.is_finite() && *seconds >= 0.0)
            .map_or(DEFAULT_DELAY, Duration::from_secs_f64);
        Some(Self {
            path,
            at: Instant::now() + delay,
            exit: std::env::var_os("SOUNDER_SCREENSHOT_EXIT").is_some(),
            requested: false,
            done: Arc::new(AtomicBool::new(false)),
        })
    }

    /// Ask egui for the picture when the time comes, and close the window
    /// after the file is written if the user asked for it.
    pub fn update(&mut self, ctx: &egui::Context) {
        if !self.requested {
            if Instant::now() < self.at {
                ctx.request_repaint_after(Duration::from_millis(100));
                return;
            }
            self.requested = true;
            let path = self.path.clone();
            let done = Arc::clone(&self.done);
            ctx.request_screenshot(move |image| {
                if let Err(error) = write_png(&path, &image) {
                    tracing::error!("{error}");
                } else {
                    tracing::info!("screenshot written to {}", path.display());
                }
                done.store(true, Ordering::Release);
            });
        }
        if self.done.load(Ordering::Acquire) {
            if self.exit {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        } else {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
    }
}

/// Write an image as an 8-bit RGBA PNG file.
fn write_png(path: &Path, image: &ColorImage) -> Result<(), String> {
    let error = |e: &dyn std::fmt::Display| format!("cannot write {}: {e}", path.display());
    let file = std::fs::File::create(path).map_err(|e| error(&e))?;
    let [width, height] = image.resolution();
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), width as u32, height as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let pixels: Vec<u8> = image
        .pixels()
        .iter()
        .flat_map(|pixel| pixel.to_srgba_unmultiplied())
        .collect();
    encoder
        .write_header()
        .and_then(|mut writer| writer.write_image_data(&pixels))
        .map_err(|e| error(&e))
}
