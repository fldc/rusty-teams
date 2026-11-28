use std::time::Duration;

use gpui_kit::*;
use store::Store;

use crate::appearance::{self, AppIcon, AppearanceSettings, SystemTheme, ThemeChoice};
use crate::theme::{self, ColorScheme, Palette, Shade, omarchy};
use crate::zoom;

#[derive(Default)]
pub struct ActiveAppearance {
    settings: AppearanceSettings,
    system: SystemTheme,
    omarchy_watcher: Option<Task<()>>,
}

impl Global for ActiveAppearance {}

pub fn system_theme(appearance: WindowAppearance) -> SystemTheme {
    SystemTheme {
        dark: matches!(
            appearance,
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        ),
        high_contrast: appearance::system_high_contrast(),
    }
}

pub fn install(store: &Store, cx: &mut App) {
    let settings = appearance::load(store);
    let system = system_theme(cx.window_appearance());
    cx.set_global(ActiveAppearance {
        settings,
        system,
        omarchy_watcher: None,
    });
    sync_omarchy_watcher(cx);
    theme::set_active_scheme(settings.color_scheme.id);
    theme::set_active_shade(effective_shade(settings, system));
    zoom::set_factor(settings.zoom);
}

fn follows_omarchy(settings: AppearanceSettings) -> bool {
    settings.color_scheme.id == theme::OMARCHY.id && settings.theme != ThemeChoice::HighContrast
}

fn effective_shade(settings: AppearanceSettings, system: SystemTheme) -> Shade {
    if follows_omarchy(settings)
        && let Some(shade) = omarchy::shade()
    {
        return shade;
    }
    settings.theme.shade(system)
}

fn sync_omarchy_watcher(cx: &mut App) -> bool {
    if !follows_omarchy(current(cx)) {
        // Dropping the task cancels it, including a poll that has not reached the UI yet.
        cx.global_mut::<ActiveAppearance>().omarchy_watcher = None;
        return false;
    }
    if cx.global::<ActiveAppearance>().omarchy_watcher.is_some() {
        return false;
    }
    let Some(mut reader) = omarchy::PaletteReader::new() else {
        return false;
    };
    let changed = reader.poll().is_some_and(omarchy::update);
    let watcher = cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(Duration::from_secs(1)).await;
            let (next_reader, palette) = cx
                .background_executor()
                .spawn(async move {
                    let palette = reader.poll();
                    (reader, palette)
                })
                .await;
            reader = next_reader;
            if let Some(palette) = palette {
                cx.update(|cx| refresh_omarchy(palette, cx));
            }
        }
    });
    cx.global_mut::<ActiveAppearance>().omarchy_watcher = Some(watcher);
    changed
}

fn refresh_omarchy(palette: Palette, cx: &mut App) {
    if follows_omarchy(current(cx)) && omarchy::update(palette) {
        // A dark-to-dark (or light-to-light) switch still changes the GPUI colors.
        restyle(cx, true);
    }
}

pub fn current(cx: &App) -> AppearanceSettings {
    cx.try_global::<ActiveAppearance>()
        .map(|active| active.settings)
        .unwrap_or_default()
}

fn system(cx: &App) -> SystemTheme {
    cx.try_global::<ActiveAppearance>()
        .map(|active| active.system)
        .unwrap_or_default()
}

fn store_settings(settings: AppearanceSettings, store: &Store, cx: &mut App) {
    appearance::save(store, &settings);
    if !cx.has_global::<ActiveAppearance>() {
        cx.set_global(ActiveAppearance::default());
    }
    cx.global_mut::<ActiveAppearance>().settings = settings;
}

fn restyle(cx: &mut App, force: bool) {
    let active = cx.global::<ActiveAppearance>();
    let shade = effective_shade(active.settings, active.system);
    let scheme = active.settings.color_scheme.id;
    if force || theme::scheme().id != scheme || theme::shade() != shade {
        theme::set_active_scheme(scheme);
        theme::set_active_shade(shade);
        theme::apply(cx);
    }
    cx.refresh_windows();
}

