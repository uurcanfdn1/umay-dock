//! Shared geometry for painting and interacting with the top controls.
#[derive(Clone, Copy)]
pub struct Button {
    pub id: i32,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
impl Button {
    pub fn contains(self, x: f32, y: f32) -> bool {
        (self.x..self.x + self.w).contains(&x) && (self.y..self.y + self.h).contains(&y)
    }
}
pub const CLOCK: i32 = 5;
pub const SHOW_DESKTOP: i32 = 6;
pub const POWER: i32 = 7;
pub const MEDIA_INDICATOR: i32 = 8;
pub const BLUETOOTH: i32 = 9;
pub const AIRPLANE: i32 = 15;
pub const CALENDAR_TAB: i32 = 16;
pub const NOTE_TAB: i32 = 17;
pub const TABS: [i32; 6] = [CALENDAR_TAB, 10, NOTE_TAB, 13, 12, 14];
const POWER_WIDTH: f32 = 34.;
const DESKTOP_WIDTH: f32 = 17.;
const RADIO_WIDTH: f32 = 28.;
pub const NOTCH_WIDTH: f32 = 540.;
const NOTCH_HEIGHT: f32 = 194.;
const TAB_STRIP: f32 = 34.;
pub const WIDE_NOTCH_WIDTH: f32 = 760.;
pub const WIDE_NOTCH_HEIGHT: f32 = 394.;

pub fn status_origin(w: f32) -> f32 {
    w - POWER_WIDTH + 62.
}

#[derive(Clone, Copy, Default)]
pub struct StatusSlots {
    pub battery: bool,
    pub bluetooth: bool,
    pub airplane: bool,
}

impl StatusSlots {
    fn radio_width(self) -> f32 {
        (f32::from(self.bluetooth) + f32::from(self.airplane)) * RADIO_WIDTH
    }
}

pub fn status_left(w: f32, slots: StatusSlots) -> f32 {
    status_origin(w) - slots.radio_width() - if slots.battery { 237. } else { 188. }
}

pub struct CenterControls {
    pub clock: Button,
    pub indicator: Button,
    pub font: f32,
    pub motion: f32,
}

impl CenterControls {
    pub fn new(w: f32, bar: f32, scale: f32, slots: StatusSlots) -> Self {
        let center = w / 2.;
        let available = status_left(w, slots) - center - 6.;
        let scale = scale.min((available / 111.).max(0.35));
        let clock_width = 140. * scale;
        let motion = (29. * scale).min(bar - 6.);
        Self {
            clock: Button {
                id: CLOCK,
                x: center - clock_width / 2.,
                y: 1.,
                w: clock_width,
                h: bar - 2.,
            },
            indicator: Button {
                id: MEDIA_INDICATOR,
                x: center + clock_width / 2. + 2. * scale,
                y: 1.,
                w: motion + 10. * scale,
                h: bar - 2.,
            },
            font: (13. * scale).clamp(9., bar - 10.),
            motion,
        }
    }

    pub fn buttons(&self, playing: bool) -> impl Iterator<Item = Button> {
        [Some(self.clock), playing.then_some(self.indicator)]
            .into_iter()
            .flatten()
    }

    pub fn right(&self, reserve_indicator: bool) -> f32 {
        let b = if reserve_indicator {
            self.indicator
        } else {
            self.clock
        };
        b.x + b.w
    }
}

pub struct ExpandedNotch {
    pub width: f32,
    pub body_height: f32,
    pub scale: f32,
}

impl ExpandedNotch {
    pub fn new(w: f32, h: f32, bar: f32, scale: f32, wide: bool) -> Self {
        let (width, height) = if wide {
            (WIDE_NOTCH_WIDTH, WIDE_NOTCH_HEIGHT)
        } else {
            (NOTCH_WIDTH, NOTCH_HEIGHT)
        };
        let full_height = height + TAB_STRIP;
        let scale = scale
            .min((w - 24.).max(1.) / width)
            .min((h - bar - 16.).max(1.) / full_height);
        Self {
            width: width * scale,
            body_height: full_height * scale,
            scale,
        }
    }

    pub fn body_top(&self, bar: f32) -> f32 {
        bar + TAB_STRIP * self.scale
    }

