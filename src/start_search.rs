use std::{path::PathBuf, sync::OnceLock};
use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;

pub struct WindowsItem {
    pub name: &'static str,
    pub aliases: &'static str,
    pub target: &'static str,
}

impl WindowsItem {
    pub fn category(&self) -> &'static str {
        if self.target.starts_with("ms-settings:") {
            "Ayarlar"
        } else {
            "Windows aracı"
        }
    }

    pub fn command(&self) -> Option<String> {
        if self.target.starts_with("ms-settings:") {
            return Some(self.target.to_owned());
        }
        let mut buffer = [0u16; 260];
        let len = unsafe { GetSystemDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
        if len == 0 || len >= buffer.len() {
            return None;
        }
        let path = PathBuf::from(String::from_utf16_lossy(&buffer[..len])).join(self.target);
        path.is_file().then(|| path.to_string_lossy().into_owned())
    }
}

pub fn windows_items() -> &'static [&'static WindowsItem] {
    static AVAILABLE: OnceLock<Vec<&WindowsItem>> = OnceLock::new();
    AVAILABLE.get_or_init(|| {
        WINDOWS
            .iter()
            .filter(|item| item.command().is_some())
            .collect()
    })
}

// Settings pages use Microsoft's ms-settings URIs. System tools resolve from the Windows system directory.
static WINDOWS: &[WindowsItem] = &[
    WindowsItem { name: "Aygıt Yöneticisi", aliases: "device manager|devmgmt.msc|sürücü yöneticisi|donanım yöneticisi", target: "devmgmt.msc" },
    WindowsItem { name: "Yüklü uygulamalar", aliases: "program ekle veya kaldır|program ekle ya da kaldır|program kaldır|uygulama kaldır|uygulama ve özellikler|add or remove programs|installed apps|apps and features|uninstall", target: "ms-settings:appsfeatures" },
    WindowsItem { name: "Programlar ve Özellikler", aliases: "programs and features|appwiz.cpl|klasik program kaldır", target: "appwiz.cpl" },
    WindowsItem { name: "Görev Yöneticisi", aliases: "task manager|taskmgr.exe|işlemler", target: "taskmgr.exe" },
    WindowsItem { name: "Disk Yönetimi", aliases: "disk management|diskmgmt.msc|disk bölümleri", target: "diskmgmt.msc" },
    WindowsItem { name: "Denetim Masası", aliases: "control panel|control.exe", target: "control.exe" },
    WindowsItem { name: "Hizmetler", aliases: "services|services.msc|servisler", target: "services.msc" },
    WindowsItem { name: "Olay Görüntüleyicisi", aliases: "event viewer|eventvwr.msc|windows günlükleri", target: "eventvwr.msc" },
    WindowsItem { name: "Görev Zamanlayıcı", aliases: "task scheduler|taskschd.msc|zamanlanmış görevler", target: "taskschd.msc" },
    WindowsItem { name: "Bilgisayar Yönetimi", aliases: "computer management|compmgmt.msc", target: "compmgmt.msc" },
    WindowsItem { name: "Sistem Bilgisi", aliases: "system information|msinfo32.exe|bios|uefi", target: "msinfo32.exe" },
    WindowsItem { name: "Ağ Bağlantıları", aliases: "network connections|ncpa.cpl|ağ bağdaştırıcısı|ethernet bağdaştırıcısı", target: "ncpa.cpl" },
    WindowsItem { name: "Ekran ayarları", aliases: "display settings|monitör|çözünürlük|ekran ölçekleme|parlaklık", target: "ms-settings:display" },
    WindowsItem { name: "Ses ayarları", aliases: "sound settings|mikrofon|hoparlör|ses çıkışı", target: "ms-settings:sound" },
    WindowsItem { name: "Ses düzeyi karıştırıcısı", aliases: "volume mixer|uygulama sesi|ses mikseri", target: "ms-settings:apps-volume" },
    WindowsItem { name: "Ağ ve İnternet", aliases: "network and internet|bağlantı durumu|internet ayarları", target: "ms-settings:network-status" },
    WindowsItem { name: "Wi-Fi ayarları", aliases: "wifi|wireless|kablosuz ağ", target: "ms-settings:network-wifi" },
    WindowsItem { name: "Uçak modu", aliases: "airplane mode|flight mode", target: "ms-settings:network-airplanemode" },
    WindowsItem { name: "Bluetooth ve cihazlar", aliases: "bluetooth settings|eşleştirme|aygıt ekle", target: "ms-settings:bluetooth" },
    WindowsItem { name: "Yazıcılar ve tarayıcılar", aliases: "printers and scanners|yazıcı ekle", target: "ms-settings:printers" },
    WindowsItem { name: "Varsayılan uygulamalar", aliases: "default apps|dosya ilişkilendirme|varsayılan tarayıcı", target: "ms-settings:defaultapps" },
    WindowsItem { name: "Başlangıç uygulamaları", aliases: "startup apps|otomatik açılan programlar", target: "ms-settings:startupapps" },
    WindowsItem { name: "Windows Update", aliases: "güncelleştirmeler|güncelleme|windows güncellemesi", target: "ms-settings:windowsupdate" },
    WindowsItem { name: "Windows Güvenliği", aliases: "windows security|defender|antivirüs", target: "ms-settings:windowsdefender" },
    WindowsItem { name: "Depolama", aliases: "storage settings|disk alanı|depolama ayarları", target: "ms-settings:storagesense" },
    WindowsItem { name: "İsteğe bağlı özellikler", aliases: "optional features|windows özellikleri|özellik ekle", target: "ms-settings:optionalfeatures" },
    WindowsItem { name: "Tarih ve saat", aliases: "date and time|saat dilimi|saat ayarları", target: "ms-settings:dateandtime" },
];

