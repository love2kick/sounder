//! Pictures for agents: a small RGB canvas with lines, boxes and text, and
//! its PNG file.
//!
//! An agent with vision reads a spectrogram or a loudness curve faster than
//! a table of numbers. The canvas has a built-in 5 × 7 pixel font with
//! capital and small letters (and two rows for the descenders), so the
//! pictures need no font file.

use std::collections::HashMap;

/// A color as red, green and blue.
pub type Rgb = [u8; 3];

/// The background of the pictures.
pub const BACKGROUND: Rgb = [18, 18, 22];
/// The color of the text.
pub const TEXT: Rgb = [230, 230, 230];
/// The color of the grid lines.
pub const GRID: Rgb = [70, 70, 80];

/// The width of one character in pixels at scale 1, with the space after it.
const CHAR_WIDTH: usize = 6;
/// The height of one character in pixels at scale 1.
const CHAR_HEIGHT: usize = 7;

/// An RGB picture in memory.
#[derive(Debug, Clone)]
pub struct Canvas {
    width: usize,
    height: usize,
    pixels: Vec<u8>,
}

impl Canvas {
    /// Make a canvas filled with [`BACKGROUND`].
    pub fn new(width: usize, height: usize) -> Self {
        let mut pixels = Vec::with_capacity(width * height * 3);
        for _ in 0..width * height {
            pixels.extend_from_slice(&BACKGROUND);
        }
        Self {
            width,
            height,
            pixels,
        }
    }

    /// The width in pixels.
    #[cfg(test)]
    pub fn width(&self) -> usize {
        self.width
    }

    /// The height in pixels.
    #[cfg(test)]
    pub fn height(&self) -> usize {
        self.height
    }

    /// Set one pixel. Pixels outside the canvas are ignored.
    pub fn set(&mut self, x: i64, y: i64, color: Rgb) {
        if x < 0 || y < 0 || x as usize >= self.width || y as usize >= self.height {
            return;
        }
        let at = (y as usize * self.width + x as usize) * 3;
        self.pixels[at..at + 3].copy_from_slice(&color);
    }

    /// Give the color of one pixel, or `None` outside the canvas.
    #[cfg(test)]
    pub fn get(&self, x: usize, y: usize) -> Option<Rgb> {
        (x < self.width && y < self.height).then(|| {
            let at = (y * self.width + x) * 3;
            [self.pixels[at], self.pixels[at + 1], self.pixels[at + 2]]
        })
    }

    /// Fill a box from `(x, y)` with the size `w` × `h`.
    pub fn fill(&mut self, x: i64, y: i64, w: i64, h: i64, color: Rgb) {
        for yy in y.max(0)..(y + h).min(self.height as i64) {
            for xx in x.max(0)..(x + w).min(self.width as i64) {
                self.set(xx, yy, color);
            }
        }
    }

    /// Draw a vertical line from `y0` to `y1` (both included).
    pub fn vline(&mut self, x: i64, y0: i64, y1: i64, color: Rgb) {
        for y in y0.min(y1)..=y0.max(y1) {
            self.set(x, y, color);
        }
    }

    /// Draw a horizontal line from `x0` to `x1` (both included).
    pub fn hline(&mut self, x0: i64, x1: i64, y: i64, color: Rgb) {
        for x in x0.min(x1)..=x0.max(x1) {
            self.set(x, y, color);
        }
    }

    /// Draw a straight line between two points.
    pub fn line(&mut self, (x0, y0): (i64, i64), (x1, y1): (i64, i64), color: Rgb) {
        let steps = (x1 - x0).abs().max((y1 - y0).abs()).max(1);
        for i in 0..=steps {
            let x = x0 + (x1 - x0) * i / steps;
            let y = y0 + (y1 - y0) * i / steps;
            self.set(x, y, color);
        }
    }

    /// Draw a text with its top left corner at `(x, y)`, each font pixel as
    /// `scale` × `scale` pixels. Give the width of the text in pixels.
    pub fn text(&mut self, x: i64, y: i64, text: &str, scale: usize, color: Rgb) -> i64 {
        let scale = scale.max(1) as i64;
        let mut left = x;
        for c in text.chars() {
            for (row, bits) in glyph(c).iter().chain(&descender(c)).enumerate() {
                for col in 0..5 {
                    if bits & (0x10 >> col) != 0 {
                        self.fill(
                            left + col * scale,
                            y + row as i64 * scale,
                            scale,
                            scale,
                            color,
                        );
                    }
                }
            }
            left += CHAR_WIDTH as i64 * scale;
        }
        left - x
    }

