use super::*;
use windows::Win32::{
    Foundation::HWND as WinHwnd,
    System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_MULTITHREADED,
    },
    UI::Accessibility as uia,
};

pub const BUTTON: i32 = 25;
pub const RESULT: u32 = WM_APP + 34;
pub const NOTICE_WIDTH: f32 = 410.;
pub const NOTICE_HEIGHT: f32 = 224.;
const STORE: &str = "https://chromewebstore.google.com/detail/picture-in-picture-extens/hkgfoiooedgoejojocmhlaklaeopbecg";
const BROWSERS: [&str; 5] = ["brave", "chrome", "msedge", "firefox", "opera"];

fn browser_id(source: &str) -> Option<&'static str> {
    let source = source.to_ascii_lowercase();
    BROWSERS
        .into_iter()
        .find(|&id| source.contains(id) || (id == "msedge" && source.contains("microsoftedge")))
}

pub fn supported(media: &media::Media) -> bool {
    media.session != 0 && browser_id(&media.audio_app).is_some()
}

impl App {
    pub unsafe fn open_picture_in_picture(&mut self, monitor: usize) {
        let Some(browser) = browser_id(&self.media.audio_app) else {
            return;
        };
        let title = self.media.title.to_lowercase();
        let source = self.media.audio_app.to_ascii_lowercase();
        self.running
            .refresh(self.started.elapsed().as_millis() as u64, true);
        let windows = self.running.windows.iter().filter(|window| {
            std::path::Path::new(&window.path)
                .file_stem()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.eq_ignore_ascii_case(browser))
        });
        let best = windows.cloned().max_by_key(|window| {
            let exact_app = window
                .app_id
                .as_ref()
                .is_some_and(|id| id.eq_ignore_ascii_case(&source));
            let title_matches = !title.is_empty() && window.title.to_lowercase().contains(&title);
            (
                title_matches,
                exact_app,
                window.hwnd == GetForegroundWindow(),
            )
        });
        self.select_notch_tab(monitor, None);
        let Some(window) = best else {
            self.pip_help(browser == "firefox");
            return;
        };
        activation::activate(window.hwnd);
        if GetForegroundWindow() != window.hwnd {
            self.pip_help(browser == "firefox");
            return;
        }
        if browser == "firefox" {
            if !firefox_shortcut() {
                self.pip_help(true);
            }
            return;
        }
        let installed = extension_installed(browser);
        if installed && extension_shortcut() {
            return;
        }
        let source = window.hwnd;
        let hwnd = source as usize;
        let controller = self.controller as usize;
        std::thread::spawn(move || unsafe {
            let success = if CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() {
                let success = chromium(hwnd as HWND).unwrap_or(false);
                CoUninitialize();
                success
            } else {
                false
            };
            if !success {
                PostMessageW(
                    controller as HWND,
                    RESULT,
                    hwnd,
                    (monitor * 2 + usize::from(installed)) as LPARAM,
                );
            }
        });
    }
    pub unsafe fn pip_help(&self, firefox: bool) {
        let message = if firefox {
            "Firefox’ta videonun üzerine gel ve Resim içinde Resim simgesine tıkla."
        } else {
            "Video sekmesini tarayıcıda açık bırakıp tekrar dene."
        };
        MessageBoxW(
            self.controller,
            wide(message).as_ptr(),
            wide("Resim içinde Resim").as_ptr(),
            MB_OK | MB_ICONINFORMATION,
        );
    }
}

pub struct Notice {
    executable: String,
    detected: bool,
    failed: bool,
}

impl Notice {
    pub unsafe fn preview(dir: &std::path::Path, base: u32, accent: u32) {
        let canvas = Canvas::new(NOTICE_WIDTH as i32, NOTICE_HEIGHT as i32, 1.);
        let preview = Self {
            executable: String::new(),
            detected: false,
            failed: false,
        };
        preview.draw(
            &canvas,
            theme::mix(base, theme::foreground(base), 0.055),
            theme::normalize_accent(accent),
            17.,
        );
        canvas.save(&dir.join("pip-notice.png"));
    }
    pub unsafe fn from_window(hwnd: HWND, detected: bool) -> Option<Self> {
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        let executable = tray_icons::process_path(pid)?;
        let name = std::path::Path::new(&executable)
            .file_stem()?
            .to_str()?
            .to_ascii_lowercase();
        BROWSERS.contains(&name.as_str()).then_some(Self {
            executable,
            detected,
            failed: false,
        })
    }

