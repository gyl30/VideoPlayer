#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub fn centered(bounds: (f64, f64), center: (f64, f64), size: (f64, f64)) -> Self {
        let w = size.0.clamp(400_f64.min(bounds.0), bounds.0);
        let h = size.1.clamp(280_f64.min(bounds.1), bounds.1);
        Self {
            x: (center.0 - w / 2.).floor().clamp(0., bounds.0 - w),
            y: (center.1 - h / 2.).floor().clamp(0., bounds.1 - h),
            w,
            h,
        }
    }

    pub fn initial((w, h): (f64, f64)) -> Self {
        Self::centered(
            (w, h),
            (w / 2., h / 2.),
            (640_f64.min(w - 32.), 560_f64.min(h - 32.)),
        )
    }

    pub fn fit(self, (w, h): (f64, f64)) -> Self {
        Self {
            x: self.x.min((w - self.w).max(0.)),
            y: self.y.min((h - self.h).max(0.)),
            w: self.w.min(w),
            h: self.h.min(h),
        }
    }

    pub fn scale(self, bounds: (f64, f64), step: f64) -> Self {
        Self::centered(
            bounds,
            (self.x + self.w / 2., self.y + self.h / 2.),
            (self.w + 48. * step, self.h + 40. * step),
        )
    }
}

#[derive(Clone, Copy)]
pub(super) struct Grab {
    initial: Rect,
    start: (f64, f64),
    pub(super) edges: (i8, i8),
}

impl Grab {
    pub fn new(rect: Rect, x: f64, y: f64, title: f64) -> Option<Self> {
        let (dx, dy) = (x - rect.x, y - rect.y);
        if !(0. ..rect.w).contains(&dx) || !(0. ..rect.h).contains(&dy) {
            return None;
        }
        let edge = |v: f64, length: f64, other: f64| {
            let reach = if other < 14. { 14. } else { 5. };
            if v < reach {
                -1
            } else if v >= length - reach {
                1
            } else {
                0
            }
        };
        let edges = (
            edge(dx, rect.w, dy.min(rect.h - dy)),
            edge(dy, rect.h, dx.min(rect.w - dx)),
        );
        (edges != (0, 0) || dy < title).then_some(Self {
            initial: rect,
            start: (x, y),
            edges,
        })
    }

    pub fn is_title(self) -> bool {
        self.edges == (0, 0)
    }

    pub fn moved(self, x: f64, y: f64, bounds: (f64, f64)) -> Rect {
        let r = self.initial.fit(bounds);
        let axis = |origin: f64, length: f64, dir: i8, diff: f64, min: f64, limit: f64| {
            let end = origin + length;
            match dir {
                -1 => {
                    let left = (origin + diff).clamp(0., (end - min).max(0.));
                    (left, end - left)
                }
                1 => (
                    origin,
                    (length + diff).clamp(min.min(limit - origin), limit - origin),
                ),
                _ if self.is_title() => ((origin + diff).clamp(0., limit - length), length),
                _ => (origin, length),
            }
        };
        let (x, w) = axis(
            r.x,
            r.w,
            self.edges.0,
            (x - self.start.0).round(),
            400.,
            bounds.0,
        );
        let (y, h) = axis(
            r.y,
            r.h,
            self.edges.1,
            (y - self.start.1).round(),
            280.,
            bounds.1,
        );
        Rect { x, y, w, h }
    }
}
