//! Built-in desktop notifications.
//!
//! [`core`] decides everything and knows nothing about D-Bus or rendering. The D-Bus interface
//! (`crate::dbus::freedesktop_notifications`) and the popup renderer ([`popups`]) are thin layers
//! on it. This module ties them to the compositor: it feeds the core the time and the config, and
//! runs the expiry timer.

use std::time::Duration;

use calloop::timer::{TimeoutAction, Timer};
use calloop::RegistrationToken;

use self::core::{CloseReason, Notification, Notifications};
use self::popups::PopupRenderer;
use crate::niri::State;
use crate::utils::get_monotonic_time;

pub mod core;
pub mod popups;

/// The notification state that lives in [`Niri`](crate::niri::Niri).
pub struct NotificationState {
    pub core: Notifications,
    pub popups: PopupRenderer,
    /// Fires at the core's next deadline.
    expiry_timer: Option<RegistrationToken>,
    /// Tells the apps that a notification was closed.
    on_closed: Option<Box<dyn Fn(u32, CloseReason)>>,
}

impl NotificationState {
    pub fn new(config: &niri_config::Notifications) -> Self {
        let mut core = Notifications::new();
        core.set_max_visible(max_visible(config), Duration::ZERO);

        Self {
            core,
            popups: PopupRenderer::new(),
            expiry_timer: None,
            on_closed: None,
        }
    }

    /// Sets what to call with the id of each notification that gets closed, and with the reason.
    pub fn set_on_closed(&mut self, on_closed: impl Fn(u32, CloseReason) + 'static) {
        self.on_closed = Some(Box::new(on_closed));
    }
}

fn max_visible(config: &niri_config::Notifications) -> Option<usize> {
    match config.max_visible {
        // Zero means no limit.
        0 => None,
        max => Some(usize::try_from(max).unwrap_or(usize::MAX)),
    }
}

impl State {
    /// Shows a notification, or puts it in the queue, and returns its id.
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

    /// Closes a notification for its app. Returns whether there was one with this id.
    pub fn close_notification(&mut self, id: u32) -> bool {
        let now = get_monotonic_time();
        if !self.niri.notifications.core.close(id, now) {
            return false;
        }

        self.notification_closed(id, CloseReason::Closed);
        self.notifications_changed();
        true
    }

    /// Applies the notification settings to the notifications that exist.
    pub fn notifications_config_changed(&mut self) {
        let max_visible = max_visible(&self.niri.config.borrow().notifications);
        let now = get_monotonic_time();
        let notifications = &mut self.niri.notifications;
        notifications.core.set_max_visible(max_visible, now);
        self.notifications_changed();
    }

    fn expire_notifications(&mut self) {
        let now = get_monotonic_time();
        for id in self.niri.notifications.core.expire(now) {
            self.notification_closed(id, CloseReason::Expired);
        }
        self.notifications_changed();
    }

    fn notification_closed(&self, id: u32, reason: CloseReason) {
        if let Some(on_closed) = &self.niri.notifications.on_closed {
            on_closed(id, reason);
        }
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