fn normalize(text: &str) -> String {
    let folded = super::search_edit::fold_search(text);
    let text: String = folded
        .chars()
        .filter(|ch| !matches!(*ch, '\u{300}'..='\u{36f}'))
        .map(|ch| match ch {
            'ç' => 'c',
            'ğ' => 'g',
            'ö' => 'o',
            'ş' => 's',
            'ü' => 'u',
            ch if ch.is_alphanumeric() => ch,
            _ => ' ',
        })
        .collect();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub struct Query {
    text: String,
}

impl Query {
    pub fn new(input: &str) -> Option<Self> {
        let text = normalize(input);
        (!text.is_empty()).then_some(Self { text })
    }

    pub fn score(&self, name: &str, aliases: &str) -> Option<u8> {
        let name = self.score_term(&normalize(name));
        let alias = aliases
            .split('|')
            .filter(|alias| !alias.is_empty())
            .filter_map(|alias| self.score_term(&normalize(alias)))
            .map(|score| score - 1)
            .max();
        name.max(alias)
    }

    fn score_term(&self, term: &str) -> Option<u8> {
        if term == self.text {
            Some(8)
        } else if term.starts_with(&self.text) {
            Some(6)
        } else if term.contains(&self.text) {
            Some(4)
        } else if self
            .text
            .split_whitespace()
            .all(|word| term.split_whitespace().any(|part| part.starts_with(word)))
        {
            Some(2)
        } else {
            None
        }
    }
}

pub fn files_target(query: &str) -> String {
    format!(
        "search-ms:query={}",
        super::search_edit::encode_query_value(query)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turkish_english_and_keyboard_spellings_find_the_same_windows_tools() {
        for (text, target) in [
            ("aygit yoneticisi", "devmgmt.msc"),
            ("Device Manager", "devmgmt.msc"),
            ("yönetici aygıt", "devmgmt.msc"),
            ("program ekle ya da kaldir", "ms-settings:appsfeatures"),
            ("add or remove programs", "ms-settings:appsfeatures"),
            ("appwiz.cpl", "appwiz.cpl"),
        ] {
            let query = Query::new(text).unwrap();
            let best = WINDOWS
                .iter()
                .filter_map(|item| Some((query.score(item.name, item.aliases)?, item.target)))
                .max_by_key(|(score, _)| *score)
                .unwrap();
            assert_eq!(best.1, target, "{text}");
        }
    }

    #[test]
    fn file_search_keeps_user_text_in_one_uri_parameter() {
        assert_eq!(
            files_target("İş & subquery=C:\\test"),
            "search-ms:query=%C4%B0%C5%9F%20%26%20subquery%3DC%3A%5Ctest"
        );
    }
}