    pub fn point(&self, w: f32, bar: f32, x: f32, y: f32) -> (f32, f32) {
        (
            (x - (w - self.width) / 2.) / self.scale,
            (y - self.body_top(bar)) / self.scale + 32.,
        )
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        (0. ..self.width / self.scale).contains(&x)
            && (32. ..32. + self.body_height / self.scale - TAB_STRIP).contains(&y)
    }
}

pub fn module_x(w: f32, scale: f32, n: usize) -> f32 {
    w / 2. + (n as f32 - 2.5) * 38. * scale - 8.
}
pub fn buttons(w: f32, bar: f32, expanded: bool, scale: f32) -> Vec<Button> {
    let mut out = vec![Button {
        id: 0,
        x: 8.,
        y: 1.,
        w: 88.,
        h: bar - 2.,
    }];
    let status_end = status_origin(w);
    for (id, x, width) in [
        (1, status_end - 237., 34.),
        (2, status_end - 201., 34.),
        (3, status_end - 167., 34.),
        (4, status_end - 133., 49.),
        (POWER, w - POWER_WIDTH - DESKTOP_WIDTH, POWER_WIDTH),
        (SHOW_DESKTOP, w - DESKTOP_WIDTH, DESKTOP_WIDTH),
    ] {
        out.push(Button {
            id,
            x,
            y: 1.,
            w: width,
            h: bar - 2.,
        });
    }
    if expanded {
        let hit = (38. * scale - 2.).min(30.);
        let tab_height = 28. * scale;
        for (n, id) in TABS.into_iter().enumerate() {
            out.push(Button {
                id,
                x: module_x(w, scale, n) + 8. - hit / 2.,
                y: bar + 3. * scale,
                w: hit,
                h: tab_height,
            });
        }
        let body_top = bar + TAB_STRIP * scale;
        for (id, x, y, size) in [
            (20, 313., 116., 40.),
            (21, 376., 116., 44.),
            (22, 441., 116., 40.),
        ] {
            out.push(Button {
                id,
                x: (w - NOTCH_WIDTH * scale) / 2. + x * scale,
                y: body_top + (y - 32.) * scale,
                w: size * scale,
                h: 42. * scale,
            });
        }
        out.push(Button {
            id: 23,
            x: (w - NOTCH_WIDTH * scale) / 2. + 430. * scale,
            y: body_top + 156. * scale,
            w: 95. * scale,
            h: 28. * scale,
        });
        out.push(Button {
            id: crate::pip::BUTTON,
            x: (w - NOTCH_WIDTH * scale) / 2. + 306. * scale,
            y: body_top + 156. * scale,
            w: 112. * scale,
            h: 28. * scale,
        });
    }
    out
}
#[cfg(test)]
pub fn hit(w: f32, bar: f32, expanded: bool, scale: f32, x: f32, y: f32) -> i32 {
    buttons(w, bar, expanded, scale)
        .into_iter()
        .find(|b| b.contains(x, y))
        .map_or(-1, |b| b.id)
}

pub fn status_buttons(
    w: f32,
    bar: f32,
    expanded: bool,
    scale: f32,
    slots: StatusSlots,
) -> Vec<Button> {
    let mut out: Vec<_> = buttons(w, bar, expanded, scale)
        .into_iter()
        .filter_map(|mut b| {
            if !slots.battery && b.id == 4 {
                return None;
            }
            if (1..=4).contains(&b.id) {
                b.x -= slots.radio_width();
                if !slots.battery {
                    b.x += 49.;
                }
            }
            Some(b)
        })
        .collect();
    let mut x = w - POWER_WIDTH - DESKTOP_WIDTH - slots.radio_width();
    for (id, visible) in [(BLUETOOTH, slots.bluetooth), (AIRPLANE, slots.airplane)] {
        if visible {
            out.push(Button {
                id,
                x,
                y: 1.,
                w: RADIO_WIDTH,
                h: bar - 2.,
            });
            x += RADIO_WIDTH;
        }
    }
    out
}
pub fn status_hit(
    w: f32,
    bar: f32,
    expanded: bool,
    scale: f32,
    x: f32,
    y: f32,
    slots: StatusSlots,
) -> i32 {
    status_buttons(w, bar, expanded, scale, slots)
        .into_iter()
        .find(|b| b.contains(x, y))
        .map_or(-1, |b| b.id)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn slots(battery: bool) -> StatusSlots {
        StatusSlots {
            battery,
            ..StatusSlots::default()
        }
    }
    #[test]
    fn expanded_clipboard_fits_a_short_display_and_keeps_input_aligned() {
        let (w, h, bar) = (800., 450., 36.);
        let layout = ExpandedNotch::new(w, h, bar, 1.5, true);
        assert!(layout.width < w);
        assert!(bar + layout.body_height < h);
        let (x, y) = layout.point(w, bar, w / 2., bar + layout.body_height * 0.8);
        assert!((x - WIDE_NOTCH_WIDTH / 2.).abs() < 0.01);
        assert!(layout.contains(x, y));
        assert!(!layout.contains(x, y + layout.body_height / layout.scale / 2.));
    }
    #[test]
    fn power_and_show_desktop_remain_on_the_right() {
        for battery in [false, true] {
            assert_eq!(
                status_hit(1920., 36., false, 1., 1868., 15., slots(battery)),
                -1
            );
            assert_eq!(
                status_hit(1920., 36., false, 1., 1869., 15., slots(battery)),
                POWER
            );
            assert_eq!(
                status_hit(1920., 36., false, 1., 1902., 15., slots(battery)),
                POWER
            );
            assert_eq!(
                status_hit(1920., 36., false, 1., 1919., 15., slots(battery)),
                SHOW_DESKTOP,
            );
        }
    }
    #[test]
    fn date_stays_centered_and_only_playing_media_has_an_indicator_target() {
        for width in [640., 1280., 1920.] {
            for bar in [24., 36., 48.] {
                for scale in [0.7, 1., 1.5] {
                    for battery in [false, true] {
                        let controls = CenterControls::new(width, bar, scale, slots(battery));
                        let clock = controls.clock;
                        assert!((clock.x + clock.w / 2. - width / 2.).abs() < 0.01);
                        assert!(controls.indicator.x > clock.x + clock.w);
                        assert!(controls.motion <= bar - 6.);
                        assert!(controls.right(true) < status_left(width, slots(battery)));
                        assert_eq!(
                            controls.buttons(false).map(|b| b.id).collect::<Vec<_>>(),
                            [CLOCK]
                        );
                        assert_eq!(
                            controls.buttons(true).map(|b| b.id).collect::<Vec<_>>(),
                            [CLOCK, MEDIA_INDICATOR]
                        );
                    }
                }
            }
        }
    }
    #[test]
    fn desktop_hides_battery_and_realigns_system_button_targets() {
        let desktop = status_buttons(1920., 27., false, 1., slots(false));
        assert!(!desktop.iter().any(|b| b.id == 4));
        assert_eq!(
            status_hit(
                1920.,
                27.,
                false,
                1.,
                status_origin(1920.) - 190. + 49. + 8.,
                13.,
                slots(false)
            ),
            2
        );
        assert_eq!(
            status_hit(
                1920.,
                27.,
                false,
                1.,
                status_origin(1920.) - 99.,
                13.,
                slots(false)
            ),
            3
        );
        assert_eq!(
            status_hit(
                1920.,
                27.,
                false,
                1.,
                status_origin(1920.) - 119.,
                13.,
                slots(true)
            ),
            4
        );
    }
    #[test]
    fn wireless_indicators_fit_between_the_clock_and_power_button() {
        let width = 640.;
        let bar = 36.;
        for bluetooth in [false, true] {
            for airplane in [false, true] {
                let slots = StatusSlots {
                    battery: true,
                    bluetooth,
                    airplane,
                };
                let controls = CenterControls::new(width, bar, 1.5, slots);
                assert!(controls.right(true) < status_left(width, slots));
                let buttons = status_buttons(width, bar, false, 1., slots);
                assert_eq!(buttons.iter().any(|b| b.id == BLUETOOTH), bluetooth);
                assert_eq!(buttons.iter().any(|b| b.id == AIRPLANE), airplane);
                for b in buttons {
                    assert_eq!(
                        status_hit(width, bar, false, 1., b.x + b.w / 2., bar / 2., slots),
                        b.id
                    );
                }
            }
        }
    }
    #[test]
    fn centered_modules_keep_their_click_targets_at_each_scale() {
        for scale in [0.7, 0.89, 1., 1.5] {
            let first = module_x(1920., scale, 0) + 8.;
            let last = module_x(1920., scale, TABS.len() - 1) + 8.;
            assert!(((first + last) / 2. - 960.).abs() < 0.01);
            for (n, id) in TABS.into_iter().enumerate() {
                let x = module_x(1920., scale, n) + 8.;
                assert_eq!(hit(1920., 27., true, scale, x, 13.), -1);
                assert_eq!(hit(1920., 27., true, scale, x, 27. + 14. * scale), id);
            }
        }
    }
}
