use super::*;
impl App {
    unsafe fn render_cover(&self, c: &Canvas, x: f32, y: f32, size: f32) {
        if let Some(art) = &self.artwork {
            c.artwork(art, x, y, size);
        } else {
            let base = self.config.top_color;
            c.rect(
                x,
                y,
                size,
                size,
                size / 6.,
                theme::mix(base, self.config.accent, 0.3),
            );
            c.glyph(
                "\u{E8D6}",
                x + size * 0.22,
                y + size * 0.22,
                size * 0.55,
                theme::foreground(base),
            );
        }
    }
    unsafe fn draw_notch_content(&self, c: &Canvas, s: &Surface, w: f32, view: NotchView) {
        let bar = self.config.bar_height;
        let layout = s.monitor.notch_layout(&self.config, view);
        let ns = layout.scale;
        let nw = layout.width;
        let fg = theme::foreground(self.config.top_color);
        let muted = theme::muted(self.config.top_color);
        let weather = view == NotchView::Weather;
        let accent = if weather {
            theme::normalize_accent(self.config.accent)
        } else {
            self.cover_color()
        };
        let mut save = 0;
        GdipSaveGraphics(c.g, &mut save);
        GdipTranslateWorldTransform(
            c.g,
            (w - nw) / 2.,
            layout.body_top(bar) - 32. * ns,
            MatrixOrderPrepend,
        );
        GdipScaleWorldTransform(c.g, ns, ns, MatrixOrderPrepend);

        if view == NotchView::Clipboard {
            s.clipboard.draw(c, self.config.top_color);
        } else if view == NotchView::Notifications {
            s.notifications.draw(c, self.config.top_color);
        } else if view == NotchView::Calendar {
            calendar::place_content(c);
            s.calendar.draw(
                c,
                self.config.top_color,
                theme::normalize_accent(self.config.accent),
                &self.config.calendar_events,
            );
        } else if view == NotchView::Notes {
            s.notes.draw(
                c,
                self.config.top_color,
                theme::normalize_accent(self.config.accent),
                &self.config.note_text,
                self.config.note_style,
            );
        } else if weather {
            self.weather.draw(
                c,
                self.config.weather_city.as_ref(),
                fg,
                muted,
                accent,
                s.top_hover == weather::CITY_BUTTON,
            );
        } else {
            self.render_cover(c, 24., 53., 86.);
            let title = self
                .media
                .title
                .lines()
                .next()
                .filter(|line| !line.is_empty())
                .unwrap_or("Müzik");
            c.text_line(title, 132., 59., 350., 23., fg, true);
            let artist = self
                .media
                .artist
                .lines()
                .next()
                .filter(|line| !line.is_empty())
                .unwrap_or(if self.media.title.is_empty() {
                    "Medya oynatılmıyor"
                } else if self.playing {
                    "Oynatılıyor"
                } else {
                    "Duraklatıldı"
                });
            c.text_line(artist, 133., 95., 350., 13., muted, false);
            self.notch_volume.draw(c, fg, muted, accent);
            c.glyph("\u{E892}", 322., 126., 22., fg);
            c.glyph(
                if self.playing { "\u{E769}" } else { "\u{E768}" },
                383.,
                121.,
                30.,
                fg,
            );
            c.glyph("\u{E893}", 450., 126., 22., fg);
            c.text(
                &format!(
                    "{} / {}",
                    media_time(self.position()),
                    media_time(self.media.duration)
                ),
                24.,
                193.,
                270.,
                11.,
                muted,
                false,
            );
            if pip::supported(&self.media) {
                if s.top_hover == pip::BUTTON {
                    c.rect(306., 188., 112., 28., 7., theme::alpha(fg, 28));
                }
                c.glyph("\u{E8A7}", 311., 194., 12., fg);
                c.text_line("Resim içinde Resim", 327., 193., 91., 10., fg, false);
            }
            c.text("Ayarlar  ↗", 438., 193., 100., 11., accent, false);
        }

        GdipRestoreGraphics(c.g, save);
    }

