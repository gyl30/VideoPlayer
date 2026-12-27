use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Clicks(Option<(Instant, f64, f64)>);

impl Clicks {
    pub fn cancel(&mut self) {
        self.0 = None;
    }

    pub fn moved(&mut self, x: f64, y: f64) {
        self.0 = self.0.filter(|&(_, px, py)| (x - px).hypot(y - py) < 6.);
    }

    pub fn double_press(&mut self, x: f64, y: f64, now: Instant) -> bool {
        self.moved(x, y);
        if let Some((last, _, _)) = self.0.take()
            && now.duration_since(last) < Duration::from_millis(350)
        {
            return true;
        }
        self.0 = Some((now, x, y));
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_nearby_presses_form_one_pair_unless_interrupted() {
        let mut clicks = Clicks::default();
        let at = Instant::now();
        let press = |c: &mut Clicks, ms| c.double_press(821., 181., at + Duration::from_millis(ms));
        assert!(!press(&mut clicks, 0));
        assert!(press(&mut clicks, 301));
        assert!(!press(&mut clicks, 350));
        clicks.moved(827., 181.);
        assert!(!press(&mut clicks, 400));
        clicks.cancel();
        assert!(!press(&mut clicks, 450));
        assert!(!press(&mut clicks, 800));
        assert!(press(&mut clicks, 900));
    }
}
