use super::*;
use windows_sys::Win32::Security::{
    AdjustTokenPrivileges, LookupPrivilegeValueW, LUID_AND_ATTRIBUTES, SE_PRIVILEGE_ENABLED,
    SE_SHUTDOWN_NAME, TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES, TOKEN_QUERY,
};
use windows_sys::Win32::System::Shutdown::{ExitWindowsEx, LockWorkStation, EWX_LOGOFF};

pub const WIDTH: f32 = 338.;
pub const HEIGHT: f32 = 264.;
const ICON: &str = "\u{E7E8}";

pub unsafe fn draw_top_icon(canvas: &Canvas, center_x: f32, center_y: f32, color: u32) {
    let mut pen = null_mut();
    if GdipCreatePen1(color, 2.1, UnitPixel, &mut pen) != 0 {
        return;
    }
    GdipSetPenStartCap(pen, LineCapRound);
    GdipSetPenEndCap(pen, LineCapRound);
    GdipDrawArc(
        canvas.g,
        pen,
        center_x - 6.25,
        center_y - 5.75,
        12.5,
        12.5,
        -55.,
        290.,
    );
    GdipDrawLine(
        canvas.g,
        pen,
        center_x,
        center_y - 7.,
        center_x,
        center_y - 1.,
    );
    GdipDeletePen(pen);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Settings,
    Lock,
    SignOut,
    Sleep,
    Restart,
    ShutDown,
}

impl Action {
    fn appearance(self) -> (&'static str, &'static str) {
        match self {
            Self::Settings => ("\u{E713}", "Ayarlar"),
            Self::Lock => ("\u{E72E}", "Ekranı kilitle"),
            Self::SignOut => ("\u{F3B1}", "Oturumu kapat"),
            Self::Sleep => ("\u{E708}", "Uyku"),
            Self::Restart => ("\u{E72C}", "Yeniden başlat"),
            Self::ShutDown => (ICON, "Kapat"),
        }
    }

    fn confirmation(self) -> Option<&'static str> {
        match self {
            Self::Settings | Self::Lock => None,
            Self::SignOut => Some("Oturum kapatılsın mı?"),
            Self::Sleep => Some("Bilgisayar uykuya alınsın mı?"),
            Self::Restart => Some("Bilgisayar yeniden başlatılsın mı?"),
            Self::ShutDown => Some("Bilgisayar kapatılsın mı?"),
        }
    }

    pub unsafe fn run(self, owner: HWND) {
        let success = match self {
            Self::Settings => return,
            Self::Lock => LockWorkStation() != 0,
            Self::SignOut => ExitWindowsEx(EWX_LOGOFF, 0) != 0,
            Self::Sleep => suspend(),
            Self::Restart | Self::ShutDown => {
                let shutdown = std::env::var_os("SystemRoot")
                    .map(PathBuf::from)
                    .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
                    .join(r"System32\shutdown.exe");
                let arguments = if self == Self::Restart {
                    "/r /t 0"
                } else {
                    "/s /t 0"
                };
                ShellExecuteW(
                    null_mut(),
                    null(),
                    wide(&shutdown.to_string_lossy()).as_ptr(),
                    wide(arguments).as_ptr(),
                    null(),
                    SW_HIDE,
                ) as isize
                    > 32
            }
        };
        if !success {
            MessageBoxW(
                owner,
                wide("Windows bu işlemi başlatamadı.").as_ptr(),
                wide("Umay Dock · Güç").as_ptr(),
                MB_OK | MB_ICONERROR,
            );
        }
    }
}

unsafe fn suspend() -> bool {
    let mut privilege = LUID::default();
    if LookupPrivilegeValueW(null(), SE_SHUTDOWN_NAME, &mut privilege) == 0 {
        return false;
    }
    let mut token = null_mut();
    if OpenProcessToken(
        GetCurrentProcess(),
        TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY,
        &mut token,
    ) == 0
    {
        return false;
    }
    let requested = TOKEN_PRIVILEGES {
        PrivilegeCount: 1,
        Privileges: [LUID_AND_ATTRIBUTES {
            Luid: privilege,
            Attributes: SE_PRIVILEGE_ENABLED,
        }],
    };
    let mut previous = TOKEN_PRIVILEGES::default();
    let mut bytes = 0;
    let enabled = AdjustTokenPrivileges(
        token,
        0,
        &requested,
        size_of::<TOKEN_PRIVILEGES>() as u32,
        &mut previous,
        &mut bytes,
    ) != 0
        && GetLastError() == ERROR_SUCCESS;
    let success = enabled && SetSuspendState(false, false, false);
    if previous.PrivilegeCount != 0 {
        AdjustTokenPrivileges(token, 0, &previous, 0, null_mut(), null_mut());
    }
    CloseHandle(token);
    success
}

