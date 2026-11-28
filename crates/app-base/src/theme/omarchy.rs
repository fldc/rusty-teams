use std::path::{Path, PathBuf};
use std::sync::RwLock;

use serde::Deserialize;

use super::schemes::RUSTY_TEAMS;
use super::{Palette, Shade};

static PALETTE: RwLock<Option<Palette>> = RwLock::new(None);

pub fn palette() -> Option<Palette> {
    *PALETTE.read().unwrap()
}

pub fn shade() -> Option<Shade> {
    palette().map(|palette| palette.shade)
}

pub fn update(palette: Palette) -> bool {
    let mut current = PALETTE.write().unwrap();
    if *current == Some(palette) {
        return false;
    }
    *current = Some(palette);
    true
}

pub fn read() -> Option<Palette> {
    parse(&read_text(directories::BaseDirs::new()?.home_dir())?)
}

pub struct PaletteReader {
    home: PathBuf,
    previous: Option<String>,
}

impl PaletteReader {
    pub fn new() -> Option<Self> {
        Some(Self::for_home(
            directories::BaseDirs::new()?.home_dir().to_owned(),
        ))
    }

    fn for_home(home: PathBuf) -> Self {
        Self {
            home,
            previous: None,
        }
    }

    pub fn poll(&mut self) -> Option<Palette> {
        // Omarchy replaces the theme directory, so reopen the path rather than holding an fd.
        let text = read_text(&self.home)?;
        if self.previous.as_ref() == Some(&text) {
            return None;
        }
        parse(self.previous.insert(text))
    }
}

fn read_text(home: &Path) -> Option<String> {
    let current = home.join(".local/state/omarchy/current/theme/colors.toml");
    match std::fs::read_to_string(current) {
        Ok(text) => Some(text),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            std::fs::read_to_string(home.join(".config/omarchy/current/theme/colors.toml")).ok()
        }
        Err(_) => None,
    }
}

#[derive(Deserialize)]
struct Colors {
    mode: Option<String>,
    background: Option<String>,
    bg: Option<String>,
    dark_background: Option<String>,
    dark_bg: Option<String>,
    foreground: Option<String>,
    fg: Option<String>,
    accent: Option<String>,
    blue: Option<String>,
    color4: Option<String>,
    muted: Option<String>,
    selection: Option<String>,
    lighter_background: Option<String>,
    lighter_bg: Option<String>,
    red: Option<String>,
    green: Option<String>,
    yellow: Option<String>,
    magenta: Option<String>,
    cyan: Option<String>,
}

fn parse(text: &str) -> Option<Palette> {
    let colors: Colors = toml::from_str(text).ok()?;
    let background = pick([&colors.background, &colors.bg])?;
    let foreground = pick([&colors.foreground, &colors.fg])?;
    let shade = match colors.mode.as_deref() {
        Some("dark") => Shade::Dark,
        Some("light") => Shade::Light,
        _ if luminance(background) > luminance(foreground) => Shade::Light,
        _ => Shade::Dark,
    };
    let base = RUSTY_TEAMS.palette(shade);
    let accent = pick([&colors.accent, &colors.blue, &colors.color4]).unwrap_or(base.accent);
    let neutral = |strength| mix(background, foreground, strength);
    let tint = |strength| mix(background, accent, strength);
    let raised = pick([&colors.lighter_background, &colors.lighter_bg])
        .filter(|color| {
            contrast(background, *color) > 1.02
                && contrast(foreground, *color) >= 4.5
                && (!shade.is_dark() || luminance(*color) > luminance(background))
        })
        .unwrap_or_else(|| neutral(0.06));
    let (window, surface, surface_raised, popup, bubble_own, bubble_other) = if shade.is_dark() {
        let window = pick([&colors.dark_background, &colors.dark_bg])
            .filter(|color| luminance(*color) < luminance(background))
            .unwrap_or(background);
        (
            window,
            neutral(0.025),
            raised,
            raised,
            tint(0.11),
            neutral(0.06),
        )
    } else {
        (
            background,
            raised,
            mix(raised, foreground, 0.04),
            mix(raised, foreground, 0.06),
            tint(0.19),
            neutral(0.10),
        )
    };
    let text_grounds = [window, background, surface, popup, bubble_own, bubble_other];
    let text_color = |color, minimum| readable(color, &text_grounds, minimum);
    let foreground = text_color(foreground, 4.5);
    let accent_text = text_color(accent, 4.5);
    let muted = pick([&colors.muted]).unwrap_or_else(|| neutral(0.54));
    let red = pick([&colors.red]).unwrap_or(base.red);
    let green = pick([&colors.green]).unwrap_or(base.green);
    let amber = pick([&colors.yellow]).unwrap_or(base.amber);
    let magenta = pick([&colors.magenta]).unwrap_or(base.out_of_office);
    let cyan = pick([&colors.cyan]).unwrap_or(base.bot_avatar);
    let avatar_palette = [accent, red, green, amber, magenta, cyan];

    Some(Palette {
        background: window,
        foreground,
        accent,
        surface,
        conversation_surface: shade.is_dark().then_some(background),
        surface_raised,
        row_hover: mix(surface, foreground, 0.08),
        popup,
        popup_hover: mix(popup, foreground, 0.08),
        popup_nested: mix(popup, foreground, 0.10),
        popup_nested_hover: mix(popup, foreground, 0.16),
        reply_surface: neutral(0.08),
        border: mix(surface, muted, 0.30),
        border_strong: mix(surface, muted, 0.65),
        text_strong: foreground,
        text_soft: text_color(neutral(0.86), 4.5),
        text_muted: text_color(muted, 4.5),
        text_faint: text_color(neutral(0.60), 3.0),
        accent_text,
        accent_soft: text_color(mix(accent, foreground, 0.35), 4.5),
        accent_strong: mix(accent, foreground, 0.18),
        on_accent: readable(background, &[accent], 4.5),
        bubble_own,
        bubble_other,
        reaction_on_own: tint(if shade.is_dark() { 0.20 } else { 0.28 }),
        mention_background: tint(if shade.is_dark() { 0.10 } else { 0.14 }),
        mention_background_own: tint(if shade.is_dark() { 0.19 } else { 0.27 }),
        own_meta: text_color(neutral(0.70), 4.5),
        own_read: accent_text,
        drop_background: (accent << 8) | 0x26,
        selection: (pick([&colors.selection]).unwrap_or(accent) << 8) | 0x80,
        rule_own: tint(0.38),
        badge_muted: neutral(0.20),
        toast_mention: tint(0.12),
        green: text_color(green, 3.0),
        red: text_color(red, 3.0),
        red_soft: text_color(red, 4.5),
        red_tint: text_color(mix(red, foreground, 0.30), 4.5),
        amber: text_color(amber, 3.0),
        out_of_office: text_color(magenta, 3.0),
        avatar_palette,
        avatar_initials: Some(avatar_palette.map(|fill| readable(foreground, &[fill], 4.5))),
        ..*base
    })
}