pub fn set_color_scheme(scheme: &'static ColorScheme, store: &Store, cx: &mut App) {
    let settings = AppearanceSettings {
        color_scheme: scheme,
        ..current(cx)
    };
    store_settings(settings, store, cx);
    let updated = sync_omarchy_watcher(cx);
    restyle(cx, updated);
}

pub fn set_theme(choice: ThemeChoice, store: &Store, cx: &mut App) {
    let settings = AppearanceSettings {
        theme: choice,
        ..current(cx)
    };
    store_settings(settings, store, cx);
    let updated = sync_omarchy_watcher(cx);
    restyle(cx, updated);
}

pub fn system_appearance_changed(appearance: WindowAppearance, cx: &mut App) {
    let system = system_theme(appearance);
    if cx.try_global::<ActiveAppearance>().is_none() || self::system(cx) == system {
        return;
    }
    cx.global_mut::<ActiveAppearance>().system = system;
    restyle(cx, false);
}

pub fn set_app_icon(icon: AppIcon, store: &Store, cx: &mut App) {
    let settings = AppearanceSettings {
        app_icon: icon,
        ..current(cx)
    };
    store_settings(settings, store, cx);
    cx.refresh_windows();
}

pub fn set_zoom(zoom: f32, store: &Store, cx: &mut App) -> bool {
    let current = current(cx);
    if (current.zoom - zoom).abs() < f32::EPSILON {
        return false;
    }
    let settings = AppearanceSettings { zoom, ..current };
    store_settings(settings, store, cx);
    zoom::set_factor(zoom);
    cx.refresh_windows();
    true
}

#[cfg(test)]
mod tests {
    use std::sync::{Mutex, MutexGuard};

    use gpui_kit::{TestAppContext, WindowAppearance};
    use store::Store;

    use super::{
        ActiveAppearance, current, install, refresh_omarchy, set_app_icon, set_color_scheme,
        set_theme, set_zoom, system_appearance_changed,
    };
    use crate::appearance::{self, AppIcon, AppearanceSettings, ThemeChoice};
    use crate::theme::{self, Shade};

    /// The active scheme and shade are process-wide (`theme::set_active_scheme` and
    /// friends), and every test here writes and reads them end to end. The harness
    /// runs tests in parallel threads, so without this lock a sibling `install()`
    /// resets the scheme to the default between one test's write and its assertion.
    static THEME_STATE: Mutex<()> = Mutex::new(());

    fn theme_state() -> MutexGuard<'static, ()> {
        THEME_STATE
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    #[gpui_kit::test]
    fn switching_saves_and_applies_live(cx: &mut TestAppContext) {
        let _theme_state = theme_state();
        let store = Store::open_in_memory().expect("in-memory store");
        cx.update(|cx| {
            gpui_kit::init(cx);
            install(&store, cx);
            theme::set_thread_scheme(None);
            theme::set_thread_shade(None);
            assert_eq!(current(cx), AppearanceSettings::default());
            let teams = theme::scheme_by_id("teams").expect("teams scheme");
            set_color_scheme(teams, &store, cx);
            set_app_icon(AppIcon::MicrosoftTeams, &store, cx);
            assert_eq!(theme::scheme().id, "teams");
            assert_eq!(theme::accent(), theme::color(teams.dark.accent));
            assert_eq!(appearance::load(&store), current(cx));
            assert_eq!(current(cx).app_icon, AppIcon::MicrosoftTeams);
            set_theme(ThemeChoice::Light, &store, cx);
            assert_eq!(theme::shade(), Shade::Light);
            assert_eq!(theme::background(), theme::color(teams.light.background));
            assert_eq!(appearance::load(&store).theme, ThemeChoice::Light);
            set_color_scheme(theme::default_scheme(), &store, cx);
            set_theme(ThemeChoice::Dark, &store, cx);
            assert_eq!(theme::scheme().id, "rusty-teams");
            assert_eq!(theme::shade(), Shade::Dark);
        });
    }

