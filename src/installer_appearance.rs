use super::*;

#[derive(Deserialize, PartialEq)]
struct Appearance {
    follow_windows: bool,
    top_color: u32,
    dock_color: u32,
    accent: u32,
    compact_scale: f32,
    expanded_scale: f32,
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
        }
    }

    fn apply(self, config: &mut Config) -> bool {
        let appearance = Self {
            compact_scale: self.compact_scale.clamp(0.7, 1.5),
            expanded_scale: self.expanded_scale.clamp(0.7, 1.5),
            ..self
        };
        if appearance == Self::from_config(config) {
            return false;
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

pub(super) struct Preview(PathBuf);

impl Preview {
    pub(super) fn start(config: &mut Config) -> Option<Self> {
        let exe = std::env::current_exe().ok()?;
        let preview = Self(exe.parent()?.parent()?.to_owned());
        preview.load()?.apply(config);
        Some(preview)
    }

    fn load(&self) -> Option<Appearance> {
        let bytes = std::fs::read(self.0.join("dock-defaults.json")).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    pub(super) fn sync(&self, config: &mut Config) -> (bool, bool) {
        let Some(appearance) = self.load() else {
            return (false, false);
        };
        let changed = appearance.apply(config);
        let complete = self.0.join("kenar-ready.txt").is_file() && config.save();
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
