//! The notification core: plain values in, popups out.

use std::collections::VecDeque;
use std::iter::zip;
use std::time::Duration;

use niri_config::PopupPosition;
use smithay::utils::{Logical, Point, Rectangle, Size};

/// What the server tells apps it supports.
///
/// Markup, icons, sounds, and persistence are absent because niri does none of them. Actions are
/// absent because niri shows no action buttons: it invokes only the default action, on a click.
pub const CAPABILITIES: &[&str] = &["body"];

/// Distance between the popups and the edges of the area they are placed in, in logical pixels.
const POPUP_MARGIN: f64 = 8.;
/// Distance between two popups, in logical pixels.
const POPUP_GAP: f64 = 8.;

/// A notification as an app sent it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Notification {
    pub summary: String,
    pub body: String,
    /// The id of the notification that this one replaces, or zero.
    pub replaces_id: u32,
    pub timeout: Timeout,
    pub urgency: Urgency,
    /// The name that the app gave for itself.
    pub app_name: String,
    /// The `desktop-entry` hint: the name of the app's desktop file, without `.desktop`.
    pub desktop_entry: Option<String>,
    /// The process id of the sender, when it is known.
    pub sender_pid: Option<u32>,
    /// Whether the app offered an action with the key `default`.
    pub has_default_action: bool,
}

/// Why a notification was closed, for the app that sent it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseReason {
    Expired,
    /// The user dismissed it.
    Dismissed,
    /// The app asked to close it.
    Closed,
}

impl CloseReason {
    /// The reason as the `NotificationClosed` signal carries it.
    pub fn code(self) -> u32 {
        match self {
            Self::Expired => 1,
            Self::Dismissed => 2,
            Self::Closed => 3,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Urgency {
    Low,
    #[default]
    Normal,
    Critical,
}

impl Urgency {
    /// Reads the value of the `urgency` hint.
    pub fn from_hint(level: u8) -> Self {
        match level {
            0 => Self::Low,
            2 => Self::Critical,
            _ => Self::Normal,
        }
    }
}

/// How long the app wants its notification to stay.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Timeout {
    /// The app leaves it to the server.
    #[default]
    Default,
    Never,
    After(Duration),
}

impl Timeout {
    /// Reads the `expire_timeout` argument of `Notify`: milliseconds, 0 for never, -1 for the
    /// server's default.
    pub fn from_expire_timeout(ms: i32) -> Self {
        match u64::try_from(ms) {
            Ok(0) => Self::Never,
            Ok(ms) => Self::After(Duration::from_millis(ms)),
            Err(_) => Self::Default,
        }
    }
}

/// A notification that is on screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Popup {
    pub id: u32,
    pub summary: String,
    pub body: String,
    /// The id of the window that the notification was matched to, if any.
    pub window: Option<u64>,
    /// Whether the app offered an action with the key `default`.
    pub has_default_action: bool,
}

/// What a click on a popup leads to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Clicked {
    /// The id of the window to focus, if any.
    pub window: Option<u64>,
    /// Whether to tell the app that its default action was invoked.
    pub invoke_default_action: bool,
}

/// What became of a notification that arrived.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Received {
    pub id: u32,
    /// The id of the window to mark urgent, if any.
    pub window: Option<u64>,
}

#[derive(Debug, Default)]
pub struct Notifications {
    /// The notifications on screen, oldest first.
    shown: Vec<Shown>,
    /// The notifications that wait for room on screen, oldest first.
    queue: VecDeque<Queued>,
    max_visible: Option<usize>,
    last_id: u32,
}

#[derive(Debug)]
struct Shown {
    popup: Popup,
    /// When the popup expires, if ever.
    deadline: Option<Duration>,
}

#[derive(Debug)]
struct Queued {
    popup: Popup,
    /// How long the popup stays once it shows: `None` is until something closes it.
    timeout: Option<Duration>,
}

impl Queued {
    fn show(self, now: Duration) -> Shown {
        Shown {
            popup: self.popup,
            deadline: self.timeout.map(|timeout| now + timeout),
        }
    }
}

impl Notifications {
    pub fn new() -> Self {
        Self::default()
    }

    /// Takes a notification that arrived at `now`, and returns its id and the window that it was
    /// matched to among `windows`, as [`match_window`] does it.
    ///
    /// While the session is locked, the notification gets no popup, now or later, and a
    /// notification that it was to replace stays as it is.
    ///
    /// The notification waits in the queue when [`Self::set_max_visible`] popups already show.
    ///
    /// Its popup expires after the time that the app gave, counted from when the popup appears.
    /// When the app gave none, that time is `default_timeout`, and `None` is never. The popup of
    /// a critical notification never expires.
    ///
    /// A notification that replaces an earlier one takes its id and its place, and its time
    /// starts again. When the id to replace is not in use, the notification is a new one with
    /// that id.
    pub fn receive(
        &mut self,
        notification: Notification,
        windows: &[WindowInfo],
        locked: bool,
        now: Duration,
        default_timeout: Option<Duration>,
    ) -> Received {
        let replaced = match notification.replaces_id {
            0 => None,
            id => Some(id),
        };
        let id = replaced.unwrap_or_else(|| self.next_id());

        let window = match_window(
            notification.sender_pid,
            notification.desktop_entry.as_deref(),
            &notification.app_name,
            windows,
        );
        let received = Received { id, window };
        if locked {
            return received;
        }

        let timeout = match (notification.urgency, notification.timeout) {
            (Urgency::Critical, _) | (_, Timeout::Never) => None,
            (_, Timeout::Default) => default_timeout,
            (_, Timeout::After(timeout)) => Some(timeout),
        };
        let new = Queued {
            popup: Popup {
                id,
                summary: notification.summary,
                body: notification.body,
                window,
                has_default_action: notification.has_default_action,
            },
            timeout,
        };

        if let Some(shown) = self.shown.iter_mut().find(|shown| shown.popup.id == id) {
            *shown = new.show(now);
        } else if let Some(queued) = self.queue.iter_mut().find(|queued| queued.popup.id == id) {
            *queued = new;
        } else {
            self.queue.push_back(new);
            self.fill(now);
        }
        received
    }