    #[gpui_kit::test]
    fn follow_os_tracks_the_window_appearance_at_runtime(cx: &mut TestAppContext) {
        let _theme_state = theme_state();
        let store = Store::open_in_memory().expect("in-memory store");
        cx.update(|cx| {
            gpui_kit::init(cx);
            install(&store, cx);
            set_theme(ThemeChoice::FollowOperatingSystem, &store, cx);
            system_appearance_changed(WindowAppearance::Dark, cx);
            assert_eq!(theme::shade(), Shade::Dark);
            system_appearance_changed(WindowAppearance::Light, cx);
            assert_eq!(theme::shade(), Shade::Light);
            set_theme(ThemeChoice::Dark, &store, cx);
            system_appearance_changed(WindowAppearance::Light, cx);
            assert_eq!(theme::shade(), Shade::Dark);
        });
    }

    #[gpui_kit::test]
    fn omarchy_restyles_same_shade_switches_and_preserves_high_contrast(cx: &mut TestAppContext) {
        use gpui_kit::component::ActiveTheme as _;

        let _theme_state = theme_state();
        let store = Store::open_in_memory().expect("in-memory store");
        cx.update(|cx| {
            gpui_kit::init(cx);
            install(&store, cx);
            set_color_scheme(theme::scheme_by_id("omarchy").unwrap(), &store, cx);
            let mut palette = theme::OMARCHY.dark;
            for background in [0x282828, 0x1a1b26] {
                palette.background = background;
                refresh_omarchy(palette, cx);
                assert_eq!(cx.theme().background, theme::color(background));
                assert_eq!(theme::shade(), Shade::Dark);
            }
            refresh_omarchy(theme::OMARCHY.light, cx);
            assert_eq!(theme::shade(), Shade::Light);
            set_theme(ThemeChoice::HighContrast, &store, cx);
            refresh_omarchy(palette, cx);
            assert_eq!(theme::shade(), Shade::HighContrast);
            assert_eq!(theme::background_hex(), theme::HIGH_CONTRAST.background);
            assert_eq!(appearance::load(&store).color_scheme.id, "omarchy");
            set_color_scheme(theme::default_scheme(), &store, cx);
            set_theme(ThemeChoice::Dark, &store, cx);
        });
    }

    #[gpui_kit::test]
    fn omarchy_watcher_only_runs_while_following(cx: &mut TestAppContext) {
        let _theme_state = theme_state();
        let store = Store::open_in_memory().unwrap();
        cx.update(|cx| {
            gpui_kit::init(cx);
            install(&store, cx);
            let watching =
                |cx: &gpui_kit::App| cx.global::<ActiveAppearance>().omarchy_watcher.is_some();
            assert!(!watching(cx));
            set_color_scheme(&theme::OMARCHY, &store, cx);
            assert_eq!(watching(cx), theme::omarchy::PaletteReader::new().is_some());
            set_theme(ThemeChoice::HighContrast, &store, cx);
            assert!(!watching(cx));
            set_theme(ThemeChoice::Dark, &store, cx);
            assert_eq!(watching(cx), theme::omarchy::PaletteReader::new().is_some());
            set_color_scheme(theme::default_scheme(), &store, cx);
            assert!(!watching(cx));
        });
    }

    #[gpui_kit::test]
    fn zoom_is_saved_and_unchanged_steps_report_nothing(cx: &mut TestAppContext) {
        let _theme_state = theme_state();
        let store = Store::open_in_memory().expect("in-memory store");
        cx.update(|cx| {
            gpui_kit::init(cx);
            install(&store, cx);
            assert!(set_zoom(1.25, &store, cx));
            assert!(!set_zoom(1.25, &store, cx));
            assert_eq!(appearance::load(&store).zoom, 1.25);
            assert!(set_zoom(1., &store, cx));
        });
    }
}
