//! Native DWM thumbnails. No capture session, screenshot, or background image stream.
use super::*;
use windows_sys::Win32::Graphics::Dwm::*;

const TILE_WIDTH: f32 = 320.;
const TILE_HEIGHT: f32 = 180.;
const TILE_GAP: f32 = 8.;
const FRAME_BORDER: f32 = 2.;
const TITLE_HEIGHT: f32 = 28.;
const MIN_CARD_WIDTH: f32 = 128.;
const CLOSE_WIDTH: f32 = 30.;
const CARD_WIDTH: f32 = TILE_WIDTH + FRAME_BORDER * 2.;

struct Card {
    bounds: RECT,
    thumbnail: RECT,
}

fn pack_cards(sizes: &[(i32, i32)], gap: i32, scale: f32) -> Vec<Card> {
    let border = (FRAME_BORDER * scale).round() as i32;
    let header = ((TITLE_HEIGHT + FRAME_BORDER) * scale).round() as i32;
    let min_width = (MIN_CARD_WIDTH * scale).round() as i32;
    let mut left = 0;
    sizes
        .iter()
        .map(|&(width, height)| {
            let card_width = (width + 2 * border).max(min_width);
            let content_left = left + (card_width - width) / 2;
            let bounds = RECT {
                left,
                top: 0,
                right: left + card_width,
                bottom: header + height + border,
            };
            let thumbnail = RECT {
                left: content_left,
                top: header,
                right: content_left + width,
                bottom: header + height,
            };
            left = bounds.right + gap;
            Card { bounds, thumbnail }
        })
        .collect()
}

#[derive(Clone, Copy)]
struct Placement {
    monitor: RECT,
    anchor: i32,
    dock_top: i32,
    bridge_half: i32,
}

unsafe fn thumbnail_size(handle: isize) -> Option<(i32, i32)> {
    let mut size = SIZE::default();
    (handle != 0
        && DwmQueryThumbnailSourceSize(handle, &mut size) >= 0
        && size.cx > 0
        && size.cy > 0)
        .then_some((size.cx, size.cy))
}

