// SPDX-License-Identifier: GPL-3.0-or-later
//! Generates crisp monochrome COSMIC-style symbolic SVG icons (`24x24`) for
//! StatusNotifierItem.
//!
//! `cosmic-applet-status-area` loads absolute SVG paths with `.symbolic(true)`
//! and tints them automatically to match the active COSMIC Dark/Light theme.

use std::env;
use std::fs;
use std::path::PathBuf;
use tracing::warn;

/// Smooth geometric rounded digit paths in a local `0..8` × `0..12` box.
fn digit_path(ch: char) -> &'static str {
    match ch {
        '0' => "M4 1C2 1 1 2.8 1 6C1 9.2 2 11 4 11C6 11 7 9.2 7 6C7 2.8 6 1 4 1Z",
        '1' => "M2.3 3L4.4 1.1V11M2.2 11H6.4",
        '2' => "M1.4 3.4C1.4 2 2.5 1 4.1 1C5.7 1 6.8 2 6.8 3.4C6.8 5.2 4.9 6.3 1.4 11H6.9",
        '3' => {
            "M1.5 2.7C1.8 1.6 2.8 1 4.1 1C5.6 1 6.7 1.9 6.7 3.3C6.7 4.6 5.6 5.6 4.1 5.6H3.3M4.1 5.6C5.8 5.6 6.9 6.6 6.9 8.2C6.9 9.9 5.7 11 4 11C2.6 11 1.6 10.3 1.2 9.2"
        }
        '4' => "M5.5 11V1L1.1 7.6H7",
        '5' => {
            "M6.5 1H2L1.5 5.4C2.1 4.9 3 4.6 4 4.6C5.7 4.6 6.9 5.8 6.9 7.7C6.9 9.7 5.6 11 3.9 11C2.5 11 1.6 10.3 1.2 9.3"
        }
        '6' => {
            "M6.1 1.7C5.5 1.2 4.8 1 4.1 1C2.1 1 1.1 3.1 1.1 6.4C1.1 9.5 2.2 11 4.1 11C5.8 11 7 9.7 7 7.9C7 6.1 5.8 4.9 4.2 4.9C2.8 4.9 1.6 5.7 1.2 6.9"
        }
        '7' => "M1.2 1H7L3.1 11",
        '8' => {
            "M4 5.5C2.5 5.5 1.5 4.6 1.5 3.2C1.5 1.9 2.6 1 4 1C5.4 1 6.5 1.9 6.5 3.2C6.5 4.6 5.5 5.5 4 5.5ZM4 5.5C2.2 5.5 1.1 6.6 1.1 8.2C1.1 9.9 2.3 11 4 11C5.7 11 6.9 9.9 6.9 8.2C6.9 6.6 5.8 5.5 4 5.5Z"
        }
        '9' => {
            "M1.9 10.3C2.5 10.8 3.2 11 3.9 11C5.9 11 6.9 8.9 6.9 5.6C6.9 2.5 5.8 1 3.9 1C2.2 1 1 2.3 1 4.1C1 5.9 2.2 7.1 3.8 7.1C5.2 7.1 6.4 6.3 6.8 5.1"
        }
        _ => "",
    }
}

/// Renders a crisp monochrome symbolic SVG (`24x24`) suitable for COSMIC's
/// Status Area panel tinting.
pub fn render_battery_svg(level: Option<u8>, charging: bool) -> String {
    let mut digits_svg = String::new();

    match level {
        Some(pct) => {
            let text = pct.min(100).to_string();
            let chars: Vec<char> = text.chars().collect();
            let (scale, step_x, y_offset, stroke_w) = match chars.len() {
                1 => (1.18f32, 8.0f32, 2.2f32, 1.85f32),
                2 => (1.06f32, 8.8f32, 2.8f32, 1.85f32),
                _ => (0.86f32, 7.6f32, 4.0f32, 1.95f32),
            };

            let digit_visual_w = 8.0 * scale;
            let total_w = (chars.len().saturating_sub(1) as f32) * step_x + digit_visual_w;
            let start_x = (24.0 - total_w) / 2.0;

            for (idx, ch) in chars.iter().enumerate() {
                let d = digit_path(*ch);
                let tx = start_x + (idx as f32) * step_x;
                digits_svg.push_str(&format!(
                    r#"<g transform="translate({tx:.2} {y_offset:.2}) scale({scale:.3})"><path d="{d}" fill="none" stroke="\#ffffff" stroke-width="{stroke_w:.2}" stroke-linecap="round" stroke-linejoin="round"/></g>"#
                ));
            }
        }
        None => {
            for cx in [7, 12, 17] {
                digits_svg.push_str(&format!(
                    r#"<circle cx="{cx}" cy="9.5" r="1.5" fill="\#ffffff"/>"#
                ));
            }
        }
    }

    // Sleek COSMIC-style rounded bottom pill bar (plus subtle bolt when charging).
    let (track_x, track_w, bolt_svg) = if charging {
        (
            2.0f32,
            14.2f32,
            r#"<path d="M20.4 17.2L17.9 20.6H19.9L19.1 23.1L22 19.6H20L20.4 17.2Z" fill="\#ffffff"/>"#,
        )
    } else {
        (2.5f32, 19.0f32, "")
    };

    let fill_svg = match level {
        Some(pct) if pct > 0 => {
            let clamped = f32::from(pct.min(100)) / 100.0;
            let fill_w = (track_w * clamped).max(2.6).min(track_w);
            format!(
                r#"<rect x="{track_x:.2}" y="19.1" width="{fill_w:.2}" height="2.6" rx="1.3" fill="\#ffffff"/>"#
            )
        }
        _ => String::new(),
    };

    // Strip any accidental escaping backslashes from raw strings above.
    let raw = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24">{digits_svg}<rect x="{track_x:.2}" y="19.1" width="{track_w:.2}" height="2.6" rx="1.3" fill="\#ffffff" fill-opacity="0.28"/>{fill_svg}{bolt_svg}</svg>"#
    );
    raw.replace("\\#", "#")
}

