//! Numbers that hold still: the sensors change every second, but the window should only say
//! something new when there is something new.

/// A shown number that moves in steps and ignores wobbling around the edge between two steps.
#[derive(Default, Clone, Copy)]
pub struct Steady(Option<f64>);

impl Steady {
    pub fn show(&mut self, x: f64, step: f64) -> f64 {
        match self.0 {
            Some(s) if (x - s).abs() < step * 0.8 => s,
            _ => {
                let s = (x / step).round() * step;
                self.0 = Some(s);
                s
            }
        }
    }
}

/// How long the battery will last.
#[derive(Default)]
pub struct Forecast {
    /// watts averaged over three minutes and over the last 20 seconds, and the seconds in each
    long: (f64, u32),
    short: (f64, u32),
    /// shown: hours, watts, and for how many seconds already
    shown: Option<(f64, f64, u32)>,
}

const FIRST: u32 = 15;
const LONG: u32 = 180;
const SHORT: u32 = 20;
/// Seconds between ordinary changes of the shown time.
const HOLD: u32 = 60;

/// No finer than the guess is: half an hour, 10 minutes, near the end 5.
fn step(h: f64) -> f64 {
    if h >= 5.0 { 0.5 } else if h >= 1.5 { 1.0 / 6.0 } else { 1.0 / 12.0 }
}

fn round(h: f64) -> f64 {
    (h / step(h)).round() * step(h)
}

fn add(a: &mut (f64, u32), x: f64, max: u32) {
    a.1 = (a.1 + 1).min(max);
    a.0 += (x - a.0) / a.1 as f64;
}

impl Forecast {
    /// Once a second: watts out of the battery and what is left in it, Wh.
    pub fn add(&mut self, w: f64, left: f64) {
        add(&mut self.long, w, LONG);
        add(&mut self.short, w, SHORT);
        let (mut due, mut jump) = (false, false);
        if let Some((_, shown, age)) = self.shown.as_mut() {
            *age += 1;
            due = *age >= HOLD;
            // a game was started or closed: do not wait for the slow average
            let ratio = self.short.0.max(0.5) / shown.max(0.5);
            if *age >= SHORT && self.short.1 >= 10 && !(0.65..=1.5).contains(&ratio) {
                // still half old, so it weighs little and is looked at again soon
                self.long = (self.short.0, FIRST);
                (due, jump) = (true, true);
            }
        }
        if self.long.1 < FIRST || !(due || self.shown.is_none()) {
            return;
        }
        let w = self.long.0.max(0.5);
        let h = left / w;
        let same = self.shown.is_some_and(|(s, ..)| (h - s).abs() < step(h) * 0.8);
        let age = if jump { HOLD - 25 } else { 0 };
        self.shown = Some(match self.shown {
            Some((s, w, _)) if same => (s, w, age),
            _ => (round(h), w, age),
        });
    }

    /// First guess right after the charger is pulled, until there are readings to count from.
    pub fn guess(&mut self, w: f64, left: f64) {
        if self.shown.is_none() {
            let w = w.max(0.5);
            // the first real look comes in 20 seconds
            self.shown = Some((round(left / w), w, HOLD - 20));
        }
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Hours left and the watts they were counted from.
    pub fn get(&self) -> Option<(f64, f64)> {
        self.shown.map(|(h, w, _)| (h, w))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noise(i: u32) -> f64 {
        [0.0, 1.4, -0.9, 0.3, -1.2, 2.6, -0.4][i as usize % 7] + (i as f64 * 0.05).sin() * 0.6
    }

    #[test]
    fn holds_still_at_steady_work() {
        let (mut f, mut left, mut changes, mut last) = (Forecast::default(), 56.0, 0, None);
        for i in 0..1200 {
            let w = 5.5 + noise(i);
            left -= w / 3600.0;
            f.add(w, left);
            if f.get().map(|x| x.0) != last {
                changes += 1;
                last = f.get().map(|x| x.0);
            }
            assert_eq!(f.get().is_some(), i + 1 >= FIRST);
        }
        // 20 minutes of work: the time itself went down by 20 minutes
        println!("changes in 20 min: {changes}");
        assert!(changes <= 6, "{changes}");
        assert!((last.unwrap() - left / 5.6).abs() < 0.8);
    }

    #[test]
    fn follows_a_game_quickly() {
        let mut f = Forecast::default();
        let mut run = |n: u32, w: f64| {
            let mut seen = Vec::new();
            for i in 0..n {
                f.add(w + noise(i), 50.0);
                let h = f.get().map_or(0.0, |x| x.0);
                if seen.last().is_none_or(|(_, l)| *l != h) {
                    seen.push((i, h));
                }
            }
            println!("{w} W: {seen:.2?}");
            seen.last().unwrap().1
        };
        run(300, 5.5);
        // truly 2.5 h, then 8.8 h
        assert!(run(90, 20.0) < 3.0);
        assert!(run(120, 5.5) > 7.4);
    }

    #[test]
    fn guesses_at_once() {
        let mut f = Forecast::default();
        f.guess(9.0, 50.0);
        assert_eq!(f.get().unwrap().0, 5.5);
        (0..8).for_each(|i| f.add(6.0 + noise(i), 50.0));
        assert_eq!(f.get().unwrap().0, 5.5);
        (0..30).for_each(|i| f.add(6.0 + noise(i), 50.0));
        assert!((7.0..=9.0).contains(&f.get().unwrap().0), "{:?}", f.get());
    }

    #[test]
    fn steady_ignores_the_edge() {
        let mut s = Steady::default();
        let got: Vec<f64> = [4.4, 4.6, 4.4, 4.7, 5.0, 4.6, 4.5].iter().map(|x| s.show(*x, 1.0)).collect();
        assert_eq!(got, [4.0, 4.0, 4.0, 4.0, 5.0, 5.0, 5.0]);
    }
}
