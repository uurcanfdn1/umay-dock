//! ChatGPT ve Gemini için Windows masaüstü öncelikli sorgu açıcı.
//! Tuşları yalnızca doğrulanmış uygulama/pencere ön plandayken gönderir.
use std::{
    env,
    path::PathBuf,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use uiautomation::{
    UIAutomation,
    inputs::Keyboard,
    types::{ControlType, TreeScope},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HWND, LPARAM},
    System::Threading::{
        OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    },
    UI::WindowsAndMessaging::{
        EnumWindows, GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId,
        IsWindowVisible, SW_RESTORE, SetForegroundWindow, ShowWindow,
    },
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Provider {
    ChatGpt,
    Gemini,
}

impl Provider {
    pub fn for_link(alias: &str, url: &str) -> Option<Self> {
        match alias.to_ascii_lowercase().as_str() {
            "gpt" if url.starts_with("https://chatgpt.com/") => Some(Self::ChatGpt),
            "gem" if url.starts_with("https://gemini.google.com/") => Some(Self::Gemini),
            _ => None,
        }
    }

    fn exe(self) -> &'static str {
        match self {
            Self::ChatGpt => "chatgpt.exe",
            Self::Gemini => "gemini.exe",
        }
    }

    fn site(self) -> &'static str {
        match self {
            Self::ChatGpt => "https://chatgpt.com/",
            Self::Gemini => "https://gemini.google.com/app",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::ChatGpt => "ChatGPT",
            Self::Gemini => "Gemini",
        }
    }
}

pub enum Outcome {
    SubmittedDesktop,
    SubmittedBrowser,
    ManualPaste,
}

/// MSIX ChatGPT uygulamasının StartApps kimliği sistemdeki kurulumdan okunur.
fn installed_chatgpt_id() -> Option<String> {
    let output = Command::new("powershell.exe")
        .args([
            "-NoProfile", "-NonInteractive", "-Command",
            "Get-StartApps | Where-Object { $_.Name -eq 'ChatGPT' -and $_.AppID -like '*!*' } | Select-Object -First 1 -ExpandProperty AppID",
        ])
        .stdin(Stdio::null()).output().ok()?;
    if !output.status.success() {
        return None;
    }
    let app_id = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if app_id.contains('!') && !app_id.contains(char::is_whitespace) {
        Some(app_id)
    } else {
        None
    }
}

fn gemini_exe_or_link() -> Option<PathBuf> {
    if let Some(root) = env::var_os("LOCALAPPDATA") {
        let exe = PathBuf::from(root).join(r"Google\Gemini\Gemini.exe");
        if exe.is_file() {
            return Some(exe);
        }
    }
    for var in ["APPDATA", "ProgramData"] {
        if let Some(root) = env::var_os(var) {
            let link =
                PathBuf::from(root).join(r"Microsoft\Windows\Start Menu\Programs\Gemini.lnk");
            if link.is_file() {
                return Some(link);
            }
        }
    }
    None
}

fn launch_desktop(provider: Provider) -> bool {
    match provider {
        Provider::ChatGpt => {
            // Explorer yalnızca MSIX app activation URI için kullanılır;
            // web araması ve dosya bağlantıları open::that ile çalışır.
            let Some(app_id) = installed_chatgpt_id() else {
                return false;
            };
            Command::new("explorer.exe")
                .arg(format!(r"shell:AppsFolder\{app_id}"))
                .stdin(Stdio::null())
                .spawn()
                .is_ok()
        }
        Provider::Gemini => {
            let Some(path) = gemini_exe_or_link() else {
                return false;
            };
            if path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("lnk"))
            {
                open::that(path).is_ok()
            } else {
                Command::new(path).stdin(Stdio::null()).spawn().is_ok()
            }
        }
    }
}

unsafe fn process_name(hwnd: HWND) -> Option<String> {
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(hwnd, &mut pid);
    }
    if pid == 0 {
        return None;
    }
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle.is_null() {
        return None;
    }
    let mut name = [0u16; 1024];
    let mut length = name.len() as u32;
    let ok = unsafe { QueryFullProcessImageNameW(handle, 0, name.as_mut_ptr(), &mut length) };
    unsafe {
        CloseHandle(handle);
    }
    if ok == 0 {
        return None;
    }
    let path = String::from_utf16_lossy(&name[..length as usize]);
    path.rsplit(['\\', '/']).next().map(str::to_lowercase)
}

