// The CML Companion icon, drawn in code (no image files): a dark rounded square holding a "C"
// ring with a dot in the middle. Used by build.rs (the .exe icon) and by the tray (live icon).
// This file is `include!`d by build.rs, so it must hold plain items only.

/// Straight (not premultiplied) RGBA pixels, top row first, `size` x `size`.
#[allow(dead_code)]
pub fn draw_icon(size: u32, accent: [u8; 3]) -> Vec<u8> {
    const BG: [f32; 3] = [27.0, 42.0, 68.0];
    const SS: u32 = 4; // 4x4 samples per pixel for smooth edges
    let acc = [accent[0] as f32, accent[1] as f32, accent[2] as f32];
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for py in 0..size {
        for px in 0..size {
            let (mut cover, mut rgb) = (0u32, [0.0f32; 3]);
            for sy in 0..SS {
                for sx in 0..SS {
                    let u = (px as f32 + (sx as f32 + 0.5) / SS as f32) / size as f32 - 0.5;
                    let v = (py as f32 + (sy as f32 + 0.5) / SS as f32) / size as f32 - 0.5;
                    // Rounded square: half size 0.48, corner radius 0.2.
                    let (qx, qy) = ((u.abs() - 0.28).max(0.0), (v.abs() - 0.28).max(0.0));
                    if (qx * qx + qy * qy).sqrt() > 0.2 {
                        continue;
                    }
                    cover += 1;
                    let d = (u * u + v * v).sqrt();
                    // The "C": a ring with a gap on the right (about +-45 degrees).
                    let gap = u > 0.0 && v.abs() < u * 0.9;
                    let on = d <= 0.1 || ((0.22..=0.34).contains(&d) && !gap);
                    let c = if on { acc } else { BG };
                    for i in 0..3 {
                        rgb[i] += c[i];
                    }
                }
            }
            if cover == 0 {
                out.extend_from_slice(&[0, 0, 0, 0]);
            } else {
                let n = cover as f32;
                out.push((rgb[0] / n).round() as u8);
                out.push((rgb[1] / n).round() as u8);
                out.push((rgb[2] / n).round() as u8);
                out.push(((cover * 255) / (SS * SS)) as u8);
            }
        }
    }
    out
}

/// Accent colours: sharing, idle/paused, needs you.
#[allow(dead_code)]
pub const ACCENT_ON: [u8; 3] = [64, 200, 236];
#[allow(dead_code)]
pub const ACCENT_IDLE: [u8; 3] = [150, 160, 178];
#[allow(dead_code)]
pub const ACCENT_ATTN: [u8; 3] = [245, 170, 40];