    pub unsafe fn launch(&mut self) -> bool {
        let ok = ShellExecuteW(
            null_mut(),
            wide("open").as_ptr(),
            wide(&self.executable).as_ptr(),
            wide(STORE).as_ptr(),
            null(),
            SW_SHOWNORMAL,
        ) as isize
            > 32;
        self.failed = !ok;
        ok
    }

    pub fn button(x: f32, y: f32) -> Option<bool> {
        if !(165. ..206.).contains(&y) {
            return None;
        }
        if (230. ..386.).contains(&x) {
            Some(true)
        } else if (123. ..220.).contains(&x) {
            Some(false)
        } else {
            None
        }
    }

    pub unsafe fn draw(&self, c: &Canvas, bg: u32, accent: u32, radius: f32) {
        let fg = theme::foreground(bg);
        let soft = theme::muted(bg);
        c.rect(0., 0., NOTICE_WIDTH, NOTICE_HEIGHT, radius, bg);
        c.focus_outline(
            0.,
            0.,
            NOTICE_WIDTH,
            NOTICE_HEIGHT,
            radius,
            theme::alpha(fg, 38),
        );
        c.rect(24., 19., 38., 38., 10., theme::alpha(accent, 45));
        c.glyph("\u{E8A7}", 35., 30., 16., fg);
        c.text_line("Resim içinde Resim", 74., 27., 312., 15., fg, true);
        let heading = if self.detected {
            "Eklentiye erişilemiyor"
        } else {
            "Tarayıcınızda gerekli eklenti yok"
        };
        c.text_line(heading, 24., 69., 362., 20., fg, true);
        c.text_line(
            if self.detected {
                "Bu profilde eklentinin etkin olduğunu kontrol et."
            } else {
                "Videoyu küçük pencerede açmak için eklentiyi kur."
            },
            24.,
            105.,
            362.,
            14.,
            soft,
            false,
        );
        c.text_line(
            if self.failed {
                "Mağaza açılamadı. Tarayıcıyı kontrol et."
            } else {
                "Mağaza sayfası tarayıcında açılır."
            },
            24.,
            129.,
            362.,
            13.,
            soft,
            false,
        );
        c.rect(123., 165., 97., 41., 10., theme::alpha(fg, 26));
        c.centered_text_line("Vazgeç", 123., 175., 97., 14., fg, false);
        c.rect(230., 165., 156., 41., 10., accent);
        c.centered_text_line(
            if self.detected {
                "Mağazayı aç"
            } else {
                "Eklentiyi kur  ↗"
            },
            230.,
            175.,
            156.,
            14.,
            theme::foreground(accent),
            true,
        );
    }
}

const GOOGLE_PIP: &str = "hkgfoiooedgoejojocmhlaklaeopbecg";

fn extension_installed(browser: &str) -> bool {
    let (variable, paths): (_, &[&str]) = match browser {
        "brave" => ("LOCALAPPDATA", &["BraveSoftware/Brave-Browser/User Data"]),
        "chrome" => ("LOCALAPPDATA", &["Google/Chrome/User Data"]),
        "msedge" => ("LOCALAPPDATA", &["Microsoft/Edge/User Data"]),
        "opera" => (
            "APPDATA",
            &[
                "Opera Software/Opera Stable",
                "Opera Software/Opera GX Stable",
            ],
        ),
        _ => return false,
    };
    let Some(base) = std::env::var_os(variable).map(PathBuf::from) else {
        return false;
    };
    let has_extension =
        |profile: &std::path::Path| profile.join("Extensions").join(GOOGLE_PIP).is_dir();
    paths.iter().any(|path| {
        let root = base.join(path);
        has_extension(&root)
            || std::fs::read_dir(root)
                .into_iter()
                .flatten()
                .filter_map(Result::ok)
                .any(|entry| has_extension(&entry.path()))
    })
}

unsafe fn extension_shortcut() -> bool {
    send_keys(&[
        (VK_MENU, 0),
        (b'P' as u16, 0),
        (b'P' as u16, KEYEVENTF_KEYUP),
        (VK_MENU, KEYEVENTF_KEYUP),
    ])
}
unsafe fn firefox_shortcut() -> bool {
    send_keys(&[
        (VK_CONTROL, 0),
        (VK_SHIFT, 0),
        (VK_OEM_6, 0),
        (VK_OEM_6, KEYEVENTF_KEYUP),
        (VK_SHIFT, KEYEVENTF_KEYUP),
        (VK_CONTROL, KEYEVENTF_KEYUP),
    ])
}