fn window_title(hwnd: HWND) -> String {
    let mut text = [0u16; 256];
    let length = unsafe { GetWindowTextW(hwnd, text.as_mut_ptr(), text.len() as i32) };
    if length <= 0 {
        String::new()
    } else {
        String::from_utf16_lossy(&text[..length as usize])
    }
}

fn is_provider_window(hwnd: HWND, provider: Provider) -> bool {
    if hwnd.is_null() {
        return false;
    }
    // Hem exe adı hem de pencere başlığı kontrol edilir.
    let exe = unsafe { process_name(hwnd) };
    exe.as_deref() == Some(provider.exe())
        && window_title(hwnd)
            .to_ascii_lowercase()
            .contains(&provider.label().to_ascii_lowercase())
}

struct WindowSearch {
    provider: Provider,
    found: HWND,
}

unsafe extern "system" fn enum_provider_window(hwnd: HWND, lparam: LPARAM) -> i32 {
    if unsafe { IsWindowVisible(hwnd) } == 0 {
        return 1;
    }
    let state = unsafe { &mut *(lparam as *mut WindowSearch) };
    if is_provider_window(hwnd, state.provider) {
        state.found = hwnd;
        return 0;
    }
    1
}

fn find_window(provider: Provider) -> Option<HWND> {
    let mut state = WindowSearch {
        provider,
        found: std::ptr::null_mut(),
    };
    unsafe {
        EnumWindows(Some(enum_provider_window), &mut state as *mut _ as LPARAM);
    }
    if state.found.is_null() {
        None
    } else {
        Some(state.found)
    }
}

fn wait_for_window(provider: Provider, wait: Duration) -> Option<HWND> {
    let start = Instant::now();
    while start.elapsed() < wait {
        if let Some(hwnd) = find_window(provider) {
            return Some(hwnd);
        }
        thread::sleep(Duration::from_millis(150));
    }
    None
}

fn focus_window(hwnd: HWND, provider: Provider) -> bool {
    if !is_provider_window(hwnd, provider) {
        return false;
    }
    unsafe {
        ShowWindow(hwnd, SW_RESTORE);
        SetForegroundWindow(hwnd);
    }
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(2) {
        if foreground_is(provider) {
            return true;
        }
        thread::sleep(Duration::from_millis(90));
    }
    false
}

fn foreground_is(provider: Provider) -> bool {
    is_provider_window(unsafe { GetForegroundWindow() }, provider)
}

fn focus_composer(automation: &UIAutomation, hwnd: HWND, provider: Provider) -> bool {
    let root = match automation.element_from_handle((hwnd as isize).into()) {
        Ok(root) => root,
        Err(_) => return false,
    };
    let condition = match automation.create_true_condition() {
        Ok(cond) => cond,
        Err(_) => return false,
    };
    let nodes = match root.find_all(TreeScope::Descendants, &condition) {
        Ok(nodes) => nodes,
        Err(_) => return false,
    };
    for node in nodes {
        if !matches!(
            node.get_control_type(),
            Ok(ControlType::Edit | ControlType::Document)
        ) {
            continue;
        }
        let tag = format!(
            "{} {}",
            node.get_name().unwrap_or_default(),
            node.get_automation_id().unwrap_or_default()
        )
        .to_lowercase();
        let composer = [
            "prompt",
            "message",
            "chat-input",
            "composer",
            "ask anything",
            "ask gemini",
            "mesaj",
            "soru sor",
            "bir şey sorun",
            "gemini'ye sorun",
        ]
        .iter()
        .any(|fragment| tag.contains(fragment));
        if composer && foreground_is(provider) && node.set_focus().is_ok() {
            return foreground_is(provider);
        }
    }
    false
}

fn clipboard_still_has(query: &str) -> bool {
    arboard::Clipboard::new()
        .and_then(|mut c| c.get_text())
        .ok()
        .is_some_and(|text| text == query)
}

fn paste_and_submit(provider: Provider, query: &str) -> bool {
    if !foreground_is(provider) || !clipboard_still_has(query) {
        return false;
    }
    let keyboard = Keyboard::new();
    if keyboard.send_keys("{Ctrl}V").is_err() {
        return false;
    }
    thread::sleep(Duration::from_millis(220));
    if !foreground_is(provider) {
        return false;
    }
    // İkinci kez doğru pencere doğrulanmadan Enter gönderilmez.
    keyboard.send_keys("{Enter}").is_ok()
}

