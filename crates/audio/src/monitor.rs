//! Subscribe on the control thread after CPAL initializes COM. The registration
//! lives as long as its stream. Windows callbacks only latch a terminal fault.
use crate::{Endpoint, Shared};
use cpal::ErrorKind;
use std::sync::Arc;
use wasapi::{
    DeviceEnumerator, DeviceEventCallbacks, DeviceEventRegistration, DeviceState, Direction, Role,
};

impl Endpoint {
    fn invalidated_by_default(&self, direction: Direction, role: Role, id: Option<&str>) -> bool {
        self.selected_by_default
            && direction == Direction::Render
            && role == Role::Console
            && id != Some(self.id.id())
    }

    fn lost(&self, id: &str, state: DeviceState) -> bool {
        self.id.id() == id && state != DeviceState::Active
    }
}

pub(super) fn subscribe(
    endpoint: &Endpoint,
    shared: &Arc<Shared>,
) -> Result<DeviceEventRegistration, String> {
    let mut events = DeviceEventCallbacks::new();
    let route = endpoint.clone();
    let signal = shared.clone();
    events.set_default_device_callback(move |direction, role, id| {
        if route.invalidated_by_default(direction, role, id.as_deref()) {
            signal.on_error(ErrorKind::DeviceChanged);
        }
    });
    let route = endpoint.clone();
    let signal = shared.clone();
    events.set_device_state_callback(move |id, status| {
        if route.lost(&id, status) {
            signal.on_error(ErrorKind::DeviceNotAvailable);
        }
    });
    let route = endpoint.clone();
    let signal = shared.clone();
    events.set_device_removed_callback(move |id| {
        if route.id.id() == id {
            signal.on_error(ErrorKind::DeviceNotAvailable);
        }
    });
    DeviceEnumerator::new()
        .and_then(|enumerator| enumerator.register_notification_callback(events))
        .map_err(|e| format!("无法监听输出设备变化，已取消播放：{e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use cpal::{DeviceId, HostId};

    #[test]
    fn only_relevant_notifications_interrupt_playback() {
        let mut route = Endpoint {
            id: DeviceId::new(HostId::Wasapi, "headset"),
            selected_by_default: true,
        };
        for (dir, role, id, expected) in [
            (Direction::Render, Role::Console, Some("headset"), false),
            (Direction::Render, Role::Console, Some("speakers"), true),
            (Direction::Render, Role::Console, None, true),
            (Direction::Render, Role::Communications, None, false),
            (Direction::Capture, Role::Console, None, false),
        ] {
            assert_eq!(route.invalidated_by_default(dir, role, id), expected);
        }
        route.selected_by_default = false;
        assert!(!route.invalidated_by_default(Direction::Render, Role::Console, Some("speakers")));
        assert!(route.lost("headset", DeviceState::Disabled));
        assert!(!route.lost("headset", DeviceState::Active));
        assert!(!route.lost("speakers", DeviceState::Disabled));
    }
}
