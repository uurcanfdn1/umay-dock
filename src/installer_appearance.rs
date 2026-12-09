use super::*;

#[derive(Deserialize, PartialEq)]
struct Appearance {
    follow_windows: bool,
    top_color: u32,
    dock_color: u32,
    accent: u32,
    compact_scale: f32,
    expanded_scale: f32,
    #[serde(default)]
    desktop: Option<Desktop>,
}

#[derive(Clone, Deserialize, PartialEq)]
struct Desktop {
    light: bool,
    dock_always_visible: bool,
    dock_preview: bool,
    icon_size: f32,
    dock_glass: bool,
    dock_frosted: bool,
    top_always_visible: bool,
    bar_height: f32,
    top_glass: bool,
    top_frosted: bool,
    wallpaper: u8,
    custom_wallpaper: Option<PathBuf>,
}

impl Desktop {
    fn apply(&self, config: &mut Config) -> bool {
        let theme = if self.light {
            settings::WindowTheme::Light
        } else {
            settings::WindowTheme::Dark
        };
        let mut changed = config.settings_theme != theme;
        config.settings_theme = theme;
        macro_rules! update {
            ($field:ident, $value:expr) => {{
                let value = $value;
                changed |= config.$field != value;
                config.$field = value;
            }};
        }
        update!(dock_always_visible, self.dock_always_visible);
        update!(dock_preview, self.dock_preview);
        update!(icon_size, self.icon_size.clamp(24., 64.));
        update!(dock_glass, self.dock_glass);
        update!(dock_frosted, self.dock_frosted);
        update!(top_always_visible, self.top_always_visible);
        update!(bar_height, self.bar_height.clamp(24., 48.));
        update!(top_glass, self.top_glass);
        update!(top_frosted, self.top_frosted);
        changed
    }

    fn apply_windows(&self, config: &mut Config) -> Result<(), String> {
        theme::set_windows_color_mode(self.light)?;
        let path = match &self.custom_wallpaper {
            Some(path) => settings::custom_desktop_wallpaper(path)?,
            None => settings::built_in_desktop_wallpaper(self.wallpaper.into())?,
        };
        settings::set_windows_desktop_wallpaper(&path)?;
        config.settings_wallpaper = if self.custom_wallpaper.is_some() {
            6
        } else {
            self.wallpaper
        };
        config.settings_wallpaper_custom = self
            .custom_wallpaper
            .as_ref()
            .map(|path| path.to_string_lossy().into_owned());
        config.settings_wallpaper_applied = true;
        config.settings_wallpaper_gallery_version = 1;
        Ok(())
    }
}

impl Appearance {
    fn from_config(config: &Config) -> Self {
        Self {
            follow_windows: config.follow_windows,
            top_color: config.top_color,
            dock_color: config.dock_color,
            accent: config.accent,
            compact_scale: config.compact_scale,
            expanded_scale: config.expanded_scale,
            desktop: None,
        }
    }

    fn apply(self, config: &mut Config) -> bool {
        let appearance = Self {
            compact_scale: self.compact_scale.clamp(0.7, 1.5),
            expanded_scale: self.expanded_scale.clamp(0.7, 1.5),
            ..self
        };
        let desktop_changed = appearance
            .desktop
            .as_ref()
            .is_some_and(|desktop| desktop.apply(config));
        let appearance = Self {
            desktop: None,
            ..appearance
        };
        if appearance == Self::from_config(config) {
            return desktop_changed;
        }
        config.follow_windows = appearance.follow_windows;
        config.top_color = appearance.top_color;
        config.dock_color = appearance.dock_color;
        config.accent = appearance.accent;
        config.compact_scale = appearance.compact_scale;
        config.expanded_scale = appearance.expanded_scale;
        true
    }
}

pub(super) struct Preview {
    folder: PathBuf,
    last_desktop: std::cell::RefCell<Option<Desktop>>,
}

impl Preview {
    pub(super) fn start(config: &mut Config) -> Option<Self> {
        let exe = std::env::current_exe().ok()?;
        let preview = Self {
            folder: exe.parent()?.parent()?.to_owned(),
            last_desktop: std::cell::RefCell::new(None),
        };
        preview.load()?.apply(config);
        Some(preview)
    }

    pub(super) fn mark_ready(&self) {
        let _ = std::fs::write(
            self.folder.join("dock-preview-ready.txt"),
            std::process::id().to_string(),
        );
    }

    pub(super) fn mark_approval_result(&self, started: bool) {
        let result = format!(
            "{} {}",
            std::process::id(),
            if started { "started" } else { "cancelled" }
        );
        let _ = std::fs::write(self.folder.join("dock-preview-approval.txt"), result);
    }

    fn load(&self) -> Option<Appearance> {
        let bytes = std::fs::read(self.folder.join("dock-defaults.json")).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    pub(super) fn sync(&self, config: &mut Config) -> (bool, bool) {
        let Some(appearance) = self.load() else {
            return (false, false);
        };
        let desktop = appearance.desktop.clone();
        let changed = appearance.apply(config);
        let finishing = self.folder.join("umay-dock-ready.txt").is_file()
            || self.folder.join("kenar-ready.txt").is_file();
        if let Some(desktop) = desktop {
            let mut last = self.last_desktop.borrow_mut();
            let unchanged = last.as_ref().is_some_and(|previous| {
                previous.light == desktop.light
                    && previous.wallpaper == desktop.wallpaper
                    && previous.custom_wallpaper == desktop.custom_wallpaper
            });
            let error_log = self.folder.join("dock-sync-error.txt");
            if !unchanged || (finishing && error_log.exists()) {
                match desktop.apply_windows(config) {
                    Ok(()) => {
                        let _ = std::fs::remove_file(error_log);
                    }
                    Err(error) => {
                        let _ = std::fs::write(error_log, error);
                    }
                }
                *last = Some(desktop);
            }
        }
        let complete = finishing && config.save();
        (changed, complete)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_setup_applies_appearance_without_replacing_personal_settings() {
        let mut config = Config {
            note_text: "My note".into(),
            ..Config::default()
        };
        let mut appearance = Appearance::from_config(&config);
        appearance.compact_scale = 1.25;
        appearance.top_color = 0xff142e45;
        assert!(appearance.apply(&mut config));
        assert_eq!(config.compact_scale, 1.25);
        assert_eq!(config.top_color, 0xff142e45);
        assert_eq!(config.note_text, "My note");
        assert!(!Appearance::from_config(&config).apply(&mut config));
    }
}
