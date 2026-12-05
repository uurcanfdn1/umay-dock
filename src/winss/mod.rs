mod capture;
mod dxgi;
mod editor;
mod output;
mod settings;
mod shell;
mod snipping_shortcut;
mod toolbar;
mod ui;

use capture::{GpuCapture, Mode, Snapshot};
use editor::Editor;
use eframe_029::egui::{self, ViewportCommand as View};
use global_hotkey_06::{hotkey::HotKey, GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use settings::Settings;
use shell::Command;
use std::{cell::Cell, rc::Rc, sync::mpsc, time::Duration};
use windows_sys059::Win32::{Foundation::HWND, UI::WindowsAndMessaging::IsWindowVisible};

enum Screen {
    Settings,
    Pending(Pending),
    Select(Box<ui::Selection>),
    Edit(Box<Editor>),
}

enum Pending {
    Desktop(Mode),
    Window(Box<xcap::Window>),
}

struct App {
    settings: Settings,
    draft: Settings,
    screen: Screen,
    shown: bool,
    window: usize,
    return_to_settings: bool,
    command_window: Option<shell::CommandWindow>,
    hotkeys: Option<GlobalHotKeyManager>,
    bindings: [Option<HotKey>; 2],
    events: mpsc::Receiver<u32>,
    event_sender: mpsc::Sender<u32>,
    snipping_shortcut: Option<snipping_shortcut::SnippingShortcut>,
    commands: mpsc::Receiver<Command>,
    status: String,
    error: bool,
    quitting: bool,
    restart_background: Rc<Cell<bool>>,
    target_to_activate: Option<shell::CaptureTarget>,
    launched_capture_target: Option<usize>,
    suspended_fullscreen: Option<usize>,
}

impl App {
    fn new(
        cc: &eframe_029::CreationContext<'_>,
        initial: Option<Command>,
        restart_background: Rc<Cell<bool>>,
    ) -> Self {
        ui::style(&cc.egui_ctx);
        let window = match cc.window_handle().map(|handle| handle.as_raw()) {
            Ok(RawWindowHandle::Win32(handle)) => {
                let hwnd = handle.hwnd.get() as HWND;
                shell::hide_taskbar_button(hwnd);
                hwnd as usize
            }
            _ => 0,
        };
        Self::initialize(window, initial, restart_background)
    }

    fn initialize(
        window: usize,
        initial: Option<Command>,
        restart_background: Rc<Cell<bool>>,
    ) -> Self {
        let (tx, events) = mpsc::channel();
        let (command_tx, commands) = mpsc::channel();

        let mut status = String::new();
        let command_window = match shell::CommandWindow::new(command_tx.clone(), window) {
            Ok(window) => Some(window),
            Err(error) => {
                status = format!("Arka plan komutları başlatılamadı: {error}");
                None
            }
        };
        let hotkeys = GlobalHotKeyManager::new().ok();
        if hotkeys.is_none() {
            status = "Genel kısayollar başlatılamadı.".into();
        }
        if let Some(command) = initial {
            let _ = command_tx.send(command);
        }
        let event_sender = tx.clone();
        GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
            if event.state == HotKeyState::Pressed {
                let _ = tx.send(event.id);
                shell::wake_window(window);
            }
        }));
        let settings = Settings::load();
        let mut app = Self {
            draft: settings.clone(),
            settings,
            screen: Screen::Settings,
            shown: false,
            window,
            return_to_settings: false,
            command_window,
            hotkeys,
            bindings: [None; 2],
            events,
            event_sender,
            snipping_shortcut: None,
            commands,
            error: !status.is_empty(),
            status,
            quitting: false,
            restart_background,
            target_to_activate: None,
            launched_capture_target: if window != 0 {
                std::env::var("WINSS_CAPTURE_TARGET")
                    .ok()
                    .and_then(|handle| handle.parse().ok())
            } else {
                None
            },
            suspended_fullscreen: None,
        };
        app.register_initial();

        app
    }

    fn register_hotkey(&mut self, key: HotKey) -> Result<(), String> {
        if settings::is_snipping_shortcut(key) {
            self.snipping_shortcut = Some(
                snipping_shortcut::SnippingShortcut::register(
                    key.id(),
                    self.event_sender.clone(),
                    self.window,
                )
                .map_err(|error| format!("Win + Shift + S etkinleştirilemedi. {error}"))?,
            );
            return Ok(());
        }
        self.hotkeys
            .as_ref()
            .ok_or("Genel kısayollar başlatılamadı.")?
            .register(key)
            .map_err(|_| {
                format!(
                    "{} kullanımda. Başka bir kısayol seç.",
                    settings::hotkey_label(key)
                )
            })
    }

    fn unregister_hotkey(&mut self, key: HotKey) {
        if settings::is_snipping_shortcut(key) {
            self.snipping_shortcut = None;
        } else if let Some(manager) = &self.hotkeys {
            let _ = manager.unregister(key);
        }
    }

    fn register_initial(&mut self) {
        let requested = [
            settings::hotkey(&self.settings.area_mod, &self.settings.area_key),
            settings::hotkey(&self.settings.full_mod, &self.settings.full_key),
        ];
        let mut fell_back = false;
        for (index, fallback) in ["A", "D"].into_iter().enumerate() {
            if let Some(key) = requested[index].filter(|key| {
                !self.bindings.contains(&Some(*key)) && self.register_hotkey(*key).is_ok()
            }) {
                self.bindings[index] = Some(key);
                continue;
            }
            fell_back = true;
            self.bindings[index] = settings::hotkey("Ctrl+Alt", fallback).filter(|key| {
                !self.bindings.contains(&Some(*key)) && self.register_hotkey(*key).is_ok()
            });
        }
        if fell_back {
            self.set_status(
                "Bir kısayol ayrılmış veya kullanımda. Etkin tuşlar Kısayollar sekmesinde gösteriliyor.",
                true,
            );
        }
    }

    fn set_status(&mut self, text: impl Into<String>, error: bool) {
        self.status = text.into();
        self.error = error;
    }

    fn apply_settings(&mut self) -> Result<(), String> {
        let mut draft = self.draft.clone();
        // UmayDock controls the lifetime and Windows startup of this feature.
        draft.auto_start = false;
        let mut next = self.bindings;
        for (index, (mods, key, saved_mods, saved_key, error)) in [
            (
                &draft.area_mod,
                &draft.area_key,
                &self.settings.area_mod,
                &self.settings.area_key,
                "Alan kısayolu geçersiz.",
            ),
            (
                &draft.full_mod,
                &draft.full_key,
                &self.settings.full_mod,
                &self.settings.full_key,
                "Tüm ekranlar kısayolu geçersiz.",
            ),
        ]
        .into_iter()
        .enumerate()
        {
            if (mods, key) != (saved_mods, saved_key) {
                next[index] = Some(settings::hotkey(mods, key).ok_or(error)?);
            }
        }
        if next[0].is_some() && next[0] == next[1] {
            return Err("İki işlem için farklı kısayollar seç.".into());
        }
        let previous = self.bindings;
        let mut added = Vec::new();
        let change: Result<(), String> = (|| {
            for key in next
                .into_iter()
                .flatten()
                .filter(|key| !previous.contains(&Some(*key)))
            {
                self.register_hotkey(key)?;
                added.push(key);
            }
            draft.save()?;
            Ok(())
        })();
        if change.is_err() {
            for key in added {
                self.unregister_hotkey(key);
            }
        } else {
            for key in previous
                .into_iter()
                .flatten()
                .filter(|key| !next.contains(&Some(*key)))
            {
                self.unregister_hotkey(key);
            }
        }
        change?;
        self.bindings = next;
        self.settings = draft;
        Ok(())
    }

    fn show_settings(&mut self, ctx: &egui::Context) {
        if matches!(self.screen, Screen::Settings) {
            ctx.send_viewport_cmd(View::Decorations(false));
            ctx.send_viewport_cmd(View::Visible(true));
            ctx.send_viewport_cmd(View::Minimized(false));
            ctx.send_viewport_cmd(View::Focus);
            if !self.shown {
                shell::center_after_layout(self.window);
            }
            self.shown = true;
        }
    }

    fn hotkey_command(&self, id: u32) -> Option<Command> {
        match self
            .bindings
            .iter()
            .position(|key| key.is_some_and(|key| key.id() == id))
        {
            Some(0) => Some(Command::Area),
            Some(1) => Some(Command::Desktop),
            _ => None,
        }
    }

    fn command(&mut self, command: Command, ctx: &egui::Context) {
        let mode = match command {
            Command::Settings => {
                if matches!(&self.screen, Screen::Select(selection) if selection.rendered().is_none())
                {
                    self.return_to_settings = true;
                    self.complete(ctx);
                } else {
                    self.show_settings(ctx);
                }
                return;
            }
            Command::Quit => {
                self.close_renderer(ctx, false);
                return;
            }
            Command::Area => Mode::Area,
            Command::Window => Mode::Window,
            Command::Monitor => Mode::Monitor,
            Command::Desktop => Mode::Desktop,
        };
        if matches!(self.screen, Screen::Settings) {
            self.return_to_settings = self.shown;
            self.queue_capture(Pending::Desktop(mode), ctx);
        } else if matches!(self.screen, Screen::Edit(_)) {
            ctx.send_viewport_cmd(View::Focus);
        }
    }

    fn queue_capture(&mut self, pending: Pending, ctx: &egui::Context) {
        self.screen = Screen::Pending(pending);
        ctx.request_repaint();
    }

    fn regular_window(ctx: &egui::Context, width: f32, height: f32) {
        for command in [
            View::WindowLevel(egui::WindowLevel::Normal),
            View::Decorations(true),
            View::Resizable(true),
            View::InnerSize(egui::vec2(width, height)),
            View::Visible(true),
            View::Focus,
        ] {
            ctx.send_viewport_cmd(command);
        }
    }

    fn show_editor(&mut self, image: image::RgbaImage, ctx: &egui::Context) {
        Self::regular_window(ctx, 900.0, 640.0);
        shell::center_after_layout(self.window);

        self.status.clear();
        self.screen = Screen::Edit(Box::new(Editor::new(image)));
    }

    fn close_renderer(&mut self, ctx: &egui::Context, restart: bool) {
        self.restart_background.set(restart);
        self.quitting = true;
        if self.window != 0 {
            // Hide while the last painted frame still exists, before the GL surface closes.
            shell::hide_window(self.window as HWND);
            shell::flush_compositor();
        }
        if let Some(window) = self.suspended_fullscreen.take() {
            shell::resume_fullscreen(window, true);
        }
        ctx.send_viewport_cmd(View::Close);
        shell::wake_window(self.window);
    }

    fn complete(&mut self, ctx: &egui::Context) {
        ctx.memory_mut(|memory| memory.close_popup());
        self.target_to_activate = None;
        let show_settings = self.return_to_settings || self.command_window.is_none();
        if !show_settings {
            self.close_renderer(ctx, true);
            return;
        }

        if let Some(window) = self.suspended_fullscreen.take() {
            shell::resume_fullscreen(window, false);
        }
        self.screen = Screen::Settings;
        self.shown = false;
        ctx.send_viewport_cmd(View::Decorations(false));
        ctx.send_viewport_cmd(View::WindowLevel(egui::WindowLevel::Normal));
        ctx.send_viewport_cmd(View::Resizable(true));
        ctx.send_viewport_cmd(View::InnerSize(egui::vec2(690.0, 520.0)));
        self.show_settings(ctx);
    }

    fn capture(&mut self, ctx: &egui::Context, hwnd: HWND) -> Result<(), String> {
        let selected_target = self
            .launched_capture_target
            .take()
            .and_then(|window| shell::capture_target(window, hwnd))
            .or_else(|| shell::foreground_target(hwnd));
        shell::hide_window(hwnd);
        shell::flush_compositor();
        std::thread::sleep(Duration::from_millis(34));
        shell::flush_compositor();
        let Screen::Pending(pending) = std::mem::replace(&mut self.screen, Screen::Settings) else {
            return Ok(());
        };
        match pending {
            Pending::Desktop(mode) => {
                let target = selected_target.or_else(|| shell::foreground_target(hwnd));
                let gpu = target.map(|target| GpuCapture {
                    monitor: target.monitor,
                    windowed: !target.fullscreen,
                });
                if mode == Mode::Monitor {
                    let image = Snapshot::take_monitor(shell::cursor(), gpu)?;
                    self.target_to_activate = target;
                    self.show_editor(image, ctx);
                    return Ok(());
                }
                let snapshot = Snapshot::take(hwnd as usize as u32, gpu)?;
                self.target_to_activate = target;
                if mode == Mode::Desktop {
                    self.show_editor(snapshot.into_desktop()?, ctx);
                } else {
                    shell::set_overlay_bounds(hwnd, snapshot.bounds);
                    ctx.send_viewport_cmd(View::Decorations(false));
                    ctx.send_viewport_cmd(View::Resizable(false));
                    ctx.send_viewport_cmd(View::WindowLevel(egui::WindowLevel::AlwaysOnTop));
                    ctx.send_viewport_cmd(View::Visible(true));
                    ctx.send_viewport_cmd(View::Focus);
                    self.status.clear();
                    self.screen = Screen::Select(Box::new(ui::Selection::new(snapshot, mode, ctx)));
                    ctx.request_repaint();
                }
            }
            Pending::Window(window) => {
                let image = window
                    .capture_image()
                    .map_err(|error| format!("Pencere yakalanamadı: {error}"))?;
                if image.width() == 0 || image.height() == 0 {
                    return Err("Pencere boş görüntü döndürdü.".into());
                }
                self.show_editor(image, ctx);
            }
        }
        Ok(())
    }

    fn export(&mut self, ctx: &egui::Context, copy: bool) -> Result<(), String> {
        let image = match &mut self.screen {
            Screen::Edit(editor) => {
                editor.commit_text(ctx);
                editor.rendered()
            }
            Screen::Select(selection) => selection
                .rendered_for_export(ctx)
                .ok_or("Kaydedilecek görüntü yok.")?,
            _ => return Ok(()),
        };
        if copy {
            output::copy(image)?;
        }
        let path = if !copy || self.settings.auto_save {
            Some(output::save(image, &self.settings.save_dir)?)
        } else {
            None
        };
        let label = match (copy, path) {
            (true, Some(path)) => format!("Panoya kopyalandı ve kaydedildi. {}", path.display()),
            (true, None) => "Panoya kopyalandı.".to_owned(),
            (false, Some(path)) => format!("Kaydedildi. {}", path.display()),
            (false, None) => unreachable!(),
        };
        self.set_status(label, false);
        self.complete(ctx);
        Ok(())
    }
}

