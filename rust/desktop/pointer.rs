//! 三个前端共用逻辑像素坐标，视频和进度条分别捕获一次按下到释放。
use player_core::{
    Action, Control, State,
    ui::{SurfaceEvent as Surface, layout, title},
};
use std::time::{Duration, Instant};

#[derive(Default, Clone, Copy)]
pub struct Viewport {
    pub width: f64,
    pub height: f64,
    pub controls: bool,
    pub fullscreen: bool,
    pub can_seek: bool,
    pub title: title::Layout,
    pub frame: title::WindowFrame,
}

impl Viewport {
    pub fn new(width: f64, height: f64, state: &State, frame: title::WindowFrame) -> Self {
        Self {
            width,
            height,
            controls: state.controls,
            fullscreen: state.fullscreen,
            can_seek: state.can_seek,
            title: title::Layout::for_theme(&state.theme),
            frame,
        }
    }

    pub fn inner_width(self) -> f64 {
        (self.width - 2. * f64::from(self.frame.width)).max(1.)
    }

    fn inner_height(self) -> f64 {
        (self.height - f64::from(self.frame.width)).max(1.)
    }

    pub fn picture_height(self) -> f64 {
        if self.controls && !self.fullscreen {
            (self.inner_height() - layout::BAR_HEIGHT as f64).max(1.)
        } else {
            self.inner_height()
        }
    }

    fn local(self, x: f64, y: f64) -> (f64, f64) {
        (
            (x / self.inner_width()).clamp(0., 1.),
            (y / self.picture_height()).clamp(0., 1.),
        )
    }

    fn hit(self, x: f64, y: f64) -> Region {
        if !(0. ..self.inner_width()).contains(&x) || !(0. ..self.inner_height()).contains(&y) {
            return Region::Outside;
        }
        let row = y - (self.inner_height() - layout::BAR_HEIGHT as f64);
        if !self.controls || row < 0. {
            return Region::Picture;
        }
        let edge = layout::TIME_GUTTER as f64;
        if self.can_seek
            && (3. ..25.).contains(&row)
            && (edge..=self.inner_width() - edge).contains(&x)
        {
            return Region::Seek;
        }
        let button = (43. ..79.)
            .contains(&row)
            .then(|| {
                layout::positions(self.inner_width() as u32).find_map(|(c, left)| {
                    (left as f64..(left + c.width()) as f64)
                        .contains(&x)
                        .then_some(c)
                })
            })
            .flatten();
        Region::Bar(button)
    }
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Region {
    #[default]
    Outside,
    Picture,
    Seek,
    Bar(Option<Control>),
}

impl Region {
    fn on_bar(self) -> bool {
        matches!(self, Self::Seek | Self::Bar(_))
    }
}

#[derive(Default, PartialEq)]
enum Drag {
    #[default]
    Idle,
    Picture,
    Seek,
}

#[derive(Default)]
pub struct Pointer {
    hover: Region,
    drag: Drag,
    last_click: Option<(Instant, f64, f64)>,
}

impl Pointer {
    pub fn dragging(&self) -> bool {
        self.drag != Drag::Idle
    }

    fn retain_nearby_click(&mut self, x: f64, y: f64) {
        self.last_click = self
            .last_click
            .filter(|&(_, px, py)| (x - px).hypot(y - py) < 6.);
    }

    fn enter(&mut self, region: Region, mut send: impl FnMut(Action)) {
        if self.hover == region {
            return;
        }
        if self.hover == Region::Picture {
            send(Action::Surface(Surface::Leave, 0., 0.));
        } else if self.hover == Region::Seek {
            send(Action::Leave);
        }
        if self.hover.on_bar() != region.on_bar() {
            send(Action::ControlsHover(region.on_bar()));
        }
        if let Region::Bar(Some(c)) = region {
            send(Action::Hint(c));
        }
        self.hover = region;
    }

    pub fn motion(&mut self, view: Viewport, x: f64, y: f64, mut send: impl FnMut(Action)) {
        let x = x - f64::from(view.frame.width);
        if self.drag == Drag::Picture {
            self.retain_nearby_click(x, y);
        }
        let region = Viewport {
            controls: view.controls || view.fullscreen,
            ..view
        }
        .hit(x, y);
        self.enter(region, &mut send);
        if self.drag == Drag::Seek {
            send(Action::Scrub(layout::seek_fraction(x, view.inner_width())));
        } else if region == Region::Seek {
            send(Action::Hover(layout::seek_fraction(x, view.inner_width())));
        } else if region == Region::Picture || self.drag == Drag::Picture {
            let (u, v) = view.local(x, y);
            send(Action::Surface(Surface::Move, u, v));
        }
    }

    pub fn press(
        &mut self,
        view: Viewport,
        x: f64,
        y: f64,
        button: Surface,
        mut send: impl FnMut(Action),
    ) {
        let x = x - f64::from(view.frame.width);
        let region = view.hit(x, y);
        self.enter(region, &mut send);
        self.retain_nearby_click(x, y);
        let previous = self.last_click.take();
        if region == Region::Seek && button == Surface::Down {
            self.drag = Drag::Seek;
            send(Action::Scrub(layout::seek_fraction(x, view.inner_width())));
        } else if region == Region::Picture {
            let (u, v) = view.local(x, y);
            if button != Surface::Down {
                send(Action::Surface(button, u, v));
            } else if previous
                .is_some_and(|(time, _, _)| time.elapsed() < Duration::from_millis(350))
            {
                send(Action::Surface(Surface::Double, u, v));
            } else {
                self.drag = Drag::Picture;
                self.last_click = Some((Instant::now(), x, y));
                send(Action::Surface(Surface::Down, u, v));
                send(Action::Pointer(u, v));
            }
        }
    }

