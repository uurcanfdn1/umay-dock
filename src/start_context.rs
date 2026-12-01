use super::*;
use windows::Win32::UI::Shell::IShellItem;

const WIDTH: f32 = 278.;
const ROW: f32 = 36.;
const PAD: f32 = 5.;

pub(super) enum Action {
    Add(IShellItem),
    Remove(String),
    RunAsAdministrator(Option<String>),
    OpenFileLocation(Option<String>),
    Rename(String),
    Ungroup(String),
    ShowTaskbar,
    RemoveShortcut(String),
    ShortcutMore(String),
    AddDockPin {
        target: String,
        app_id: Option<String>,
    },
    RemoveDockPin(String),
    CloseDockWindows(Vec<(usize, u32)>),
}

impl Action {
    pub(super) fn enabled(&self) -> bool {
        match self {
            Self::CloseDockWindows(windows) => !windows.is_empty(),
            Self::RunAsAdministrator(path) | Self::OpenFileLocation(path) => path.is_some(),
            _ => true,
        }
    }

    fn appearance(&self) -> (&'static str, &'static str) {
        match self {
            Self::Add(_) => ("\u{E718}", "Sabitlenenlere ekle"),
            Self::Remove(_) => ("\u{E77A}", "Sabitlenenlerden kaldır"),
            Self::RunAsAdministrator(_) => ("\u{E7EF}", "Yönetici olarak çalıştır"),
            Self::OpenFileLocation(_) => ("\u{E8B7}", "Dosya konumunu aç"),
            Self::Rename(_) => ("\u{E70F}", "Yeniden adlandır"),
            Self::Ungroup(_) => ("\u{E8B7}", "Grubu dağıt"),
            Self::ShowTaskbar => ("\u{E8A7}", "Windows görev çubuğunu göster"),
            Self::RemoveShortcut(_) => ("\u{E77A}", "Kısayoldan kaldır"),
            Self::ShortcutMore(_) => ("\u{E712}", "Diğer"),
            Self::AddDockPin { .. } => ("\u{E718}", "Kısayola ekle"),
            Self::RemoveDockPin(_) => ("\u{E77A}", "Kısayoldan kaldır"),
            Self::CloseDockWindows(_) => ("\u{E711}", "Uygulamayı kapat"),
        }
    }
}

pub(super) struct Menu {
    pub(super) actions: Vec<Action>,
    origin: POINT,
    scale: f32,
    pub(super) selected: Option<usize>,
}

impl Menu {
    pub(super) fn new(
        actions: Vec<Action>,
        anchor: POINT,
        work: RECT,
        scale: f32,
        above: bool,
    ) -> Self {
        let scale = scale.min(((work.right - work.left) as f32 / WIDTH).max(0.25));
        let (width, height) = size(actions.len(), scale);
        Self {
            actions,
            origin: POINT {
                x: anchor
                    .x
                    .clamp(work.left, (work.right - width).max(work.left)),
                y: (anchor.y - if above { height } else { 0 })
                    .clamp(work.top, (work.bottom - height).max(work.top)),
            },
            scale,
            selected: None,
        }
    }

    pub(super) fn hit(&self, x: f32, y: f32) -> Option<usize> {
        let x = x / self.scale;
        let y = y / self.scale - PAD;
        if !(PAD..WIDTH - PAD).contains(&x) || !(0. ..self.actions.len() as f32 * ROW).contains(&y)
        {
            return None;
        }
        let row = (y / ROW) as usize;
        self.actions[row].enabled().then_some(row)
    }

    pub(super) fn move_selection(&mut self, up: bool) {
        let count = self.actions.len();
        let start = self
            .selected
            .map_or(if up { 0 } else { count.saturating_sub(1) }, |index| index);
        let direction = if up { count.saturating_sub(1) } else { 1 };
        self.selected = (1..=count)
            .map(|step| (start + step * direction) % count)
            .find(|&index| self.actions[index].enabled());
    }

    pub(super) fn row_anchor(&self, row: usize) -> POINT {
        POINT {
            x: self.origin.x + (PAD * self.scale).round() as i32,
            y: self.origin.y + ((PAD + (row + 1) as f32 * ROW) * self.scale).round() as i32,
        }
    }

