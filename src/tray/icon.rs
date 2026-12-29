// SPDX-License-Identifier: GPL-3.0-only
//! Pure ARGB32 system tray icon renderer showing the AirPods battery percentage
//! and a bottom battery bar with zero external font or image dependencies.

use ksni::Icon;

const SIZE: usize = 64;

/// 5x7 crisp bold bitmap glyphs for digits `0`-`9` and `.`.
fn glyph(ch: char) -> [u8; 7] {
    match ch {
        '0' => [
            0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110,
        ],
        '1' => [
            0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110,
        ],
        '2' => [
            0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111,
        ],
        '3' => [
            0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110,
        ],
        '4' => [
            0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010,
        ],
        '5' => [
            0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110,
        ],
        '6' => [
            0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110,
        ],
        '7' => [
            0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000,
        ],
        '8' => [
            0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110,
        ],
        '9' => [
            0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100,
        ],
        '.' => [
            0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b01100, 0b01100,
        ],
        _ => [
            0b00000, 0b00000, 0b00000, 0b01110, 0b00000, 0b00000, 0b00000,
        ],
    }
}

/// Renders a 64x64 StatusNotifierItem ARGB32 (`[A, R, G, B]`) icon containing
/// the battery percentage number and a colored progress bar along the bottom.
pub fn render_battery_icon(level: Option<u8>, charging: bool) -> Icon {
    let mut canvas = vec![0u8; SIZE * SIZE * 4];

    let label = match level {
        Some(pct) => pct.min(100).to_string(),
        None => "...".to_owned(),
    };

    // Build a foreground mask for the digits so we can draw a crisp 2px dark
    // outline behind white text for legibility on both light and dark panels.
    let mut mask = vec![false; SIZE * SIZE];
    let chars: Vec<char> = label.chars().collect();
    let (scale, gap) = match chars.len() {
        1 => (6usize, 0usize),
        2 => (5usize, 4usize),
        _ => (4usize, 2usize),
    };

    let glyph_w = 5 * scale;
    let total_w = chars.len() * glyph_w + chars.len().saturating_sub(1) * gap;
    let start_x = SIZE.saturating_sub(total_w) / 2;
    let start_y = match chars.len() {
        1 => 6,
        2 => 10,
        _ => 13,
    };

    for (idx, ch) in chars.iter().enumerate() {
        let rows = glyph(*ch);
        let ox = start_x + idx * (glyph_w + gap);
        for (ry, row_bits) in rows.iter().enumerate() {
            for rx in 0..5 {
                if (row_bits >> (4 - rx)) & 1 == 1 {
                    for sy in 0..scale {
                        for sx in 0..scale {
                            let px = ox + rx * scale + sx;
                            let py = start_y + ry * scale + sy;
                            if px < SIZE && py < SIZE {
                                mask[py * SIZE + px] = true;
                            }
                        }
                    }
                }
            }
        }
    }

    // Draw dark outline around text pixels.
    for y in 0..SIZE {
        for x in 0..SIZE {
            if mask[y * SIZE + x] {
                continue;
            }
            let mut near = false;
            let y0 = y.saturating_sub(2);
            let y1 = (y + 2).min(SIZE - 1);
            let x0 = x.saturating_sub(2);
            let x1 = (x + 2).min(SIZE - 1);
            'search: for ny in y0..=y1 {
                for nx in x0..=x1 {
                    if mask[ny * SIZE + nx] {
                        near = true;
                        break 'search;
                    }
                }
            }
            if near {
                set_px(&mut canvas, x, y, [215, 16, 18, 22]);
            }
        }
    }

    // Draw crisp white text foreground (slight cyan tint while charging).
    let text_color = if charging {
        [255, 120, 225, 255]
    } else {
        [255, 248, 250, 252]
    };
    for y in 0..SIZE {
        for x in 0..SIZE {
            if mask[y * SIZE + x] {
                set_px(&mut canvas, x, y, text_color);
            }
        }
    }

    // Draw bottom battery progress bar with dark track background.
    let bar_x = 4usize;
    let bar_w = SIZE - 8;
    let bar_y = 51usize;
    let bar_h = 8usize;

    for y in bar_y..(bar_y + bar_h) {
        for x in bar_x..(bar_x + bar_w) {
            set_px(&mut canvas, x, y, [220, 28, 32, 38]);
        }
    }

    if let Some(pct) = level {
        let clamped = usize::from(pct.min(100));
        let fill_w = (bar_w * clamped) / 100;
        let fill_color = bar_color(pct, charging);
        for y in (bar_y + 1)..(bar_y + bar_h - 1) {
            for x in bar_x..(bar_x + fill_w).min(bar_x + bar_w) {
                set_px(&mut canvas, x, y, fill_color);
            }
        }
    }

    Icon {
        width: SIZE as i32,
        height: SIZE as i32,
        data: canvas,
    }
}

fn bar_color(level: u8, charging: bool) -> [u8; 4] {
    if charging {
        [255, 56, 189, 248] // cyan/blue
    } else if level <= 15 {
        [255, 239, 68, 68] // red
    } else if level <= 30 {
        [255, 245, 158, 11] // amber
    } else {
        [255, 52, 211, 153] // green
    }
}

fn set_px(buf: &mut [u8], x: usize, y: usize, argb: [u8; 4]) {
    let i = (y * SIZE + x) * 4;
    buf[i..i + 4].copy_from_slice(&argb);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_expected_argb32_buffer_dimensions() {
        for level in [None, Some(0), Some(84), Some(100)] {
            let icon = render_battery_icon(level, false);
            assert_eq!(icon.width, 64);
            assert_eq!(icon.height, 64);
            assert_eq!(icon.data.len(), 64 * 64 * 4);
            assert!(icon.data.iter().any(|&b| b != 0));
        }
    }

    #[test]
    fn different_levels_and_charging_produce_distinct_icons() {
        let icon_84 = render_battery_icon(Some(84), false);
        let icon_20 = render_battery_icon(Some(20), false);
        let icon_84_charging = render_battery_icon(Some(84), true);

        assert_ne!(icon_84.data, icon_20.data);
        assert_ne!(icon_84.data, icon_84_charging.data);
    }
}