    pub unsafe fn draw_top(&self, i: usize) {
        let s = &self.surfaces[i];
        let prefs = self.prefs(i);
        let r = s.monitor.rect;
        let dpi = s.monitor.scale;
        let now = self.started.elapsed().as_millis() as u64;
        let visibility = if s.top.is_null() {
            1.
        } else {
            s.top_reveal.amount(now)
        };
        let top = r.top - ((1. - visibility) * 13. * dpi).round() as i32;
        let w = (r.right - r.left) as f32 / dpi;
        let bar = self.config.bar_height;
        let expansion = if s.top.is_null() {
            f32::from(s.expanded)
        } else {
            s.notch_reveal.amount(now)
        };
        let layout = s.monitor.notch_layout(&self.config, s.notch_view);
        let ns = layout.scale;
        let transition = s.notch_transition.map(|(from, start)| {
            let t = (now.saturating_sub(start) as f32 / s.notch_view.transition_ms(from) as f32)
                .min(1.);
            (from, t * t * (3. - 2. * t))
        });
        let slide = transition
            .filter(|(from, _)| s.notch_view.wide() || from.wide())
            .map(|(_, blend)| blend);
        let next = (layout.width, layout.body_height);
        // Resize the native glass once instead of rebuilding its path and region on every frame.
        let resize = transition.filter(|_| slide.is_none() || !self.config.top_frosted);
        let (shape_width, shape_height) = resize.map_or(next, |(previous, blend)| {
            let before = s.monitor.notch_layout(&self.config, previous);
            (
                before.width + (next.0 - before.width) * blend,
                before.body_height + (next.1 - before.body_height) * blend,
            )
        });
        let nh = bar + shape_height * expansion;
        let c = Canvas::new(
            r.right - r.left,
            ((if s.notch_view.available(prefs.notch) {
                nh
            } else {
                bar
            }) * dpi)
                .ceil() as i32,
            dpi,
        )
        .with_press(self.control_press(s.top));
        let fg = theme::foreground(self.config.top_color);
        let muted = theme::muted(self.config.top_color);
        let weather = s.notch_view == NotchView::Weather;
        let accent = if weather {
            theme::normalize_accent(self.config.accent)
        } else {
            self.cover_color()
        };
        let expanded_shape = s.notch_view.available(prefs.notch) && expansion > 0.;
        let rounding = if expanded_shape {
            self.config.panel_radius(1.)
        } else {
            0.
        };
        let path = if expanded_shape {
            top_outline(w, shape_width, nh, bar, rounding, dpi)
        } else {
            top_bar_outline(w, bar, dpi)
        };
        if self.config.top_frosted {
            self.frost.backdrops.sync(
                s.top,
                &c,
                POINT { x: r.left, y: top },
                path,
                dpi,
                [
                    bar.to_bits(),
                    dpi.to_bits(),
                    if expanded_shape {
                        shape_width.to_bits()
                    } else {
                        0
                    },
                    rounding.to_bits(),
                ],
                255,
            );
        } else {
            self.frost.backdrops.hide(s.top);
        }
        c.fill(path, self.theme_tint(false));
        let music = f32::from(s.notch_view == NotchView::Music);
        let music_weight =
            transition
                .filter(|_| slide.is_none())
                .map_or(music, |(previous, blend)| {
                    f32::from(previous == NotchView::Music) * (1. - blend) + music * blend
                });
        if s.expanded && music_weight > 0. && self.config.glow && self.artwork.is_some() {
            c.glow(
                path,
                (w - shape_width) / 2. - shape_width * 0.22,
                bar - nh * 0.4,
                shape_width * 1.45,
                nh * 1.8,
                self.cover_color(),
                (f32::from(self.config.glow_intensity) * music_weight).round() as u8,
            );
        }
        // A single shape and a single fill keep glass opacity continuous at the shoulders.
        let mixer_open = self.panel.open == Some((i, panels::Kind::Mixer));
        let power_open = self.panel.open == Some((i, panels::Kind::Power));
        let by = (bar - 20.) / 2.;
        let power_accent = theme::mix(theme::normalize_accent(self.config.accent), fg, 0.38);
        let center =
            hover::CenterControls::new(w, bar, self.config.compact_scale, self.status.slots());
        for b in
            hover::status_buttons(w, bar, false, ns, self.status.slots())
                .into_iter()
                .chain(center.buttons(
                    self.playing && prefs.notch && self.config.clock_options.media_indicator,
                ))
        {
            if (s.top_hover == b.id
                || (b.id == 3 && mixer_open)
                || (b.id == hover::CLOCK && s.notch_tab == Some(NotchView::Calendar))
                || (b.id == hover::POWER && power_open))
                && !c.pressed(b.x, b.y, b.w, b.h)
            {
                c.rect(b.x, b.y, b.w, b.h, 6., theme::alpha(fg, 30));
            }
            let glyph_x = b.x + (b.w - 16.) / 2.;
            let glyph_y = by + 1.;
            match b.id {
                1 => c.glyph("\u{E70D}", glyph_x, glyph_y, 16., fg),
                2 => c.glyph(
                    self.status.network.glyph(),
                    glyph_x,
                    glyph_y,
                    16.,
                    if self.status.network == status::Network::WifiIdle {
                        muted
                    } else {
                        fg
                    },
                ),
                3 => c.glyph(
                    "\u{E767}",
                    glyph_x,
                    glyph_y,
                    16.,
                    if mixer_open { accent } else { fg },
                ),
                4 => {
                    c.glyph(self.status.battery_glyph(), b.x + 3., glyph_y, 15., fg);
                    if let Some(percent) = self.status.percent {
                        c.centered_text_line(
                            &format!("{percent}%"),
                            b.x + 17.,
                            by + 1.,
                            b.w - 17.,
                            11.,
                            fg,
                            false,
                        );
                    } else {
                        c.centered_text_line("–", b.x + 17., by + 1., b.w - 17., 11., muted, false);
                    }
                }
                hover::BLUETOOTH => c.glyph(
                    "\u{E702}",
                    glyph_x,
                    glyph_y,
                    16.,
                    if self.status.bluetooth == Some(true) {
                        fg
                    } else {
                        muted
                    },
                ),
                hover::AIRPLANE => c.glyph("\u{E709}", glyph_x, glyph_y, 16., fg),
                hover::POWER => power_menu::draw_top_icon(
                    &c,
                    b.x + b.w / 2.,
                    b.y + b.h / 2.,
                    if power_open { power_accent } else { fg },
                ),
                _ => {}
            }
        }
        c.text("Umay Dock", 16., by, 80., 13., fg, true);
        self.draw_tray_pins(&c, i, w, bar, fg);
        let clock_font = if self.config.clock_options.show_seconds
            && self.config.clock_options.show_date
            && !self.config.clock_options.twenty_four_hours
        {
            center.font * 0.82
        } else {
            center.font
        };
        c.centered_text_line(
            &self.clock,
            center.clock.x,
            (bar - clock_font * 1.45) / 2.,
            center.clock.w,
            clock_font,
            fg,
            true,
        );
        let indicator = if s.top_hover == hover::SHOW_DESKTOP && !c.pressed(w - 17., 0., 17., bar) {
            fg
        } else {
            muted
        };
        c.rect(w - 8., bar * 0.25, 2., bar * 0.5, 1., indicator);
        if expanded_shape {
            let mut save = 0;
            GdipSaveGraphics(c.g, &mut save);
            GdipSetClipPath(c.g, path, CombineModeIntersect);
            let tabs_bottom = layout.body_top(bar);
            let icon = 16_f32.min(22. * ns);
            let icon_y = (bar + tabs_bottom - icon) / 2.;
            let tab_width = (38. * ns - 2.).min(30.);
            let selected = s.notch_view.tab();
            for (n, g) in [
                Some("\u{E787}"),
                Some("\u{E8D6}"),
                Some("\u{E70F}"),
                Some("\u{E7ED}"),
                Some("\u{E8C8}"),
                Some("\u{E713}"),
            ]
            .iter()
            .enumerate()
            {
                let center = hover::module_x(w, ns, n) + 8.;
                let x = center - icon / 2.;
                let color = if n == selected { accent } else { muted };
                let tab_top = bar + 3. * ns;
                if s.top_hover == hover::TABS[n]
                    && !c.pressed(center - tab_width / 2., tab_top, tab_width, 28. * ns)
                {
                    c.rect(
                        center - tab_width / 2.,
                        tab_top,
                        tab_width,
                        28. * ns,
                        6.,
                        theme::alpha(fg, 25),
                    );
                }
                if let Some(glyph) = g {
                    c.glyph(glyph, x, icon_y, icon, color);
                } else {
                    weather::symbol(&c, 2, x, icon_y, icon, fg);
                }
            }
            if selected < hover::TABS.len() {
                c.rect(
                    hover::module_x(w, ns, selected) + 1.,
                    tabs_bottom - 3. * ns,
                    13.,
                    2.,
                    1.,
                    accent,
                );
            }
            GdipSetClipRect(
                c.g,
                0.,
                tabs_bottom,
                w,
                (nh - tabs_bottom).max(0.),
                CombineModeIntersect,
            );
            if let Some(blend) = slide {
                GdipTranslateWorldTransform(c.g, 0., -9. * (1. - blend), MatrixOrderPrepend);
                self.draw_notch_content(&c, s, w, s.notch_view);
            } else if let Some((previous, blend)) = transition {
                let layer_width = layout
                    .width
                    .max(s.monitor.notch_layout(&self.config, previous).width);
                let left = (w - layer_width) / 2.;
                let width = (layer_width * dpi).ceil() as i32;
                for (view, opacity) in [(previous, 1. - blend), (s.notch_view, blend)] {
                    if opacity <= 0. {
                        continue;
                    }
                    let content = Canvas::new(width, c.h, dpi);
                    self.draw_notch_content(&content, s, layer_width, view);
                    c.blend_layer(&content, left, opacity);
                }
            } else {
                self.draw_notch_content(&c, s, w, s.notch_view);
            }
            GdipRestoreGraphics(c.g, save);
        }
        GdipDeletePath(path);
        if let Some(dir) = &self.render_dir {
            c.save(
                &dir.join(if s.notch_view == NotchView::Notes && s.expanded {
                    "panel-notes.png"
                } else if s.notch_view == NotchView::Calendar && s.expanded {
                    "panel-calendar.png"
                } else if weather && s.expanded {
                    "notch-weather.png"
                } else if s.expanded {
                    "notch-expanded.png"
                } else if self.playing && prefs.notch && self.config.clock_options.media_indicator {
                    "notch-compact-playing.png"
                } else {
                    "notch-compact.png"
                }),
            );
        }
        let alpha = if self.config.top_frosted {
            255
        } else {
            (visibility * 255.).max(4.) as u8
        };
        c.present_alpha(s.top, r.left, top, alpha);
    }
    pub unsafe fn draw_motion(&self, i: usize) {
        let s = &self.surfaces[i];
        if !s.top_open || !self.prefs(i).notch || s.top_reveal.active() {
            ShowWindow(s.motion, SW_HIDE);
            ShowWindow(s.wave, SW_HIDE);
            return;
        }
        let phase = if self.playing && self.config.animations {
            self.started.elapsed().as_secs_f32() * 5.
        } else {
            0.
        };
        if self.playing && self.config.clock_options.media_indicator {
            self.draw_media_indicator(s, phase);
        } else {
            ShowWindow(s.motion, SW_HIDE);
        }
        if s.expanded
            && s.notch_view == NotchView::Music
            && !s.notch_reveal.active()
            && s.notch_transition.is_none()
        {
            self.draw_media_wave(s, phase);
        } else {
            ShowWindow(s.wave, SW_HIDE);
        }
    }