impl eframe_029::App for App {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe_029::Frame) {
        while let Ok(command) = self.commands.try_recv() {
            self.command(command, ctx);
        }
        while let Ok(id) = self.events.try_recv() {
            if let Some(command) = self.hotkey_command(id) {
                self.command(command, ctx);
            }
        }
        if self.quitting {
            return;
        }
        if ctx.input(|i| i.viewport().close_requested()) {
            if self.command_window.is_none() {
                return;
            }
            self.return_to_settings = false;
            self.complete(ctx);
            return;
        }
        let hwnd = match frame.window_handle().map(|handle| handle.as_raw()) {
            Ok(RawWindowHandle::Win32(handle)) => handle.hwnd.get() as HWND,
            _ => return,
        };
        if matches!(self.screen, Screen::Select(_) | Screen::Edit(_)) {
            if let Some(target) = self.target_to_activate {
                if unsafe { IsWindowVisible(hwnd) } != 0 {
                    self.target_to_activate = None;
                    self.suspended_fullscreen = shell::activate_capture(hwnd, target);
                    if self.suspended_fullscreen.is_some() {
                        ctx.send_viewport_cmd(View::Focus);
                    }
                } else {
                    ctx.request_repaint_after(Duration::from_millis(16));
                }
            }
        }
        match &mut self.screen {
            Screen::Settings if !self.shown => ctx.send_viewport_cmd(View::Visible(false)),
            Screen::Settings => {
                match ui::settings(
                    ctx,
                    &mut self.draft,
                    self.bindings,
                    &self.status,
                    self.error,
                ) {
                    ui::SettingsAction::Capture(mode) => self.command(Command::for_mode(mode), ctx),
                    ui::SettingsAction::Save => match self.apply_settings() {
                        Ok(()) => self.set_status("Ayarlar kaydedildi.", false),
                        Err(error) => self.set_status(error, true),
                    },
                    ui::SettingsAction::Close => {
                        self.return_to_settings = false;
                        self.complete(ctx);
                    }
                    ui::SettingsAction::None => {}
                }
            }
            Screen::Pending(_) => {
                if let Err(error) = self.capture(ctx, hwnd) {
                    self.set_status(error, true);
                    self.return_to_settings = true;
                    self.complete(ctx);
                }
            }
            Screen::Select(selection) => {
                shell::set_overlay_bounds(hwnd, selection.snapshot.bounds);
                match selection.show(ctx, &self.status, self.error) {
                    ui::SelectionAction::Settings => self.command(Command::Settings, ctx),
                    ui::SelectionAction::Cancel => self.complete(ctx),
                    ui::SelectionAction::Image(image) => self.show_editor(image, ctx),
                    ui::SelectionAction::Desktop => {
                        if let Screen::Select(selection) =
                            std::mem::replace(&mut self.screen, Screen::Settings)
                        {
                            match selection.snapshot.into_desktop() {
                                Ok(image) => self.show_editor(image, ctx),
                                Err(error) => {
                                    self.set_status(error, true);
                                    self.return_to_settings = true;
                                    self.complete(ctx);
                                }
                            }
                        }
                    }
                    ui::SelectionAction::Window(window) => {
                        self.queue_capture(Pending::Window(window), ctx)
                    }
                    ui::SelectionAction::Edit(action) => self.editor_action(action, ctx),
                    ui::SelectionAction::None => {}
                }
            }
            Screen::Edit(editor) => {
                let action = ui::editor(ctx, editor, &self.status, self.error);
                self.editor_action(action, ctx);
            }
        }
    }
}

