use super::*;

const WIDTH: f32 = 138.;
const RIGHT: f32 = hover::WIDE_NOTCH_WIDTH - 24.;
const TOP: f32 = 44.;
const HEIGHT: f32 = 34.;

#[derive(Default)]
pub struct ClearList {
    confirming: bool,
    message: &'static str,
}

pub enum Click {
    Miss,
    Handled,
    Clear,
}

impl ClearList {
    pub fn click(&mut self, x: f32, y: f32, enabled: bool) -> Click {
        if enabled && (RIGHT - WIDTH..RIGHT).contains(&x) && (TOP..TOP + HEIGHT).contains(&y) {
            self.message = "";
            self.confirming = !self.confirming;
            if self.confirming {
                Click::Handled
            } else {
                Click::Clear
            }
        } else {
            self.confirming = false;
            Click::Miss
        }
    }

    pub fn completed(&mut self, success: bool) {
        self.message = if success {
            "Temizlendi."
        } else {
            "Temizlenemedi."
        };
    }

    pub unsafe fn draw(&self, c: &Canvas, surface: u32, enabled: bool, confirm_text: &str) {
        let fg = theme::foreground(surface);
        let label = if self.confirming && enabled {
            confirm_text
        } else {
            self.message
        };
        c.text_line(label, 184., 53., RIGHT - WIDTH - 196., 14., fg, false);
        if enabled {
            let fill = if self.confirming {
                theme::mix(surface, fg, 0.28)
            } else {
                theme::mix(surface, fg, 0.16)
            };
            let x = RIGHT - WIDTH;
            c.rect(x, TOP, WIDTH, HEIGHT, 8., fill);
            let label = if self.confirming {
                "Silmeyi onayla"
            } else {
                "Hepsini sil"
            };
            c.centered_text_line(label, x, TOP + 7., WIDTH, 14., fg, true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clearing_requires_two_clicks_and_a_click_elsewhere_cancels() {
        let mut clear = ClearList::default();
        let (x, y) = (RIGHT - WIDTH / 2., TOP + 10.);
        assert!(matches!(clear.click(x, y, false), Click::Miss));
        assert!(matches!(clear.click(x, y, true), Click::Handled));
        assert!(matches!(clear.click(24., y, true), Click::Miss));
        assert!(matches!(clear.click(x, y, true), Click::Handled));
        assert!(matches!(clear.click(x, y, true), Click::Clear));
        assert!(matches!(clear.click(x, y, true), Click::Handled));
    }
}
