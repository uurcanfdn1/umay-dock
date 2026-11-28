const DURATION: u64 = 180;

#[derive(Default)]
pub struct Reveal {
    open: bool,
    transition: Option<(f32, u64)>,
}

impl Reveal {
    pub fn set(&mut self, open: bool, now: u64, animated: bool) {
        if !animated {
            self.open = open;
            self.transition = None;
        } else if self.open != open {
            self.transition = Some((self.amount(now), now));
            self.open = open;
        }
    }

    pub fn amount(&self, now: u64) -> f32 {
        let end = f32::from(self.open);
        let Some((start, at)) = self.transition else {
            return end;
        };
        let t = (now.saturating_sub(at) as f32 / DURATION as f32).min(1.);
        let eased = t * t * (3. - 2. * t);
        start + (end - start) * eased
    }

    pub fn active(&self) -> bool {
        self.transition.is_some()
    }

    pub fn step(&mut self, now: u64) -> bool {
        let Some((_, at)) = self.transition else {
            return false;
        };
        if now.saturating_sub(at) >= DURATION {
            self.transition = None;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reversing_an_in_progress_reveal_preserves_the_current_position() {
        let mut reveal = Reveal::default();
        reveal.set(true, 0, true);
        let midpoint = reveal.amount(DURATION / 2);
        assert!((0. ..1.).contains(&midpoint));
        reveal.set(false, DURATION / 2, true);
        assert_eq!(reveal.amount(DURATION / 2), midpoint);
        assert!(reveal.step(DURATION * 2));
        assert_eq!(reveal.amount(DURATION * 2), 0.);
        assert!(!reveal.active());
    }
}
