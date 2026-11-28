//! Starts the command palette only while its window is in use.
use global_hotkey::{
    hotkey::HotKey, GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState,
};
use std::{
    process::{Child, Command},
    ptr::null_mut,
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE},
    System::Threading::{CreateEventW, ResetEvent, SetEvent},
};

const TOGGLE_EVENT: &str = "Local\\UmayDock.CommandPalette.Toggle";

pub struct PaletteHost {
    event: HANDLE,
    child: Option<Child>,
    manager: Option<GlobalHotKeyManager>,
    hotkey: Option<HotKey>,
    enabled: bool,
}

impl PaletteHost {
    pub fn disabled() -> Self {
        Self {
            event: null_mut(),
            child: None,
            manager: None,
            hotkey: None,
            enabled: false,
        }
    }

    pub fn new(enabled: bool) -> Self {
        let mut host = Self::disabled();
        host.set_enabled(enabled);
        host
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        if enabled {
            if self.event.is_null() {
                let name = super::wide(TOGGLE_EVENT);
                self.event = unsafe { CreateEventW(std::ptr::null(), 0, 0, name.as_ptr()) };
            }
            self.listen();
        } else {
            self.stop();
        }
    }

    fn listen(&mut self) {
        if self.hotkey.is_some() || self.child.is_some() {
            return;
        }
        if self.manager.is_none() {
            self.manager = GlobalHotKeyManager::new().ok();
        }
        if let Some(manager) = &self.manager {
            let preferred = super::command_palette::configured_hotkey();
            let default = super::command_palette::default_hotkey();
            self.hotkey = [preferred, default]
                .into_iter()
                .find(|key| manager.register(*key).is_ok());
        }
    }

    pub fn poll(&mut self) {
        if !self.enabled {
            return;
        }
        if let Some(child) = &mut self.child {
            if !matches!(child.try_wait(), Ok(Some(_))) {
                return;
            }
            self.child = None;
            // The palette may have saved a new binding while it owned the shortcut.
            self.listen();
        }
        let receiver = GlobalHotKeyEvent::receiver();
        let mut pressed = false;
        while let Ok(event) = receiver.try_recv() {
            pressed |= event.state == HotKeyState::Pressed
                && self.hotkey.is_some_and(|key| key.id() == event.id);
        }
        if pressed {
            self.toggle();
        }
    }

    pub fn toggle(&mut self) {
        if !self.enabled {
            return;
        }
        if let Some(child) = &mut self.child {
            if matches!(child.try_wait(), Ok(None)) {
                if !self.event.is_null() {
                    unsafe { SetEvent(self.event) };
                }
                return;
            }
            self.child = None;
        }
        // The palette registers the shortcut itself while open so rebinding stays immediate.
        self.release_hotkey();
        if !self.event.is_null() {
            unsafe { ResetEvent(self.event) };
        }
        self.child = std::env::current_exe()
            .ok()
            .and_then(|exe| Command::new(exe).arg("--command-palette").spawn().ok());
        if self.child.is_none() {
            self.listen();
        }
    }

    fn release_hotkey(&mut self) {
        if let (Some(manager), Some(hotkey)) = (&self.manager, self.hotkey.take()) {
            let _ = manager.unregister(hotkey);
        }
    }

    pub fn stop(&mut self) {
        self.release_hotkey();
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for PaletteHost {
    fn drop(&mut self) {
        self.stop();
        if !self.event.is_null() {
            unsafe { CloseHandle(self.event) };
        }
    }
}
