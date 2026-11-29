#[derive(Default)]
pub struct Gate {
    pub visible: bool,
    entered: Option<u64>,
    left: Option<u64>,
}
impl Gate {
    pub fn reset(&mut self) {
        self.visible = false;
        self.entered = None;
        self.left = None;
    }
    pub fn update(
        &mut self,
        enabled: bool,
        force: bool,
        hover: bool,
        now: u64,
        show_delay: u64,
        hide_delay: u64,
    ) -> bool {
        if !enabled {
            self.reset();
            return false;
        }
        if force {
            self.visible = true;
            self.entered = None;
            self.left = None;
            return true;
        }
        if hover {
            self.left = None;
            if !self.visible {
                let enter = self.entered.get_or_insert(now);
                if now.saturating_sub(*enter) >= show_delay {
                    self.visible = true;
                }
            }
        } else {
            self.entered = None;
            if self.visible {
                let leave = self.left.get_or_insert(now);
                if now.saturating_sub(*leave) >= hide_delay {
                    self.visible = false;
                    self.left = None;
                }
            }
        }
        self.visible
    }
}
/// Never reveal the dock over an exclusive or borderless fullscreen window.
/// In particular, hovering the bottom activation strip must not interrupt games.
pub fn dock_can_show(enabled: bool, native_tray: bool, fullscreen: bool) -> bool {
    enabled && !native_tray && !fullscreen
}

/// The full-width maximized-window fill applies only to the persistent dock.
pub fn dock_maximized_fill(always_visible: bool, open: bool, fill_enabled: bool, maximized: bool) -> bool {
    always_visible && open && fill_enabled && maximized
}

/// Revealing an auto-hidden dock must not shrink or reposition other windows.
pub fn dock_reserves_work_area(always_visible: bool, enabled: bool, visible_or_animating: bool) -> bool {
    always_visible && enabled && visible_or_animating
}

#[cfg(test)]
#[test]
fn auto_hidden_dock_is_compact_overlay_and_keeps_the_activation_strip() {
    assert!(dock_can_show(true, false, false));
    assert!(!dock_can_show(true, true, false));
    assert!(!dock_can_show(false, false, false));
    assert!(!dock_maximized_fill(false, true, true, true));
    assert!(!dock_reserves_work_area(false, true, true));
    assert!(dock_maximized_fill(true, true, true, true));
    assert!(dock_reserves_work_area(true, true, true));
    let mut gate = Gate::default();
    assert!(!gate.update(true, false, false, 0, 60, 360));
    assert!(!gate.update(true, false, true, 10, 60, 360));
    assert!(gate.update(true, false, true, 71, 60, 360));
}

#[cfg(test)]
#[test]
fn fullscreen_blocks_dock_even_at_bottom_activation_strip() {
    let mut gate = Gate::default();
    assert!(!dock_can_show(true, false, true));
    assert!(!gate.update(dock_can_show(true, false, true), false, true, 100, 0, 360));
    // A previously open dock must close immediately when a fullscreen game starts.
    assert!(gate.update(dock_can_show(true, false, false), false, true, 200, 0, 360));
    assert!(!gate.update(dock_can_show(true, false, true), true, true, 201, 0, 360));
    // After exiting fullscreen, the regular bottom-edge trigger still works.
    assert!(gate.update(dock_can_show(true, false, false), false, true, 300, 0, 360));
    assert!(gate.update(dock_can_show(true, false, false), false, false, 700, 0, 360));
    assert!(!gate.update(dock_can_show(true, false, false), false, false, 1061, 0, 360));
}

pub struct DockLayout {
    pub width: f32,
    pub height: f32,
    pub icon: f32,
    pub step: f32,
    pub count: usize,
    pub padding: f32,
}

pub struct DockFrame {
    pub left: i32,
    pub width: i32,
    pub height: i32,
    pub icon_offset: i32,
}
impl DockLayout {
    pub fn bottom_clearance(&self, scale: f32, offset: f32) -> i32 {
        (self.height * scale).ceil() as i32 + (offset * scale).round() as i32
    }

    pub fn frame(&self, monitor_width: i32, scale: f32, offset: f32, fill: f32) -> DockFrame {
        let compact_width = (self.width * scale).ceil() as i32;
        let height = (self.height * scale).ceil() as i32;
        let compact_left = (monitor_width - compact_width) / 2;
        let width = compact_width + ((monitor_width - compact_width) as f32 * fill).round() as i32;
        let left = (monitor_width - width) / 2;
        DockFrame {
            left,
            width,
            height: height + ((offset * scale).round() * fill).round() as i32,
            icon_offset: compact_left - left,
        }
    }

