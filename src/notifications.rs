use super::*;
use std::{cell::Cell, sync::mpsc};
use windows::{
    ApplicationModel::Package,
    Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED},
    UI::Notifications::{
        KnownNotificationBindings,
        Management::{
            UserNotificationListener as Listener, UserNotificationListenerAccessStatus as Access,
        },
        NotificationKinds,
    },
};

const ROWS: usize = 3;
const LEFT: f32 = 24.;
const CARD_WIDTH: f32 = hover::WIDE_NOTCH_WIDTH - 2. * LEFT;
const LIST_TOP: f32 = 82.;
const CARD_HEIGHT: f32 = 96.;
const ROW_HEIGHT: f32 = CARD_HEIGHT + 7.;

struct Notice {
    time: i64,
    app: String,
    title: String,
    body: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notice_detail_keeps_the_full_body_and_returns_to_the_same_list_position() {
        let body = "Bildirim metni\n".repeat(55);
        let notice = || Notice {
            time: 0,
            app: "Umay Dock".into(),
            title: "Başlık".into(),
            body: body.clone(),
        };
        let mut pane = Pane {
            status: Status::Ready,
            notices: vec![notice(), notice(), notice(), notice()],
            offset: 1,
            ..Default::default()
        };
        assert!(!pane.click(100., LIST_TOP + CARD_HEIGHT + 1.));
        assert!(pane.click(100., LIST_TOP + 20.));
        let detail = pane.detail.as_ref().unwrap();
        assert_eq!(detail.text, format!("Başlık\n\n{body}"));
        detail.max_offset.set(110.);
        pane.scroll(-240);
        assert_eq!(pane.detail.as_ref().unwrap().offset, 110.);
        assert!(pane.click(50., 60.));
        assert!(pane.detail.is_none());
        assert_eq!(pane.offset, 1);
    }
}

struct Detail {
    app: String,
    text: String,
    offset: f32,
    max_offset: Cell<f32>,
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Status {
    #[default]
    Checking,
    Unpackaged,
    Setup,
    SetupFailed,
    Restart,
    Permission,
    Denied,
    Unavailable,
    Ready,
}

enum Result {
    Access(Option<Access>),
    List(Option<Vec<Notice>>),
    Registered(bool),
}

#[derive(Default)]
pub struct Pane {
    status: Status,
    pending: Option<mpsc::Receiver<Result>>,
    notices: Vec<Notice>,
    clear: clear_list::ClearList,
    detail: Option<Detail>,
    offset: usize,
    next: u64,
}

fn worker(f: impl FnOnce() -> Result + Send + 'static) -> Option<mpsc::Receiver<Result>> {
    let (send, recv) = mpsc::channel();
    std::thread::Builder::new()
        .name("kenar-notifications".into())
        .spawn(move || {
            let initialized = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
            let _ = send.send(f());
            if initialized {
                unsafe { CoUninitialize() };
            }
        })
        .ok()?;
    Some(recv)
}

impl Pane {
    pub fn open(&mut self) {
        *self = Self::default();
        self.status = if Package::Current().is_err() {
            if notification_identity::bundled() {
                Status::Setup
            } else {
                Status::Unpackaged
            }
        } else {
            Status::Checking
        };
    }

    pub fn close(&mut self) {
        *self = Self::default();
    }