    /// Fill a box from `(x, y)` with the size `w` × `h` with the colors of
    /// `color` from 1 at the top to 0 at the bottom.
    pub fn gradient(&mut self, x: i64, y: i64, w: i64, h: i64, color: impl Fn(f32) -> Rgb) {
        for row in 0..h {
            let value = 1.0 - row as f32 / (h - 1).max(1) as f32;
            self.fill(x, y + row, w, 1, color(value));
        }
    }

    /// Draw a text on a dark box, so it stays readable over a picture.
    pub fn label(&mut self, x: i64, y: i64, text: &str, scale: usize, color: Rgb) {
        let w = text_width(text, scale) as i64;
        let h = ((CHAR_HEIGHT + 2) * scale.max(1)) as i64;
        self.fill(x - 2, y - 2, w + 3, h + 4, BACKGROUND);
        self.text(x, y, text, scale, color);
    }

    /// Put pictures of the same width under each other in one picture.
    pub fn stack(pictures: &[Canvas]) -> Canvas {
        let width = pictures.first().map_or(0, |p| p.width);
        let height = pictures.iter().map(|p| p.height).sum();
        let mut pixels = Vec::with_capacity(width * height * 3);
        for picture in pictures {
            debug_assert_eq!(picture.width, width, "the pictures have one width");
            pixels.extend_from_slice(&picture.pixels);
        }
        Self {
            width,
            height,
            pixels,
        }
    }

    /// Give the picture as a PNG file: with a palette if the picture has
    /// 256 colors or less (a third of the size), else with RGB pixels.
    ///
    /// # Errors
    ///
    /// Gives a message if the encoder fails.
    pub fn png(&self) -> Result<Vec<u8>, String> {
        let mut data = Vec::new();
        let mut encoder = png::Encoder::new(&mut data, self.width as u32, self.height as u32);
        encoder.set_depth(png::BitDepth::Eight);
        let indexed = self.indexed();
        match &indexed {
            Some((palette, _)) => {
                encoder.set_color(png::ColorType::Indexed);
                encoder.set_palette(palette.as_slice());
            }
            None => encoder.set_color(png::ColorType::Rgb),
        }
        let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
        let pixels = indexed
            .as_ref()
            .map_or(&self.pixels, |(_, indices)| indices);
        writer.write_image_data(pixels).map_err(|e| e.to_string())?;
        writer.finish().map_err(|e| e.to_string())?;
        Ok(data)
    }

    /// Give the palette (RGB bytes) and the palette index of each pixel, or
    /// `None` if the picture has more than 256 colors.
    fn indexed(&self) -> Option<(Vec<u8>, Vec<u8>)> {
        let mut index: HashMap<Rgb, u8> = HashMap::new();
        let mut palette = Vec::new();
        let mut indices = Vec::with_capacity(self.width * self.height);
        for color in self.pixels.as_chunks::<3>().0 {
            let next = index.len();
            let i = match index.get(color) {
                Some(i) => *i,
                None => {
                    let i = u8::try_from(next).ok()?;
                    index.insert(*color, i);
                    palette.extend_from_slice(color);
                    i
                }
            };
            indices.push(i);
        }
        Some((palette, indices))
    }
}

/// Give the width of a text in pixels.
pub fn text_width(text: &str, scale: usize) -> usize {
    text.chars().count() * CHAR_WIDTH * scale.max(1)
}

/// The number of color steps of [`heat`] and of each side of
/// [`diverging`]: fewer colors than the eye can tell apart in a plot, so a
/// picture fits a PNG palette.
const COLOR_STEPS: f32 = 96.0;

/// Give a color for a value from 0 (dark) to 1 (bright): black, violet, red,
/// orange, yellow and white, like the "inferno" map of plots.
pub fn heat(value: f32) -> Rgb {
    const STOPS: [(f32, Rgb); 6] = [
        (0.0, [0, 0, 4]),
        (0.25, [70, 12, 110]),
        (0.5, [180, 50, 80]),
        (0.7, [240, 120, 30]),
        (0.88, [250, 210, 60]),
        (1.0, [255, 255, 220]),
    ];
    let v = (value.clamp(0.0, 1.0) * COLOR_STEPS).round() / COLOR_STEPS;
    for pair in STOPS.windows(2) {
        let ((a, ca), (b, cb)) = (pair[0], pair[1]);
        if v <= b {
            let t = (v - a) / (b - a);
            let mix =
                |i: usize| (f32::from(ca[i]) + t * (f32::from(cb[i]) - f32::from(ca[i]))) as u8;
            return [mix(0), mix(1), mix(2)];
        }
    }
    STOPS[STOPS.len() - 1].1
}

