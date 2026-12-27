use super::{Panel, Picture};
use floem::{
    ViewId, WindowIdExt, action, close_window,
    event::{Event, EventListener},
    prelude::*,
    views::{drag_resize_window_area, dyn_container, empty, stack, tooltip},
    window::{ResizeDirection, WindowId},
};
use player_core::{
    TitleBar,
    ui::title::{self, Button},
};

pub(super) fn decorate(
    window: WindowId,
    panel: Panel,
    content: impl IntoView + 'static,
) -> impl IntoView {
    use ResizeDirection::*;
    let fullscreen = panel.state.get_untracked().fullscreen;
    if fullscreen || cfg!(target_os = "macos") {
        return content.into_any();
    }
    let layout = floem::reactive::create_memo(move |_| {
        panel.state.with(|s| title::Layout::for_theme(&s.theme))
    });
    let maximized = panel.maximized;
    let hover = create_rw_signal(None);
    let pressed = create_rw_signal(None);
    let width = create_rw_signal(0u32);
    let id = ViewId::new();
    let frame = create_rw_signal(None);
    floem::reactive::create_effect(move |cache: Option<TitleBar>| {
        panel.title_tick.track();
        let mut cache = cache.unwrap_or_default();
        if let Some(next) = panel.state.with(|state| {
            cache.update(
                state,
                width.get(),
                title::WindowState {
                    active: panel.focused.get(),
                    maximized: maximized.get(),
                    hover: hover.get(),
                    pressed: pressed.get(),
                },
            )
        }) {
            panel.scrolling.set(cache.scrolling());
            frame.set(Some(super::image(next)));
            id.request_paint();
        }
        cache
    });
    let button = move |button: Button, width: u32| {
        tooltip(
            empty()
                .style(move |s| s.height_full().width(f64::from(width)))
                .on_event_cont(EventListener::PointerEnter, move |_| {
                    hover.set(Some(button))
                })
                .on_event_cont(EventListener::PointerLeave, move |_| {
                    hover.set(None);
                    pressed.set(None);
                })
                .on_event_cont(EventListener::PointerDown, move |e| {
                    if matches!(e,Event::PointerDown(event) if event.button.is_primary()) {
                        pressed.set(Some(button));
                    }
                })
                .on_event_cont(EventListener::PointerUp, move |_| pressed.set(None))
                .on_click_stop(move |_| {
                    if !panel.state.with_untracked(|state| state.help_open) {
                        activate(window, button);
                    }
                }),
            move || label(move || button.label(maximized.get())).style(|s| s.padding(5.)),
        )
    };
    let drag = move || {
        empty()
            .style(|s| s.height_full().flex_grow(1_f32))
            .on_event_stop(EventListener::PointerDown, move |event| {
                if !panel.state.with_untracked(|state| state.help_open)
                    && let Event::PointerDown(e) = event
                    && e.button.is_primary()
                {
                    if e.count == 2 {
                        action::toggle_window_maximized();
                    } else {
                        action::drag_window();
                    }
                }
            })
    };
    let caption = stack((
        Picture { id, frame }
            .style(|s| s.absolute().size_full())
            .pointer_events(|| false),
        dyn_container(
            move || layout.get(),
            move |layout| {
                let [a, b, c] = layout
                    .buttons
                    .map(|key| button(key, layout.button_width(key)));
                let margin = f64::from(layout.inset);
                if layout.left {
                    h_stack((a, b, c, drag()))
                        .style(move |s| s.size_full().padding_left(margin))
                        .into_any()
                } else {
                    h_stack((drag(), a, b, c))
                        .style(move |s| s.size_full().padding_right(margin))
                        .into_any()
                }
            },
        )
        .style(|s| s.size_full()),
    ))
    .style(move |s| {
        s.width_full()
            .height(f64::from(layout.get().height))
            .flex_shrink(0_f32)
    })
    .on_resize(move |bounds| width.set(bounds.width().round() as u32));
    let edge = move |direction| {
        drag_resize_window_area(direction, empty()).style(move |s| {
            let s = s
                .absolute()
                .z_index(2)
                .apply_if(maximized.get(), |s| s.hide());
            match direction {
                North => s.inset_top(0.).width_full().height(5.),
                South => s.inset_bottom(0.).width_full().height(5.),
                West => s.inset_left(0.).height_full().width(5.),
                East => s.inset_right(0.).height_full().width(5.),
                NorthWest => s.inset_top(0.).inset_left(0.).size(10., 10.),
                NorthEast => s.inset_top(0.).inset_right(0.).size(10., 10.),
                SouthWest => s.inset_bottom(0.).inset_left(0.).size(10., 10.),
                SouthEast => s.inset_bottom(0.).inset_right(0.).size(10., 10.),
            }
        })
    };
    v_stack((
        caption,
        content,
        edge(North),
        edge(East),
        edge(South),
        edge(West),
        edge(NorthWest),
        edge(NorthEast),
        edge(SouthEast),
        edge(SouthWest),
    ))
    .style(|s| s.size_full())
    .on_event_cont(EventListener::WindowMaximizeChanged, move |event| {
        if let Event::WindowMaximizeChanged(value) = event {
            maximized.set(*value);
        }
    })
    .into_any()
}

fn minimize(window: WindowId) {
    #[cfg(target_os = "linux")]
    if let Some(xid) = super::xid(window) {
        if let Err(error) = player_x11::minimize_xid(xid) {
            eprintln!("最小化窗口失败 {error}");
        }
        return;
    }
    window.minimized(true);
}

pub(super) fn activate(window: WindowId, button: Button) {
    match button {
        Button::Minimize => minimize(window),
        Button::Maximize => action::toggle_window_maximized(),
        Button::Close => close_window(window),
    }
}