#[derive(PartialEq)]
struct Entry {
    hwnd: HWND,
    title: String,
}
unsafe fn windows(pin: &Pin) -> Vec<Entry> {
    pin.running
        .iter()
        .filter(|h| IsWindow(**h) != 0)
        .map(|h| {
            let mut title = vec![0u16; GetWindowTextLengthW(*h) as usize + 1];
            let n = GetWindowTextW(*h, title.as_mut_ptr(), title.len() as i32);
            Entry {
                hwnd: *h,
                title: String::from_utf16_lossy(&title[..n.max(0) as usize]),
            }
        })
        .collect()
}
fn contains(r: RECT, p: POINT) -> bool {
    p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom
}
fn close_rect(tile: RECT, scale: f32) -> RECT {
    RECT {
        left: (tile.right - (CLOSE_WIDTH * scale).round() as i32).max(tile.left),
        top: tile.top,
        right: tile.right,
        bottom: tile.top + ((TITLE_HEIGHT + FRAME_BORDER) * scale).round() as i32,
    }
}
pub fn position(m: RECT, width: i32, height: i32, anchor: i32, dock_top: i32, scale: f32) -> RECT {
    let margin = (8. * scale).round() as i32;
    let left = (anchor - width / 2).clamp(
        m.left + margin,
        (m.right - margin - width).max(m.left + margin),
    );
    let top = (dock_top - height - (12. * scale) as i32).max(m.top + margin);
    RECT {
        left,
        top,
        right: left + width,
        bottom: top + height,
    }
}
pub struct Preview {
    pub hwnd: HWND,
    pub frame: HWND,
    hover: i32,
    close_hover: bool,
    owner: Option<(usize, usize)>,
    candidate: Option<(usize, usize)>,
    since: u64,
    leave: Option<u64>,
    refresh: u64,
    entries: Vec<Entry>,
    handles: Vec<isize>,
    source_sizes: Vec<Option<(i32, i32)>>,
    ready: Vec<bool>,
    tiles: Vec<Card>,
    page: usize,
    cols: usize,
    rect: RECT,
    bridge: RECT,
    placement: Option<Placement>,
    scale: f32,
    radius: f32,
    bg: u32,
    fg: u32,
    reveal: reveal::Reveal,
    slide: i32,
    closing: bool,
}
impl Preview {
    pub fn new(hwnd: HWND) -> Self {
        Self {
            hwnd,
            frame: if hwnd.is_null() {
                null_mut()
            } else {
                unsafe { window("Kenar Preview Frames", true, false) }
            },
            hover: -1,
            close_hover: false,
            owner: None,
            candidate: None,
            since: 0,
            leave: None,
            refresh: 0,
            entries: Vec::new(),
            handles: Vec::new(),
            source_sizes: Vec::new(),
            ready: Vec::new(),
            tiles: Vec::new(),
            page: 0,
            cols: 1,
            rect: RECT::default(),
            bridge: RECT::default(),
            placement: None,
            scale: 1.,
            radius: 6.,
            bg: 0xff202024,
            fg: 0xffffffff,
            reveal: reveal::Reveal::default(),
            slide: 0,
            closing: false,
        }
    }
    pub fn owns(&self, hwnd: HWND) -> bool {
        hwnd == self.hwnd || !self.frame.is_null() && hwnd == self.frame
    }
    pub unsafe fn hide(&mut self) {
        if !self.frame.is_null() {
            ShowWindow(self.frame, SW_HIDE);
        }
        self.hover = -1;
        self.close_hover = false;
        self.clear();
        if !self.hwnd.is_null() {
            ShowWindow(self.hwnd, SW_HIDE);
        }
        self.owner = None;
        self.candidate = None;
        self.entries.clear();
        self.placement = None;
        self.leave = None;
        self.reveal = reveal::Reveal::default();
        self.slide = 0;
        self.closing = false;
    }
    unsafe fn clear(&mut self) {
        for handle in self.handles.drain(..) {
            if handle != 0 {
                DwmUnregisterThumbnail(handle);
            }
        }
        self.source_sizes.clear();
        self.ready.clear();
        self.tiles.clear();
    }
    pub fn holds(&self, i: usize, p: POINT) -> bool {
        !self.closing
            && self.owner.is_some_and(|(surface, _)| surface == i)
            && (contains(
                self.rect,
                POINT {
                    x: p.x,
                    y: p.y - self.slide,
                },
            ) || contains(self.bridge, p))
    }
    pub fn visibility_active(&self) -> bool {
        self.reveal.active()
    }

