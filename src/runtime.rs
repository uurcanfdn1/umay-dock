use super::*;

pub(super) fn clock_label(date: &SYSTEMTIME, options: settings::ClockOptions) -> String {
    let months = [
        "Ocak", "Şubat", "Mart", "Nisan", "Mayıs", "Haziran", "Temmuz", "Ağustos", "Eylül", "Ekim",
        "Kasım", "Aralık",
    ];
    let mut label = if options.show_date {
        let month = months[usize::from(date.wMonth.saturating_sub(1)).min(11)];
        format!("{} {} · ", date.wDay, month)
    } else {
        String::new()
    };
    let hour = if options.twenty_four_hours {
        date.wHour
    } else {
        (date.wHour + 11) % 12 + 1
    };
    use std::fmt::Write;
    let _ = write!(label, "{hour:02}:{:02}", date.wMinute);
    if options.show_seconds {
        let _ = write!(label, ":{:02}", date.wSecond);
    }
    if !options.twenty_four_hours {
        label.push_str(if date.wHour < 12 { " ÖÖ" } else { " ÖS" });
    }
    label
}

#[cfg(test)]
mod clock_tests {
    use super::*;

    #[test]
    fn clock_can_show_seconds_and_twelve_hour_time_without_a_date() {
        let date = SYSTEMTIME {
            wHour: 13,
            wMinute: 4,
            wSecond: 9,
            ..SYSTEMTIME::default()
        };
        let options = settings::ClockOptions {
            show_date: false,
            show_seconds: true,
            twenty_four_hours: false,
            ..settings::ClockOptions::default()
        };
        assert_eq!(clock_label(&date, options), "01:04:09 ÖS");
    }

    #[test]
    fn midnight_and_the_turkish_month_are_displayed_together() {
        let date = SYSTEMTIME {
            wDay: 1,
            wMonth: 12,
            wMinute: 5,
            ..SYSTEMTIME::default()
        };
        assert_eq!(
            clock_label(&date, settings::ClockOptions::default()),
            "1 Aralık · 00:05"
        );
    }
}