fn pick<const N: usize>(values: [&Option<String>; N]) -> Option<u32> {
    values
        .into_iter()
        .filter_map(|value| value.as_deref())
        .find_map(rgb)
}

fn rgb(value: &str) -> Option<u32> {
    let value = value.trim();
    if let Some(hex) = value.strip_prefix('#') {
        return rgb_hex(hex);
    }
    if let Some(hex) = value.strip_prefix("0x").filter(|hex| hex.len() == 8) {
        if hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Some(u32::from_str_radix(hex, 16).ok()? & 0xffffff);
        }
        return None;
    }
    let (function, body) = value.split_once('(')?;
    if !function.eq_ignore_ascii_case("rgb") && !function.eq_ignore_ascii_case("rgba") {
        return None;
    }
    let body = body.strip_suffix(')')?;
    if !body.contains(',') {
        return rgb_hex(body);
    }
    let mut parts = body.split(',').map(str::trim);
    let mut color = 0;
    for _ in 0..3 {
        let component = parts.next()?;
        if component.is_empty() || !component.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        let channel = component.parse::<u32>().unwrap_or(u32::MAX).min(255);
        color = (color << 8) | channel;
    }
    if let Some(alpha) = parts.next() {
        if !alpha
            .bytes()
            .all(|byte| byte.is_ascii_digit() || byte == b'.')
            || !alpha.parse::<f32>().ok()?.is_finite()
        {
            return None;
        }
    }
    parts.next().is_none().then_some(color)
}

fn rgb_hex(hex: &str) -> Option<u32> {
    if !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    match hex.len() {
        6 => u32::from_str_radix(hex, 16).ok(),
        8 => Some(u32::from_str_radix(hex, 16).ok()? >> 8),
        _ => None,
    }
}

fn channel(color: u32, shift: u32) -> f64 {
    f64::from((color >> shift) & 0xff)
}

fn mix(first: u32, second: u32, weight: f64) -> u32 {
    [16, 8, 0].into_iter().fold(0, |color, shift| {
        let value = (channel(first, shift) * (1. - weight) + channel(second, shift) * weight)
            .round() as u32;
        color | (value << shift)
    })
}