impl App {
    fn editor_action(&mut self, action: ui::EditorAction, ctx: &egui::Context) {
        match action {
            ui::EditorAction::Cancel => self.complete(ctx),
            ui::EditorAction::Save | ui::EditorAction::Copy => {
                if let Err(error) = self.export(ctx, matches!(action, ui::EditorAction::Copy)) {
                    self.set_status(error, true);
                }
            }
            ui::EditorAction::None => {}
        }
    }
}

fn parse_command(args: impl IntoIterator<Item = String>) -> Result<Option<Command>, &'static str> {
    let mut args = args.into_iter();
    let command = match args.next().as_deref() {
        None | Some("--settings") => Some(Command::Settings),
        Some("--background") => None,
        Some("--quit") => Some(Command::Quit),
        Some("--capture") => Some(match args.next().as_deref() {
            None | Some("area") => Command::Area,
            Some("window") => Command::Window,
            Some("monitor") => Command::Monitor,
            Some("desktop") => Command::Desktop,
            _ => return Err("Kullanım: WinSS.exe --capture [area|window|monitor|desktop]"),
        }),
        _ => {
            return Err("Kullanım: WinSS.exe [--settings | --background | --capture MOD | --quit]")
        }
    };
    if args.next().is_some() {
        return Err("Fazladan komut satırı argümanı.");
    }
    Ok(command)
}