    unsafe fn draw_media_indicator(&self, s: &Surface, phase: f32) {
        let r = s.monitor.rect;
        let dpi = s.monitor.scale;
        let bar = self.config.bar_height;
        let screen_width = (r.right - r.left) as f32 / dpi;
        let center = hover::CenterControls::new(
            screen_width,
            bar,
            self.config.compact_scale,
            self.status.slots(),
        );
        let scale = center.motion / 30.;
        let unit = dpi * scale;
        let gif = self.dancer.animation(self.config.music_indicator);
        let (width, height) = gif.map_or((30., 30.), |gif| gif.fit(30.));
        let c = Canvas::new(
            (width * unit).ceil() as i32,
            (height * unit).ceil() as i32,
            unit,
        );
        let elapsed = if self.config.animations {
            self.media_play_started.elapsed()
        } else {
            std::time::Duration::ZERO
        };
        if gif.is_none_or(|gif| !gif.draw(&c, width, height, elapsed)) {
            let color = theme::mix(
                self.cover_color(),
                theme::foreground(self.config.top_color),
                0.30,
            );
            for n in 0..4 {
                let h = 7. + (phase * 1.4 + n as f32 * 1.6).sin().abs() * 15.;
                c.rect(3. + n as f32 * 6., (30. - h) / 2., 2.5, h, 1.25, color);
            }
        }
        let x = r.left
            + ((center.indicator.x + (center.indicator.w - width * scale) / 2.) * dpi).round()
                as i32;
        let y = r.top + ((bar - height * scale) / 2. * dpi).round() as i32;
        self.present_media_motion(&c, s.motion, x, y, "equalizer.png");
    }