    /// Sets how many popups show at once: the rest wait in a queue. `None` is no limit.
    ///
    /// Popups that already show stay when the limit goes down.
    pub fn set_max_visible(&mut self, max_visible: Option<usize>, now: Duration) {
        self.max_visible = max_visible;
        self.fill(now);
    }

    /// Removes the notification with this id, on screen or in the queue. Returns whether there
    /// was one.
    pub fn close(&mut self, id: u32, now: Duration) -> bool {
        let len = self.shown.len() + self.queue.len();
        self.shown.retain(|shown| shown.popup.id != id);
        self.queue.retain(|queued| queued.popup.id != id);
        self.fill(now);
        self.shown.len() + self.queue.len() != len
    }

    /// Takes a click on the popup with this id: removes the popup and returns what the click
    /// leads to. Returns `None` when no popup with this id is on screen.
    pub fn click(&mut self, id: u32, now: Duration) -> Option<Clicked> {
        let idx = self.shown.iter().position(|shown| shown.popup.id == id)?;
        let popup = self.shown.remove(idx).popup;
        self.fill(now);

        Some(Clicked {
            window: popup.window,
            invoke_default_action: popup.has_default_action,
        })
    }

    /// Removes every notification, on screen and in the queue, and returns their ids, oldest
    /// first.
    pub fn dismiss_all(&mut self) -> Vec<u32> {
        let shown = self.shown.drain(..).map(|shown| shown.popup.id);
        let queued = self.queue.drain(..).map(|queued| queued.popup.id);
        shown.chain(queued).collect()
    }

    /// Removes the popups whose time is up at `now` and returns their ids.
    pub fn expire(&mut self, now: Duration) -> Vec<u32> {
        let mut expired = Vec::new();
        self.shown.retain(|shown| {
            let is_expired = shown.deadline.is_some_and(|deadline| deadline <= now);
            if is_expired {
                expired.push(shown.popup.id);
            }
            !is_expired
        });
        self.fill(now);
        expired
    }

    /// When [`Self::expire`] next has something to remove, if ever.
    pub fn next_deadline(&self) -> Option<Duration> {
        self.shown.iter().filter_map(|shown| shown.deadline).min()
    }

    /// Shows queued notifications, oldest first, while there is room.
    fn fill(&mut self, now: Duration) {
        while self.max_visible.is_none_or(|max| self.shown.len() < max) {
            let Some(queued) = self.queue.pop_front() else {
                break;
            };
            self.shown.push(queued.show(now));
        }
    }

    fn next_id(&mut self) -> u32 {
        loop {
            // Zero is not a valid id.
            self.last_id = self.last_id.checked_add(1).unwrap_or(1);
            // An app can put any id in use by "replacing" it.
            let id = self.last_id;
            let mut used = self
                .popups()
                .chain(self.queue.iter().map(|queued| &queued.popup));
            if used.all(|popup| popup.id != id) {
                return id;
            }
        }
    }

    /// The popups to show, oldest first.
    pub fn popups(&self) -> impl ExactSizeIterator<Item = &Popup> {
        self.shown.iter().map(|shown| &shown.popup)
    }
}

/// A window as the matching rule sees it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WindowInfo {
    pub id: u64,
    /// The process id of the client that owns the window, when it is known.
    pub pid: Option<u32>,
    pub app_id: Option<String>,
    pub is_focused: bool,
    /// When the window last got focus: `None` is never.
    pub last_focused: Option<Duration>,
}

/// Finds the window that a notification belongs to, and returns its id.
///
/// The windows of the sender's process match first. When there are none, the windows whose app id
/// is the `desktop-entry` hint match, and when there are none of those either, the windows whose
/// app id is the app name. App ids are compared without regard to ASCII case and to a `.desktop`
/// suffix.
///
/// Of several windows that match, the focused one wins, then the one that had focus last.
pub fn match_window(
    sender_pid: Option<u32>,
    desktop_entry: Option<&str>,
    app_name: &str,
    windows: &[WindowInfo],
) -> Option<u64> {
    let most_recent = |matches: &dyn Fn(&WindowInfo) -> bool| {
        windows
            .iter()
            .filter(|window| matches(window))
            .max_by_key(|window| (window.is_focused, window.last_focused))
            .map(|window| window.id)
    };
    let by_app_id = |name: &str| {
        let name = app_id_key(name);
        if name.is_empty() {
            return None;
        }
        most_recent(&|window| {
            let app_id = window.app_id.as_deref().map(app_id_key);
            app_id.is_some_and(|app_id| app_id.eq_ignore_ascii_case(name))
        })
    };

    sender_pid
        .and_then(|pid| most_recent(&|window| window.pid == Some(pid)))
        .or_else(|| desktop_entry.and_then(by_app_id))
        .or_else(|| by_app_id(app_name))
}

/// The part of an app id, or of the name of a desktop file, that is compared.
fn app_id_key(name: &str) -> &str {
    name.strip_suffix(".desktop").unwrap_or(name)
}

/// Places popups of the given sizes in the `position` corner of `area`, first one nearest the
/// corner.
///
/// Returns the top-left point of each popup, in the coordinates of `area`.
pub fn place_popups(
    position: PopupPosition,
    area: Rectangle<f64, Logical>,
    sizes: &[Size<f64, Logical>],
) -> Vec<Point<f64, Logical>> {
    let (at_left, at_top) = match position {
        PopupPosition::TopLeft => (true, true),
        PopupPosition::TopRight => (false, true),
        PopupPosition::BottomLeft => (true, false),
        PopupPosition::BottomRight => (false, false),
    };

    let left = area.loc.x + POPUP_MARGIN;
    let right = area.loc.x + area.size.w - POPUP_MARGIN;
    // The edge of the next popup that faces the corner.
    let mut edge = if at_top {
        area.loc.y + POPUP_MARGIN
    } else {
        area.loc.y + area.size.h - POPUP_MARGIN
    };

    sizes
        .iter()
        .map(|size| {
            let x = if at_left { left } else { right - size.w };
            let y = if at_top { edge } else { edge - size.h };
            if at_top {
                edge += size.h + POPUP_GAP;
            } else {
                edge -= size.h + POPUP_GAP;
            }
            Point::from((x, y))
        })
        .collect()
}

