//! Color themes the interface or the terminal can follow instead of Noctalia: Ghostty's
//! collection built in, plus the user's own, kept as Ghostty theme files in
//! `$XDG_CONFIG_HOME/rexia/themes`. A custom theme hides a built-in one of the same name.
use crate::noctalia::{Palette, TerminalColors, palette::parse_hex};
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::OnceLock,
};

/// Ghostty's themes, each after a `--- Name` line; see `assets/themes/README.md`.
const BUILT_IN: &str = include_str!("../assets/themes/ghostty.themes");

/// What the interface and the terminal take their colors from. A theme is named; `None`
/// follows Noctalia.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ThemeChoice {
    /// The interface's theme, or its theme in dark mode with `interface_by_mode`.
    pub interface: Option<String>,
    /// The terminal's theme, or its theme in dark mode with `terminal_by_mode`.
    pub terminal: Option<String>,
    /// The interface follows Noctalia's mode: `interface` in dark mode and
    /// `light_interface` in light mode.
    pub interface_by_mode: bool,
    pub light_interface: Option<String>,
    /// The terminal follows the interface's mode: `terminal` in dark mode and
    /// `light_terminal` in light mode.
    pub terminal_by_mode: bool,
    pub light_terminal: Option<String>,
}

impl ThemeChoice {
    /// The interface's theme while Noctalia is dark or light.
    pub fn interface_for(&self, dark: bool) -> Option<&str> {
        by_mode(
            self.interface_by_mode,
            dark,
            &self.interface,
            &self.light_interface,
        )
    }

    /// The terminal's theme while the interface is dark or light.
    pub fn terminal_for(&self, dark: bool) -> Option<&str> {
        by_mode(
            self.terminal_by_mode,
            dark,
            &self.terminal,
            &self.light_terminal,
        )
    }
}

fn by_mode<'a>(
    on: bool,
    dark: bool,
    dark_theme: &'a Option<String>,
    light_theme: &'a Option<String>,
) -> Option<&'a str> {
    if on && !dark {
        light_theme.as_deref()
    } else {
        dark_theme.as_deref()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    pub name: String,
    pub colors: TerminalColors,
    /// One of the user's, in the themes folder.
    pub custom: bool,
}

impl Theme {
    pub fn dark(&self) -> bool {
        is_dark(self.colors.background)
    }
}

/// The themes folder.
pub fn folder() -> PathBuf {
    crate::settings::default_path().with_file_name("themes")
}

fn built_in() -> &'static [Theme] {
    static THEMES: OnceLock<Vec<Theme>> = OnceLock::new();
    THEMES.get_or_init(|| {
        BUILT_IN
            .split("--- ")
            .filter_map(|entry| {
                let (name, text) = entry.split_once('\n')?;
                Some(Theme {
                    name: name.to_owned(),
                    colors: parse_ghostty(text).ok()?,
                    custom: false,
                })
            })
            .collect()
    })
}

fn custom_in(folder: &Path) -> Vec<Theme> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    entries
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            let name = path.file_name()?.to_str()?.to_owned();
            if name.starts_with('.') {
                return None;
            }
            let colors = parse_ghostty(&std::fs::read_to_string(&path).ok()?).ok()?;
            Some(Theme {
                name,
                colors,
                custom: true,
            })
        })
        .collect()
}

/// Every theme, custom ones first, each group by name.
pub fn all() -> Vec<Theme> {
    all_in(&folder())
}

fn all_in(folder: &Path) -> Vec<Theme> {
    let mut themes = custom_in(folder);
    themes.sort_by_key(|theme| theme.name.to_lowercase());
    let custom: Vec<String> = themes.iter().map(|theme| theme.name.clone()).collect();
    themes.extend(
        built_in()
            .iter()
            .filter(|theme| !custom.contains(&theme.name))
            .cloned(),
    );
    themes
}

/// The theme called `name`, custom first.
pub fn find(name: &str) -> Option<Theme> {
    find_in(&folder(), name)
}

fn find_in(folder: &Path, name: &str) -> Option<Theme> {
    let custom = folder.join(name);
    if !name.contains('/')
        && let Ok(text) = std::fs::read_to_string(&custom)
        && let Ok(colors) = parse_ghostty(&text)
    {
        return Some(Theme {
            name: name.to_owned(),
            colors,
            custom: true,
        });
    }
    built_in().iter().find(|theme| theme.name == name).cloned()
}

/// xterm's colors, for any a theme leaves out.
const XTERM: [u32; 16] = [
    0x000000, 0xcd0000, 0x00cd00, 0xcdcd00, 0x0000ee, 0xcd00cd, 0x00cdcd, 0xe5e5e5, 0x7f7f7f,
    0xff0000, 0x00ff00, 0xffff00, 0x5c5cff, 0xff00ff, 0x00ffff, 0xffffff,
];

