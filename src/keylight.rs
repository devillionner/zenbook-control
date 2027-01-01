//! Keyboard light: goes out after a minute without a touch, or never, as the user chose.
//! The level is set straight in the laptop, so no admin and no ASUS program is needed.

/// Seconds without a touch before the light goes out.
pub const AFTER: u64 = 60;

#[derive(Default)]
pub struct KeyLight {
    /// the level the user had while using the laptop
    level: u32,
    /// we put the light out, this is what to bring back
    out: bool,
    /// second of this pause at which the light was last set again
    again: u64,
    /// false until the first look
    seen: bool,
}

impl KeyLight {
    pub fn dark(&self) -> bool {
        self.out
    }

    /// `now`: the level the laptop has, `idle`: seconds without a touch. Returns the level to set.
    pub fn step(&mut self, now: u32, idle: u64, auto: bool) -> Option<u32> {
        if self.out {
            if idle < AFTER || !auto {
                self.out = false;
                // not if it was already turned on with the key
                return (now == 0).then_some(self.level);
            }
            return None;
        }
        // well before anything puts the light out by itself, so this is the user's own choice
        let first = !std::mem::replace(&mut self.seen, true);
        if first || idle < AFTER / 2 {
            (self.level, self.again) = (now, 0);
            return None;
        }
        if self.level == 0 {
            return None;
        }
        if auto {
            if idle >= AFTER && now > 0 {
                self.out = true;
                return Some(0);
            }
        } else if (now == 0 && idle >= self.again + 10) || [AFTER + 2, AFTER + 8].iter().any(|t| self.again < *t && idle >= *t) {
            // the ASUS program has its own minute; it may put the light out without the laptop telling
            self.again = idle;
            return Some(self.level);
        }
        None
    }

    /// The program closes: what to bring back.
    pub fn leave(&mut self) -> Option<u32> {
        std::mem::take(&mut self.out).then_some(self.level)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs a pause second by second, returns what was set and when.
    fn pause(k: &mut KeyLight, now: &mut u32, auto: bool, secs: u64, asus: Option<u64>) -> Vec<(u64, u32)> {
        let mut log = vec![];
        for s in 0..secs {
            if asus == Some(s) {
                *now = 0;
            }
            if let Some(v) = k.step(*now, s, auto) {
                *now = v;
                log.push((s, v));
            }
        }
        log
    }

    #[test]
    fn goes_out_and_comes_back() {
        let (mut k, mut now) = (KeyLight::default(), 2);
        assert_eq!(pause(&mut k, &mut now, true, 200, None), [(60, 0)]);
        assert_eq!(k.step(now, 0, true), Some(2));
    }

    #[test]
    fn stays_on_against_asus() {
        let (mut k, mut now) = (KeyLight::default(), 3);
        pause(&mut k, &mut now, false, 300, Some(60));
        assert_eq!(now, 3);
    }

    #[test]
    fn off_by_hand_stays_off() {
        for auto in [true, false] {
            let (mut k, mut now) = (KeyLight::default(), 0);
            assert!(pause(&mut k, &mut now, auto, 300, None).is_empty());
            assert_eq!(k.step(0, 0, auto), None);
        }
    }

    #[test]
    fn switch_while_dark() {
        let (mut k, mut now) = (KeyLight::default(), 1);
        pause(&mut k, &mut now, true, 100, None);
        assert_eq!(k.step(0, 100, false), Some(1));
    }
}