/// Give a color for a difference from -1 to 1: blue for less, dark for no
/// difference, orange for more.
pub fn diverging(value: f32) -> Rgb {
    const LESS: Rgb = [70, 150, 255];
    const MORE: Rgb = [255, 140, 30];
    let v = (value.clamp(-1.0, 1.0) * COLOR_STEPS).round() / COLOR_STEPS;
    let (color, t) = if v < 0.0 { (LESS, -v) } else { (MORE, v) };
    let dark = BACKGROUND;
    let mix =
        |i: usize| (f32::from(dark[i]) + t * (f32::from(color[i]) - f32::from(dark[i]))) as u8;
    [mix(0), mix(1), mix(2)]
}

/// Give the two rows under the line of a character: the descender of g, j,
/// p, q and y.
fn descender(c: char) -> [u8; 2] {
    match c {
        'g' | 'y' => [0x01, 0x0E],
        'j' => [0x12, 0x0C],
        'p' => [0x10, 0x10],
        'q' => [0x01, 0x01],
        _ => [0; 2],
    }
}

/// Give the rows of a character: 7 rows of 5 bits, the left pixel first.
/// The descenders of small letters are in [`descender`]. Unknown
/// characters give `?`.
fn glyph(c: char) -> [u8; 7] {
    match c {
        ' ' => [0; 7],
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1F],
        '3' => [0x1F, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        'A' => [0x0E, 0x11, 0x11, 0x11, 0x1F, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'D' => [0x1C, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1C],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F],
        'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'J' => [0x07, 0x02, 0x02, 0x02, 0x02, 0x12, 0x0C],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x11, 0x19, 0x15, 0x13, 0x11, 0x11],
        'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'Q' => [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x15, 0x0A],
        'X' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
        'Y' => [0x11, 0x11, 0x11, 0x0A, 0x04, 0x04, 0x04],
        'Z' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
        'a' => [0, 0, 0x0E, 0x01, 0x0F, 0x11, 0x0F],
        'b' => [0x10, 0x10, 0x16, 0x19, 0x11, 0x11, 0x1E],
        'c' => [0, 0, 0x0E, 0x10, 0x10, 0x11, 0x0E],
        'd' => [0x01, 0x01, 0x0D, 0x13, 0x11, 0x11, 0x0F],
        'e' => [0, 0, 0x0E, 0x11, 0x1F, 0x10, 0x0E],
        'f' => [0x06, 0x09, 0x08, 0x1C, 0x08, 0x08, 0x08],
        'g' => [0, 0, 0x0F, 0x11, 0x11, 0x11, 0x0F],
        'h' => [0x10, 0x10, 0x16, 0x19, 0x11, 0x11, 0x11],
        'i' => [0x04, 0, 0x0C, 0x04, 0x04, 0x04, 0x0E],
        'j' => [0x02, 0, 0x06, 0x02, 0x02, 0x02, 0x02],
        'k' => [0x10, 0x10, 0x12, 0x14, 0x18, 0x14, 0x12],
        'l' => [0x0C, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'm' => [0, 0, 0x1A, 0x15, 0x15, 0x11, 0x11],
        'n' => [0, 0, 0x16, 0x19, 0x11, 0x11, 0x11],
        'o' => [0, 0, 0x0E, 0x11, 0x11, 0x11, 0x0E],
        'p' => [0, 0, 0x1E, 0x11, 0x11, 0x11, 0x1E],
        'q' => [0, 0, 0x0F, 0x11, 0x11, 0x11, 0x0F],
        'r' => [0, 0, 0x16, 0x19, 0x10, 0x10, 0x10],
        's' => [0, 0, 0x0E, 0x10, 0x0E, 0x01, 0x1E],
        't' => [0x08, 0x08, 0x1C, 0x08, 0x08, 0x09, 0x06],
        'u' => [0, 0, 0x11, 0x11, 0x11, 0x13, 0x0D],
        'v' => [0, 0, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'w' => [0, 0, 0x11, 0x11, 0x15, 0x15, 0x0A],
        'x' => [0, 0, 0x11, 0x0A, 0x04, 0x0A, 0x11],
        'y' => [0, 0, 0x11, 0x11, 0x11, 0x11, 0x0F],
        'z' => [0, 0, 0x1F, 0x02, 0x04, 0x08, 0x1F],
        '.' | '·' => [0, 0, 0, 0, 0, 0x0C, 0x0C],
        ',' => [0, 0, 0, 0, 0x0C, 0x04, 0x08],
        '-' | '−' | '–' => [0, 0, 0, 0x1F, 0, 0, 0],
        '+' => [0, 0x04, 0x04, 0x1F, 0x04, 0x04, 0],
        ':' => [0, 0x0C, 0x0C, 0, 0x0C, 0x0C, 0],
        '/' => [0, 0x01, 0x02, 0x04, 0x08, 0x10, 0],
        '%' => [0x18, 0x19, 0x02, 0x04, 0x08, 0x13, 0x03],
        '(' => [0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02],
        ')' => [0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08],
        '#' => [0x0A, 0x0A, 0x1F, 0x0A, 0x1F, 0x0A, 0x0A],
        '_' => [0, 0, 0, 0, 0, 0, 0x1F],
        '=' => [0, 0, 0x1F, 0, 0x1F, 0, 0],
        '<' => [0x02, 0x04, 0x08, 0x10, 0x08, 0x04, 0x02],
        '>' => [0x08, 0x04, 0x02, 0x01, 0x02, 0x04, 0x08],
        '\'' => [0x0C, 0x04, 0x08, 0, 0, 0, 0],
        '"' => [0x0A, 0x0A, 0, 0, 0, 0, 0],
        '!' => [0x04, 0x04, 0x04, 0x04, 0x04, 0, 0x04],
        '[' => [0x0E, 0x08, 0x08, 0x08, 0x08, 0x08, 0x0E],
        ']' => [0x0E, 0x02, 0x02, 0x02, 0x02, 0x02, 0x0E],
        '*' => [0, 0x04, 0x15, 0x0E, 0x15, 0x04, 0],
        '&' => [0x0C, 0x12, 0x14, 0x08, 0x15, 0x12, 0x0D],
        _ => [0x0E, 0x11, 0x01, 0x02, 0x04, 0, 0x04],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_sets_pixels_and_png_has_the_size() {
        let mut canvas = Canvas::new(80, 20);
        let width = canvas.text(1, 1, "Bar 12", 2, TEXT);
        assert_eq!(width as usize, text_width("Bar 12", 2));
        let lit = (0..80)
            .flat_map(|x| (0..20).map(move |y| (x, y)))
            .filter(|(x, y)| canvas.get(*x, *y) == Some(TEXT))
            .count();
        assert!(lit > 50, "{lit}");
        let png = canvas.png().unwrap();
        let decoder = png::Decoder::new(std::io::Cursor::new(png));
        let reader = decoder.read_info().unwrap();
        assert_eq!((reader.info().width, reader.info().height), (80, 20));
    }

    #[test]
    fn small_letters_have_their_own_shapes() {
        for (small, capital) in ('a'..='z').zip('A'..='Z') {
            assert_ne!(glyph(small), glyph(capital), "{small}");
            assert_ne!(glyph(small), glyph('?'), "{small}");
        }
    }

    #[test]
    fn a_picture_with_few_colors_has_a_palette() {
        let mut canvas = Canvas::new(300, 40);
        for x in 0..300 {
            canvas.vline(x, 0, 30, heat(x as f32 / 299.0));
        }
        canvas.text(2, 31, "Low end", 1, TEXT);
        let png = canvas.png().unwrap();
        let mut reader = png::Decoder::new(std::io::Cursor::new(png))
            .read_info()
            .unwrap();
        assert_eq!(reader.info().color_type, png::ColorType::Indexed);
        // One byte for each pixel: the palette index.
        let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
        assert_eq!(pixels.len(), 300 * 40);
        reader.next_frame(&mut pixels).unwrap();
        let palette = reader.info().palette.as_ref().unwrap().to_vec();
        let at = usize::from(pixels[0]) * 3;
        assert_eq!(palette[at..at + 3], heat(0.0));
    }

    #[test]
    fn heat_goes_from_dark_to_bright() {
        let dark = heat(0.0);
        let bright = heat(1.0);
        let sum = |c: Rgb| c.iter().map(|v| u32::from(*v)).sum::<u32>();
        assert!(sum(dark) < 20);
        assert!(sum(bright) > 700);
        assert!(sum(heat(0.5)) > sum(heat(0.25)));
    }
}