/// A Ghostty theme file: `palette = N=#rrggbb` lines plus `background`, `foreground`,
/// `cursor-color`, `cursor-text`, `selection-background` and `selection-foreground`.
pub fn parse_ghostty(text: &str) -> Result<TerminalColors> {
    let mut values: HashMap<&str, u32> = HashMap::new();
    let mut ansi = XTERM;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let (key, value) = (key.trim(), value.trim());
        if key == "palette" {
            if let Some((index, color)) = value.split_once('=')
                && let Ok(index) = index.trim().parse::<usize>()
                && index < 16
                && let Some(color) = parse_hex(color)
            {
                ansi[index] = color;
            }
        } else if let Some(color) = parse_hex(value) {
            values.insert(key, color);
        }
    }
    let (Some(&background), Some(&foreground)) =
        (values.get("background"), values.get("foreground"))
    else {
        bail!("the theme has no background and foreground colors");
    };
    let get = |key: &str, otherwise: u32| values.get(key).copied().unwrap_or(otherwise);
    Ok(TerminalColors {
        foreground,
        background,
        cursor: get("cursor-color", foreground),
        cursor_text: get("cursor-text", background),
        selection_background: get(
            "selection-background",
            crate::noctalia::palette::mix(background, foreground, 0.25),
        ),
        selection_foreground: get("selection-foreground", foreground),
        ansi,
    })
}

/// An iTerm `.itermcolors` file: a property list of colors as RGB components.
pub fn parse_iterm(text: &str) -> Result<TerminalColors> {
    let mut colors: HashMap<String, u32> = HashMap::new();
    let mut rest = text;
    while let Some(start) = rest.find("<key>") {
        rest = &rest[start + 5..];
        let Some(end) = rest.find("</key>") else {
            break;
        };
        let name = rest[..end].trim().to_owned();
        rest = &rest[end + 6..];
        if !rest.trim_start().starts_with("<dict>") {
            continue;
        }
        let Some(close) = rest.find("</dict>") else {
            break;
        };
        if let Some(color) = iterm_color(&rest[..close]) {
            colors.insert(name, color);
        }
        rest = &rest[close + 7..];
    }
    let get = |name: &str| colors.get(name).copied();
    let (Some(background), Some(foreground)) = (get("Background Color"), get("Foreground Color"))
    else {
        bail!("not an iTerm theme: it has no background and foreground colors");
    };
    let mut ansi = XTERM;
    for (index, color) in ansi.iter_mut().enumerate() {
        if let Some(value) = get(&format!("Ansi {index} Color")) {
            *color = value;
        }
    }
    Ok(TerminalColors {
        foreground,
        background,
        cursor: get("Cursor Color").unwrap_or(foreground),
        cursor_text: get("Cursor Text Color").unwrap_or(background),
        selection_background: get("Selection Color")
            .unwrap_or_else(|| crate::noctalia::palette::mix(background, foreground, 0.25)),
        selection_foreground: get("Selected Text Color").unwrap_or(foreground),
        ansi,
    })
}

/// One color's `<dict>` body: `Red Component` and so on, each a `<real>` from 0 to 1.
fn iterm_color(dict: &str) -> Option<u32> {
    let component = |name: &str| -> Option<u32> {
        let after = &dict[dict.find(&format!("<key>{name} Component</key>"))?..];
        let value = &after[after.find("<real>")? + 6..];
        let value: f32 = value[..value.find("</real>")?].trim().parse().ok()?;
        Some((value.clamp(0., 1.) * 255.).round() as u32)
    };
    Some(component("Red")? << 16 | component("Green")? << 8 | component("Blue")?)
}

/// The colors as a Ghostty theme file.
pub fn to_ghostty(colors: &TerminalColors) -> String {
    let mut text = String::new();
    for (index, color) in colors.ansi.iter().enumerate() {
        text.push_str(&format!("palette = {index}=#{color:06x}\n"));
    }
    for (key, color) in [
        ("background", colors.background),
        ("foreground", colors.foreground),
        ("cursor-color", colors.cursor),
        ("cursor-text", colors.cursor_text),
        ("selection-background", colors.selection_background),
        ("selection-foreground", colors.selection_foreground),
    ] {
        text.push_str(&format!("{key} = #{color:06x}\n"));
    }
    text
}

/// Add a Ghostty or iTerm theme file to the custom themes, named after the file. Returns
/// the name.
pub fn import(path: &Path) -> Result<String> {
    import_into(&folder(), path)
}

fn import_into(folder: &Path, path: &Path) -> Result<String> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("couldn't read {}", path.display()))?;
    let colors = if text.trim_start().starts_with("<?xml") || text.contains("<plist") {
        parse_iterm(&text)?
    } else {
        parse_ghostty(&text)?
    };
    let name = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .filter(|stem| !stem.is_empty() && !stem.starts_with('.'))
        .unwrap_or("Imported")
        .to_owned();
    std::fs::create_dir_all(folder)?;
    std::fs::write(folder.join(&name), to_ghostty(&colors))?;
    Ok(name)
}

/// Remove a custom theme.
pub fn remove(name: &str) -> Result<()> {
    if name.contains('/') {
        bail!("not a theme name: {name}");
    }
    Ok(std::fs::remove_file(folder().join(name))?)
}

fn luminance(color: u32) -> f32 {
    let channel = |shift: u32| ((color >> shift) & 0xff) as f32;
    0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
}