impl App {
    pub unsafe fn tick(&mut self, force: bool) {
        self.keep_win_start_hook_alive();
        self.poll_start();
        if self.weather.poll_search()
            && matches!(self.panel.open, Some((_, panels::Kind::WeatherCity)))
        {
            self.draw_panel();
        }
        let apps_changed = self.sync_running_apps(false);
        let mut changed = apps_changed;
        while let Ok(data) = self.media_rx.try_recv() {
            if data.session != self.media.session
                || data.title != self.media.title
                || data.artist != self.media.artist
                || data.playing != self.media.playing
                || data.position != self.media.position
            {
                self.media_received = Instant::now();
            }
            if self.media.cover != data.cover {
                self.artwork = if data.cover.is_empty() {
                    None
                } else {
                    Artwork::decode(&data.cover)
                };
            }
            if data.playing && !self.playing {
                self.media_play_started = Instant::now();
            }
            self.playing = data.playing;
            self.media = data;
            changed = true;
        }
        let weather_visible = self
            .surfaces
            .iter()
            .any(|s| s.top_open && s.notch_tab == Some(NotchView::Weather));
        let weather_changed = self
            .weather
            .poll_forecast(self.config.weather_city.as_ref(), weather_visible);
        let now = self.started.elapsed().as_millis() as u64;
        self.poll_tray(now);
        self.poll_mixer(now);
        let tray_monitor = self.native_tray_monitor();
        let second = now / 1000;
        let second_changed = second != self.last_second;
        let mut installer_style_changed = false;
        if second_changed {
            if let Some(preview) = &self.installer_appearance {
                let (appearance_changed, finished) = preview.sync(&mut self.config);
                changed |= appearance_changed;
                installer_style_changed = appearance_changed;
                if finished {
                    self.installer_appearance = None;
                }
            }
        }
        if second_changed || force {
            let status = status::Status::read();
            changed |= status != self.status;
            self.status = status;
        }
        if second_changed {
            // Explorer can create or replace a taskbar after Dock startup.
            if self.render_dir.is_none() && self.taskbars_to_hide() != self.hidden_taskbars {
                self.sync_taskbars();
            }
            self.calendar_reminders();
            self.persist_note();
            self.count_start_app_usage(second);
        }
        self.last_second = second;
        let mut pt: POINT = zeroed();
        GetCursorPos(&mut pt);
        self.check_panel_outside(pt);
        let mut time: SYSTEMTIME = zeroed();
        GetLocalTime(&mut time);
        let tick = (
            time.wMonth,
            time.wDay,
            time.wHour * 60 + time.wMinute,
            if self.config.clock_options.show_seconds {
                time.wSecond
            } else {
                0
            },
        );
        let clock_changed = force || self.last_clock_tick != Some(tick);
        if clock_changed {
            self.last_clock_tick = Some(tick);
            self.clock = clock_label(&time, self.config.clock_options);
        }
        let show_media_indicator = self.playing && self.config.clock_options.media_indicator;
        let desktop = desktop_active();
        let foreground = GetForegroundWindow();
        let left_down = GetAsyncKeyState(VK_LBUTTON as i32) < 0;
        let right_down = GetAsyncKeyState(VK_RBUTTON as i32) < 0;
        let fullscreen = if desktop {
            null_mut()
        } else {
            workspace::fullscreen_monitor(foreground)
        };
        // A revealed auto-hidden dock must float above the foreground window,
        // including while another window is being dragged. Keep the existing
        // behind-the-dragged-window behavior in always-visible mode.
        let moving = if desktop || !self.config.dock_always_visible {
            null_mut()
        } else {
            dock::moving_window()
        };
        // The maximized fill is only used by a persistent dock. Enumerating
        // every top-level window at 25 Hz wastes CPU (especially on auto-hide).
        let maximized_monitors = if self.config.dock_always_visible
            && self.config.dock_fill_maximized
        {
            self.maximized.refresh(now, force).to_vec()
        } else {
            Vec::new()
        };
        if !fullscreen.is_null()
            && self.panel.open.is_some_and(|(i, _)| {
                MonitorFromRect(&self.surfaces[i].monitor.rect, MONITOR_DEFAULTTONULL) == fullscreen
            })
        {
            self.close_panel();
        }
        let mut animate = false;
        let mut preview_candidate = None;
        for i in 0..self.surfaces.len() {
            let prefs = self.prefs(i);
            let dock_context = self.dock_context_open(self.surfaces[i].dock);
            let layout = self.dock_layout(
                (self.surfaces[i].monitor.rect.right - self.surfaces[i].monitor.rect.left) as f32
                    / self.surfaces[i].monitor.scale,
            );
            let s = &mut self.surfaces[i];
            let r = s.monitor.rect;
            let monitor = if fullscreen.is_null()
                && tray_monitor.is_null()
                && maximized_monitors.is_empty()
            {
                null_mut()
            } else {
                MonitorFromRect(&r, MONITOR_DEFAULTTONULL)
            };
            let is_fullscreen = !fullscreen.is_null() && monitor == fullscreen;
            let native_tray = !tray_monitor.is_null() && monitor == tray_monitor;
            let scale = s.monitor.scale;
            let w = (r.right - r.left) as f32 / scale;
            let h = (r.bottom - r.top) as f32 / scale;
            let x = (pt.x - r.left) as f32 / scale;
            let y = (pt.y - r.top) as f32 / scale;
            let inside = pt.x >= r.left && pt.x < r.right && pt.y >= r.top && pt.y < r.bottom;
            let bar = self.config.bar_height;
            let center =
                hover::CenterControls::new(w, bar, self.config.compact_scale, self.status.slots());
            let notch_layout = s.monitor.notch_layout(&self.config, s.notch_view);
            let at_edge = inside && pt.y == r.top;
            let picking_city = self.panel.open == Some((i, panels::Kind::WeatherCity));
            let power_open = self.panel.open.is_some_and(|(monitor, kind)| {
                monitor == i && matches!(kind, panels::Kind::Power | panels::Kind::PipNotice)
            });
            let slider_held = self.notch_volume.dragging(s.top);
            let over_popup = inside
                && y >= bar - 1.
                && (x - w / 2.).abs() < notch_layout.width / 2. + 4.
                && y < bar + notch_layout.body_height + 4.;
            let over_trigger = inside
                && center
                    .buttons(show_media_indicator && prefs.notch)
                    .any(|button| button.contains(x, y));
            let lost_focus =
                !s.previous_focus.is_null() && !foreground.is_null() && foreground != s.top;
            // A press inside the calendar may still be held after the weather panel shrinks.
            s.notch_switch_pressed &= left_down;
            let outside_press = (right_down || left_down && !s.notch_switch_pressed)
                && !over_popup
                && !over_trigger;
            if s.notch_tab.is_some_and(|view| !view.available(prefs.notch))
                || is_fullscreen
                || (!picking_city && !slider_held && (lost_focus || outside_press))
            {
                s.notch_tab = None;
            }
            if s.was_desktop
                && !desktop
                && !self.config.top_always_visible
                && !at_edge
                && !picking_city
                && !power_open
                && s.notch_tab.is_none()
            {
                s.top_gate.reset();
                s.top_open = false;
            }
            let over_top = slider_held
                || picking_city
                || power_open
                || s.notch_tab.is_some()
                || inside && (at_edge || s.top_open && y < bar);
            s.was_desktop = desktop;
            let top = s.top_gate.update(
                prefs.top && !is_fullscreen,
                desktop || self.config.top_always_visible,
                over_top,
                now,
                self.config.show_delay,
                self.config.hide_delay,
            );
            if !top {
                s.notch_tab = None;
            }
            let expanded = s.notch_tab.is_some();
            let view = s.notch_tab.unwrap_or(s.notch_view);
            let previous = std::mem::replace(&mut s.notch_view, view);
            if !self.config.animations
                || !top
                || !s.top_open
                || !prefs.notch
                || expanded != s.expanded
            {
                s.notch_transition = None;
            } else if view != previous {
                s.notch_transition = Some((previous, now));
            }
            let outgoing = s.notch_transition.map(|(view, _)| view);
            if !expanded || (view != NotchView::Clipboard && outgoing != Some(NotchView::Clipboard))
            {
                s.clipboard.reset();
            }
            if !expanded
                || (view != NotchView::Notifications && outgoing != Some(NotchView::Notifications))
            {
                s.notifications.close();
            }
            if !expanded {
                s.restore_notch_focus();
            }
            let list_changed = expanded
                && match view {
                    NotchView::Clipboard => s.clipboard.poll(now),
                    NotchView::Notifications => s.notifications.poll(now),
                    _ => false,
                };
            let preview_hold = self.preview.holds(i, pt);
            let over_dock = layout.hit_trigger(
                x,
                y,
                w,
                h,
                inside,
                s.dock_open,
                self.config.dock_bottom_offset,
                self.config.dock_trigger_width,
                self.config.dock_trigger_height,
            ) || preview_hold
                || dock_context
                || self.shelf.holds_dock(i, pt)
                || self
                    .dock_press
                    .as_ref()
                    .is_some_and(|press| press.hwnd == s.dock);
            let dock = s.dock_gate.update(
                behavior::dock_can_show(prefs.dock, native_tray, is_fullscreen),
                // The auto-hidden mode stays hidden even on the desktop
                // until the mouse reaches the bottom activation strip.
                self.config.dock_always_visible || self.installer_appearance.is_some(),
                over_dock,
                now,
                if left_down {
                    0
                } else {
                    self.config.show_delay
                },
                self.config.hide_delay,
            );
            let previous_fill = s.dock_fill.amount(now);
            let fill = behavior::dock_maximized_fill(
                self.config.dock_always_visible,
                dock,
                self.config.dock_fill_maximized,
                maximized_monitors.contains(&monitor),
            );
            s.dock_fill
                .set(
                    fill,
                    now,
                    self.config.dock_always_visible && self.config.animations && dock && s.dock_open,
                );
            let layer_changed = s.dock_drag_window != moving && dock::set_layer(s.dock, moving);
            if layer_changed {
                s.dock_drag_window = moving;
                self.frost.backdrops.hide(s.dock);
            }
            let hover = if dock
                && inside
                && (x - w / 2.).abs() < layout.width / 2.
                && y >= h - self.config.dock_bottom_offset - layout.height
                && y < h - self.config.dock_bottom_offset
            {
                layout
                    .click_index(
                        x - (w - layout.width) / 2.,
                        y - (h - self.config.dock_bottom_offset - layout.height),
                    )
                    .map_or(-1, |index| index as i32)
            } else {
                -1
            };
            if hover >= 0 && self.dock_press.is_none() && !dock_context {
                preview_candidate = Some((i, hover as usize));
            }
            let top_hover = if top && inside {
                let layout = s.monitor.notch_layout(&self.config, view);
                if expanded && view == NotchView::Weather && y >= layout.body_top(bar) {
                    let (x, y) = layout.point(w, bar, x, y);
                    weather::city_button(x, y)
                } else if expanded && view.uses_focus() && y >= layout.body_top(bar) {
                    -1
                } else {
                    center
                        .buttons(show_media_indicator)
                        .find(|b| (b.id == hover::CLOCK || prefs.notch) && b.contains(x, y))
                        .map_or_else(
                            || {
                                hover::status_hit(
                                    w,
                                    bar,
                                    expanded,
                                    layout.scale,
                                    x,
                                    y,
                                    self.status.slots(),
                                )
                            },
                            |b| b.id,
                        )
                }
            } else {
                -1
            };
            let redraw_top = force
                || top_hover != s.top_hover
                || changed
                || top != s.top_open
                || expanded != s.expanded
                || clock_changed
                || top && (IsWindowVisible(s.top) == 0 || IsIconic(s.top) != 0)
                || list_changed
                || previous != view
                || weather_changed && view == NotchView::Weather
                || expanded && view == NotchView::Music && second_changed && self.playing;
            let redraw_dock = force
                || installer_style_changed
                || apps_changed
                || layer_changed
                || s.dock_fill.amount(now) != previous_fill
                || dock != s.dock_open
                || hover != s.hover
                || dock && IsWindowVisible(s.dock) == 0;
            let dock_just_opened = dock && !s.dock_open;
            s.top_open = top;
            s.expanded = expanded;
            s.dock_open = dock;
            let smooth = self.config.animations && !is_fullscreen;
            s.top_reveal.set(top, now, smooth);
            s.dock_reveal.set(dock, now, smooth && !native_tray);
            s.notch_reveal.set(expanded, now, smooth);
            s.hover = hover;
            s.top_hover = top_hover;
            if !top && !s.top_reveal.active() {
                self.frost.backdrops.hide(s.top);
                if IsWindowVisible(s.top) != 0 {
                    ShowWindow(s.top, SW_HIDE);
                }
                if IsWindowVisible(s.motion) != 0 {
                    ShowWindow(s.motion, SW_HIDE);
                }
                if IsWindowVisible(s.wave) != 0 {
                    ShowWindow(s.wave, SW_HIDE);
                }
            }
            if !dock && !s.dock_reveal.active() {
                self.frost.backdrops.hide(s.dock);
                if IsWindowVisible(s.dock) != 0 {
                    ShowWindow(s.dock, SW_HIDE);
                }
            }
            animate |= top
                && prefs.notch
                && self.playing
                && self.config.animations
                && (self.config.clock_options.media_indicator
                    || expanded && view == NotchView::Music);
            if redraw_top && top {
                self.draw_top(i);
                ShowWindow(self.surfaces[i].top, SW_SHOWNOACTIVATE);
                self.draw_motion(i);
            }
            if redraw_dock && dock {
                self.draw_dock(i);
                if dock_just_opened && !self.config.dock_always_visible {
                    // Re-raise without taking input focus above normal/maximized
                    // windows. Fullscreen games are blocked by dock_can_show.
                    SetWindowPos(
                        self.surfaces[i].dock,
                        HWND_TOPMOST,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                    );
                }
                ShowWindow(self.surfaces[i].dock, SW_SHOWNOACTIVATE);
            }
        }
        self.tick_shelf(pt, now, fullscreen);
        if let Some(press) = &self.dock_press {
            let open = self
                .surfaces
                .iter()
                .position(|surface| surface.dock == press.hwnd && surface.dock_open);
            if open.is_none() || press.button_released() {
                self.cancel_dock_press();
                if let Some(i) = open {
                    self.draw_dock(i);
                }
            }
        }
        self.layout_taskbar_widget(now);
        self.poll_notch_volume(now);
        self.update_tray_tooltip(now, pt);
        self.preview.observe(
            preview_candidate,
            pt,
            now,
            &self.surfaces,
            &self.pins,
            &self.config,
        );
        for h in &self.hidden_taskbars {
            if IsWindowVisible(*h) != 0 && !self.temporary_taskbar(*h) {
                ShowWindow(*h, SW_HIDE);
            }
        }
        if self.render_dir.is_none() {
            self.workspace.sync(
                &self.surfaces,
                &self.config,
                &self.hidden_taskbars,
                self.pins.len(),
                now,
                force,
            );
        }
        if animate != self.animation_timer {
            if animate {
                // Do not mark the timer active if Windows failed to create it:
                // the next UI tick must be allowed to retry.
                self.animation_timer = SetTimer(self.controller, 2, 40, None) != 0;
            } else {
                KillTimer(self.controller, 2);
                self.animation_timer = false;
            }
        }
        self.schedule_visibility();
    }