fn try_desktop_send(provider: Provider, query: &str) -> bool {
    let Some(hwnd) = wait_for_window(provider, Duration::from_secs(7)) else {
        return false;
    };
    if !focus_window(hwnd, provider) {
        return false;
    }
    thread::sleep(Duration::from_millis(450));
    let automation = UIAutomation::new().ok();
    let focused = automation
        .as_ref()
        .is_some_and(|ui| focus_composer(ui, hwnd, provider));
    if !focused && provider == Provider::ChatGpt {
        // ChatGPT yeni sohbet kısayolu; ardından yeniden mesaj alanı aranır.
        if Keyboard::new().send_keys("{Ctrl}N").is_err() {
            return false;
        }
        thread::sleep(Duration::from_millis(550));
        let Some(new_hwnd) = wait_for_window(provider, Duration::from_secs(2)) else {
            return false;
        };
        if !focus_window(new_hwnd, provider) {
            return false;
        }
        if !automation
            .as_ref()
            .is_some_and(|ui| focus_composer(ui, new_hwnd, provider))
        {
            return false;
        }
    } else if !focused {
        return false;
    }
    // Otomatik gönderim yalnızca doğrulanmış sohbet alanına yapılır.
    paste_and_submit(provider, query)
}

fn browser_window_matches(provider: Provider) -> bool {
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.is_null() {
        return false;
    }
    let name = window_title(hwnd).to_ascii_lowercase();
    let exe = unsafe { process_name(hwnd) }.unwrap_or_default();
    [
        "chrome.exe",
        "msedge.exe",
        "firefox.exe",
        "brave.exe",
        "opera.exe",
    ]
    .contains(&exe.as_str())
        && name.contains(&provider.label().to_ascii_lowercase())
}

fn browser_send(provider: Provider, query: &str) -> bool {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(8) {
        if browser_window_matches(provider) {
            let hwnd = unsafe { GetForegroundWindow() };
            if let Ok(automation) = UIAutomation::new() {
                if focus_composer_browser(&automation, hwnd) && clipboard_still_has(query) {
                    if Keyboard::new().send_keys("{Ctrl}V").is_ok() {
                        thread::sleep(Duration::from_millis(220));
                        if browser_window_matches(provider) {
                            return Keyboard::new().send_keys("{Enter}").is_ok();
                        }
                    }
                }
            }
            return false;
        }
        thread::sleep(Duration::from_millis(160));
    }
    false
}

fn focus_composer_browser(automation: &UIAutomation, hwnd: HWND) -> bool {
    let Ok(root) = automation.element_from_handle((hwnd as isize).into()) else {
        return false;
    };
    let Ok(condition) = automation.create_true_condition() else {
        return false;
    };
    let Ok(nodes) = root.find_all(TreeScope::Descendants, &condition) else {
        return false;
    };
    for node in nodes {
        if !matches!(
            node.get_control_type(),
            Ok(ControlType::Edit | ControlType::Document)
        ) {
            continue;
        }
        let description = format!(
            "{} {}",
            node.get_name().unwrap_or_default(),
            node.get_automation_id().unwrap_or_default()
        )
        .to_lowercase();
        if [
            "message",
            "prompt",
            "ask anything",
            "ask gemini",
            "composer",
            "soru",
            "mesaj",
        ]
        .iter()
        .any(|fragment| description.contains(fragment))
            && node.set_focus().is_ok()
            && !unsafe { GetForegroundWindow() }.is_null()
        {
            return true;
        }
    }
    false
}

pub fn run(provider: Provider, query: String) -> Result<Outcome, String> {
    if query.trim().is_empty() {
        return Err("Arama metni boş olamaz.".into());
    }
    let mut clipboard = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    clipboard
        .set_text(query.clone())
        .map_err(|e| e.to_string())?;

    if launch_desktop(provider) {
        return if try_desktop_send(provider, &query) {
            Ok(Outcome::SubmittedDesktop)
        } else {
            Ok(Outcome::ManualPaste)
        };
    }

    open::that(provider.site()).map_err(|e| format!("{} açılamadı: {e}", provider.label()))?;
    if browser_send(provider, &query) {
        Ok(Outcome::SubmittedBrowser)
    } else {
        Ok(Outcome::ManualPaste)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_alias_only_routes_verified_ai_domains() {
        assert_eq!(
            Provider::for_link("gpt", "https://chatgpt.com/?q={query}"),
            Some(Provider::ChatGpt)
        );
        assert_eq!(
            Provider::for_link("gem", "https://gemini.google.com/app"),
            Some(Provider::Gemini)
        );
        assert_eq!(Provider::for_link("gpt", "https://other.example/"), None);
        assert_eq!(
            Provider::for_link("pplx", "https://www.perplexity.ai/"),
            None
        );
    }
}