fn launch(command: Option<Command>) -> std::io::Result<()> {
    let mut process = std::process::Command::new(std::env::current_exe()?);
    let args: &[&str] = match command {
        None => &["--winss-background"],
        Some(Command::Settings) => &["--winss-settings"],
        Some(Command::Area) => &["--winss-capture", "area"],
        Some(Command::Window) => &["--winss-capture", "window"],
        Some(Command::Monitor) => &["--winss-capture", "monitor"],
        Some(Command::Desktop) => &["--winss-capture", "desktop"],
        Some(Command::Quit) => return Ok(()),
    };
    process.env_remove("WINSS_CAPTURE_TARGET");
    if matches!(
        command,
        Some(Command::Area | Command::Window | Command::Monitor | Command::Desktop)
    ) {
        if let Some(target) = shell::foreground_target(std::ptr::null_mut()) {
            process.env("WINSS_CAPTURE_TARGET", target.window.to_string());
        }
    }
    process.args(args).spawn()?;
    Ok(())
}

fn wait_in_background() -> std::io::Result<Option<Command>> {
    let app = App::initialize(0, None, Rc::new(Cell::new(false)));
    if app.command_window.is_none() {
        return Err(std::io::Error::other(app.status));
    }
    while shell::pump_message()? {
        let command = app
            .commands
            .try_recv()
            .ok()
            .or_else(|| app.events.try_iter().find_map(|id| app.hotkey_command(id)));
        if command.is_some() {
            return Ok(command);
        }
    }
    Ok(None)
}