unsafe fn send_keys(keys: &[(u16, u32)]) -> bool {
    let inputs: Vec<_> = keys
        .iter()
        .map(|&(key, flags)| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: key,
                    dwFlags: flags,
                    ..KEYBDINPUT::default()
                },
            },
        })
        .collect();
    SendInput(
        inputs.len() as u32,
        inputs.as_ptr(),
        size_of::<INPUT>() as i32,
    ) == inputs.len() as u32
}

unsafe fn chromium(hwnd: HWND) -> windows::core::Result<bool> {
    let automation: uia::IUIAutomation =
        CoCreateInstance(&uia::CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
    let root = automation.ElementFromHandle(WinHwnd(hwnd))?;
    if invoke_button(&automation, &root, pip_label)? {
        return Ok(true);
    }
    if !invoke_button(&automation, &root, media_label)? {
        return Ok(false);
    }
    // Chromium creates the media bubble asynchronously. Retry only against this browser window.
    for _ in 0..10 {
        std::thread::sleep(std::time::Duration::from_millis(80));
        if invoke_button(&automation, &root, pip_label).unwrap_or(false) {
            return Ok(true);
        }
        // A browser can expose its media bubble as a separate owned window.
        let mut popup = null_mut();
        loop {
            popup = FindWindowExW(null_mut(), popup, null(), null());
            if popup.is_null() {
                break;
            }
            if IsWindowVisible(popup) != 0
                && GetAncestor(popup, GA_ROOTOWNER) == hwnd
                && popup != hwnd
                && automation
                    .ElementFromHandle(WinHwnd(popup))
                    .is_ok_and(|element| {
                        invoke_button(&automation, &element, pip_label).unwrap_or(false)
                    })
            {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

unsafe fn invoke_button(
    automation: &uia::IUIAutomation,
    root: &uia::IUIAutomationElement,
    matches: fn(&str, &str) -> bool,
) -> windows::core::Result<bool> {
    let buttons = automation.CreatePropertyCondition(
        uia::UIA_ControlTypePropertyId,
        &windows::Win32::System::Variant::VARIANT::from(uia::UIA_ButtonControlTypeId.0),
    )?;
    let items = root.FindAll(uia::TreeScope_Descendants, &buttons)?;
    let mut candidate = None;
    for i in 0..items.Length()? {
        let Ok(item) = items.GetElement(i) else {
            continue;
        };
        if item.CurrentIsOffscreen().is_ok_and(|value| value.as_bool())
            || !item.CurrentIsEnabled().is_ok_and(|value| value.as_bool())
        {
            continue;
        }
        let name = item
            .CurrentName()
            .unwrap_or_default()
            .to_string()
            .to_lowercase();
        let class = item.CurrentClassName().unwrap_or_default().to_string();
        if matches(&name, &class) {
            if candidate.is_some() {
                return Ok(false);
            }
            candidate = item
                .GetCurrentPatternAs::<uia::IUIAutomationInvokePattern>(uia::UIA_InvokePatternId)
                .ok();
        }
    }
    Ok(candidate.is_some_and(|button| button.Invoke().is_ok()))
}

fn media_label(label: &str, class: &str) -> bool {
    class == "MediaToolbarButtonView"
        || [
            "control your music",
            "global media controls",
            "media controls",
            "medya denetimleri",
            "medya kontrolleri",
            "müziğinizi",
            "müzik, video ve diğer içeriklerinizi kontrol edin",
        ]
        .iter()
        .any(|name| label.starts_with(name))
}

fn pip_label(label: &str, _class: &str) -> bool {
    [
        "enter picture-in-picture",
        "enter picture in picture",
        "resim içinde resim moduna gir",
        "resim içinde resme gir",
        "resim içinde resim moduna geç",
        "pencere içinde pencere moduna gir",
    ]
    .iter()
    .any(|name| label.starts_with(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_browser_media_and_enter_actions_match() {
        assert_eq!(browser_id("Brave"), Some("brave"));
        assert_eq!(browser_id("Firefox-308046B0AF4A39CB"), Some("firefox"));
        assert_eq!(browser_id("Spotify.exe"), None);
        assert_eq!(browser_id("Opera GX"), Some("opera"));
        assert!(pip_label("enter picture-in-picture", ""));
        assert!(pip_label("pencere içinde pencere moduna gir", ""));
        assert!(!pip_label("exit picture-in-picture", ""));
        assert!(!pip_label("pencere içinde pencere modundan çık", ""));
        assert!(media_label(
            "müzik, video ve diğer içeriklerinizi kontrol edin",
            ""
        ));
        assert!(media_label("", "MediaToolbarButtonView"));
    }
}
