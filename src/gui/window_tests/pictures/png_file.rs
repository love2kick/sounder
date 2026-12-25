//! Small PNG files: at most 256 colors, with the best compression.

use std::collections::HashMap;

/// The colors of a palette.
const COLORS: usize = 256;

/// Encode RGB `pixels` with `width` pixels in a row as a PNG file with a palette.
pub(super) fn encode(width: u32, pixels: &[[u8; 3]]) -> Vec<u8> {
    let (palette, index) = palette(pixels);
    let rows: Vec<u8> = pixels.iter().map(|color| index[color]).collect();
    let height = pixels.len() as u32 / width;
    let mut data = Vec::new();
    let mut encoder = png::Encoder::new(&mut data, width, height);
    encoder.set_color(png::ColorType::Indexed);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_palette(palette.concat());
    encoder.set_compression(png::Compression::High);
    encoder.set_filter(png::Filter::NoFilter);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&rows).unwrap();
    writer.finish().unwrap();
    data
}

/// Give at most [`COLORS`] colors for `pixels`, and the place of each color of the
/// pixels in this list. It is a median cut: the box of colors with the largest
/// error splits at the mean of its longest side.
fn palette(pixels: &[[u8; 3]]) -> (Vec<[u8; 3]>, HashMap<[u8; 3], u8>) {
    let mut counts: HashMap<[u8; 3], u64> = HashMap::new();
    for color in pixels {
        *counts.entry(*color).or_default() += 1;
    }
    let mut colors: Vec<_> = counts.into_iter().collect();
    colors.sort_unstable();
    let mut boxes = vec![ColorBox::new(colors)];
    while boxes.len() < COLORS {
        let worst = (0..boxes.len()).max_by(|&a, &b| boxes[a].error.total_cmp(&boxes[b].error));
        let Some(worst) = worst.filter(|&i| boxes[i].error > 0.0) else {
            break;
        };
        let (low, high) = boxes.swap_remove(worst).split();
        boxes.extend([low, high]);
    }
    let index = boxes.iter().enumerate();
    let index = index.flat_map(|(i, b)| b.colors.iter().map(move |(color, _)| (*color, i as u8)));
    let index = index.collect();
    (
        boxes
            .iter()
            .map(|b| b.mean.map(|v| v.round() as u8))
            .collect(),
        index,
    )
}

/// Some colors with their pixel counts.
struct ColorBox {
    colors: Vec<([u8; 3], u64)>,
    mean: [f64; 3],
    /// The channel with the largest error.
    axis: usize,
    /// The squared error of that channel, with a weight that keeps rare colors.
    error: f64,
}

impl ColorBox {
    fn new(colors: Vec<([u8; 3], u64)>) -> Self {
        // The root of the count: small text and thin lines keep their colors.
        let weight = |count: u64| (count as f64).sqrt();
        let total: f64 = colors.iter().map(|(_, n)| weight(*n)).sum();
        let sum = |value: &dyn Fn(&[u8; 3]) -> f64| -> f64 {
            colors.iter().map(|(c, n)| value(c) * weight(*n)).sum()
        };
        let mean = [0, 1, 2].map(|i| sum(&|c| f64::from(c[i])) / total);
        let errors = [0, 1, 2].map(|i| sum(&|c| (f64::from(c[i]) - mean[i]).powi(2)));
        let axis = (0..3).fold(0, |best, i| if errors[i] > errors[best] { i } else { best });
        Self {
            colors,
            mean,
            axis,
            error: errors[axis],
        }
    }

    /// Split a box with two colors or more.
    fn split(self) -> (Self, Self) {
        let (axis, middle) = (self.axis, self.mean[self.axis]);
        let is_low = |(color, _): &([u8; 3], u64)| f64::from(color[axis]) <= middle;
        let (low, high) = self.colors.into_iter().partition(is_low);
        (Self::new(low), Self::new(high))
    }
}

#[test]
fn few_colors_stay_the_same_and_many_colors_stay_near() {
    let few: Vec<[u8; 3]> = (0..100).map(|i| [i, 0, 255 - i]).collect();
    let (colors, index) = palette(&few);
    assert!(few.iter().all(|c| colors[index[c] as usize] == *c));

    let many: Vec<[u8; 3]> = (0..4096_u32)
        .map(|i| [(i % 64) as u8 * 4, (i / 64) as u8 * 4, 90])
        .collect();
    let (colors, index) = palette(&many);
    assert!(colors.len() <= COLORS);
    let far = many.iter().map(|c| {
        let near = colors[index[c] as usize];
        (0..3).map(|i| c[i].abs_diff(near[i])).max().unwrap()
    });
    assert!(far.max().unwrap() <= 24);

    let file = encode(64, &many);
    let mut reader = png::Decoder::new(std::io::Cursor::new(file))
        .read_info()
        .unwrap();
    assert_eq!((reader.info().width, reader.info().height), (64, 64));
    let mut rows = vec![0; reader.output_buffer_size().unwrap()];
    reader.next_frame(&mut rows).unwrap();
}