    pub fn new(count: usize, icon: f32, gap: f32, height: f32, screen: f32, padding: f32) -> Self {
        let available = (screen - 48.).max(64.);
        if count == 0 {
            return Self {
                width: 140f32.min(available),
                height,
                icon,
                step: icon + gap,
                count: 0,
                padding,
            };
        }
        let padding = padding.min((available - icon) / 2.).max(8.);
        let natural = 2. * padding + count as f32 * icon + count.saturating_sub(1) as f32 * gap;
        let fit = (available - 2. * padding) / (natural - 2. * padding);
        let factor = fit.clamp(0.01, 1.);
        let icon = icon * factor;
        let gap = gap * factor;
        Self {
            width: natural.min(available),
            height: height.max(icon + 26.),
            icon,
            step: icon + gap,
            count,
            padding,
        }
    }
    #[cfg(test)]
    pub fn hit(&self, x: f32, y: f32, w: f32, h: f32, inside: bool, open: bool) -> bool {
        self.hit_offset(x, y, w, h, inside, open, 0.)
    }
    #[cfg(test)]
    pub fn hit_offset(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        inside: bool,
        open: bool,
        offset: f32,
    ) -> bool {
        inside
            && (x - w / 2.).abs() < self.width / 2. + if open { 4. } else { 0. }
            && (y >= h - 3. || open && y > h - offset - self.height - 4.)
    }
    pub fn hit_trigger(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        inside: bool,
        open: bool,
        offset: f32,
        trigger_width: f32,
        trigger_height: f32,
    ) -> bool {
        let dx = (x - w / 2.).abs();
        let trigger = dx < trigger_width.min(w) / 2. && y >= h - trigger_height;
        let body = open && dx < self.width / 2. + 4. && y > h - offset - self.height - 4.;
        let bridge = open
            && offset > 0.
            && dx < self.width.max(trigger_width.min(w)) / 2.
            && y >= h - offset;
        inside && (trigger || body || bridge)
    }
    pub fn index(&self, x: f32) -> i32 {
        let index = ((x - self.padding) / self.step).floor() as i32;
        if index >= 0 && (index as usize) < self.count {
            index
        } else {
            -1
        }
    }
    pub fn click_index(&self, x: f32, y: f32) -> Option<usize> {
        let index = self.index(x);
        (index >= 0 && (0. ..self.height).contains(&y) && x < self.width - self.padding)
            .then_some(index as usize)
    }
    pub fn drop_index(&self, x: f32, y: f32) -> Option<usize> {
        if self.count == 0 || !(0. ..self.height).contains(&y) || !(0. ..self.width).contains(&x) {
            return None;
        }
        Some((((x - self.padding) / self.step).floor() as usize).min(self.count - 1))
    }
}