    unsafe fn count_start_app_usage(&mut self, second: u64) {
        if self.config.start_frequent && !matches!(self.panel.open, Some((_, panels::Kind::Start)))
        {
            let mut input = LASTINPUTINFO {
                cbSize: size_of::<LASTINPUTINFO>() as u32,
                dwTime: 0,
            };
            if GetLastInputInfo(&mut input) != 0
                && (GetTickCount64() as u32).wrapping_sub(input.dwTime) < 300_000
            {
                let foreground = GetAncestor(GetForegroundWindow(), GA_ROOTOWNER);
                if let Some(window) = self
                    .running
                    .windows
                    .iter()
                    .find(|window| window.hwnd == foreground)
                {
                    let id = window.app_id.as_deref();
                    let exact_app = id.is_some_and(|id| {
                        id.contains('!') || id.to_ascii_lowercase().contains("_crx_")
                    });
                    let keys = [
                        apps::usage_key(id, ""),
                        (!exact_app && !window.path.is_empty()).then(|| window.key.clone()),
                    ];
                    for key in keys.into_iter().flatten() {
                        let seconds = self.config.start_app_usage.entry(key).or_default();
                        *seconds = seconds.saturating_add(1);
                        self.usage_dirty = true;
                    }
                }
            }
        }
        if second % 30 == 0 && self.usage_dirty && self.config.save() {
            self.usage_dirty = false;
        }
    }