    pub fn release(&mut self, view: Viewport, x: f64, y: f64, mut send: impl FnMut(Action)) {
        let x = x - f64::from(view.frame.width);
        match std::mem::take(&mut self.drag) {
            Drag::Seek => {
                send(Action::Scrub(layout::seek_fraction(x, view.inner_width())));
                send(Action::CommitSeek);
            }
            Drag::Picture => {
                self.retain_nearby_click(x, y);
                let (u, v) = view.local(x, y);
                send(Action::Surface(Surface::Up, u, v));
            }
            Drag::Idle => {}
        }
    }

    pub fn leave(&mut self, mut send: impl FnMut(Action)) {
        self.enter(Region::Outside, &mut send);
        self.last_click = None;
    }

    pub fn cancel(&mut self, mut send: impl FnMut(Action)) {
        self.leave(&mut send);
        self.drag = Drag::Idle;
        send(Action::CancelSeek);
        send(Action::ControlsFocus(false));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window() -> Viewport {
        Viewport {
            width: 1000.,
            height: 650.,
            controls: true,
            fullscreen: false,
            can_seek: true,
            ..Viewport::default()
        }
    }

    #[test]
    fn framed_picture_and_seek_use_the_inner_rectangle() {
        let view = Viewport {
            frame: title::WindowState::default().frame("xp", false),
            ..window()
        };
        let mut pointer = Pointer::default();
        let mut actions = Vec::new();
        pointer.press(view, 3., 275., Surface::Down, |a| actions.push(a));
        assert!(actions.is_empty());
        pointer.press(view, 252., 275., Surface::Down, |a| actions.push(a));
        assert!(matches!(actions.last(), Some(Action::Pointer(0.25, 0.5))));
        pointer.release(view, 252., 275., |_| {});
        pointer.press(view, 500., 553., Surface::Down, |a| actions.push(a));
        assert!(matches!(actions.last(), Some(Action::Scrub(0.5))));
    }

    #[test]
    fn dragging_or_losing_focus_breaks_a_picture_double_click() {
        let view = window();
        let (x, y) = (528., 359.);
        #[derive(Debug)]
        enum Finish {
            Release,
            Return,
            Cancel,
        }
        for (dx, dy) in [(52., -57.), (-20., 0.), (0., 16.), (6., 0.)] {
            for finish in [Finish::Release, Finish::Return, Finish::Cancel] {
                let mut pointer = Pointer::default();
                pointer.press(view, x, y, Surface::Down, |_| {});
                match finish {
                    Finish::Return => {
                        pointer.motion(view, x + dx, y + dy, |_| {});
                        pointer.motion(view, x, y, |_| {});
                        pointer.release(view, x, y, |_| {});
                    }
                    Finish::Release => pointer.release(view, x + dx, y + dy, |_| {}),
                    Finish::Cancel => pointer.cancel(|_| {}),
                }
                let mut actions = Vec::new();
                pointer.press(view, x, y, Surface::Down, |a| actions.push(a));
                assert!(
                    matches!(actions.last(), Some(Action::Pointer(..))),
                    "{finish:?} ({dx}, {dy}) {actions:?}"
                );
                pointer.release(view, x, y, |_| {});
                pointer.press(view, x + 1., y, Surface::Down, |a| actions.push(a));
                assert!(matches!(
                    actions.last(),
                    Some(Action::Surface(Surface::Double, ..))
                ));
            }
        }
    }

    #[test]
    fn scrub_commits_only_on_release_and_focus_loss_cancels_it() {
        let mut pointer = Pointer::default();
        let mut actions = Vec::new();
        let mut send = |a| actions.push(a);
        pointer.press(window(), 500., 568., Surface::Down, &mut send);
        pointer.motion(window(), 1000., 150., &mut send);
        pointer.release(window(), 1000., 150., &mut send);
        pointer.press(window(), 500., 568., Surface::Down, &mut send);
        pointer.cancel(&mut send);
        pointer.release(window(), 500., 568., &mut send);
        assert!(matches!(actions[0], Action::ControlsHover(true)));
        assert!(matches!(actions[1], Action::Scrub(0.5)));
        assert!(actions.iter().any(|a| matches!(a, Action::Scrub(1.))));
        assert_eq!(
            actions
                .iter()
                .filter(|a| matches!(a, Action::CommitSeek))
                .count(),
            1
        );
        assert!(actions.iter().any(|a| matches!(a, Action::CancelSeek)));
        assert!(
            !actions
                .iter()
                .any(|a| matches!(a, Action::Seek(_) | Action::Pointer(..)))
        );
    }

    #[test]
    fn fullscreen_bar_overlays_the_picture_and_modified_clicks_stay_distinct() {
        let view = Viewport {
            controls: false,
            fullscreen: true,
            ..window()
        };
        let mut pointer = Pointer::default();
        let mut actions = Vec::new();
        // X11 切换全屏前可能没有鼠标移出通知，旧窗口的悬停状态必须失效。
        pointer.motion(window(), 500., 568., |a| actions.push(a));
        pointer.cancel(|a| actions.push(a));
        assert!(
            actions
                .iter()
                .any(|a| matches!(a, Action::ControlsHover(false)))
        );
        actions.clear();
        pointer.motion(view, 500., 590., |a| actions.push(a));
        assert!(matches!(actions.as_slice(), [Action::ControlsHover(true)]));
        for button in [Surface::Range, Surface::Toggle, Surface::Context] {
            actions.clear();
            pointer.press(view, 500., 325., button, |a| actions.push(a));
            assert!(
                matches!(actions.last(), Some(Action::Surface(event, 0.5, 0.5)) if *event == button)
            );
            assert!(!actions.iter().any(|a| matches!(a, Action::Pointer(..))));
        }
    }
}