fn is_dark(color: u32) -> bool {
    luminance(color) < 128.
}

/// How far apart two colors look, roughly: their difference in luminance.
fn contrast(a: u32, b: u32) -> f32 {
    (luminance(a) - luminance(b)).abs()
}

/// The theme's accent: its blue, or the bright blue when the blue barely shows against the
/// background, or the cursor if neither does.
pub fn accent(colors: &TerminalColors) -> u32 {
    [colors.ansi[4], colors.ansi[12], colors.cursor]
        .into_iter()
        .find(|color| contrast(*color, colors.background) > 40.)
        .unwrap_or(colors.foreground)
}

/// Interface colors from a terminal theme: its background for surfaces, its foreground for
/// text, and its palette for the accents.
pub fn interface_palette(colors: &TerminalColors) -> Palette {
    let dark = is_dark(colors.background);
    let primary = accent(colors);
    let on_primary = if contrast(primary, colors.background) > contrast(primary, colors.foreground)
    {
        colors.background
    } else {
        colors.foreground
    };
    let roles: HashMap<String, u32> = [
        ("surface", colors.background),
        ("on_surface", colors.foreground),
        ("primary", primary),
        ("on_primary", on_primary),
        ("secondary", colors.ansi[5]),
        ("tertiary", colors.ansi[2]),
        ("error", colors.ansi[1]),
        ("on_error", colors.background),
        ("hover", primary),
        ("on_hover", on_primary),
    ]
    .into_iter()
    .map(|(role, color)| (role.to_owned(), color))
    .collect();
    let mut palette = Palette::from_roles(&roles, dark);
    palette.terminal = Some(colors.clone());
    palette
}

#[cfg(test)]
mod tests {
    use super::*;

    const DRACULA: &str = "palette = 0=#21222c\npalette = 4=#bd93f9\npalette = 15=#ffffff\nbackground = #282a36\nforeground = #f8f8f2\ncursor-color = #f8f8f2\nselection-background = #44475a\n";

    #[test]
    fn ghostty_files_read_and_write_back() {
        let colors = parse_ghostty(DRACULA).unwrap();
        assert_eq!(colors.background, 0x282a36);
        assert_eq!(colors.ansi[4], 0xbd93f9);
        assert_eq!(colors.ansi[1], XTERM[1], "missing colors are xterm's");
        assert_eq!(colors.cursor_text, 0x282a36);
        assert_eq!(parse_ghostty(&to_ghostty(&colors)).unwrap(), colors);
        assert!(parse_ghostty("palette = 0=#000000\n").is_err());
    }

    #[test]
    fn every_built_in_theme_reads() {
        let themes = built_in();
        assert!(themes.len() > 900, "{} themes", themes.len());
        assert!(themes.iter().any(|theme| theme.name == "Dracula"));
        assert_eq!(
            BUILT_IN.matches("--- ").count(),
            themes.len(),
            "a theme failed to read"
        );
    }

    #[test]
    fn iterm_files_read() {
        let component =
            |name: &str, value: f32| format!("<key>{name} Component</key>\n<real>{value}</real>\n");
        let color = |key: &str, r: f32, g: f32, b: f32| {
            format!(
                "<key>{key}</key>\n<dict>\n<key>Color Space</key>\n<string>sRGB</string>\n{}{}{}</dict>\n",
                component("Blue", b),
                component("Green", g),
                component("Red", r)
            )
        };
        let text = format!(
            "<?xml version=\"1.0\"?>\n<plist version=\"1.0\">\n<dict>\n{}{}{}</dict>\n</plist>\n",
            color("Ansi 1 Color", 1., 0., 0.),
            color("Background Color", 0., 0., 0.),
            color("Foreground Color", 1., 1., 1.)
        );
        let colors = parse_iterm(&text).unwrap();
        assert_eq!(
            (colors.ansi[1], colors.background, colors.foreground),
            (0xff0000, 0, 0xffffff)
        );
    }

    #[test]
    fn imported_themes_are_custom_and_hide_built_in_ones() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("Dracula.conf");
        std::fs::write(&file, DRACULA.replace("#282a36", "#101010")).unwrap();
        let themes = folder.path().join("themes");
        assert_eq!(import_into(&themes, &file).unwrap(), "Dracula");
        let dracula = find_in(&themes, "Dracula").unwrap();
        assert!(dracula.custom);
        assert_eq!(dracula.colors.background, 0x101010);
        let all = all_in(&themes);
        assert_eq!(
            all.iter().filter(|theme| theme.name == "Dracula").count(),
            1
        );
        assert!(all[0].custom, "custom themes come first");
    }

    #[test]
    fn interface_colors_come_from_the_theme() {
        let colors = parse_ghostty(DRACULA).unwrap();
        let palette = interface_palette(&colors);
        assert!(palette.dark);
        assert_eq!(palette.surface, 0x282a36);
        assert_eq!(palette.on_surface, 0xf8f8f2);
        assert_eq!(palette.primary, 0xbd93f9);
        let light = parse_ghostty("background = #fafafa\nforeground = #202020\n").unwrap();
        assert!(!interface_palette(&light).dark);
    }
}