    pub unsafe fn schedule_visibility(&mut self) {
        let active = self.panel_visibility_active()
            || self.preview.visibility_active()
            || self.settings_reveal.active()
            || self.surfaces.iter().any(|s| {
                s.top_reveal.active()
                    || s.dock_reveal.active()
                    || s.dock_fill.active()
                    || s.notch_reveal.active()
                    || s.notch_transition.is_some()
            });
        if active != self.visibility_timer {
            if active {
                self.visibility_timer = SetTimer(self.controller, 3, 15, None) != 0;
            } else {
                KillTimer(self.controller, 3);
                self.visibility_timer = false;
            }
        }
    }

    pub unsafe fn animate_visibility(&mut self) {
        let now = self.started.elapsed().as_millis() as u64;
        self.animate_panel_visibility(now);
        self.preview.animate_visibility(now);
        self.animate_settings_visibility(now);
        for i in 0..self.surfaces.len() {
            let s = &mut self.surfaces[i];
            let top = s.top_reveal.step(now);
            let notch = s.notch_reveal.step(now);
            let dock = s.dock_reveal.step(now) | s.dock_fill.step(now);
            let transition = s.notch_transition.is_some();
            if s.notch_transition.is_some_and(|(from, at)| {
                now.saturating_sub(at) >= s.notch_view.transition_ms(from)
            }) {
                s.notch_transition = None;
            }
            if top || notch || transition {
                if !s.top_open && !s.top_reveal.active() {
                    self.frost.backdrops.hide(s.top);
                    ShowWindow(s.top, SW_HIDE);
                    ShowWindow(s.motion, SW_HIDE);
                    ShowWindow(s.wave, SW_HIDE);
                } else {
                    self.draw_top(i);
                    self.draw_motion(i);
                }
            }
            if dock {
                let s = &self.surfaces[i];
                if !s.dock_open && !s.dock_reveal.active() {
                    self.frost.backdrops.hide(s.dock);
                    ShowWindow(s.dock, SW_HIDE);
                } else {
                    self.draw_dock(i);
                }
            }
        }
        self.schedule_visibility();
    }
    pub unsafe fn animate(&self) {
        for (i, s) in self.surfaces.iter().enumerate() {
            if s.top_open && self.prefs(i).notch {
                self.draw_motion(i);
            }
        }
    }
    pub fn cover_color(&self) -> u32 {
        self.artwork
            .as_ref()
            .map(|a| a.color)
            .unwrap_or_else(|| theme::normalize_accent(self.config.accent))
    }
    pub fn position(&self) -> i64 {
        let elapsed = if self.playing {
            (self.media_received.elapsed().as_secs_f64() * 10_000_000.) as i64
        } else {
            0
        };
        (self.media.position + elapsed).clamp(0, self.media.duration.max(0))
    }
    pub fn theme_tint(&self, dock: bool) -> u32 {
        let base = if dock {
            self.config.dock_color
        } else {
            self.config.top_color
        };
        let glass = if dock {
            self.config.dock_glass
        } else {
            self.config.top_glass
        };
        let ratio = if dock {
            self.config.dock_transparency
        } else {
            self.config.transparency
        };
        let tint = if glass {
            theme::transparent_tint(base, ratio)
        } else {
            theme::alpha(base, 255)
        };
        theme::frost_tint(
            tint,
            if dock {
                self.config.dock_frosted
            } else {
                self.config.top_frosted
            },
        )
    }
    pub unsafe fn refresh_system_theme(&mut self) {
        if self.config.follow_windows {
            let t = theme::system();
            self.config.accent = t.accent;
            self.config.top_color = t.surface;
            self.config.dock_color = t.surface;
            self.changed();
        }
    }
}
