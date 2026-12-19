//! Built-in desktop notifications.
//!
//! [`core`] decides everything and knows nothing about D-Bus or rendering. The D-Bus interface
//! (`crate::dbus::freedesktop_notifications`) and the popup renderer ([`popups`]) are thin layers
//! on it. This module ties them to the compositor: it feeds the core the time and the config, and
//! runs the expiry timer.

use std::time::Duration;

use calloop::timer::{TimeoutAction, Timer};
use calloop::RegistrationToken;

use self::core::{Notification, Notifications};
use self::popups::PopupRenderer;
use crate::niri::State;
use crate::utils::get_monotonic_time;

pub mod core;
pub mod popups;

/// The notification state that lives in [`Niri`](crate::niri::Niri).
#[derive(Default)]
pub struct NotificationState {
    pub core: Notifications,
    pub popups: PopupRenderer,
    /// Fires at the core's next deadline.
    expiry_timer: Option<RegistrationToken>,
}

impl State {
    /// Shows a notification and returns its id.
    pub fn notify(&mut self, notification: Notification) -> u32 {
        let default_timeout = {
            let config = self.niri.config.borrow();
            let ms = config.notifications.default_timeout_ms;
            // Zero means that popups stay.
            (ms != 0).then(|| Duration::from_millis(u64::from(ms)))
        };

        let now = get_monotonic_time();
        let id = self
            .niri
            .notifications
            .core
            .notify(notification, now, default_timeout);

        self.notifications_changed();
        id
    }

    fn expire_notifications(&mut self) {
        let now = get_monotonic_time();
        self.niri.notifications.core.expire(now);
        self.notifications_changed();
    }

    /// Redraws and rearms the expiry timer after the core changed.
    fn notifications_changed(&mut self) {
        if let Some(token) = self.niri.notifications.expiry_timer.take() {
            self.niri.event_loop.remove(token);
        }

        if let Some(deadline) = self.niri.notifications.core.next_deadline() {
            let timer = Timer::from_duration(deadline.saturating_sub(get_monotonic_time()));
            let token = self
                .niri
                .event_loop
                .insert_source(timer, |_, _, state| {
                    // The source is dropped on return: forget its token first.
                    state.niri.notifications.expiry_timer = None;
                    state.expire_notifications();
                    TimeoutAction::Drop
                })
                .unwrap();
            self.niri.notifications.expiry_timer = Some(token);
        }

        // FIXME: redraw only the output with the popups.
        self.niri.queue_redraw_all();
    }
}