    pub fn poll(&mut self, now: u64) -> bool {
        if matches!(
            self.status,
            Status::Unpackaged | Status::Setup | Status::SetupFailed | Status::Restart
        ) {
            return false;
        }
        if let Some(pending) = &self.pending {
            let result = match pending.try_recv() {
                Ok(result) => result,
                Err(mpsc::TryRecvError::Empty) => return false,
                Err(mpsc::TryRecvError::Disconnected) => Result::List(None),
            };
            self.pending = None;
            match result {
                Result::Access(access) => {
                    self.next = now;
                    self.status = match access {
                        Some(Access::Allowed) => Status::Checking,
                        Some(Access::Denied) => Status::Denied,
                        _ => Status::Unavailable,
                    };
                }
                Result::Registered(registered) => {
                    self.status = if registered {
                        Status::Restart
                    } else {
                        Status::SetupFailed
                    };
                }
                Result::List(Some(notices)) => {
                    self.notices = notices;
                    self.offset = self.offset.min(self.notices.len().saturating_sub(ROWS));
                    self.status = Status::Ready;
                }
                Result::List(None) => {
                    self.notices.clear();
                    self.detail = None;
                    self.status = Status::Unavailable;
                }
            }
            return true;
        }
        if now < self.next {
            return false;
        }
        self.next = now + 5000;
        let previous = self.status;
        match Listener::Current()
            .and_then(|listener| listener.GetAccessStatus().map(|status| (listener, status)))
        {
            Ok((listener, Access::Allowed)) => {
                self.pending = listener
                    .GetNotificationsAsync(NotificationKinds::Toast)
                    .ok()
                    .and_then(|op| {
                        worker(move || {
                            Result::List((|| {
                                let items = op.join().ok()?;
                                let binding = KnownNotificationBindings::ToastGeneric().ok()?;
                                let mut notices = Vec::new();
                                for i in 0..items.Size().ok()?.min(100) {
                                    let Ok(item) = items.GetAt(i) else { continue };
                                    let app = item
                                        .AppInfo()
                                        .and_then(|app| app.DisplayInfo())
                                        .and_then(|info| info.DisplayName())
                                        .map_or_else(
                                            |_| "Uygulama".into(),
                                            |name| name.to_string_lossy(),
                                        );
                                    let mut text = Vec::new();
                                    if let Ok(elements) = item
                                        .Notification()
                                        .and_then(|data| data.Visual())
                                        .and_then(|visual| visual.GetBinding(&binding))
                                        .and_then(|toast| toast.GetTextElements())
                                    {
                                        for j in 0..elements.Size().unwrap_or(0) {
                                            if let Ok(line) =
                                                elements.GetAt(j).and_then(|element| element.Text())
                                            {
                                                let line = line.to_string_lossy();
                                                if !line.trim().is_empty() {
                                                    text.push(line);
                                                }
                                            }
                                        }
                                    }
                                    notices.push(Notice {
                                        time: item
                                            .CreationTime()
                                            .map_or(0, |time| time.UniversalTime),
                                        app,
                                        title: text.first().cloned().unwrap_or_default(),
                                        body: text.get(1..).unwrap_or_default().join("\n"),
                                    });
                                }
                                notices.sort_by_key(|item| std::cmp::Reverse(item.time));
                                Some(notices)
                            })())
                        })
                    });
                if self.pending.is_none() {
                    self.notices.clear();
                    self.detail = None;
                    self.status = Status::Unavailable;
                }
            }
            result => {
                self.notices.clear();
                self.detail = None;
                self.status = match result {
                    Ok((_, Access::Unspecified)) => Status::Permission,
                    Ok((_, Access::Denied)) => Status::Denied,
                    _ => Status::Unavailable,
                };
            }
        }
        previous != self.status
    }

    pub fn click(&mut self, x: f32, y: f32) -> bool {
        if self.detail.is_some() {
            if (LEFT..LEFT + 96.).contains(&x) && (44. ..78.).contains(&y) {
                self.detail = None;
                return true;
            }
            return false;
        }
        match self.clear.click(
            x,
            y,
            self.status == Status::Ready && !self.notices.is_empty(),
        ) {
            clear_list::Click::Clear => {
                let success = Listener::Current()
                    .and_then(|listener| {
                        if listener.GetAccessStatus()? != Access::Allowed {
                            return Ok(false);
                        }
                        listener.ClearNotifications()?;
                        Ok(true)
                    })
                    .unwrap_or(false);
                self.clear.completed(success);
                if success {
                    self.pending = None;
                    self.notices.clear();
                    self.offset = 0;
                    self.next = 0;
                }
                return true;
            }
            clear_list::Click::Handled => return true,
            clear_list::Click::Miss => {}
        }
        if self.status == Status::Ready
            && (LEFT..LEFT + CARD_WIDTH).contains(&x)
            && (LIST_TOP..LIST_TOP + ROW_HEIGHT * ROWS as f32).contains(&y)
        {
            let row = y - LIST_TOP;
            if row % ROW_HEIGHT >= CARD_HEIGHT {
                return false;
            }
            let index = self.offset + (row / ROW_HEIGHT) as usize;
            if let Some(notice) = self.notices.get(index) {
                let text = match (notice.title.is_empty(), notice.body.is_empty()) {
                    (true, true) => "Bu bildirimde metin yok.".into(),
                    (true, false) => notice.body.clone(),
                    (false, true) => notice.title.clone(),
                    (false, false) => format!("{}\n\n{}", notice.title, notice.body),
                };
                self.detail = Some(Detail {
                    app: notice.app.clone(),
                    text,
                    offset: 0.,
                    max_offset: Cell::new(0.),
                });
                return true;
            }
            return false;
        }
        if self.pending.is_some() || !(24. ..182.).contains(&x) || !(131. ..166.).contains(&y) {
            return false;
        }
        if matches!(self.status, Status::Setup | Status::SetupFailed) {
            self.pending = worker(|| Result::Registered(notification_identity::register()));
            self.status = if self.pending.is_some() {
                Status::Checking
            } else {
                Status::SetupFailed
            };
            return true;
        }
        if self.status != Status::Permission {
            return false;
        }
        self.pending = Listener::Current()
            .and_then(|listener| listener.RequestAccessAsync())
            .ok()
            .and_then(|op| worker(move || Result::Access(op.join().ok())));
        self.status = if self.pending.is_some() {
            Status::Checking
        } else {
            Status::Unavailable
        };
        true
    }

    pub fn scroll(&mut self, delta: i16) {
        if let Some(detail) = &mut self.detail {
            let step = f32::from(delta) / 120. * 58.;
            detail.offset = (detail.offset - step).clamp(0., detail.max_offset.get());
            return;
        }
        self.offset = if delta < 0 {
            (self.offset + 1).min(self.notices.len().saturating_sub(ROWS))
        } else {
            self.offset.saturating_sub(1)
        };
    }

