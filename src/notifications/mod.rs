//! Built-in desktop notifications.
//!
//! [`core`] decides everything and knows nothing about D-Bus or rendering. The D-Bus interface
//! (`crate::dbus::freedesktop_notifications`) and the popup renderer ([`popups`]) are thin layers
//! on it. This module ties them to the compositor: it feeds the core the time and the config, and
//! runs the expiry timer.

use std::time::Duration;

use calloop::timer::{TimeoutAction, Timer};
use calloop::RegistrationToken;

use self::core::{CloseReason, Notification, Notifications, WindowInfo};
use self::popups::PopupRenderer;
use crate::niri::{LockState, State};
use crate::utils::{get_monotonic_time, with_toplevel_role};
use crate::window::mapped::MappedId;
use crate::window::Mapped;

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
    /// Tells the apps that the default action of a notification was invoked.
    on_default_action: Option<Box<OnDefaultAction>>,
}

/// Takes the id of a notification and an activation token for its app.
type OnDefaultAction = dyn Fn(u32, &str);

impl NotificationState {
    pub fn new(config: &niri_config::Notifications) -> Self {
        let mut core = Notifications::new();
        core.set_max_visible(max_visible(config), Duration::ZERO);

        Self {
            core,
            popups: PopupRenderer::new(),
            expiry_timer: None,
            on_closed: None,
            on_default_action: None,
        }
    }

    /// Sets what to call with the id of each notification that gets closed, and with the reason.
    pub fn set_on_closed(&mut self, on_closed: impl Fn(u32, CloseReason) + 'static) {
        self.on_closed = Some(Box::new(on_closed));
    }

    /// Sets what to call when the user invokes the default action of a notification: with the id
    /// of the notification, and with an activation token for the app.
    pub fn set_on_default_action(&mut self, on_default_action: impl Fn(u32, &str) + 'static) {
        self.on_default_action = Some(Box::new(on_default_action));
    }
}

fn window_info(mapped: &Mapped) -> WindowInfo {
    let pid = mapped.credentials().map(|credentials| credentials.pid);
    WindowInfo {
        id: mapped.id().get(),
        pid: pid.and_then(|pid| u32::try_from(pid).ok()),
        app_id: with_toplevel_role(mapped.toplevel(), |role| role.app_id.clone()),
        is_focused: mapped.is_focused(),
        last_focused: mapped.get_focus_timestamp(),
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
    /// Takes a notification from an app and returns its id.
    ///
    /// The window that the notification belongs to becomes urgent, unless it has the focus. The
    /// notification gets a popup, at once or after a wait in the queue, unless the session is
    /// locked.
    pub fn notify(&mut self, notification: Notification) -> u32 {
        let default_timeout = {
            let config = self.niri.config.borrow();
            let ms = config.notifications.default_timeout_ms;
            // Zero means that popups stay.
            (ms != 0).then(|| Duration::from_millis(u64::from(ms)))
        };

        let windows: Vec<_> = self
            .niri
            .layout
            .windows()
            .map(|(_, mapped)| window_info(mapped))
            .collect();
        // A popup made while the lock screen is on its way would show after the unlock.
        let locked = !matches!(self.niri.lock_state, LockState::Unlocked);

        let now = get_monotonic_time();
        let core = &mut self.niri.notifications.core;
        let received = core.receive(notification, &windows, locked, now, default_timeout);

        if let Some(id) = received.window {
            let mut windows = self.niri.layout.held_windows_mut();
            if let Some(mapped) = windows.find(|mapped| mapped.id().get() == id) {
                mapped.set_urgent(true);
            }
        }

        self.notifications_changed();
        received.id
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

    /// Takes a click on the popup of a notification.
    ///
    /// The window that the notification belongs to gets the focus. The app is told that its
    /// default action was invoked, if it offered one, and gets an activation token. The
    /// notification is dismissed.
    pub fn click_notification(&mut self, id: u32) {
        let now = get_monotonic_time();
        let Some(clicked) = self.niri.notifications.core.click(id, now) else {
            return;
        };

        let window = clicked.window.map(MappedId::specific);
        if let Some(window) = window.and_then(|id| self.niri.find_window_by_id(id)) {
            self.focus_window(&window);
            self.niri.layer_shell_on_demand_focus = None;
        }

        if clicked.invoke_default_action {
            let (token, _) = self.niri.activation_state.create_external_token(None);
            if let Some(on_default_action) = &self.niri.notifications.on_default_action {
                on_default_action(id, token.as_str());
            }
        }

        self.notification_closed(id, CloseReason::Dismissed);
        self.notifications_changed();
    }

    /// Dismisses every notification: those with a popup and those in the queue.
    pub fn dismiss_notifications(&mut self) {
        for id in self.niri.notifications.core.dismiss_all() {
            self.notification_closed(id, CloseReason::Dismissed);
        }
        self.notifications_changed();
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