fn run(args: impl IntoIterator<Item = String>) -> Result<(), Box<dyn std::error::Error>> {
    let initial = parse_command(args)?;
    shell::init_dpi();
    let Some(instance) = shell::Instance::acquire(initial)? else {
        return Ok(());
    };
    if initial.is_none() {
        let command = wait_in_background()?;
        drop(instance);
        if command.is_some() {
            launch(command)?;
        }
        return Ok(());
    }
    let restart_background = Rc::new(Cell::new(false));
    let app_restart = restart_background.clone();
    let mut viewport = egui::ViewportBuilder::default()
        .with_visible(false)
        .with_decorations(false)
        .with_taskbar(false)
        .with_inner_size([690.0, 520.0])
        .with_min_inner_size([580.0, 430.0])
        .with_icon(ui::icon());
    viewport = viewport.with_app_id("Umay.WinSS");
    if matches!(initial, Some(Command::Quit)) {
        return Ok(());
    }
    let options = eframe_029::NativeOptions {
        renderer: eframe_029::Renderer::Wgpu,
        wgpu_options: eframe_029::egui_wgpu::WgpuConfiguration {
            supported_backends: wgpu_22::Backends::DX12,
            ..Default::default()
        },
        viewport,
        centered: true,
        ..Default::default()
    };
    eframe_029::run_native(
        "Umay Hub · Ekran Görüntüsü",
        options,
        Box::new(move |cc| Ok(Box::new(App::new(cc, initial, app_restart)))),
    )?;
    drop(instance);
    if restart_background.get() {
        launch(None)?;
    }
    Ok(())
}

pub fn run_command(args: impl IntoIterator<Item = String>) -> std::process::ExitCode {
    if let Err(error) = run(args) {
        let message: Vec<u16> = error.to_string().encode_utf16().chain([0]).collect();
        let title: Vec<u16> = "WinSS".encode_utf16().chain([0]).collect();
        unsafe {
            use windows_sys059::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR};
            MessageBoxW(
                std::ptr::null_mut(),
                message.as_ptr(),
                title.as_ptr(),
                MB_ICONERROR,
            );
        }
        return std::process::ExitCode::FAILURE;
    }
    std::process::ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manual_launch_opens_settings_but_startup_stays_hidden() {
        assert!(matches!(
            parse_command(std::iter::empty()),
            Ok(Some(Command::Settings))
        ));
        assert!(matches!(parse_command(["--background".into()]), Ok(None)));
    }
}