#[cfg(test)]
#[test]
fn dock_expands_to_the_screen_edges_without_moving_icons() {
    let layout = DockLayout::new(7, 32., 8., 60., 1536., 16.);
    let compact = layout.frame(1921, 1.25, 4., 0.);
    let middle = layout.frame(1921, 1.25, 4., 0.5);
    let full = layout.frame(1921, 1.25, 4., 1.);
    assert!(compact.width < middle.width && middle.width < full.width);
    assert_eq!(full.left, 0);
    assert_eq!(full.width, 1921);
    assert_eq!(full.height, layout.bottom_clearance(1.25, 4.));
    assert_eq!(middle.left + middle.icon_offset, compact.left);
    assert_eq!(full.left + full.icon_offset, compact.left);
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dock_click_ignores_outer_padding_and_vertical_exit() {
        let layout = DockLayout::new(2, 34., 21., 61., 1920., 33.);
        assert_eq!(layout.click_index(33., 30.), Some(0));
        assert_eq!(layout.click_index(layout.width - layout.padding, 30.), None);
        assert_eq!(layout.click_index(60., -1.), None);
    }
    #[test]
    fn dock_reorder_accepts_end_padding_and_ignores_releases_outside() {
        let layout = DockLayout::new(3, 34., 21., 61., 1920., 33.);
        assert_eq!(layout.drop_index(2., 25.), Some(0));
        assert_eq!(layout.drop_index(layout.width - 2., 25.), Some(2));
        assert_eq!(layout.drop_index(layout.width / 2., -2.), None);
        assert_eq!(layout.drop_index(layout.width + 2., 25.), None);
    }
    #[test]
    fn activation_strip_is_independent_of_icon_count_and_respects_its_settings() {
        for count in [1, 8] {
            let layout = DockLayout::new(count, 34., 21., 61., 1920., 33.);
            assert!(layout.hit_trigger(1150., 1076., 1920., 1080., true, false, 0., 480., 8.));
            assert!(!layout.hit_trigger(1150., 1068., 1920., 1080., true, false, 0., 480., 8.));
            assert!(!layout.hit_trigger(1210., 1079., 1920., 1080., true, false, 0., 480., 8.));
            assert!(!layout.hit_trigger(1150., 1076., 1920., 1080., true, false, 0., 240., 8.));
            assert!(layout.hit_trigger(1150., 1068., 1920., 1080., true, false, 0., 480., 16.));
            assert!(!layout.hit_trigger(1150., 1076., 1920., 1080., false, false, 0., 480., 8.));
        }
    }
    #[test]
    fn floating_dock_can_be_reached_from_bottom_edge() {
        let layout = DockLayout::new(3, 36., 14., 70., 1920., 32.);
        assert!(layout.hit_offset(960., 1079., 1920., 1080., true, false, 60.));
        assert!(layout.hit_offset(960., 970., 1920., 1080., true, true, 60.));
        assert!(!layout.hit_offset(960., 970., 1920., 1080., true, false, 60.));
        assert!(!layout.hit_offset(960., 940., 1920., 1080., true, true, 60.));
        assert!(!layout.hit_offset(960., 1079., 1920., 1080., false, true, 60.));
    }
    #[test]
    fn desktop_return_forces_bar_open_without_hover() {
        let mut g = Gate::default();
        assert!(g.update(true, true, false, 0, 60, 240));
        g.reset();
        assert!(!g.update(true, false, false, 100, 60, 240));
        assert!(g.update(true, true, false, 200, 60, 240));
        assert!(g.update(true, true, false, 1000, 60, 240));
    }
    #[test]
    fn edge_has_consistent_dwell_and_hide_delay() {
        let mut g = Gate::default();
        assert!(!g.update(true, false, true, 100, 60, 240));
        assert!(g.update(true, false, true, 160, 60, 240));
        assert!(g.update(true, false, false, 200, 60, 240));
        assert!(g.update(true, false, false, 430, 60, 240));
        assert!(!g.update(true, false, false, 440, 60, 240));
    }
    #[test]
    fn reenter_cancels_pending_hide() {
        let mut g = Gate::default();
        g.update(true, true, false, 0, 0, 240);
        g.update(true, false, false, 100, 0, 240);
        assert!(g.update(true, false, true, 300, 0, 240));
        assert!(g.update(true, false, false, 500, 0, 240));
        assert!(g.update(true, false, false, 700, 0, 240));
    }
    #[test]
    fn disabled_monitor_stays_hidden_even_on_desktop() {
        let mut g = Gate::default();
        assert!(!g.update(false, true, true, 10, 0, 0));
    }
    #[test]
    fn added_apps_expand_dock_without_changing_icons() {
        let a = DockLayout::new(4, 36., 14., 70., 1920., 32.);
        let b = DockLayout::new(8, 36., 14., 70., 1920., 32.);
        assert!(b.width > a.width);
        assert_eq!(a.icon, b.icon);
    }
    #[test]
    fn many_apps_fit_screen_without_clipping() {
        let d = DockLayout::new(49, 64., 24., 100., 1280., 32.);
        assert!(d.width < 1280.);
        assert!(
            d.padding
                + d.count as f32 * d.icon
                + d.count.saturating_sub(1) as f32 * (d.step - d.icon)
                <= d.width - d.padding + 0.01
        );
    }
    #[test]
    fn dock_only_opens_in_its_actual_small_edge() {
        let d = DockLayout::new(5, 36., 14., 70., 1920., 32.);
        assert!(d.hit(960., 1079., 1920., 1080., true, false));
        assert!(!d.hit(100., 1079., 1920., 1080., true, false));
        assert!(!d.hit(960., 1040., 1920., 1080., true, false));
        assert!(d.hit(960., 1040., 1920., 1080., true, true));
        assert!(!d.hit(960., 1079., 1920., 1080., false, true));
    }
    #[test]
    fn empty_dock_still_accepts_drop_but_has_no_launcher() {
        let d = DockLayout::new(0, 34., 21., 60., 1920., 32.);
        assert_eq!(d.count, 0);
        assert_eq!(d.index(d.width / 2.), -1);
        assert!(d.hit(960., 1079., 1920., 1080., true, false));
    }
    #[test]
    fn first_icon_is_first_actual_app() {
        let d = DockLayout::new(1, 34., 21., 60., 1920., 32.);
        assert_eq!(d.index(d.padding + 17.), 0);
        assert_eq!(d.index(d.padding - 1.), -1);
        assert_eq!(d.count, 1);
    }
    #[test]
    fn padding_is_equal_and_hover_stays_inside_canvas() {
        let d = DockLayout::new(3, 34., 21., 60., 1920., 32.);
        let right = d.padding + 2. * d.step + d.icon;
        assert!((d.width - right - d.padding).abs() < 0.01);
        assert!(d.padding > d.icon * 0.05 + 6.);
    }
}