fn luminance(color: u32) -> f64 {
    let linear = |shift| {
        let value = channel(color, shift) / 255.;
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(16) + 0.7152 * linear(8) + 0.0722 * linear(0)
}

fn contrast(first: u32, second: u32) -> f64 {
    let (first, second) = (luminance(first), luminance(second));
    (first.max(second) + 0.05) / (first.min(second) + 0.05)
}

fn readable(color: u32, backgrounds: &[u32], target: f64) -> u32 {
    let worst = |color| {
        backgrounds
            .iter()
            .map(|bg| contrast(color, *bg))
            .fold(f64::INFINITY, f64::min)
    };
    if worst(color) >= target {
        return color;
    }
    let endpoint = if worst(0xffffff) > worst(0) {
        0xffffff
    } else {
        0
    };
    (1..=16)
        .map(|step| mix(color, endpoint, f64::from(step) / 16.))
        .find(|candidate| worst(*candidate) >= target)
        .unwrap_or(endpoint)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_dark_and_light_palettes_and_keeps_text_readable() {
        let dark = parse(
            r##"
            mode = "dark"
            background = "#282828"
            dark_background = "#1e1e1e"
            foreground = "#d4be98"
            accent = "#7daea3"
            lighter_background = "#3c3836"
            muted = "#665c54"
        "##,
        )
        .unwrap();
        let light = parse(
            r##"
            bg = "#f1eee7"
            fg = "#303038"
            color4 = "rgb(91, 95, 199)"
        "##,
        )
        .unwrap();
        assert_eq!(dark.shade, Shade::Dark);
        assert_eq!(dark.background, 0x1e1e1e);
        assert_eq!(dark.conversation_surface, Some(0x282828));
        assert_eq!(dark.foreground, 0xd4be98);
        assert_eq!(dark.accent, 0x7daea3);
        assert_eq!(dark.surface_raised, 0x3c3836);
        assert_eq!(dark.popup, 0x3c3836);
        assert!(luminance(dark.bubble_own) < luminance(mix(0x282828, dark.accent, 0.19)));
        assert_eq!(light.shade, Shade::Light);
        assert_eq!(light.background, 0xf1eee7);
        assert_eq!(light.conversation_surface, None);
        assert_eq!(light.accent, 0x5b5fc7);
        for palette in [dark, light] {
            for surface in [
                palette.background,
                palette.conversation_surface.unwrap_or(palette.surface),
                palette.popup,
                palette.bubble_own,
                palette.bubble_other,
            ] {
                assert!(contrast(palette.foreground, surface) >= 4.5);
                assert!(contrast(palette.accent_text, surface) >= 4.5);
                assert!(contrast(palette.text_muted, surface) >= 4.5);
            }
            assert!(contrast(palette.on_accent, palette.accent) >= 4.5);
            for (fill, ink) in palette
                .avatar_palette
                .into_iter()
                .zip(palette.avatar_initials.unwrap())
            {
                assert!(contrast(fill, ink) >= 4.5);
            }
        }
    }

    #[test]
    fn handles_omarchy_hex_functions_and_bright_avatar_fills() {
        let palette = parse(
            r##"
            background = "rgb(2c2525)"
            dark_background = "0xff211b1b"
            foreground = "RGBA(e6d9dbff)"
            accent = "rgb(243, 141, 112)"
            red = "#fd6883"
            green = "#adda78"
            yellow = "#f9cc6c"
            magenta = "#a8a9eb"
            cyan = "#85dacc"
        "##,
        )
        .unwrap();
        assert_eq!(palette.conversation_surface, Some(0x2c2525));
        assert_eq!(palette.background, 0x211b1b);
        assert_eq!(palette.foreground, 0xe6d9db);
        assert_eq!(palette.avatar_palette[3], 0xf9cc6c);
        for (fill, ink) in palette
            .avatar_palette
            .into_iter()
            .zip(palette.avatar_initials.unwrap())
        {
            assert!(contrast(fill, ink) >= 4.5);
        }
        assert_eq!(rgb("RGB(18, 900, 52)"), Some(0x12ff34));
    }

    #[test]
    fn missing_or_invalid_palette_is_ignored() {
        assert!(parse("background = \"invalid\"").is_none());
        assert!(parse("not TOML").is_none());
        assert_eq!(rgb("#12ff3488"), Some(0x12ff34));
        assert_eq!(rgb("0xff12ff34"), Some(0x12ff34));
        assert_eq!(rgb("rgba(18, 255, 52, 0.5)"), Some(0x12ff34));
    }

    #[test]
    fn reads_palette_after_atomic_replacement_and_supports_legacy_path() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();
        let current = home.join(".local/state/omarchy/current/theme");
        let legacy = home.join(".config/omarchy/current/theme");
        std::fs::create_dir_all(&current).unwrap();
        std::fs::create_dir_all(&legacy).unwrap();
        let dark = "background = '#202020'\nforeground = '#ffffff'";
        let light = "background = '#ffffff'\nforeground = '#202020'";
        std::fs::write(legacy.join("colors.toml"), light).unwrap();
        let mut reader = PaletteReader::for_home(home.to_owned());
        assert_eq!(reader.poll().unwrap().shade, Shade::Light);
        assert!(reader.poll().is_none());
        std::fs::write(current.join("colors.toml"), dark).unwrap();
        assert_eq!(reader.poll().unwrap().shade, Shade::Dark);
        let replace = |text| {
            std::fs::write(current.join("next.toml"), text).unwrap();
            std::fs::rename(current.join("next.toml"), current.join("colors.toml")).unwrap();
        };
        replace("invalid TOML");
        assert!(reader.poll().is_none());
        assert_eq!(reader.previous.as_deref(), Some("invalid TOML"));
        replace(light);
        assert_eq!(reader.poll().unwrap().shade, Shade::Light);
        assert!(reader.poll().is_none());
    }
}
