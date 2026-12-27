use super::Result;
use std::collections::VecDeque;
use x11rb::{
    protocol::xinput::{self, ConnectionExt, PointerEventFlags, XIEventMask},
    rust_connection::RustConnection,
};

// winit 0.30 把旧式滚轮的按下和释放都转成滚动。只对这两种事件配对，
// 保留触控板的连续轴输入和同一帧内的多次滚动。
#[derive(Default)]
pub(crate) struct WheelButtons(VecDeque<(bool, bool)>);

impl WheelButtons {
    pub fn watch(conn: &RustConnection, id: u32) -> Result<()> {
        conn.xinput_xi_query_version(2, 0)?.reply()?;
        conn.xinput_xi_select_events(
            id,
            &[xinput::EventMask {
                deviceid: xinput::Device::ALL_MASTER.into(),
                mask: vec![XIEventMask::BUTTON_PRESS],
            }],
        )?
        .check()?;
        Ok(())
    }

    pub fn push(&mut self, event: xinput::ButtonPressEvent) {
        if !matches!(event.detail, 4 | 5)
            || event.flags.contains(PointerEventFlags::POINTER_EMULATED)
        {
            return;
        }
        if self.0.len() >= 64 {
            self.0.clear();
        }
        let up = event.detail == 4;
        self.0.extend([(up, true), (up, false)]);
    }

    pub fn accept(&mut self, up: bool) -> bool {
        while let Some((direction, pressed)) = self.0.pop_front() {
            if direction == up {
                return pressed;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wheel_pairs_legacy_events_without_throttling_axis_input() {
        let mut wheel = WheelButtons::default();
        for detail in [4, 4, 5] {
            wheel.push(xinput::ButtonPressEvent {
                detail,
                ..Default::default()
            });
        }
        for up in [true, true, false] {
            assert!(wheel.accept(up));
            assert!(!wheel.accept(up));
        }
        wheel.push(xinput::ButtonPressEvent {
            detail: 4,
            flags: PointerEventFlags::POINTER_EMULATED,
            ..Default::default()
        });
        assert!(wheel.accept(true));
        assert!(wheel.accept(true));
    }
}
