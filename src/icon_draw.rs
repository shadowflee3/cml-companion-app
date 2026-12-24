// The CML Companion icon, drawn in code: a dark rounded square that holds a "C" with a dot in the middle.
// The tray uses it, and build.rs includes this file for the icon of the .exe.

/// The colour of the "C": sharing, idle or paused, and waiting for the member.
pub const ACCENT_ON: [u8; 3] = [64, 200, 236];
#[allow(dead_code)] // build.rs only uses the first one.
pub const ACCENT_IDLE: [u8; 3] = [150, 160, 178];
#[allow(dead_code)]
pub const ACCENT_ATTN: [u8; 3] = [245, 170, 40];

const BACKGROUND: [u8; 3] = [27, 42, 68];
/// Each pixel is the average of this many samples in each direction, which makes the edges smooth.
const SAMPLES: u32 = 4;

/// The icon as RGBA pixels, `size` x `size`, top row first.
pub fn draw_icon(size: u32, accent: [u8; 3]) -> Vec<u8> {
    let position = |pixel: u32, sample: u32| {
        let offset = (sample as f32 + 0.5) / SAMPLES as f32;
        (pixel as f32 + offset) / size as f32 - 0.5
    };
    let mut pixels = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let samples = (0..SAMPLES * SAMPLES).map(|i| (position(x, i % SAMPLES), position(y, i / SAMPLES)));
            let colors: Vec<[u8; 3]> = samples.filter_map(|(x, y)| color_at(x, y, accent)).collect();
            let count = colors.len() as u32;
            for channel in 0..3 {
                let sum: u32 = colors.iter().map(|color| u32::from(color[channel])).sum();
                pixels.push((sum as f32 / count.max(1) as f32).round() as u8);
            }
            pixels.push((count * 255 / (SAMPLES * SAMPLES)) as u8);
        }
    }
    pixels
}

/// The colour at a point, or None outside the square. The middle of the icon is (0, 0) and its edges are at 0.5.
fn color_at(x: f32, y: f32, accent: [u8; 3]) -> Option<[u8; 3]> {
    const CORNER: f32 = 0.2;
    const STRAIGHT: f32 = 0.28;
    let corner = f32::hypot((x.abs() - STRAIGHT).max(0.0), (y.abs() - STRAIGHT).max(0.0));
    if corner > CORNER {
        return None;
    }
    let distance = f32::hypot(x, y);
    // The gap that makes a "C" out of the ring, on the right.
    let gap = x > 0.0 && y.abs() < x * 0.9;
    let ring = (0.22..=0.34).contains(&distance) && !gap;
    let dot = distance <= 0.1;
    Some(if ring || dot { accent } else { BACKGROUND })
}