    pub unsafe fn animate_visibility(&mut self, now: u64) {
        if !self.reveal.step(now) {
            return;
        }
        if self.closing && !self.reveal.active() {
            self.hide();
            return;
        }
        self.slide = ((1. - self.reveal.amount(now)) * 10. * self.scale).round() as i32;
        for window in [self.hwnd, self.frame] {
            SetWindowPos(
                window,
                null_mut(),
                self.rect.left,
                self.rect.top + self.slide,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }
    pub unsafe fn observe(
        &mut self,
        candidate: Option<(usize, usize)>,
        p: POINT,
        now: u64,
        surfaces: &[Surface],
        pins: &[Pin],
        config: &Config,
    ) {
        if !config.dock_preview || self.hwnd.is_null() {
            self.hide();
            return;
        }
        if self
            .owner
            .is_some_and(|(i, n)| i >= surfaces.len() || n >= pins.len() || !surfaces[i].dock_open)
        {
            self.hide();
        }
        if self.closing {
            return;
        }
        let over = self.owner.is_some_and(|(i, _)| self.holds(i, p));
        if candidate != self.candidate {
            self.candidate = candidate;
            self.since = now;
        }
        if over || candidate == self.owner && self.owner.is_some() {
            self.leave = None;
        } else if self.owner.is_some() {
            let leave = self.leave.get_or_insert(now);
            if now.saturating_sub(*leave) > 240 && candidate.is_none() {
                if config.animations {
                    self.closing = true;
                    self.reveal.set(false, now, true);
                } else {
                    self.hide();
                }
                return;
            }
        }
        if let Some((i, n)) = candidate {
            if self.owner != candidate
                && now.saturating_sub(self.since) >= if self.owner.is_some() { 180 } else { 450 }
            {
                let entries = windows(&pins[n]);
                if entries.is_empty() {
                    self.since = now;
                    return;
                }
                self.entries = entries;
                self.page = 0;
                self.owner = candidate;
                self.leave = None;
                self.refresh = now;
                let surface = &surfaces[i];
                let m = surface.monitor.rect;
                self.scale = surface.monitor.scale;
                self.reveal.set(true, now, config.animations);
                self.slide = ((1. - self.reveal.amount(now)) * 10. * self.scale).round() as i32;
                let w = (m.right - m.left) as f32 / self.scale;
                let layout = behavior::DockLayout::new(
                    pins.len(),
                    config.icon_size,
                    config.icon_gap,
                    config.dock_height,
                    w,
                    config.dock_padding,
                );
                self.cols = self.entries.len().min(4).min(
                    ((w - 16. + TILE_GAP) / (CARD_WIDTH + TILE_GAP))
                        .floor()
                        .max(1.) as usize,
                );
                let anchor = m.left
                    + (((w - layout.width) / 2.
                        + layout.padding
                        + n as f32 * layout.step
                        + layout.icon / 2.)
                        * self.scale)
                        .round() as i32;
                let dock_top = m.bottom
                    - ((layout.height + config.dock_bottom_offset) * self.scale).round() as i32;
                self.placement = Some(Placement {
                    monitor: m,
                    anchor,
                    dock_top,
                    bridge_half: (layout.icon * self.scale).round() as i32,
                });
                self.bg = theme::frost_tint(
                    theme::alpha(
                        config.dock_color,
                        if config.dock_glass {
                            ((100 - config.dock_transparency.min(100)) as f32 * 2.55) as u8
                        } else {
                            255
                        },
                    ),
                    config.dock_frosted,
                );
                self.fg = theme::foreground(config.dock_color);
                self.radius = config.panel_radius(6.);
                self.bind();
            }
        }
        if let Some((_, n)) = self.owner {
            let radius = config.panel_radius(6.);
            if self.radius != radius {
                self.radius = radius;
                self.clip_thumbnails();
                self.draw_frame();
            }
            if now.saturating_sub(self.refresh) > 1000 {
                self.refresh = now;
                let entries = windows(&pins[n]);
                if entries.is_empty() {
                    self.hide();
                    return;
                }
                if entries != self.entries
                    || self
                        .handles
                        .iter()
                        .zip(&self.source_sizes)
                        .any(|(&handle, &size)| thumbnail_size(handle) != size)
                {
                    self.entries = entries;
                    self.page = self.page.min((self.entries.len() - 1) / self.cols);
                    self.bind();
                }
            }
            let adjusted = POINT {
                x: p.x,
                y: p.y - self.slide,
            };
            let point = POINT {
                x: adjusted.x - self.rect.left,
                y: adjusted.y - self.rect.top,
            };
            let hover = if contains(self.rect, adjusted) {
                self.card(point)
            } else {
                -1
            };
            let close_hover = hover >= 0
                && contains(
                    close_rect(self.tiles[hover as usize].bounds, self.scale),
                    point,
                );
            if hover != self.hover || close_hover != self.close_hover {
                self.hover = hover;
                self.close_hover = close_hover;
                self.draw_frame();
            }
        }
    }
    unsafe fn bind(&mut self) {
        let Some(placement) = self.placement else {
            return;
        };
        self.clear();
        let gap = (TILE_GAP * self.scale).round() as i32;
        let max_width = (TILE_WIDTH * self.scale).min(
            ((placement.monitor.right - placement.monitor.left) as f32
                - (16. + 2. * FRAME_BORDER) * self.scale)
                .max(1.),
        );
        let max_height = (TILE_HEIGHT * self.scale).min(
            ((placement.dock_top - placement.monitor.top) as f32
                - (20. + TITLE_HEIGHT + 2. * FRAME_BORDER) * self.scale)
                .max(1.),
        );
        let mut sizes = Vec::with_capacity(self.cols);
        for entry in self
            .entries
            .iter()
            .skip(self.page * self.cols)
            .take(self.cols)
        {
            let mut thumb = 0;
            if DwmRegisterThumbnail(self.hwnd, entry.hwnd, &mut thumb) < 0 {
                thumb = 0;
            }
            let size = thumbnail_size(thumb);
            let (width, height) = size.map_or((max_width, max_height), |(w, h)| {
                let ratio = (max_width / w as f32).min(max_height / h as f32);
                (w as f32 * ratio, h as f32 * ratio)
            });
            sizes.push((width.round().max(1.) as i32, height.round().max(1.) as i32));
            self.handles.push(thumb);
            self.source_sizes.push(size);
        }
        self.tiles = pack_cards(&sizes, gap.max(1), self.scale);
        let width = self.tiles.last().map_or(1, |tile| tile.bounds.right);
        let height = self
            .tiles
            .iter()
            .map(|tile| tile.bounds.bottom)
            .max()
            .unwrap_or(1);
        self.rect = position(
            placement.monitor,
            width,
            height,
            placement.anchor,
            placement.dock_top,
            self.scale,
        );
        self.bridge = RECT {
            left: self.rect.left.max(placement.anchor - placement.bridge_half),
            right: self
                .rect
                .right
                .min(placement.anchor + placement.bridge_half),
            top: self.rect.bottom,
            bottom: placement.dock_top + 4,
        };
        // Each thumbnail has its own slim frame/title. Gaps are cut out;
        // there is no common panel enclosing the row.
        for (tile, &thumb) in self.tiles.iter().zip(&self.handles) {
            let content = tile.thumbnail;
            let props = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_RECTDESTINATION
                    | DWM_TNP_VISIBLE
                    | DWM_TNP_OPACITY
                    | DWM_TNP_SOURCECLIENTAREAONLY,
                rcDestination: content,
                rcSource: RECT::default(),
                opacity: 255,
                fVisible: 1,
                fSourceClientAreaOnly: 0,
            };
            self.ready
                .push(thumb != 0 && DwmUpdateThumbnailProperties(thumb, &props) >= 0);
        }
        self.clip_thumbnails();
        SetWindowPos(
            self.hwnd,
            HWND_TOPMOST,
            self.rect.left,
            self.rect.top + self.slide,
            width,
            height,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        InvalidateRect(self.hwnd, null(), 0);
        self.draw_frame();
    }
    unsafe fn clip_thumbnails(&self) {
        let region = CreateRectRgn(0, 0, 0, 0);
        if region.is_null() {
            return;
        }
        let diameter = (2. * self.radius * self.scale).round() as i32;
        for tile in &self.tiles {
            let t = tile.thumbnail;
            let part = CreateRectRgn(t.left, t.top, t.right, t.bottom);
            if part.is_null() {
                continue;
            }
            if diameter > 0 {
                let b = tile.bounds;
                let mask = CreateRoundRectRgn(b.left, b.top, b.right, b.bottom, diameter, diameter);
                if !mask.is_null() {
                    CombineRgn(part, part, mask, RGN_AND);
                    DeleteObject(mask);
                }
            }
            CombineRgn(region, region, part, RGN_OR);
            DeleteObject(part);
        }
        if SetWindowRgn(self.hwnd, region, 1) == 0 {
            DeleteObject(region);
        }
    }
    fn card(&self, point: POINT) -> i32 {
        self.tiles
            .iter()
            .position(|tile| contains(tile.bounds, point))
            .map_or(-1, |n| n as i32)
    }

    pub unsafe fn click(&mut self, x: f32, y: f32) {
        if self.closing {
            return;
        }
        let point = POINT {
            x: x as i32,
            y: y as i32,
        };
        let col = self.card(point);
        if col >= 0 {
            let hwnd = self.entries[self.page * self.cols + col as usize].hwnd;
            if contains(
                close_rect(self.tiles[col as usize].bounds, self.scale),
                point,
            ) {
                self.close_hover = false;
                self.draw_frame();
                if IsWindow(hwnd) != 0 {
                    PostMessageW(hwnd, WM_CLOSE, 0, 0);
                }
                self.refresh = 0;
                return;
            }
            if IsWindow(hwnd) != 0 {
                activation::activate(hwnd);
            }
            self.hide();
        }
    }
    pub unsafe fn check_activate(&mut self, hwnd: HWND) {
        // Only the disposable regression probe is eligible for this diagnostic.
        let mut title = [0u16; 128];
        let n = GetWindowTextW(hwnd, title.as_mut_ptr(), 128);
        if String::from_utf16_lossy(&title[..n.max(0) as usize]) != "Kenar monitor regression probe"
        {
            return;
        }
        self.hide();
        self.entries = vec![Entry {
            hwnd,
            title: "Kenar monitor regression probe".into(),
        }];
        self.page = 0;
        self.cols = 1;
        self.scale = 1.;
        self.tiles = pack_cards(&[(TILE_WIDTH as i32, TILE_HEIGHT as i32)], 8, self.scale);
        self.click(20., 70.);
    }
    pub unsafe fn wheel(&mut self, delta: i16) {
        if self.owner.is_none() {
            return;
        }
        let max = (self.entries.len().saturating_sub(1)) / self.cols;
        self.page = if delta < 0 {
            (self.page + 1).min(max)
        } else {
            self.page.saturating_sub(1)
        };
        self.bind();
    }
    unsafe fn draw_frame(&self) {
        if self.frame.is_null() || self.owner.is_none() {
            return;
        }
        let c = Canvas::new(
            self.rect.right - self.rect.left,
            self.rect.bottom - self.rect.top,
            self.scale,
        );
        for (col, tile) in self.tiles.iter().enumerate() {
            let content = tile.thumbnail;
            let tile = tile.bounds;
            let x = tile.left as f32 / self.scale;
            let y = tile.top as f32 / self.scale;
            let w = (tile.right - tile.left) as f32 / self.scale;
            let h = (tile.bottom - tile.top) as f32 / self.scale;
            let header = (content.top - tile.top) as f32 / self.scale;
            let hover = self.hover == col as i32;
            let tint = theme::alpha(
                theme::mix(self.bg, self.fg, if hover { 0.13 } else { 0.035 }),
                (self.bg >> 24) as u8,
            );
            // Keep the frame and its title separate from the native thumbnail.
            let mut state = 0;
            GdipSaveGraphics(c.g, &mut state);
            GdipSetClipRect(
                c.g,
                content.left as f32 / self.scale,
                content.top as f32 / self.scale,
                (content.right - content.left) as f32 / self.scale,
                (content.bottom - content.top) as f32 / self.scale,
                CombineModeExclude,
            );
            c.rect(x, y, w, h, self.radius, tint);
            // Reduce background text bleed in the header while retaining the Dock tint.
            GdipSetClipRect(c.g, x, y, w, header, CombineModeIntersect);
            c.rect(x, y, w, h, self.radius, theme::alpha(tint, 195));
            GdipRestoreGraphics(c.g, state);
            let outline = rounded(
                x + 0.75,
                y + 0.75,
                w - 1.5,
                h - 1.5,
                (self.radius - 0.75).max(0.),
            );
            c.stroke(
                outline,
                theme::alpha(
                    theme::mix(self.bg, self.fg, if hover { 0.48 } else { 0.22 }),
                    if hover { 210 } else { 130 },
                ),
                if hover { 1.5 } else { 1. },
            );
            GdipDeletePath(outline);
            let close = close_rect(tile, self.scale);
            let close_x = close.left as f32 / self.scale;
            let close_w = (close.right - close.left) as f32 / self.scale;
            let close_hover = hover && self.close_hover;
            if close_hover {
                c.rect(
                    close_x + 3.,
                    y + 3.,
                    close_w - 6.,
                    header - 6.,
                    5.,
                    0xffb13b49,
                );
            }
            let center_x = close_x + close_w / 2.;
            let center_y = y + header / 2.;
            let arm = (close_w / 4.).min(3.5);
            let close_color = if close_hover { 0xffffffff } else { self.fg };
            c.line(
                center_x - arm,
                center_y - arm,
                center_x + arm,
                center_y + arm,
                1.4,
                close_color,
            );
            c.line(
                center_x + arm,
                center_y - arm,
                center_x - arm,
                center_y + arm,
                1.4,
                close_color,
            );
            if let Some(entry) = self.entries.get(self.page * self.cols + col) {
                let title = if entry.title.is_empty() {
                    "Pencere"
                } else {
                    &entry.title
                };
                let text_y = center_y - 9.;
                let width = close_x - x - 15.;
                let shadow = theme::alpha(theme::foreground(self.fg), 230);
                c.text_line(title, x + 9., text_y + 1., width, 13., shadow, true);
                c.text_line(title, x + 9., text_y, width, 13., self.fg, true);
            }
        }
        c.present(self.frame, self.rect.left, self.rect.top + self.slide);
        SetWindowPos(
            self.frame,
            self.hwnd,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
    }
    pub unsafe fn paint(&self, dc: HDC) {
        if self.owner.is_none() {
            return;
        }
        let c = Canvas::new(
            self.rect.right - self.rect.left,
            self.rect.bottom - self.rect.top,
            self.scale,
        );
        c.rect(
            0.,
            0.,
            c.w as f32 / self.scale,
            c.h as f32 / self.scale,
            0.,
            self.bg | 0xff000000,
        );
        for (col, tile) in self.tiles.iter().enumerate() {
            let tile = tile.thumbnail;
            let y = tile.top as f32 / self.scale;
            let width = (tile.right - tile.left) as f32 / self.scale;
            if width >= 90. && !self.ready.get(col).copied().unwrap_or(false) {
                c.text(
                    "Önizleme kullanılamıyor",
                    tile.left as f32 / self.scale + 14.,
                    y + (tile.bottom - tile.top) as f32 / self.scale / 2. - 8.,
                    width - 28.,
                    11.,
                    self.fg,
                    false,
                );
            }
        }
        c.blit(dc);
    }
}

impl App {
    pub unsafe fn preview_check(&mut self) {
        let mut report = serde_json::json!({"passed":false,"reason":"No running pinned app on an enabled monitor"});
        let surface = (0..self.surfaces.len()).find(|i| self.prefs(*i).dock);
        let pin = (0..self.pins.len()).find(|n| !windows(&self.pins[*n]).is_empty());
        if let (Some(i), Some(n)) = (surface, pin) {
            self.preview.hide();
            let saved = self.surfaces[i].dock_open;
            self.surfaces[i].dock_open = true;
            let mut config = self.config.clone();
            config.dock_preview = true;
            let now = self.started.elapsed().as_millis() as u64;
            let p = POINT {
                x: -32000,
                y: -32000,
            };
            self.preview
                .observe(Some((i, n)), p, now, &self.surfaces, &self.pins, &config);
            self.preview.observe(
                Some((i, n)),
                p,
                now + 500,
                &self.surfaces,
                &self.pins,
                &config,
            );
            let dc = GetDC(self.preview.hwnd);
            self.preview.paint(dc);
            ReleaseDC(self.preview.hwnd, dc);
            DwmFlush();
            let non_layered =
                GetWindowLongPtrW(self.preview.hwnd, GWL_EXSTYLE) & WS_EX_LAYERED as isize == 0;
            let ready = self.preview.ready.iter().filter(|r| **r).count();
            report = serde_json::json!({"passed":ready>0&&non_layered,"native_thumbnails":self.preview.handles.len(),"ready":ready,"window_count":self.preview.entries.len(),"destination_non_layered":non_layered,"frame_layered":GetWindowLongPtrW(self.preview.frame,GWL_EXSTYLE)&WS_EX_LAYERED as isize!=0,"frame_alpha":self.preview.bg>>24,"expected_dock_alpha":self.theme_tint(true)>>24,"width":self.preview.rect.right-self.preview.rect.left,"height":self.preview.rect.bottom-self.preview.rect.top});
            report["card_widths"] = serde_json::json!(self
                .preview
                .tiles
                .iter()
                .map(|tile| tile.bounds.right - tile.bounds.left)
                .collect::<Vec<_>>());
            report["gaps"] = serde_json::json!(self
                .preview
                .tiles
                .windows(2)
                .map(|pair| pair[1].bounds.left - pair[0].bounds.right)
                .collect::<Vec<_>>());
            self.preview.hide();
            self.surfaces[i].dock_open = saved;
        }
        let _ = std::fs::write(
            Config::path().with_file_name("preview-check.json"),
            serde_json::to_vec_pretty(&report).unwrap_or_default(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixes_portrait_and_landscape_cards_with_constant_spacing() {
        let tiles = pack_cards(&[(320, 140), (67, 180), (81, 180)], 8, 1.);
        let widths: Vec<_> = tiles
            .iter()
            .map(|tile| tile.bounds.right - tile.bounds.left)
            .collect();
        let gaps: Vec<_> = tiles
            .windows(2)
            .map(|pair| pair[1].bounds.left - pair[0].bounds.right)
            .collect();
        assert_eq!(widths, [324, 128, 128]);
        assert_eq!(gaps, [8, 8]);
        assert_eq!(tiles[1].thumbnail.right - tiles[1].thumbnail.left, 67);
        assert!(tiles.iter().all(|tile| tile.thumbnail.top == 30));
    }

    #[test]
    fn close_zone_ends_where_the_thumbnail_begins_at_scaled_dpi() {
        let scale = 1.25;
        let tiles = pack_cards(&[(40, 220)], 10, scale);
        let card = &tiles[0];
        let close = close_rect(card.bounds, scale);
        assert_eq!(close.bottom, card.thumbnail.top);
        assert!(contains(
            close,
            POINT {
                x: close.left,
                y: close.bottom - 1
            }
        ));
        assert!(!contains(
            close,
            POINT {
                x: close.left,
                y: close.bottom
            }
        ));
    }
    #[test]
    fn preview_fits_negative_coordinate_monitor_and_sits_above_dock() {
        let monitor = RECT {
            left: -1920,
            top: 0,
            right: 0,
            bottom: 1080,
        };
        for anchor in [-1910, -960, -10] {
            let r = position(monitor, 912, 194, anchor, 980, 1.);
            assert!(r.left >= monitor.left && r.right <= monitor.right);
            assert!(r.bottom < 980);
        }
    }
    #[test]
    fn moving_from_dock_to_preview_keeps_it_open() {
        let mut preview = Preview::new(null_mut());
        preview.owner = Some((0, 0));
        preview.rect = RECT {
            left: 100,
            top: 700,
            right: 340,
            bottom: 894,
        };
        preview.bridge = RECT {
            left: 180,
            top: 894,
            right: 250,
            bottom: 910,
        };
        assert!(preview.holds(0, POINT { x: 210, y: 900 }));
        assert!(preview.holds(0, POINT { x: 150, y: 800 }));
        assert!(!preview.holds(1, POINT { x: 210, y: 900 }));
        assert!(!preview.holds(0, POINT { x: 350, y: 900 }));
    }
}
