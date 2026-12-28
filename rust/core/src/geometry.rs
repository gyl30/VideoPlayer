#[derive(Clone, Copy)]
pub(crate) struct Rect(pub f64, pub f64, pub f64, pub f64);
impl Rect {
    pub(crate) fn contains(self, x: f64, y: f64) -> bool {
        (self.0..self.0 + self.2).contains(&x) && (self.1..self.1 + self.3).contains(&y)
    }
}
