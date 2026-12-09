//! Render the application's own buffers without capturing the user's display.
use super::*;
pub unsafe fn run(dir: PathBuf) {
    let _ = std::fs::create_dir_all(&dir);
    let _ = windows::Win32::System::Com::CoInitializeEx(
        None,
        windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
    );
    let mut token = 0;
    let mut gdip: GdiplusStartupInput = zeroed();
    gdip.GdiplusVersion = 1;
    if GdiplusStartup(&mut token, &gdip, null_mut()) != 0 {
        return;
    }
    let config = Config::load();
    pip::Notice::preview(&dir, config.top_color, config.accent);
    let _ = std::fs::write(
        dir.join("loaded-settings.json"),
        serde_json::to_vec_pretty(&config).unwrap_or_default(),
    );
    let pins = apps::load(&config.pins);
    let (rx, media_commands) = media::start(config.media_priority);
    let mut media = rx
        .recv_timeout(std::time::Duration::from_secs(3))
        .unwrap_or_default();
    if media.session != 0 && media.cover.is_empty() {
        let deadline = Instant::now() + std::time::Duration::from_secs(3);
        while let Ok(next) = rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            media = next;
            if !media.cover.is_empty() {
                break;
            }
        }
    }
    let artwork = if media.cover.is_empty() {
        None
    } else {
        Artwork::decode(&media.cover)
    };
    let color = artwork.as_ref().map(|a| a.color);
    let mut prefs = config.clone();
    prefs
        .monitors
        .insert("preview".into(), MonitorPrefs::default());
    let mut app = App {
        panel: panels::Panel::default(),
        controller: null_mut(),
        settings: null_mut(),
        palette: palette_host::PaletteHost::disabled(),
        screenshot: winss_host::WinSsHost::disabled(),
        preview: previews::Preview::new(null_mut()),
        logo: Artwork::icon(include_bytes!("../assets/umay-dock-logo.png")),
        surfaces: vec![Surface {
            monitor: Monitor {
                id: "preview".into(),
                rect: RECT {
                    left: 0,
                    top: 0,
                    right: 1600,
                    bottom: 1000,
                },
                work: RECT {
                    left: 0,
                    top: 0,
                    right: 1600,
                    bottom: 1000,
                },
                scale: 1.,
                primary: true,
            },
            top: null_mut(),
            dock: null_mut(),
            motion: null_mut(),
            wave: null_mut(),
            top_open: true,
            expanded: true,
            notch_tab: None,
            notch_switch_pressed: false,
            notch_view: NotchView::Music,
            notch_transition: None,
            clipboard: clipboard::Pane::default(),
            notifications: notifications::Pane::default(),
            calendar: calendar::Calendar::default(),
            notes: notes::Notes::default(),
            previous_focus: null_mut(),
            top_reveal: reveal::Reveal::default(),
            dock_reveal: reveal::Reveal::default(),
            dock_fill: reveal::Reveal::default(),
            dock_drag_window: null_mut(),
            notch_reveal: reveal::Reveal::default(),
            dock_open: true,
            hover: -1,
            top_hover: -1,
            top_gate: behavior::Gate::default(),
            dock_gate: behavior::Gate::default(),
            was_desktop: true,
        }],
        pins,
        running: running::State::default(),
        config: prefs,
        selected: 0,
        settings_scale: 1.,
        settings_pos: POINT { x: 0, y: 0 },
        settings_reveal: reveal::Reveal::default(),
        settings_open: false,
        settings_frame: std::cell::RefCell::default(),
        settings_backdrop: std::cell::RefCell::default(),
        settings_hover_targets: std::cell::RefCell::default(),
        display_cache: settings::DisplayCache::default(),
        display_pending: None,
        display_status: String::new(),
        display_probe_due: Instant::now()+std::time::Duration::from_secs(4),
        display_overlays: Vec::new(),
        display_overlay_font: null_mut(),
        display_overlays_until: None,
        clock: "25 Kasım · 12:34".into(),
        status: status::Status::read(),
        last_clock_tick: None,
        calendar_notice: false,
        note_dirty: false,
        hook: null_mut(),
        hidden_taskbars: Vec::new(),
        guard_started: false,
        playing: media.playing,
        slider: 0,
        media,
        media_rx: rx,
        media_commands,
        notch_volume: mixer::NotchVolume::default(),
        artwork,
        media_received: Instant::now(),
        media_play_started: Instant::now(),
        dancer: dancer::Dancer::default(),
        weather: weather::State::default(),
        started: Instant::now(),
        animation_timer: false,
        visibility_timer: false,
        page: settings::QUICK,
        settings_nav: settings::Navigation::default(),
        updater: updates::Updater::default(),
        frost: frost::Frost::default(),
        dock_press: None,
        win_start_hook: None,
        win_helper: None,
        pressed_control: None,
        shelf: file_shelf::Shelf::default(),
        widgets: taskbar_widgets::Widgets::default(),
        maximized: running::MaximizedState::default(),
        app_scroll: 0,
        last_second: 0,
        installer_appearance: None,
        usage_dirty: false,
        render_dir: Some(dir.clone()),
        workspace: workspace::Workspace::capture(),
    };
    app.sync_running_apps(true);
    app.notch_volume.sync(&app.media.audio_app, 0);
    app.draw_top(0);
    app.draw_motion(0);
    let wave_first = std::fs::read(dir.join("wave.png")).unwrap_or_default();
    app.started = Instant::now() - std::time::Duration::from_millis(500);
    app.draw_motion(0);
    let wave_changes = wave_first != std::fs::read(dir.join("wave.png")).unwrap_or_default();
    app.draw_dock(0);
    app.surfaces[0].expanded = false;
    let playing = app.playing;
    app.playing = false;
    app.draw_top(0);
    app.playing = true;
    app.draw_top(0);
    app.draw_motion(0);
    let equalizer_first = std::fs::read(dir.join("equalizer.png")).unwrap_or_default();
    app.started = Instant::now() - std::time::Duration::from_millis(900);
    app.draw_motion(0);
    let equalizer_changes =
        equalizer_first != std::fs::read(dir.join("equalizer.png")).unwrap_or_default();
    app.playing = playing;
    for page in 0..settings::PAGE_COUNT {
        app.page = page;
        app.draw_settings();
    }
    let layout_preview=dir.join("expanded-layout");
    let _=std::fs::create_dir_all(&layout_preview);
    app.render_display_editor_preview(&layout_preview);
    app.render_display_confirmation_preview(&dir.join("settings-display-confirmation.png"));
    // Render optional styles from a clone; never write them to the user's settings.
    let saved_config = app.config.clone();
    let examples = dir.join("examples");
    let _ = std::fs::create_dir_all(&examples);
    app.render_dir = Some(examples);
    let playing = app.playing;
    app.playing = true;
    app.config.animations = true;
    app.config.music_indicator = if saved_config.music_indicator == dancer::Indicator::Custom {
        dancer::Indicator::Custom
    } else {
        dancer::Indicator::Dance
    };
    for (name, ms) in [("dance-first.png", 0), ("dance-later.png", 760)] {
        app.media_play_started = Instant::now() - std::time::Duration::from_millis(ms);
        app.draw_motion(0);
        if let Some(examples) = &app.render_dir {
            let _ = std::fs::copy(examples.join("equalizer.png"), examples.join(name));
        }
    }
    app.playing = false;
    app.surfaces[0].expanded = true;
    app.surfaces[0].notch_view = NotchView::Weather;
    app.started = Instant::now()
        - std::time::Duration::from_millis(NotchView::Weather.transition_ms(NotchView::Music) / 2);
    app.surfaces[0].notch_transition = Some((NotchView::Music, 0));
    app.draw_top(0);
    if let Some(examples) = &app.render_dir {
        let _ = std::fs::copy(
            examples.join("notch-weather.png"),
            examples.join("notch-transition.png"),
        );
    }
    app.surfaces[0].notch_transition = None;
    app.draw_top(0);
    app.surfaces[0].notch_view = NotchView::Music;
    app.playing = playing;
    app.config.dock_border = true;
    app.config.dock_border_width = 4.;
    app.config.dock_border_color = 0xff83b8ff;
    app.surfaces[0].hover = 0;
    app.draw_dock(0);
    app.surfaces[0].expanded = true;
    app.surfaces[0].top_hover = 12;
    let title = std::mem::replace(
        &mut app.media.title,
        "PUAN DURUMUNA BAKMAMALI VE YENİ SEZON HAZIRLIKLARI HAKKINDA UZUN BİR BAŞLIK".into(),
    );
    app.draw_top(0);
    app.media.title = title;
    app.config = saved_config;
    app.render_dir = Some(dir.clone());
    let panels = app.check_panels();
    app.surfaces[0].notch_view = NotchView::Calendar;
    app.surfaces[0].expanded = true;
    app.draw_top(0);
    app.surfaces[0].notch_view = NotchView::Notes;
    app.draw_top(0);
    let report = serde_json::json!({"panels":panels,"status":format!("{:?}",app.status),"wave_changes":wave_changes,"equalizer_changes":equalizer_changes,"cover_bytes":app.media.cover.len(),"cover_decoded":app.artwork.is_some(),"cover_color":color.map(|c|format!("#{:06X}",c&0xffffff)),"media_title":app.media.title,"media_source":app.media.source,"media_audio_app":app.media.audio_app,"notch_volume":app.notch_volume.report(),"playing":app.playing,"pins":app.pins.iter().map(|p|serde_json::json!({"name":p.name,"target":p.target,"process":p.process,"native_icon":!p.icon.is_null(),"icon_source":p.icon_source})).collect::<Vec<_>>(),"top_color":format!("#{:06X}",app.config.top_color&0xffffff),"accent":format!("#{:06X}",app.config.accent&0xffffff),"dock_width":app.dock_layout(1600.).width});
    let _ = std::fs::write(
        dir.join("report.json"),
        serde_json::to_vec_pretty(&report).unwrap_or_default(),
    );
    for p in &app.pins {
        if !p.icon.is_null() {
            DestroyIcon(p.icon);
        }
    }
    drop(app);
    settings::release_gnome_settings_artwork();
    GdiplusShutdown(token);
}