const ACTIONS: [Action; 6] = [
    Action::Settings,
    Action::Lock,
    Action::SignOut,
    Action::Sleep,
    Action::Restart,
    Action::ShutDown,
];
const ROWS: usize = 3;

#[derive(Clone, Copy)]
struct Bounds {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl Bounds {
    fn hit(self, x: f32, y: f32) -> bool {
        (self.x..self.x + self.w).contains(&x) && (self.y..self.y + self.h).contains(&y)
    }
}

const CANCEL: Bounds = Bounds {
    x: 18.,
    y: 164.,
    w: 145.,
    h: 42.,
};
const CONFIRM: Bounds = Bounds { x: 175., ..CANCEL };

#[derive(Default)]
pub struct Menu {
    pending: Option<Action>,
    hovered: Option<usize>,
    selected: Option<usize>,
    pressed: Option<usize>,
}

impl Menu {
    pub fn height(&self) -> f32 {
        match self.pending {
            None => HEIGHT,
            Some(Action::SignOut) => 228.,
            Some(_) => 184.,
        }
    }

    fn bounds(&self, index: usize) -> Bounds {
        if let Some(action) = self.pending {
            return Bounds {
                y: if action == Action::SignOut {
                    CANCEL.y
                } else {
                    120.
                },
                ..[CANCEL, CONFIRM][index]
            };
        }
        if index < ROWS {
            Bounds {
                x: 16.,
                y: 46. + index as f32 * 35.,
                w: WIDTH - 32.,
                h: 34.,
            }
        } else {
            Bounds {
                x: 16. + (index - ROWS) as f32 * 104.,
                y: 168.,
                w: 98.,
                h: 78.,
            }
        }
    }

    fn count(&self) -> usize {
        if self.pending.is_some() {
            2
        } else {
            ACTIONS.len()
        }
    }

    fn hit(&self, x: f32, y: f32) -> Option<usize> {
        (0..self.count()).find(|&i| self.bounds(i).hit(x, y))
    }

    pub fn pointer(&mut self, x: f32, y: f32) -> bool {
        let hovered = self.hit(x, y);
        std::mem::replace(&mut self.hovered, hovered) != hovered
    }

    pub fn press(&mut self, x: f32, y: f32) {
        self.pressed = self.hit(x, y);
    }

    pub fn release(&mut self, x: f32, y: f32) -> Option<Action> {
        let pressed = self.pressed.take()?;
        if self.hit(x, y) == Some(pressed) {
            return self.activate(pressed);
        }
        None
    }

    pub fn back(&mut self) -> bool {
        let Some(action) = self.pending else {
            return false;
        };
        *self = Self::default();
        self.selected = ACTIONS.iter().position(|&item| item == action);
        true
    }

    fn activate(&mut self, index: usize) -> Option<Action> {
        if let Some(action) = self.pending {
            if index == 0 {
                self.back();
                return None;
            }
            return Some(action);
        }
        let action = ACTIONS[index];
        if action.confirmation().is_some() {
            *self = Self {
                pending: Some(action),
                selected: Some(0),
                ..Self::default()
            };
            return None;
        }
        Some(action)
    }

    pub fn key(&mut self, key: u16, backwards: bool, repeated: bool) -> Option<Action> {
        let count = self.count();
        match key {
            VK_TAB | VK_UP | VK_DOWN | VK_LEFT | VK_RIGHT => {
                let reverse = matches!(key, VK_UP | VK_LEFT) || (key == VK_TAB && backwards);
                self.selected = Some(
                    self.selected
                        .map_or(if reverse { count - 1 } else { 0 }, |i| {
                            (i + if reverse { count - 1 } else { 1 }) % count
                        }),
                );
            }
            VK_RETURN | VK_SPACE if !repeated => {
                return self.selected.and_then(|i| self.activate(i))
            }
            _ => {}
        }
        None
    }