/// Finds the popup that holds `pos`, among popups of the given sizes placed as [`place_popups`]
/// places them. Returns its index in `sizes`.
pub fn popup_at(
    position: PopupPosition,
    area: Rectangle<f64, Logical>,
    sizes: &[Size<f64, Logical>],
    pos: Point<f64, Logical>,
) -> Option<usize> {
    let locations = place_popups(position, area, sizes);
    let mut rects = zip(locations, sizes).map(|(loc, &size)| Rectangle::new(loc, size));
    rects.position(|rect| rect.contains(pos))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TIMEOUT: Option<Duration> = Some(Duration::from_millis(5000));

    impl Notifications {
        /// Receives a notification in an unlocked session with no windows.
        fn notify(
            &mut self,
            notification: Notification,
            now: Duration,
            default_timeout: Option<Duration>,
        ) -> u32 {
            self.receive(notification, &[], false, now, default_timeout)
                .id
        }
    }

    fn notification(summary: &str, body: &str) -> Notification {
        Notification {
            summary: summary.to_owned(),
            body: body.to_owned(),
            ..Default::default()
        }
    }

    fn at(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    fn ids(notifications: &Notifications) -> Vec<u32> {
        notifications.popups().map(|popup| popup.id).collect()
    }

    fn texts(notifications: &Notifications) -> Vec<(&str, &str)> {
        notifications
            .popups()
            .map(|popup| (popup.summary.as_str(), popup.body.as_str()))
            .collect()
    }

    #[test]
    fn notification_shows_popup_with_summary_and_body() {
        let mut notifications = Notifications::new();
        assert_eq!(notifications.popups().len(), 0);

        notifications.notify(
            notification("Build done", "0 errors"),
            Duration::ZERO,
            TIMEOUT,
        );

        assert_eq!(texts(&notifications), [("Build done", "0 errors")]);
    }

    #[test]
    fn each_notification_gets_its_own_nonzero_id_and_popups_keep_arrival_order() {
        let mut notifications = Notifications::new();

        let first = notifications.notify(notification("first", ""), Duration::ZERO, TIMEOUT);
        let second = notifications.notify(notification("second", ""), Duration::ZERO, TIMEOUT);

        assert_ne!(first, 0);
        assert_ne!(second, 0);
        assert_ne!(first, second);
        let ids: Vec<u32> = notifications.popups().map(|popup| popup.id).collect();
        assert_eq!(ids, [first, second]);
        assert_eq!(texts(&notifications), [("first", ""), ("second", "")]);
    }

    #[test]
    fn popup_expires_after_default_timeout() {
        let mut notifications = Notifications::new();
        let arrival = Duration::from_millis(1000);
        let id = notifications.notify(notification("hi", ""), arrival, TIMEOUT);

        assert_eq!(
            notifications.next_deadline(),
            Some(Duration::from_millis(6000))
        );

        assert_eq!(notifications.expire(Duration::from_millis(5999)), [0u32; 0]);
        assert_eq!(notifications.popups().len(), 1);

        assert_eq!(notifications.expire(Duration::from_millis(6000)), [id]);
        assert_eq!(notifications.popups().len(), 0);
        assert_eq!(notifications.next_deadline(), None);
    }

    #[test]
    fn popups_expire_each_at_its_own_time() {
        let mut notifications = Notifications::new();
        let first = notifications.notify(notification("first", ""), Duration::ZERO, TIMEOUT);
        let second = notifications.notify(
            notification("second", ""),
            Duration::from_millis(2000),
            TIMEOUT,
        );

        assert_eq!(
            notifications.next_deadline(),
            Some(Duration::from_millis(5000))
        );
        assert_eq!(notifications.expire(Duration::from_millis(5000)), [first]);
        assert_eq!(texts(&notifications), [("second", "")]);

        assert_eq!(
            notifications.next_deadline(),
            Some(Duration::from_millis(7000))
        );
        assert_eq!(notifications.expire(Duration::from_millis(9000)), [second]);
        assert_eq!(notifications.popups().len(), 0);
    }

    #[test]
    fn popup_without_timeout_stays() {
        let mut notifications = Notifications::new();
        notifications.notify(notification("hi", ""), Duration::ZERO, None);

        assert_eq!(notifications.next_deadline(), None);
        assert_eq!(
            notifications.expire(Duration::from_secs(1_000_000)),
            [0u32; 0]
        );
        assert_eq!(notifications.popups().len(), 1);
    }

    #[test]
    fn body_markup_is_kept_as_plain_text() {
        let mut notifications = Notifications::new();
        notifications.notify(
            notification("Tom & Jerry", "<b>bold</b> <a href=\"x\">link</a> 1 < 2"),
            Duration::ZERO,
            TIMEOUT,
        );

        assert_eq!(
            texts(&notifications),
            [("Tom & Jerry", "<b>bold</b> <a href=\"x\">link</a> 1 < 2")]
        );
    }

    #[test]
    fn capabilities_are_only_what_is_supported() {
        assert_eq!(CAPABILITIES, ["body"]);
    }

    #[test]
    fn popups_stack_from_the_configured_corner_of_the_area() {
        // An output of 1920×1080 with a 30 px bar on top.
        let area = Rectangle::new(Point::from((0., 30.)), Size::from((1920., 1050.)));
        let sizes = [Size::from((300., 60.)), Size::from((200., 40.))];

        // 8 px from the edges of the area, and 8 px between popups. The first popup is the one
        // nearest the corner: at the top the stack grows downward, at the bottom upward.
        assert_eq!(
            place_popups(PopupPosition::TopRight, area, &sizes),
            [Point::from((1612., 38.)), Point::from((1712., 106.))]
        );
        assert_eq!(
            place_popups(PopupPosition::TopLeft, area, &sizes),
            [Point::from((8., 38.)), Point::from((8., 106.))]
        );
        assert_eq!(
            place_popups(PopupPosition::BottomRight, area, &sizes),
            [Point::from((1612., 1012.)), Point::from((1712., 964.))]
        );
        assert_eq!(
            place_popups(PopupPosition::BottomLeft, area, &sizes),
            [Point::from((8., 1012.)), Point::from((8., 964.))]
        );
    }

    #[test]
    fn replacement_updates_the_popup_in_place_and_restarts_its_timeout() {
        let mut notifications = Notifications::new();
        let first = notifications.notify(notification("Download", "10%"), at(0), TIMEOUT);
        let second = notifications.notify(notification("other", ""), at(0), TIMEOUT);

        let replacement = Notification {
            replaces_id: first,
            ..notification("Download", "90%")
        };
        let id = notifications.notify(replacement, at(3000), TIMEOUT);

        // Same id, same place in the stack, new text.
        assert_eq!(id, first);
        assert_eq!(ids(&notifications), [first, second]);
        assert_eq!(texts(&notifications), [("Download", "90%"), ("other", "")]);

        // The other popup expires 5 s after its arrival, the replaced one 5 s after its
        // replacement.
        assert_eq!(notifications.expire(at(5000)), [second]);
        assert_eq!(notifications.expire(at(7999)), [0u32; 0]);
        assert_eq!(notifications.expire(at(8000)), [first]);
    }

    #[test]
    fn replacement_of_an_unknown_id_shows_a_new_popup_with_that_id() {
        let mut notifications = Notifications::new();
        let first = notifications.notify(notification("first", ""), at(0), TIMEOUT);

        // The app's earlier notification, id 7, is gone, or it never existed.
        let replacement = Notification {
            replaces_id: 7,
            ..notification("again", "")
        };
        assert_eq!(notifications.notify(replacement, at(0), TIMEOUT), 7);
        assert_eq!(ids(&notifications), [first, 7]);

        // Ids given out later do not collide with it.
        for _ in 0..10 {
            notifications.notify(notification("more", ""), at(0), TIMEOUT);
        }
        let mut all = ids(&notifications);
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), 12);
    }

    #[test]
    fn close_removes_the_popup() {
        let mut notifications = Notifications::new();
        let first = notifications.notify(notification("first", ""), at(0), TIMEOUT);
        let second = notifications.notify(notification("second", ""), at(0), TIMEOUT);

        assert!(notifications.close(first, at(0)));
        assert_eq!(ids(&notifications), [second]);

        // It is gone: a second close finds nothing, and nothing is left to expire for it.
        assert!(!notifications.close(first, at(0)));
        assert_eq!(notifications.expire(at(5000)), [second]);
    }

    #[test]
    fn close_of_an_unknown_id_changes_nothing() {
        let mut notifications = Notifications::new();
        let id = notifications.notify(notification("hi", ""), at(0), TIMEOUT);

        assert!(!notifications.close(id + 1, at(0)));
        assert!(!notifications.close(0, at(0)));
        assert_eq!(ids(&notifications), [id]);
    }

    #[test]
    fn timeout_given_by_the_app_is_used_instead_of_the_default() {
        let mut notifications = Notifications::new();
        let short = Notification {
            timeout: Timeout::After(Duration::from_millis(1000)),
            ..notification("short", "")
        };
        let long = Notification {
            timeout: Timeout::After(Duration::from_millis(60_000)),
            ..notification("long", "")
        };
        let short = notifications.notify(short, at(0), TIMEOUT);
        let long = notifications.notify(long, at(0), TIMEOUT);
        let default = notifications.notify(notification("default", ""), at(0), TIMEOUT);

        assert_eq!(notifications.next_deadline(), Some(at(1000)));
        assert_eq!(notifications.expire(at(1000)), [short]);
        assert_eq!(notifications.expire(at(5000)), [default]);
        assert_eq!(notifications.expire(at(59_999)), [0u32; 0]);
        assert_eq!(notifications.expire(at(60_000)), [long]);
    }

    #[test]
    fn app_can_ask_for_no_timeout() {
        let mut notifications = Notifications::new();
        let never = Notification {
            timeout: Timeout::Never,
            ..notification("stay", "")
        };
        let id = notifications.notify(never, at(0), TIMEOUT);

        assert_eq!(notifications.next_deadline(), None);
        assert_eq!(notifications.expire(at(1_000_000_000)), [0u32; 0]);
        assert_eq!(ids(&notifications), [id]);
    }

    #[test]
    fn timeout_given_by_the_app_is_used_when_the_default_is_never() {
        let mut notifications = Notifications::new();
        let timed = Notification {
            timeout: Timeout::After(Duration::from_millis(1000)),
            ..notification("timed", "")
        };
        let id = notifications.notify(timed, at(0), None);

        assert_eq!(notifications.expire(at(1000)), [id]);
    }

    #[test]
    fn expire_timeout_argument_is_read_as_the_specification_says() {
        assert_eq!(Timeout::from_expire_timeout(-1), Timeout::Default);
        assert_eq!(Timeout::from_expire_timeout(0), Timeout::Never);
        assert_eq!(
            Timeout::from_expire_timeout(2500),
            Timeout::After(Duration::from_millis(2500))
        );
        // Other negative values are not defined: the default is the safe reading.
        assert_eq!(Timeout::from_expire_timeout(i32::MIN), Timeout::Default);
    }

    #[test]
    fn critical_notification_does_not_expire() {
        let mut notifications = Notifications::new();
        let critical = Notification {
            urgency: Urgency::Critical,
            ..notification("Battery at 2%", "")
        };
        // Not even when the app gave it a timeout.
        let critical_with_timeout = Notification {
            urgency: Urgency::Critical,
            timeout: Timeout::After(Duration::from_millis(1000)),
            ..notification("Disk full", "")
        };
        let first = notifications.notify(critical, at(0), TIMEOUT);
        let second = notifications.notify(critical_with_timeout, at(0), TIMEOUT);

        assert_eq!(notifications.next_deadline(), None);
        assert_eq!(notifications.expire(at(1_000_000_000)), [0u32; 0]);
        assert_eq!(ids(&notifications), [first, second]);
    }

    #[test]
    fn low_and_normal_notifications_expire() {
        let mut notifications = Notifications::new();
        let low = Notification {
            urgency: Urgency::Low,
            ..notification("low", "")
        };
        let normal = Notification {
            urgency: Urgency::Normal,
            ..notification("normal", "")
        };
        let low = notifications.notify(low, at(0), TIMEOUT);
        let normal = notifications.notify(normal, at(0), TIMEOUT);

        assert_eq!(notifications.expire(at(5000)), [low, normal]);
    }

    #[test]
    fn replacement_by_a_critical_notification_stops_the_timeout() {
        let mut notifications = Notifications::new();
        let id = notifications.notify(notification("Battery at 10%", ""), at(0), TIMEOUT);
        let critical = Notification {
            replaces_id: id,
            urgency: Urgency::Critical,
            ..notification("Battery at 2%", "")
        };
        notifications.notify(critical, at(1000), TIMEOUT);

        assert_eq!(notifications.expire(at(1_000_000_000)), [0u32; 0]);
        assert_eq!(texts(&notifications), [("Battery at 2%", "")]);
    }

    #[test]
    fn urgency_hint_is_read_as_the_specification_says() {
        assert_eq!(Urgency::from_hint(0), Urgency::Low);
        assert_eq!(Urgency::from_hint(1), Urgency::Normal);
        assert_eq!(Urgency::from_hint(2), Urgency::Critical);
        // Not defined: an unknown level must not make a popup stay forever.
        assert_eq!(Urgency::from_hint(3), Urgency::Normal);
    }

    fn limited(max_visible: usize) -> Notifications {
        let mut notifications = Notifications::new();
        notifications.set_max_visible(Some(max_visible), at(0));
        notifications
    }

    #[test]
    fn at_most_max_visible_popups_show_and_the_rest_appear_in_arrival_order() {
        let mut notifications = limited(2);
        let a = notifications.notify(notification("a", ""), at(0), TIMEOUT);
        let b = notifications.notify(notification("b", ""), at(100), TIMEOUT);
        let c = notifications.notify(notification("c", ""), at(200), TIMEOUT);
        let d = notifications.notify(notification("d", ""), at(300), TIMEOUT);

        assert_eq!(ids(&notifications), [a, b]);

        assert_eq!(notifications.expire(at(5000)), [a]);
        assert_eq!(ids(&notifications), [b, c]);

        assert_eq!(notifications.expire(at(5100)), [b]);
        assert_eq!(ids(&notifications), [c, d]);
    }

    #[test]
    fn timeout_of_a_queued_notification_starts_when_its_popup_appears() {
        let mut notifications = limited(1);
        let a = notifications.notify(notification("a", ""), at(0), TIMEOUT);
        let b = notifications.notify(notification("b", ""), at(0), TIMEOUT);

        // Only the visible popup has a deadline.
        assert_eq!(notifications.next_deadline(), Some(at(5000)));

        // Both were due by now, had they both been on screen from the start.
        assert_eq!(notifications.expire(at(6000)), [a]);
        assert_eq!(ids(&notifications), [b]);
        assert_eq!(notifications.next_deadline(), Some(at(11_000)));
        assert_eq!(notifications.expire(at(11_000)), [b]);
    }

    #[test]
    fn close_of_a_popup_makes_room_for_a_queued_notification() {
        let mut notifications = limited(1);
        let a = notifications.notify(notification("a", ""), at(0), TIMEOUT);
        let b = notifications.notify(notification("b", ""), at(0), TIMEOUT);

        assert!(notifications.close(a, at(2000)));

        assert_eq!(ids(&notifications), [b]);
        assert_eq!(notifications.next_deadline(), Some(at(7000)));
    }

    #[test]
    fn close_removes_a_notification_from_the_queue() {
        let mut notifications = limited(1);
        let a = notifications.notify(notification("a", ""), at(0), TIMEOUT);
        let b = notifications.notify(notification("b", ""), at(0), TIMEOUT);
        let c = notifications.notify(notification("c", ""), at(0), TIMEOUT);

        assert!(notifications.close(b, at(1000)));
        assert_eq!(ids(&notifications), [a]);

        // When room frees up, the closed one does not appear.
        assert_eq!(notifications.expire(at(5000)), [a]);
        assert_eq!(ids(&notifications), [c]);
    }

    #[test]
    fn replacement_of_a_queued_notification_keeps_its_place_in_the_queue() {
        let mut notifications = limited(1);
        let a = notifications.notify(notification("a", ""), at(0), TIMEOUT);
        let b = notifications.notify(notification("b", "old"), at(0), TIMEOUT);
        let c = notifications.notify(notification("c", ""), at(0), TIMEOUT);

        let replacement = Notification {
            replaces_id: b,
            ..notification("b", "new")
        };
        assert_eq!(notifications.notify(replacement, at(1000), TIMEOUT), b);
        assert_eq!(ids(&notifications), [a]);

        assert_eq!(notifications.expire(at(5000)), [a]);
        assert_eq!(texts(&notifications), [("b", "new")]);
        // Its timeout runs from the moment it appeared.
        assert_eq!(notifications.expire(at(10_000)), [b]);
        assert_eq!(ids(&notifications), [c]);
    }

    #[test]
    fn critical_popup_holds_its_slot() {
        let mut notifications = limited(1);
        let critical = Notification {
            urgency: Urgency::Critical,
            ..notification("critical", "")
        };
        let critical = notifications.notify(critical, at(0), TIMEOUT);
        let queued = notifications.notify(notification("queued", ""), at(0), TIMEOUT);

        assert_eq!(notifications.expire(at(1_000_000_000)), [0u32; 0]);
        assert_eq!(ids(&notifications), [critical]);

        assert!(notifications.close(critical, at(1_000_000_000)));
        assert_eq!(ids(&notifications), [queued]);
    }

    #[test]
    fn raising_the_limit_shows_queued_notifications_and_lowering_it_hides_nothing() {
        let mut notifications = limited(1);
        let a = notifications.notify(notification("a", ""), at(0), TIMEOUT);
        let b = notifications.notify(notification("b", ""), at(0), TIMEOUT);
        let c = notifications.notify(notification("c", ""), at(0), TIMEOUT);
        assert_eq!(ids(&notifications), [a]);

        notifications.set_max_visible(Some(2), at(1000));
        assert_eq!(ids(&notifications), [a, b]);
        assert_eq!(notifications.next_deadline(), Some(at(5000)));

        notifications.set_max_visible(Some(1), at(2000));
        assert_eq!(ids(&notifications), [a, b]);

        // Two popups must go before the third fits under the lower limit.
        assert_eq!(notifications.expire(at(5000)), [a]);
        assert_eq!(ids(&notifications), [b]);
        assert_eq!(notifications.expire(at(6000)), [b]);
        assert_eq!(ids(&notifications), [c]);

        notifications.set_max_visible(None, at(6000));
        for _ in 0..50 {
            notifications.notify(notification("more", ""), at(6000), TIMEOUT);
        }
        assert_eq!(notifications.popups().len(), 51);
    }

    fn window(id: u64, pid: u32, app_id: &str, last_focused: u64) -> WindowInfo {
        WindowInfo {
            id,
            pid: Some(pid),
            app_id: Some(app_id.to_owned()),
            is_focused: false,
            last_focused: Some(at(last_focused)),
        }
    }

    #[test]
    fn window_of_the_sender_process_matches() {
        let windows = [
            window(1, 100, "org.gnome.Nautilus", 10),
            window(2, 200, "foot", 20),
            window(3, 300, "firefox", 30),
        ];

        assert_eq!(match_window(Some(200), None, "", &windows), Some(2));
    }

    #[test]
    fn process_match_wins_over_the_desktop_entry_and_the_app_name() {
        let windows = [
            window(1, 100, "firefox", 30),
            window(2, 200, "foot", 10),
            window(3, 300, "notify-send", 20),
        ];

        // A script in a terminal that claims to be something else.
        assert_eq!(
            match_window(Some(200), Some("firefox"), "notify-send", &windows),
            Some(2)
        );
    }

    #[test]
    fn desktop_entry_matches_an_app_id_when_no_process_matches() {
        let windows = [
            window(1, 100, "foot", 30),
            window(2, 200, "org.telegram.desktop", 10),
        ];

        // The sender is a helper process with no window, or it is unknown.
        for sender_pid in [Some(999), None] {
            assert_eq!(
                match_window(sender_pid, Some("org.telegram.desktop"), "foot", &windows),
                Some(2)
            );
        }
    }

    #[test]
    fn app_name_matches_an_app_id_when_nothing_else_matches() {
        let windows = [window(1, 100, "foot", 30), window(2, 200, "slack", 10)];

        assert_eq!(match_window(Some(999), None, "slack", &windows), Some(2));
        // A desktop-entry hint that names no window does not stop the app name.
        assert_eq!(
            match_window(Some(999), Some("com.slack.Slack"), "slack", &windows),
            Some(2)
        );
    }

    #[test]
    fn app_ids_are_compared_without_case_and_without_the_desktop_suffix() {
        let windows = [window(1, 100, "firefox", 10)];
        assert_eq!(match_window(None, None, "Firefox", &windows), Some(1));
        assert_eq!(
            match_window(None, Some("firefox.desktop"), "", &windows),
            Some(1)
        );

        let windows = [window(1, 100, "Slack.desktop", 10)];
        assert_eq!(match_window(None, Some("slack"), "", &windows), Some(1));

        // Only the whole app id matches.
        let windows = [window(1, 100, "firefox-nightly", 10)];
        assert_eq!(match_window(None, Some("firefox"), "fire", &windows), None);
    }

    #[test]
    fn of_several_matches_the_most_recently_focused_window_is_chosen() {
        let mut windows = vec![
            window(1, 100, "firefox", 10),
            window(2, 100, "firefox", 30),
            window(3, 100, "firefox", 20),
            // More recent than all of them, and not a match.
            window(4, 200, "foot", 40),
        ];
        // A window that never had focus is the least recent.
        windows.push(WindowInfo {
            last_focused: None,
            ..window(5, 100, "firefox", 0)
        });

        assert_eq!(match_window(Some(100), None, "", &windows), Some(2));
        assert_eq!(match_window(None, Some("firefox"), "", &windows), Some(2));
        assert_eq!(match_window(None, None, "firefox", &windows), Some(2));

        // The order of the list does not decide.
        windows.reverse();
        assert_eq!(match_window(Some(100), None, "", &windows), Some(2));
    }

    #[test]
    fn focused_window_is_the_most_recently_focused_whatever_its_timestamp() {
        // The timestamp of a window is written a moment after it gets focus.
        let windows = [
            window(1, 100, "firefox", 30),
            WindowInfo {
                is_focused: true,
                ..window(2, 100, "firefox", 10)
            },
        ];

        assert_eq!(match_window(Some(100), None, "", &windows), Some(2));
    }

    #[test]
    fn nothing_matches_when_no_window_fits() {
        let windows = [window(1, 100, "foot", 10)];

        assert_eq!(
            match_window(Some(999), Some("slack"), "Slack", &windows),
            None
        );
        assert_eq!(match_window(None, None, "", &[]), None);
    }

    #[test]
    fn missing_values_match_nothing() {
        // A window with no known process and no app id, and a notification with an empty app
        // name: nothing here is a name to match by.
        let windows = [
            WindowInfo {
                id: 1,
                ..Default::default()
            },
            WindowInfo {
                id: 2,
                app_id: Some(String::new()),
                ..Default::default()
            },
        ];

        assert_eq!(match_window(None, None, "", &windows), None);
        assert_eq!(match_window(None, Some(""), "", &windows), None);
        assert_eq!(match_window(None, Some(".desktop"), "", &windows), None);
    }

    fn from_process(pid: u32, summary: &str) -> Notification {
        Notification {
            sender_pid: Some(pid),
            ..notification(summary, "")
        }
    }

    fn popup_windows(notifications: &Notifications) -> Vec<Option<u64>> {
        notifications.popups().map(|popup| popup.window).collect()
    }

    #[test]
    fn notification_yields_its_window_and_its_popup_keeps_it() {
        let mut notifications = limited(1);
        let windows = [window(1, 100, "foot", 10), window(2, 200, "slack", 20)];

        let first = notifications.receive(from_process(200, "a"), &windows, false, at(0), TIMEOUT);
        // By the app name this time, and into the queue.
        let by_name = Notification {
            app_name: "foot".to_owned(),
            ..notification("b", "")
        };
        let second = notifications.receive(by_name, &windows, false, at(0), TIMEOUT);

        assert_eq!(first.window, Some(2));
        assert_eq!(second.window, Some(1));
        assert_eq!(popup_windows(&notifications), [Some(2)]);

        // The popup that comes out of the queue has kept its window too.
        assert_eq!(notifications.expire(at(5000)), [first.id]);
        assert_eq!(ids(&notifications), [second.id]);
        assert_eq!(popup_windows(&notifications), [Some(1)]);
    }

    #[test]
    fn notification_without_a_window_shows_its_popup_and_yields_no_window() {
        let mut notifications = Notifications::new();
        let windows = [window(1, 100, "foot", 10)];

        let received =
            notifications.receive(from_process(999, "hi"), &windows, false, at(0), TIMEOUT);

        assert_eq!(received.window, None);
        assert_eq!(ids(&notifications), [received.id]);
        assert_eq!(popup_windows(&notifications), [None]);
    }

    #[test]
    fn notification_for_the_focused_window_shows_its_popup() {
        let mut notifications = Notifications::new();
        let windows = [WindowInfo {
            is_focused: true,
            ..window(1, 100, "foot", 10)
        }];

        let received =
            notifications.receive(from_process(100, "hi"), &windows, false, at(0), TIMEOUT);

        assert_eq!(ids(&notifications), [received.id]);
        assert_eq!(popup_windows(&notifications), [Some(1)]);
    }

    #[test]
    fn replacement_is_matched_again() {
        let mut notifications = Notifications::new();
        let windows = [window(1, 100, "foot", 10), window(2, 100, "foot", 20)];
        let first = notifications.receive(from_process(100, "a"), &windows, false, at(0), TIMEOUT);
        assert_eq!(popup_windows(&notifications), [Some(2)]);

        // The other window of the app had focus since.
        let windows = [window(1, 100, "foot", 30), window(2, 100, "foot", 20)];
        let replacement = Notification {
            replaces_id: first.id,
            ..from_process(100, "b")
        };
        let second = notifications.receive(replacement, &windows, false, at(1000), TIMEOUT);

        assert_eq!(second.window, Some(1));
        assert_eq!(popup_windows(&notifications), [Some(1)]);
    }

    #[test]
    fn locked_session_yields_the_window_and_makes_no_popup() {
        let mut notifications = Notifications::new();
        let windows = [window(1, 100, "foot", 10)];

        let received =
            notifications.receive(from_process(100, "secret"), &windows, true, at(0), TIMEOUT);

        assert_eq!(received.window, Some(1));
        assert_ne!(received.id, 0);
        assert_eq!(notifications.popups().len(), 0);
        assert_eq!(notifications.next_deadline(), None);
    }

    #[test]
    fn no_popup_appears_after_unlock_for_a_notification_from_the_locked_session() {
        let mut notifications = limited(1);
        let before = notifications.notify(notification("before", ""), at(0), TIMEOUT);

        // It did not show, and it did not wait in the queue either.
        let during =
            notifications.receive(notification("during", ""), &[], true, at(1000), TIMEOUT);
        assert_eq!(ids(&notifications), [before]);

        // Unlocked: room frees up, and new notifications show.
        assert_eq!(notifications.expire(at(5000)), [before]);
        assert_eq!(notifications.popups().len(), 0);
        notifications.set_max_visible(None, at(5000));
        assert_eq!(notifications.popups().len(), 0);

        let after = notifications.notify(notification("after", ""), at(6000), TIMEOUT);
        assert_ne!(after, during.id);
        assert_eq!(texts(&notifications), [("after", "")]);
    }

    #[test]
    fn replacement_in_a_locked_session_leaves_the_popup_as_it_was() {
        let mut notifications = Notifications::new();
        let id = notifications.notify(notification("Download", "10%"), at(0), TIMEOUT);

        let replacement = Notification {
            replaces_id: id,
            ..notification("Download", "90%")
        };
        let received = notifications.receive(replacement, &[], true, at(3000), TIMEOUT);

        assert_eq!(received.id, id);
        assert_eq!(texts(&notifications), [("Download", "10%")]);
        // Its time did not start again.
        assert_eq!(notifications.expire(at(5000)), [id]);
    }

    fn with_default_action(pid: u32, summary: &str) -> Notification {
        Notification {
            has_default_action: true,
            ..from_process(pid, summary)
        }
    }

    #[test]
    fn click_removes_the_popup_and_yields_its_window_and_default_action() {
        let mut notifications = Notifications::new();
        let windows = [window(7, 100, "chat", 1)];
        let received = notifications.receive(
            with_default_action(100, "message"),
            &windows,
            false,
            Duration::ZERO,
            TIMEOUT,
        );

        let clicked = notifications.click(received.id, at(10));

        assert_eq!(
            clicked,
            Some(Clicked {
                window: Some(7),
                invoke_default_action: true,
            })
        );
        assert_eq!(ids(&notifications), [0; 0]);
        // A second click finds nothing.
        assert_eq!(notifications.click(received.id, at(20)), None);
    }

    #[test]
    fn click_without_a_window_or_a_default_action_only_removes_the_popup() {
        let mut notifications = Notifications::new();
        let id = notifications.notify(notification("a", ""), Duration::ZERO, TIMEOUT);
        let other = notifications.notify(notification("b", ""), Duration::ZERO, TIMEOUT);

        let clicked = notifications.click(id, at(10));

        assert_eq!(
            clicked,
            Some(Clicked {
                window: None,
                invoke_default_action: false,
            })
        );
        assert_eq!(ids(&notifications), [other]);
    }

    #[test]
    fn click_makes_room_for_a_queued_notification_whose_time_starts_then() {
        let mut notifications = limited(1);
        let first = notifications.notify(notification("a", ""), Duration::ZERO, None);
        let second = notifications.notify(notification("b", ""), Duration::ZERO, TIMEOUT);

        notifications.click(first, at(1000));

        assert_eq!(ids(&notifications), [second]);
        assert_eq!(notifications.next_deadline(), Some(at(6000)));
    }

    #[test]
    fn click_does_not_reach_a_queued_notification() {
        let mut notifications = limited(1);
        let first = notifications.notify(notification("a", ""), Duration::ZERO, TIMEOUT);
        let queued = notifications.notify(notification("b", ""), Duration::ZERO, TIMEOUT);

        assert_eq!(notifications.click(queued, at(10)), None);
        assert_eq!(ids(&notifications), [first]);
        notifications.close(first, at(20));
        assert_eq!(ids(&notifications), [queued]);
    }

    #[test]
    fn replacement_decides_whether_a_click_invokes_the_default_action() {
        let mut notifications = Notifications::new();
        let id = notifications.notify(with_default_action(1, "a"), Duration::ZERO, TIMEOUT);
        let replacement = Notification {
            replaces_id: id,
            ..notification("b", "")
        };
        notifications.notify(replacement, at(10), TIMEOUT);

        let clicked = notifications.click(id, at(20)).unwrap();
        assert!(!clicked.invoke_default_action);
    }

    #[test]
    fn dismiss_all_removes_the_popups_and_the_queue_and_yields_their_ids() {
        let mut notifications = limited(2);
        let a = notifications.notify(notification("a", ""), Duration::ZERO, TIMEOUT);
        let b = notifications.notify(notification("b", ""), Duration::ZERO, None);
        let c = notifications.notify(notification("c", ""), Duration::ZERO, TIMEOUT);

        assert_eq!(notifications.dismiss_all(), [a, b, c]);

        assert_eq!(ids(&notifications), [0; 0]);
        assert_eq!(notifications.next_deadline(), None);
        // Nothing waited in the queue to show later.
        assert_eq!(notifications.expire(at(60_000)), [0; 0]);
        assert_eq!(ids(&notifications), [0; 0]);
        assert_eq!(notifications.dismiss_all(), [0; 0]);

        // New notifications show as before.
        let d = notifications.notify(notification("d", ""), at(10), TIMEOUT);
        assert_eq!(ids(&notifications), [d]);
    }

    fn sizes(heights: &[f64]) -> Vec<Size<f64, Logical>> {
        heights.iter().map(|&h| Size::from((300., h))).collect()
    }

    #[test]
    fn popup_at_finds_the_popup_that_holds_the_point() {
        let area = Rectangle::new(Point::from((0., 30.)), Size::from((1000., 800.)));
        // Popups at x 692 to 992: the first at y 38 to 88, the second at y 96 to 196.
        let sizes = sizes(&[50., 100.]);
        let at = |x, y| popup_at(PopupPosition::TopRight, area, &sizes, Point::from((x, y)));

        assert_eq!(at(700., 40.), Some(0));
        assert_eq!(at(990., 87.), Some(0));
        assert_eq!(at(700., 100.), Some(1));
        assert_eq!(at(990., 195.), Some(1));
    }

    #[test]
    fn popup_at_finds_nothing_outside_the_popups() {
        let area = Rectangle::new(Point::from((0., 30.)), Size::from((1000., 800.)));
        let sizes = sizes(&[50., 100.]);
        let at = |x, y| popup_at(PopupPosition::TopRight, area, &sizes, Point::from((x, y)));

        // Left of the popups, in the margins, in the gap between two, and below the last.
        assert_eq!(at(691., 50.), None);
        assert_eq!(at(995., 50.), None);
        assert_eq!(at(700., 35.), None);
        assert_eq!(at(700., 92.), None);
        assert_eq!(at(700., 197.), None);
        assert_eq!(
            popup_at(PopupPosition::TopRight, area, &[], Point::from((700., 50.))),
            None
        );
    }

    #[test]
    fn popup_at_follows_the_position_of_the_popups() {
        let area = Rectangle::new(Point::from((0., 30.)), Size::from((1000., 800.)));
        // Popups at x 8 to 308: the first at y 772 to 822, the second above it at y 664 to 764.
        let sizes = sizes(&[50., 100.]);
        let at = |x, y| popup_at(PopupPosition::BottomLeft, area, &sizes, Point::from((x, y)));

        assert_eq!(at(10., 780.), Some(0));
        assert_eq!(at(300., 700.), Some(1));
        // Where the first popup is in the top right corner.
        assert_eq!(at(700., 40.), None);
    }

    #[test]
    fn close_reasons_have_the_codes_of_the_specification() {
        assert_eq!(CloseReason::Expired.code(), 1);
        assert_eq!(CloseReason::Dismissed.code(), 2);
        assert_eq!(CloseReason::Closed.code(), 3);
    }
}
