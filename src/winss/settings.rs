use global_hotkey_06::hotkey::{Code, HotKey, Modifiers};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct Settings {
    pub save_dir: PathBuf,
    pub full_mod: String,
    pub full_key: String,
    pub area_mod: String,
    pub area_key: String,
    pub auto_start: bool,
    pub auto_save: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            save_dir: dirs::picture_dir()
                .unwrap_or_else(|| PathBuf::from("."))
                .join("EkranGoruntuleri"),
            full_mod: "Ctrl+Shift".into(),
            full_key: "S".into(),
            area_mod: "Yok".into(),
            area_key: "PrintScreen".into(),
            auto_start: false,
            auto_save: false,
        }
    }
}

impl Settings {
    pub fn load() -> Self {
        config_path()
            .and_then(|path| fs::read(path).ok())
            .and_then(|data| serde_json::from_slice(&data).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> Result<(), String> {
        let path = config_path().ok_or("Ayar klasörü bulunamadı.")?;
        fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
        let contents = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
        let temporary = path.with_extension("tmp");
        fs::write(&temporary, contents).map_err(|e| e.to_string())?;
        fs::rename(temporary, path).map_err(|e| e.to_string())
    }
}

fn config_path() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("win_ss_gui").join("config.json"))
}

pub fn hotkey(modifiers: &str, key: &str) -> Option<HotKey> {
    let modifiers = match modifiers {
        "Win+Shift" if key == "S" => Modifiers::SUPER | Modifiers::SHIFT,
        "Ctrl+Shift" => Modifiers::CONTROL | Modifiers::SHIFT,
        "Ctrl+Alt" => Modifiers::CONTROL | Modifiers::ALT,
        "Alt+Shift" => Modifiers::ALT | Modifiers::SHIFT,
        "Ctrl" => Modifiers::CONTROL,
        "Alt" => Modifiers::ALT,
        "Yok" => Modifiers::empty(),
        _ => return None,
    };
    let code = match key {
        "A" => Code::KeyA,
        "S" => Code::KeyS,
        "D" => Code::KeyD,
        "P" => Code::KeyP,
        "F8" => Code::F8,
        "F9" => Code::F9,
        "F10" => Code::F10,
        "F11" => Code::F11,
        "PrintScreen" => Code::PrintScreen,
        _ => return None,
    };
    if modifiers.is_empty() && matches!(code, Code::KeyA | Code::KeyS | Code::KeyD | Code::KeyP) {
        return None;
    }
    Some(HotKey::new(Some(modifiers), code))
}

pub fn is_snipping_shortcut(key: HotKey) -> bool {
    key.matches(Modifiers::SUPER | Modifiers::SHIFT, Code::KeyS)
}

pub fn output_dir_label(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

pub fn hotkey_label(hotkey: HotKey) -> String {
    let mut parts = Vec::new();
    for (flag, name) in [
        (Modifiers::SUPER, "Win"),
        (Modifiers::CONTROL, "Ctrl"),
        (Modifiers::ALT, "Alt"),
        (Modifiers::SHIFT, "Shift"),
    ] {
        if hotkey.mods.contains(flag) {
            parts.push(name);
        }
    }
    let key = hotkey.key.to_string();
    parts.push(if key == "PrintScreen" {
        "PrtSc"
    } else {
        key.strip_prefix("Key").unwrap_or(&key)
    });
    parts.join(" + ")
}