    pub unsafe fn draw(&self, canvas: &Canvas, surface: u32, accent: u32, radius: f32) {
        let fg = theme::foreground(surface);
        let muted = theme::muted(surface);
        let accent_ink = theme::mix(accent, fg, if theme::bright(surface) { 0.50 } else { 0.38 });
        let height = self.height();
        canvas.rect(0., 0., WIDTH, height, radius, surface);
        if radius > 0. {
            canvas.focus_outline(0., 0., WIDTH, height, radius, theme::alpha(fg, 29));
        }
        if let Some((action, question)) = self.pending.and_then(|a| Some((a, a.confirmation()?))) {
            let (icon, label) = action.appearance();
            let top = (height - 184.) / 2. + 20.;
            canvas.rect(
                WIDTH / 2. - 22.,
                top,
                44.,
                44.,
                14.,
                theme::alpha(accent, 34),
            );
            canvas.glyph(icon, WIDTH / 2. - 11., top + 11., 22., accent_ink);
            canvas.centered_text_line(question, 16., top + 57., WIDTH - 32., 17., fg, true);
            for (i, text) in ["Vazgeç", label].into_iter().enumerate() {
                let b = self.bounds(i);
                let highlight = self.hovered == Some(i) && !canvas.pressed(b.x, b.y, b.w, b.h);
                let (fill, ink) = if i == 0 {
                    (theme::alpha(fg, if highlight { 38 } else { 19 }), fg)
                } else {
                    (
                        theme::mix(
                            accent,
                            theme::foreground(accent),
                            if highlight { 0.15 } else { 0. },
                        ),
                        theme::foreground(accent),
                    )
                };
                canvas.rect(b.x, b.y, b.w, b.h, 12., fill);
                canvas.centered_text_line(text, b.x, b.y + 11., b.w, 13., ink, true);
                if self.selected == Some(i) {
                    canvas.focus_outline(b.x, b.y, b.w, b.h, 12., ink);
                }
            }
            return;
        }
        canvas.heavy_text_line("Oturum ve güç", 21., 17., WIDTH - 42., 16., fg, false);
        canvas.rect(17., 157., WIDTH - 34., 1., 0., theme::alpha(fg, 26));
        for (i, action) in ACTIONS.into_iter().enumerate() {
            let b = self.bounds(i);
            let (icon, label) = action.appearance();
            let highlight = self.hovered == Some(i) && !canvas.pressed(b.x, b.y, b.w, b.h);
            if i < ROWS {
                if highlight {
                    canvas.rect(b.x, b.y, b.w, b.h, 9., theme::alpha(fg, 23));
                }
                canvas.glyph(icon, b.x + 10., b.y + 8., 18., accent_ink);
                canvas.text_line(label, b.x + 42., b.y + 7., b.w - 72., 14., fg, false);
                if action == Action::Settings {
                    canvas.glyph("\u{E76C}", b.x + b.w - 24., b.y + 10., 13., muted);
                }
            } else {
                canvas.rect(
                    b.x,
                    b.y,
                    b.w,
                    b.h,
                    13.,
                    theme::alpha(accent, if highlight { 62 } else { 25 }),
                );
                canvas.glyph(icon, b.x + (b.w - 22.) / 2., b.y + 13., 22., accent_ink);
                canvas.centered_text_line(label, b.x, b.y + 45., b.w, 12., fg, false);
            }
            if self.selected == Some(i) {
                canvas.focus_outline(b.x, b.y, b.w, b.h, 10., accent_ink);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shutdown_requires_a_separate_confirmation() {
        let mut menu = Menu::default();
        let b = menu.bounds(5);
        menu.press(b.x + 1., b.y + 1.);
        assert_eq!(menu.release(b.x + 1., b.y + 1.), None);
        assert_eq!(menu.pending, Some(Action::ShutDown));
        assert_eq!(menu.key(VK_RETURN, false, true), None);
        menu.press(b.x + 1., b.y + 1.);
        assert_eq!(menu.release(b.x + 1., b.y + 1.), None);
        let confirm = menu.bounds(1);
        assert_eq!(menu.release(confirm.x + 1., confirm.y + 1.), None);
        menu.press(confirm.x + 1., confirm.y + 1.);
        assert_eq!(
            menu.release(confirm.x + 1., confirm.y + 1.),
            Some(Action::ShutDown)
        );
    }

    #[test]
    fn settings_opens_directly_and_cancel_returns_to_menu() {
        let mut menu = Menu::default();
        menu.key(VK_TAB, false, false);
        assert_eq!(menu.key(VK_RETURN, false, false), Some(Action::Settings));
        assert_eq!(menu.activate(2), None);
        assert!(menu.back());
        assert_eq!(menu.pending, None);
        assert_eq!(menu.selected, Some(2));
    }
}