    pub unsafe fn draw(&self, c: &Canvas, surface: u32) {
        let fg = theme::foreground(surface);
        let app_color = theme::mix(surface, fg, 0.93);
        let card_color = theme::mix(surface, fg, 0.09);
        let line = |text: &str, x, y, width, size, color, bold| {
            c.pixel_aligned_text(
                text,
                RectF {
                    X: x,
                    Y: y,
                    Width: width,
                    Height: size * 1.65,
                },
                size,
                color,
                bold,
                false,
            )
        };
        if let Some(detail) = &self.detail {
            c.rect(LEFT, 44., 96., 34., 8., theme::mix(surface, fg, 0.16));
            line("‹ Liste", LEFT + 11., 50., 75., 15., fg, true);
            line(
                &detail.app,
                LEFT + 112.,
                49.,
                CARD_WIDTH - 112.,
                17.,
                fg,
                true,
            );
            c.rect(LEFT, LIST_TOP, CARD_WIDTH, 302., 9., card_color);
            let max_offset = c.scrollable_text(
                &detail.text,
                RectF {
                    X: LEFT + 15.,
                    Y: LIST_TOP + 12.,
                    Width: CARD_WIDTH - 30.,
                    Height: 278.,
                },
                17.,
                fg,
                detail.offset,
            );
            detail.max_offset.set(max_offset);
            if max_offset > 0. {
                line(
                    "Devamı için kaydır",
                    LEFT,
                    397.,
                    CARD_WIDTH,
                    14.,
                    app_color,
                    false,
                );
            }
            return;
        }
        line("Bildirimler", LEFT, 46., CARD_WIDTH, 21., fg, true);
        self.clear.draw(
            c,
            surface,
            self.status == Status::Ready && !self.notices.is_empty(),
            "Windows Bildirim Merkezi de temizlenir.",
        );
        if self.status != Status::Ready || self.notices.is_empty() {
            let (heading, extra) = match self.status {
                Status::Checking => ("Bildirimler okunuyor…", ""),
                Status::Unpackaged => (
                    "Bu Umay Dock kurulumunda bildirim erişimi yok.",
                    "Bildirim destekli Umay Dock kurucusu gerekiyor.",
                ),
                Status::Setup => ("Bildirim kurulumu tamamlanmayı bekliyor.", ""),
                Status::SetupFailed => (
                    "Windows bildirim kimliğini kaydedemedi.",
                    "Kurulumu tekrar deneyebilirsin.",
                ),
                Status::Restart => (
                    "Bildirim kurulumu tamamlandı.",
                    "İzin vermek için Umay Dock’u kapatıp yeniden aç.",
                ),
                Status::Permission => ("Bildirimleri burada görmek için izin ver.", ""),
                Status::Denied => (
                    "Bildirim erişimi kapalı.",
                    "Windows gizlilik ayarlarından izin verebilirsin.",
                ),
                Status::Unavailable => ("Bildirimler şu anda okunamadı.", ""),
                Status::Ready => ("Bildirim yok.", ""),
            };
            line(heading, LEFT, 87., CARD_WIDTH, 16., fg, true);
            line(extra, LEFT, 111., CARD_WIDTH, 14., fg, false);
            let button = match self.status {
                Status::Permission => Some("Bildirim izni ver"),
                Status::Setup => Some("Kurulumu tamamla"),
                Status::SetupFailed => Some("Tekrar dene"),
                _ => None,
            };
            if let Some(button) = button {
                c.rect(24., 131., 158., 35., 8., theme::mix(surface, fg, 0.18));
                line(button, 35., 137., 135., 15., fg, true);
            }
            return;
        }
        for (n, notice) in self.notices.iter().skip(self.offset).take(ROWS).enumerate() {
            let y = LIST_TOP + n as f32 * ROW_HEIGHT;
            let text_x = LEFT + 15.;
            let text_width = CARD_WIDTH - 30.;
            c.rect(LEFT, y, CARD_WIDTH, CARD_HEIGHT, 9., card_color);
            line(
                &notice.app,
                text_x,
                y + 7.,
                text_width - 50.,
                13.,
                app_color,
                false,
            );
            line(
                "Aç ›",
                LEFT + CARD_WIDTH - 52.,
                y + 7.,
                40.,
                13.,
                app_color,
                false,
            );
            line(&notice.title, text_x, y + 25., text_width, 18., fg, true);
            c.pixel_aligned_text(
                &notice.body,
                RectF {
                    X: text_x,
                    Y: y + 46.,
                    Width: text_width,
                    Height: 43.,
                },
                16.,
                fg,
                false,
                true,
            );
        }
        if self.notices.len() > ROWS {
            line(
                "Daha fazlası için kaydır",
                LEFT,
                401.,
                CARD_WIDTH,
                14.,
                fg,
                false,
            );
        }
    }
}