    pub(super) unsafe fn draw(&self, hwnd: HWND, base: u32, accent: u32) {
        let (width, height) = size(self.actions.len(), self.scale);
        let logical_height = height as f32 / self.scale;
        let canvas = Canvas::new(width, height, self.scale);
        let foreground = theme::foreground(base);
        let surface = theme::mix(base, foreground, 0.065);
        canvas.rect(0., 0., WIDTH, logical_height, 12., surface);
        canvas.focus_outline(
            0.5,
            0.5,
            WIDTH - 1.,
            logical_height - 1.,
            12.,
            theme::alpha(foreground, 42),
        );
        for (index, action) in self.actions.iter().enumerate() {
            let y = PAD + index as f32 * ROW;
            let selected = self.selected == Some(index);
            if selected {
                let highlight = theme::mix(surface, theme::normalize_accent(accent), 0.22);
                canvas.rect(PAD, y, WIDTH - 2. * PAD, ROW, 8., highlight);
            }
            let (glyph, text) = action.appearance();
            canvas.glyph(
                glyph,
                16.,
                y + 11.,
                15.,
                if selected {
                    foreground
                } else {
                    theme::muted(surface)
                },
            );
            let ink = if action.enabled() {
                foreground
            } else {
                theme::mix(surface, foreground, 0.46)
            };
            canvas.text_line(text, 42., y + 9., WIDTH - 53., 13., ink, false);
            if matches!(action, Action::ShortcutMore(_)) {
                canvas.glyph("\u{E70D}", WIDTH - 32., y + 11., 14., foreground);
            }
        }
        canvas.present(hwnd, self.origin.x, self.origin.y);
    }
}

fn size(rows: usize, scale: f32) -> (i32, i32) {
    (
        (WIDTH * scale).ceil() as i32,
        ((2. * PAD + ROW * rows as f32) * scale).ceil() as i32,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_menu_inside_the_monitor_and_matches_rows_at_scaled_dpi() {
        let work = RECT {
            left: -1600,
            top: 20,
            right: 0,
            bottom: 890,
        };
        let mut menu = Menu::new(
            vec![Action::Remove("test".into()), Action::ShowTaskbar],
            POINT { x: -1, y: 889 },
            work,
            1.25,
            false,
        );
        let (width, height) = size(menu.actions.len(), 1.25);
        assert_eq!(menu.origin.x + width, work.right);
        assert_eq!(menu.origin.y + height, work.bottom);
        assert_eq!(menu.hit(40., 2.), None);
        assert_eq!(menu.hit(40., 37.), Some(0));
        assert_eq!(menu.hit(40., 74.), Some(1));
        menu.move_selection(true);
        assert_eq!(menu.selected, Some(1));
        menu.move_selection(false);
        assert_eq!(menu.selected, Some(0));
    }

    #[test]
    fn dock_menu_opens_above_the_icon_and_can_pin_an_open_app() {
        let mut menu = Menu::new(
            vec![
                Action::AddDockPin {
                    target: "example.exe".into(),
                    app_id: None,
                },
                Action::CloseDockWindows(vec![(1, 2)]),
            ],
            POINT { x: 100, y: 800 },
            RECT {
                left: 0,
                top: 0,
                right: 1200,
                bottom: 900,
            },
            1.,
            true,
        );
        assert_eq!(menu.origin.y + size(2, 1.).1, 800);
        assert_eq!(menu.hit(50., 16.), Some(0));
        assert_eq!(menu.hit(50., 55.), Some(1));
        menu.move_selection(false);
        assert_eq!(menu.selected, Some(0));
        menu.move_selection(true);
        assert_eq!(menu.selected, Some(1));
    }

    #[test]
    fn unavailable_file_actions_are_visible_but_cannot_be_activated() {
        let mut menu = Menu::new(
            vec![
                Action::RunAsAdministrator(None),
                Action::OpenFileLocation(None),
                Action::AddDockPin {
                    target: "example.exe".into(),
                    app_id: None,
                },
            ],
            POINT { x: 20, y: 20 },
            RECT {
                left: 0,
                top: 0,
                right: 1200,
                bottom: 900,
            },
            1.,
            false,
        );
        assert_eq!(menu.hit(50., 18.), None);
        assert_eq!(menu.hit(50., 54.), None);
        assert_eq!(menu.hit(50., 90.), Some(2));
        menu.move_selection(false);
        assert_eq!(menu.selected, Some(2));
    }
}