    unsafe fn draw_media_wave(&self, s: &Surface, phase: f32) {
        let r = s.monitor.rect;
        let dpi = s.monitor.scale;
        let layout = s.monitor.notch_layout(&self.config, NotchView::Music);
        let unit = dpi * layout.scale;
        let c = Canvas::new(
            (490. * unit).ceil() as i32,
            (26. * unit).ceil() as i32,
            unit,
        );
        let pos = if self.media.duration > 0 {
            self.position() as f32 / self.media.duration as f32
        } else {
            0.
        };
        c.wave(
            488.,
            13.,
            pos,
            phase,
            if self.playing { 3.8 } else { 0. },
            self.cover_color(),
        );
        let x = r.left + (r.right - r.left) / 2 - (245. * unit).round() as i32;
        let y = r.top
            + (layout.body_top(self.config.bar_height) * dpi + (174. - 32. - 13.) * unit).round()
                as i32;
        self.present_media_motion(&c, s.wave, x, y, "wave.png");
    }

    unsafe fn present_media_motion(
        &self,
        canvas: &Canvas,
        window: HWND,
        x: i32,
        y: i32,
        name: &str,
    ) {
        if let Some(dir) = &self.render_dir {
            canvas.save(&dir.join(name));
        }
        if !window.is_null() {
            canvas.present(window, x, y);
            SetWindowPos(
                window,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
    }
    pub unsafe fn draw_dock(&self, i: usize) {
        let s = &self.surfaces[i];
        let r = s.monitor.rect;
        let dpi = s.monitor.scale;
        let layout = self.dock_layout((r.right - r.left) as f32 / dpi);
        let now = self.started.elapsed().as_millis() as u64;
        let fill = s.dock_fill.amount(now);
        let frame = layout.frame(r.right - r.left, dpi, self.config.dock_bottom_offset, fill);
        let c = Canvas::new(frame.width, frame.height, dpi).with_press(
            self.control_press(s.dock)
                .map(|(x, y)| (x - frame.icon_offset, y)),
        );
        let width = frame.width as f32 / dpi;
        let height = frame.height as f32 / dpi;
        let edge = 1. - fill * (1. + 1. / dpi);
        let radius = self
            .config
            .dock_radius(layout.width - 2., layout.height - 1.)
            * (1. - fill);
        let path = dock_outline(width, height, radius, dpi, edge);
        let x = r.left + frame.left;
        let visibility = if s.dock.is_null() {
            1.
        } else {
            s.dock_reveal.amount(now)
        };
        let y = r.bottom - layout.bottom_clearance(dpi, self.config.dock_bottom_offset)
            + ((1. - visibility) * 22. * dpi).round() as i32;
        if self.config.dock_frosted {
            self.frost.backdrops.sync(
                s.dock,
                &c,
                POINT { x, y },
                path,
                dpi,
                [
                    radius.to_bits(),
                    fill.to_bits(),
                    edge.to_bits(),
                    dpi.to_bits(),
                ],
                255,
            );
        } else {
            self.frost.backdrops.hide(s.dock);
        }
        let fg = theme::foreground(self.config.dock_color);
        let tint = self.theme_tint(true);
        let surface = theme::alpha(theme::mix(tint, fg, 0.035), ((tint >> 24) as u8).max(1));
        c.fill(path, surface);
        GdipDeletePath(path);
        if self.config.dock_border {
            let width = self.config.dock_border_width;
            let half = width / 2.;
            let top = (half - 1. / dpi).max(0.);
            let inset = (edge + half).max(0.);
            let border = rounded(
                inset,
                top,
                width - inset * 2.,
                height - top - inset,
                (radius - half).max(0.),
            );
            c.stroke(border, self.config.dock_border_color, width);
            GdipDeletePath(border);
        }
        GdipTranslateWorldTransform(c.g, frame.icon_offset as f32 / dpi, 0., MatrixOrderPrepend);
        let drag = self
            .dock_press
            .as_ref()
            .filter(|press| press.hwnd == s.dock && press.dragging);
        let accent = theme::normalize_accent(self.config.accent);
        let foreground = GetForegroundWindow();
        let owner = GetAncestor(foreground, GA_ROOTOWNER);
        let size = layout.icon;
        let icon_y = (layout.height - size) / 2. - 3.;
        let indicator_bottom = if self.config.dock_border {
            (self.config.dock_border_width + 2.).max(5.)
        } else {
            5.
        };
        for (n, pin) in self.pins.iter().enumerate() {
            let slot = layout.padding + n as f32 * layout.step;
            let center = slot + size / 2.;
            let hovered = s.hover == n as i32 && !c.pressed(slot, 0., layout.step, layout.height);
            let dragging = drag.is_some_and(|press| press.index == n);
            if dragging || (drag.is_none() && hovered) {
                let tile = (size + 12.).min(layout.step);
                c.rect(
                    center - tile / 2.,
                    icon_y - 5.,
                    tile,
                    size + 10.,
                    12.,
                    theme::alpha(fg, if dragging { 34 } else { 22 }),
                );
            }
            if let Some(image) = &pin.image {
                c.app_icon(image, slot, icon_y, size);
            } else {
                c.icon(pin.icon, slot, icon_y, size);
            }
            if pin.running.iter().any(|&window| IsWindow(window) != 0) {
                let active = pin.running.contains(&foreground) || pin.running.contains(&owner);
                let width = if active { 10. } else { 4. };
                let color = if active {
                    accent
                } else {
                    theme::alpha(accent, 174)
                };
                c.rect(
                    center - width / 2.,
                    layout.height - indicator_bottom - 4.,
                    width,
                    4.,
                    2.,
                    color,
                );
            }
        }
        if let Some((press, slot)) = drag
            .and_then(|press| press.over.map(|slot| (press, slot)))
            .filter(|(press, slot)| press.index != *slot)
        {
            let start = layout.padding + slot as f32 * layout.step;
            let gap = layout.step - layout.icon;
            let x = if slot < press.index {
                start - gap / 2.
            } else {
                start + layout.icon + gap / 2.
            };
            c.rect(x - 1., 10., 2., layout.height - 20., 1., self.config.accent);
        }
        if layout.count == 0 {
            c.centered_text_line(
                "Uygulamayı bırak",
                0.,
                (layout.height - 16.) / 2.,
                layout.width,
                11.,
                fg,
                true,
            );
        }
        if let Some(dir) = &self.render_dir {
            c.save(&dir.join("dock.png"));
        }
        let alpha = if self.config.dock_frosted {
            255
        } else {
            (visibility * 255.).max(4.) as u8
        };
        c.present_alpha(s.dock, x, y, alpha);
    }
}