/// Manages atomically written symbolic SVG files in the user's runtime directory.
pub struct IconCache {
    dir: PathBuf,
}

impl IconCache {
    pub fn new() -> Self {
        let base = env::var_os("XDG_RUNTIME_DIR")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                // SAFETY: `getuid` has no preconditions and cannot fail.
                let uid = unsafe { libc::getuid() };
                PathBuf::from(format!("/tmp/cosmic-airpods-{uid}"))
            });
        Self {
            dir: base.join("cosmic-airpods").join("icons"),
        }
    }

    #[cfg(test)]
    pub fn with_dir(dir: PathBuf) -> Self {
        Self { dir }
    }

    /// Writes the symbolic SVG for `(level, charging)` atomically if not yet
    /// present and returns its absolute file path.
    pub fn ensure_icon(&self, level: Option<u8>, charging: bool) -> Option<String> {
        if let Err(err) = fs::create_dir_all(&self.dir) {
            warn!(%err, dir = %self.dir.display(), "failed to create tray icon cache directory");
            return None;
        }

        let filename = match (level, charging) {
            (Some(pct), true) => format!("battery-{}-chg.svg", pct.min(100)),
            (Some(pct), false) => format!("battery-{}.svg", pct.min(100)),
            (None, _) => "battery-pending.svg".to_owned(),
        };

        let path = self.dir.join(&filename);
        if !path.exists() {
            let svg = render_battery_svg(level, charging);
            let tmp = self.dir.join(format!(".{filename}.tmp"));
            if let Err(err) = fs::write(&tmp, svg) {
                warn!(%err, path = %tmp.display(), "failed to write temp tray icon SVG");
                return None;
            }
            if let Err(err) = fs::rename(&tmp, &path) {
                warn!(%err, path = %path.display(), "failed to finalize tray icon SVG");
                let _ = fs::remove_file(&tmp);
                return None;
            }
        }

        Some(path.to_string_lossy().into_owned())
    }

    /// Removes cached runtime SVG files on clean shutdown.
    pub fn cleanup(&self) {
        if self.dir.exists() {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_valid_symbolic_svgs() {
        for level in [None, Some(0), Some(7), Some(79), Some(100)] {
            for charging in [false, true] {
                let svg = render_battery_svg(level, charging);
                assert!(svg.starts_with("<svg "));
                assert!(svg.ends_with("</svg>"));
                assert!(svg.contains(r#"viewBox="0 0 24 24""#));
                assert!(!svg.contains("\\#"));
                if charging {
                    assert!(svg.contains("L17.9 20.6"));
                } else {
                    assert!(!svg.contains("L17.9 20.6"));
                }
            }
        }
    }

    #[test]
    fn icon_cache_writes_distinct_files_and_cleans_up() {
        let dir = env::temp_dir().join(format!("cosmic-airpods-icon-test-{}", std::process::id()));
        let cache = IconCache::with_dir(dir.clone());
        cache.cleanup();

        let p79 = cache.ensure_icon(Some(79), false).expect("79 icon");
        let p20 = cache.ensure_icon(Some(20), false).expect("20 icon");
        let p79_chg = cache.ensure_icon(Some(79), true).expect("79 chg icon");

        assert_ne!(p79, p20);
        assert_ne!(p79, p79_chg);
        assert!(PathBuf::from(&p79).exists());
        assert!(PathBuf::from(&p20).exists());
        assert!(PathBuf::from(&p79_chg).exists());

        cache.cleanup();
        assert!(!dir.exists());
    }
}
