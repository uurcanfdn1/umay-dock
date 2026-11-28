use super::*;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Duration;
use velopack::{sources, UpdateCheck, UpdateManager, VelopackApp};

const SOURCE: Option<&str> = option_env!("KENAR_UPDATE_SOURCE");
const INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);

fn notification_path() -> PathBuf {
    Config::path().with_file_name("last-update-notified.txt")
}

pub fn run(auto_apply: bool) {
    VelopackApp::build()
        .on_after_install_fast_callback(|_| {
            notification_identity::register_after_install_or_update();
        })
        .on_after_update_fast_callback(|_| {
            notification_identity::register_after_install_or_update();
        })
        .on_before_uninstall_fast_callback(|_| notification_identity::unregister())
        .set_auto_apply_on_startup(auto_apply && SOURCE.is_some())
        .run();
}

#[derive(Default)]
enum State {
    #[default]
    Idle,
    Checking,
    Current,
    Ready(String),
    Failed,
}

#[derive(Default)]
pub struct Updater {
    manager: Option<UpdateManager>,
    next_check: Option<Instant>,
    result: Option<Receiver<State>>,
    state: State,
    notified_version: Option<String>,
}

impl Updater {
    pub fn new() -> Self {
        let manager = SOURCE.and_then(|source| {
            if source.starts_with("https://github.com/") {
                UpdateManager::new(sources::GithubSource::new(source, None, false), None, None).ok()
            } else {
                UpdateManager::new(sources::FileSource::new(source), None, None).ok()
            }
        });
        let state = manager
            .as_ref()
            .and_then(UpdateManager::get_update_pending_restart)
            .map_or(State::Idle, |asset| State::Ready(asset.Version));
        Self {
            manager,
            next_check: Some(Instant::now() + Duration::from_secs(15)),
            state,
            result: None,
            notified_version: std::fs::read_to_string(notification_path()).ok(),
        }
    }

    pub fn is_installed(&self) -> bool {
        self.manager.is_some()
    }

    pub fn status(&self) -> String {
        if !self.is_installed() {
            return "Güncellemeler kurulum paketiyle etkinleşir.".to_owned();
        }
        match &self.state {
            State::Idle => "Güncellemeleri denetleyebilirsin.".to_owned(),
            State::Checking => {
                "Güncellemeler denetleniyor. Yeni sürüm varsa indirilecek.".to_owned()
            }
            State::Current => "Umay Dock güncel.".to_owned(),
            State::Ready(version) => {
                format!("{version} indirildi. Yeniden açıldığında kurulabilir.")
            }
            State::Failed => "Güncelleme tamamlanamadı. Tekrar denetleyebilirsin.".to_owned(),
        }
    }

    pub fn button(&self) -> &'static str {
        match self.state {
            State::Checking => "Denetleniyor…",
            State::Ready(_) => "Şimdi yeniden başlat",
            _ => "Güncellemeleri denetle",
        }
    }

    fn check(&mut self) {
        let Some(manager) = self.manager.clone().filter(|_| self.result.is_none()) else {
            return;
        };
        let (tx, rx) = mpsc::channel();
        let worker = std::thread::Builder::new()
            .name("kenar-update".to_owned())
            .spawn(move || {
                let pending = manager.get_update_pending_restart();
                let state = match manager.check_for_updates() {
                    Ok(UpdateCheck::UpdateAvailable(update)) => {
                        if pending
                            .as_ref()
                            .is_some_and(|asset| asset.Version == update.TargetFullRelease.Version)
                            || manager.download_updates(&update, None).is_ok()
                        {
                            State::Ready(update.TargetFullRelease.Version.clone())
                        } else {
                            State::Failed
                        }
                    }
                    Ok(_) => pending.map_or(State::Current, |asset| State::Ready(asset.Version)),
                    Err(_) => pending.map_or(State::Failed, |asset| State::Ready(asset.Version)),
                };
                let _ = tx.send(state);
            });
        self.next_check = Some(Instant::now() + INTERVAL);
        match worker {
            Ok(_) => {
                self.result = Some(rx);
                self.state = State::Checking;
            }
            Err(_) => self.state = State::Failed,
        }
    }

    pub fn check_soon(&mut self) {
        self.next_check = Some(Instant::now());
    }

    fn take_notification(&mut self) -> Option<String> {
        let State::Ready(version) = &self.state else {
            return None;
        };
        if self.notified_version.as_ref() == Some(version) {
            return None;
        }
        self.notified_version = Some(version.clone());
        Some(version.clone())
    }

    fn tick(&mut self, automatic: bool) -> bool {
        if let Some(rx) = &self.result {
            self.state = match rx.try_recv() {
                Ok(state) => state,
                Err(TryRecvError::Disconnected) => State::Failed,
                Err(TryRecvError::Empty) => return false,
            };
            self.result = None;
            return true;
        }
        if automatic
            && self.is_installed()
            && self.next_check.is_some_and(|at| Instant::now() >= at)
        {
            self.check();
            return true;
        }
        false
    }
}

impl App {
    pub unsafe fn update_tick(&mut self) {
        if self.updater.tick(self.config.auto_update)
            && self.page == 6
            && IsWindowVisible(self.settings) != 0
        {
            self.draw_settings();
        }
        if let Some(version) = self.updater.take_notification() {
            let mut icon: NOTIFYICONDATAW = zeroed();
            icon.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
            icon.hWnd = self.controller;
            icon.uID = 1;
            icon.uFlags = NIF_INFO;
            icon.dwInfoFlags = NIIF_INFO;
            for (dst, src) in icon
                .szInfoTitle
                .iter_mut()
                .zip("Umay Dock güncellemesi".encode_utf16())
            {
                *dst = src;
            }
            let message = format!("Umay Dock {version} indirildi. Güncellemeler’i açmak için tıkla.");
            let max_len = icon.szInfo.len() - 1;
            for (dst, src) in icon
                .szInfo
                .iter_mut()
                .zip(message.encode_utf16().take(max_len))
            {
                *dst = src;
            }
            if Shell_NotifyIconW(NIM_MODIFY, &icon) != 0 {
                self.calendar_notice = false;
                let path = notification_path();
                if let Some(parent) = path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let _ = std::fs::write(path, version);
            }
        }
    }

    pub unsafe fn update_action(&mut self) {
        if matches!(self.updater.state, State::Ready(_)) {
            let scheduled = self.updater.manager.as_ref().is_some_and(|manager| {
                manager.get_update_pending_restart().is_some_and(|asset| {
                    manager
                        .wait_exit_then_apply_updates(asset, true, true, ["--background"])
                        .is_ok()
                })
            });
            if scheduled {
                PostMessageW(self.controller, WM_CLOSE, 0, 0);
                return;
            }
            self.updater.state = State::Failed;
        } else {
            self.updater.check();
        }
        self.draw_settings();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_notifies_when_a_downloaded_version_changes() {
        let mut updater = Updater {
            notified_version: Some("0.2.38".into()),
            ..Updater::default()
        };
        assert_eq!(updater.take_notification(), None);
        updater.state = State::Ready("0.2.38".into());
        assert_eq!(updater.take_notification(), None);
        updater.state = State::Ready("0.2.39".into());
        assert_eq!(updater.take_notification().as_deref(), Some("0.2.39"));
        assert_eq!(updater.take_notification(), None);
    }
}
