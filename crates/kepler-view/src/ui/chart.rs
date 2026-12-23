//! Small line charts, drawn once into an image. All series share one scale that
//! starts at zero, so heights can be compared honestly.

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use super::theme;

pub struct Series<'a> {
    pub values: &'a [f32],
    pub color: Color,
}

/// Image pixels per logical pixel, for smooth lines.
const DENSITY: usize = 2;
/// Half the line width in image pixels.
const HALF_WIDTH: f32 = 1.5;

/// The top of the scale: the largest value of all series, never zero.
pub fn scale(series: &[Series]) -> f32 {
    series
        .iter()
        .flat_map(|s| s.values)
        .fold(0.0f32, |a, b| a.max(*b))
        .max(f32::EPSILON)
}

/// Draw the series over each other, first at the bottom, each spread over the
/// full width.
pub fn line_chart(images: &mut Assets<Image>, size: UVec2, series: &[Series]) -> impl Bundle {
    let image = images.add(draw(size, series));
    (
        ImageNode::new(image),
        Node {
            width: px(size.x),
            height: px(size.y),
            ..default()
        },
    )
}

fn draw(size: UVec2, series: &[Series]) -> Image {
    let (w, h) = (size.x as usize * DENSITY, size.y as usize * DENSITY);
    let mut pixels = vec![0u8; w * h * 4];
    let mut paint = |x: usize, y: usize, color: Color, cover: f32| {
        let c = color.to_srgba();
        let at = (y * w + x) * 4;
        let over = cover * c.alpha;
        let under = f32::from(pixels[at + 3]) / 255.0;
        let alpha = over + under * (1.0 - over);
        for (n, new) in [c.red, c.green, c.blue].into_iter().enumerate() {
            let old = f32::from(pixels[at + n]) / 255.0;
            let mixed = (new * over + old * under * (1.0 - over)) / alpha.max(f32::EPSILON);
            pixels[at + n] = (mixed * 255.0) as u8;
        }
        pixels[at + 3] = (alpha * 255.0) as u8;
    };
    for y in [0, h / 2, h - 1] {
        (0..w).for_each(|x| paint(x, y, theme::EDGE, 1.0));
    }

    let top = scale(series);
    let room = h as f32 - 2.0 * HALF_WIDTH - 1.0;
    for s in series.iter().filter(|s| !s.values.is_empty()) {
        let last = (s.values.len() - 1) as f32;
        let height = |x: f32| {
            let at = (x / (w - 1) as f32).clamp(0.0, 1.0) * last;
            let (a, b) = (at.floor() as usize, at.ceil() as usize);
            let v = s.values[a] + (s.values[b] - s.values[a]) * at.fract();
            HALF_WIDTH + room * (1.0 - v / top)
        };
        for x in 0..w {
            // Cover everything the line crosses within this column, so that steep
            // parts stay connected.
            let ends = [height(x as f32 - 0.5), height(x as f32 + 0.5)];
            let (lo, hi) = (
                ends[0].min(ends[1]) - HALF_WIDTH,
                ends[0].max(ends[1]) + HALF_WIDTH,
            );
            for y in lo.floor().max(0.0) as usize..=(hi.ceil() as usize).min(h - 1) {
                let cover = (hi.min(y as f32 + 1.0) - lo.max(y as f32)).clamp(0.0, 1.0);
                paint(x, y, s.color, cover);
            }
        }
    }
    Image::new(
        Extent3d {
            width: w as u32,
            height: h as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        pixels,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rising_line_ends_higher_than_it_starts() {
        let values = [0.0, 5.0, 10.0];
        let image = draw(
            UVec2::new(40, 20),
            &[Series {
                values: &values,
                color: Color::WHITE,
            }],
        );
        let data = image.data.expect("pixels");
        let topmost = |x: usize| (1..39).find(|y| data[(y * 80 + x) * 4 + 3] > 200);
        assert!(topmost(2) > topmost(40) && topmost(40) > topmost(77));
    }

    #[test]
    fn odd_input_does_not_panic() {
        for values in [&[][..], &[0.0], &[0.0, 0.0], &[1.0; 5000]] {
            draw(
                UVec2::new(300, 60),
                &[Series {
                    values,
                    color: Color::WHITE,
                }],
            );
        }
    }
}
