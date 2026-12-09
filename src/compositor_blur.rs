//! How the compositor blurs what's behind translucent windows, so rexia can blur what's
//! behind its own floating panels the same way. niri, umbriel and Hyprland all describe a
//! dual Kawase blur: passes, how far apart each samples, then noise and color adjustments.
//! Read once at startup; any other compositor gets a moderate blur.
use gpui_wgpu::BlurStyle;
use std::path::{Path, PathBuf};

/// A blur like most compositors' defaults.
const DEFAULT: BlurStyle = BlurStyle {
    passes: 3,
    offset: 3.,
    noise: 0.02,
    saturation: 1.,
    brightness: 1.,
    contrast: 1.,
};

/// The running compositor's blur, or `None` when it has blur turned off.
pub fn detect() -> Option<BlurStyle> {
    let desktop = std::env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .to_lowercase();
    let config = config_dir();
    if desktop.contains("umbriel") {
        let text = std::fs::read_to_string(config.join("umbriel/config.toml")).ok();
        return text.map_or(Some(DEFAULT), |text| umbriel(&text));
    }
    if desktop.contains("niri") {
        let text = std::fs::read_to_string(config.join("niri/config.kdl")).ok();
        return text.map_or(Some(DEFAULT), |text| niri(&text));
    }
    if desktop.contains("hyprland") {
        return hyprland();
    }
    Some(DEFAULT)
}

fn config_dir() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| Path::new(&home).join(".config")))
        .unwrap_or_default()
}

/// umbriel's `[appearance.blur]` table: `enabled`, `passes`, `radius`, `noise`,
/// `saturation`, `brightness` and `contrast`.
fn umbriel(config: &str) -> Option<BlurStyle> {
    let Ok(config) = config.parse::<toml::Table>() else {
        return Some(DEFAULT);
    };
    let Some(blur) = config
        .get("appearance")
        .and_then(|a| a.get("blur"))
        .and_then(|b| b.as_table())
    else {
        return Some(DEFAULT);
    };
    if blur.get("enabled").and_then(|e| e.as_bool()) == Some(false) {
        return None;
    }
    let number = |key: &str, default: f32| {
        blur.get(key)
            .and_then(|v| v.as_float().or_else(|| v.as_integer().map(|i| i as f64)))
            .map_or(default, |v| v as f32)
    };
    Some(BlurStyle {
        passes: number("passes", DEFAULT.passes as f32).max(1.) as u32,
        offset: number("radius", DEFAULT.offset),
        noise: number("noise", DEFAULT.noise),
        saturation: number("saturation", DEFAULT.saturation),
        brightness: number("brightness", DEFAULT.brightness),
        contrast: number("contrast", DEFAULT.contrast),
    })
}

/// niri's top-level `blur { … }` block: `passes`, `offset`, `noise` and `saturation`, or
/// `off`. Window rules' `blur true` lines aren't it.
fn niri(config: &str) -> Option<BlurStyle> {
    let mut depth = 0usize;
    let mut block: Option<Vec<&str>> = None;
    for line in config.lines() {
        let code = line.split("//").next().unwrap_or("").trim();
        if let Some(lines) = &mut block {
            if code.starts_with('}') && depth == 1 {
                break;
            }
            lines.push(code);
        } else if depth == 0 && code.starts_with("blur") && code.ends_with('{') {
            block = Some(Vec::new());
        }
        depth += code.matches('{').count();
        depth = depth.saturating_sub(code.matches('}').count());
    }
    let Some(lines) = block else {
        return Some(DEFAULT);
    };
    let mut style = DEFAULT;
    for line in lines {
        let mut words = line.split_whitespace();
        let (Some(key), value) = (words.next(), words.next()) else {
            continue;
        };
        let value = value.and_then(|v| v.parse::<f32>().ok());
        match (key, value) {
            ("off", _) => return None,
            ("passes", Some(v)) => style.passes = v.max(1.) as u32,
            ("offset", Some(v)) => style.offset = v,
            ("noise", Some(v)) => style.noise = v,
            ("saturation", Some(v)) => style.saturation = v,
            _ => {}
        }
    }
    Some(style)
}

/// Hyprland's `decoration:blur` options, from `hyprctl`.
fn hyprland() -> Option<BlurStyle> {
    let option = |name: &str| -> Option<f32> {
        let output = std::process::Command::new("hyprctl")
            .args(["getoption", &format!("decoration:blur:{name}"), "-j"])
            .output()
            .ok()?;
        let value: serde_json::Value = serde_json::from_slice(&output.stdout).ok()?;
        value
            .get("float")
            .or_else(|| value.get("int"))
            .and_then(|v| v.as_f64())
            .map(|v| v as f32)
    };
    if option("enabled") == Some(0.) {
        return None;
    }
    Some(BlurStyle {
        passes: option("passes").map_or(DEFAULT.passes, |p| p.max(1.) as u32),
        offset: option("size").unwrap_or(DEFAULT.offset),
        noise: option("noise").unwrap_or(DEFAULT.noise),
        saturation: 1. + option("vibrancy").unwrap_or(0.),
        brightness: option("brightness").unwrap_or(DEFAULT.brightness),
        contrast: option("contrast").unwrap_or(DEFAULT.contrast),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn umbriel_settings_are_read() {
        let style = umbriel(
            "[appearance]\nborder_width = 2\n[appearance.blur]\nbrightness = 1.0\n\
             contrast = 1.0\nenabled = true\nnoise = 0.02\npasses = 3\nradius = 3\n\
             saturation = 1.25\n",
        )
        .unwrap();
        assert_eq!(style.passes, 3);
        assert_eq!(style.offset, 3.);
        assert_eq!(style.saturation, 1.25);
        assert_eq!(umbriel("[appearance.blur]\nenabled = false\n"), None);
        assert_eq!(umbriel("[appearance]\n"), Some(DEFAULT));
    }

    #[test]
    fn niri_reads_its_blur_block_not_window_rules() {
        let config = "window-rule {\n    blur true\n}\nblur {\n    passes 4\n    offset 2.5\n    \
                      noise 0.02 // grain\n    saturation 1.25\n}\nlayer-rule {\n    blur true\n}\n";
        let style = niri(config).unwrap();
        assert_eq!(style.passes, 4);
        assert_eq!(style.offset, 2.5);
        assert_eq!(style.saturation, 1.25);
        assert_eq!(niri("blur {\n    off\n}\n"), None);
        assert_eq!(niri("window-rule {\n    blur true\n}\n"), Some(DEFAULT));
    }
}
