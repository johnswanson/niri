//! The notification core: plain values in, popups out.

use std::time::Duration;

use smithay::utils::{Logical, Point, Rectangle, Size};

/// What the server tells apps it supports.
///
/// Markup, actions, icons, sounds, and persistence are absent because niri does none of them.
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
}

/// A notification that is on screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Popup {
    pub id: u32,
    pub summary: String,
    pub body: String,
}

#[derive(Debug, Default)]
pub struct Notifications {
    entries: Vec<Entry>,
    last_id: u32,
}

#[derive(Debug)]
struct Entry {
    popup: Popup,
    /// When the popup expires, if ever.
    deadline: Option<Duration>,
}

impl Notifications {
    pub fn new() -> Self {
        Self::default()
    }

    /// Takes a notification that arrived at `now` and returns its id.
    ///
    /// The popup expires `default_timeout` after `now`, or never when `default_timeout` is `None`.
    pub fn notify(
        &mut self,
        notification: Notification,
        now: Duration,
        default_timeout: Option<Duration>,
    ) -> u32 {
        let id = self.next_id();
        self.entries.push(Entry {
            popup: Popup {
                id,
                summary: notification.summary,
                body: notification.body,
            },
            deadline: default_timeout.map(|timeout| now + timeout),
        });
        id
    }

    /// Removes the popups whose time is up at `now` and returns their ids.
    pub fn expire(&mut self, now: Duration) -> Vec<u32> {
        let mut expired = Vec::new();
        self.entries.retain(|entry| {
            let is_expired = entry.deadline.is_some_and(|deadline| deadline <= now);
            if is_expired {
                expired.push(entry.popup.id);
            }
            !is_expired
        });
        expired
    }

    /// When [`Self::expire`] next has something to remove, if ever.
    pub fn next_deadline(&self) -> Option<Duration> {
        self.entries.iter().filter_map(|entry| entry.deadline).min()
    }

    fn next_id(&mut self) -> u32 {
        // Zero is not a valid id.
        self.last_id = self.last_id.checked_add(1).unwrap_or(1);
        self.last_id
    }

    /// The popups to show, oldest first.
    pub fn popups(&self) -> impl ExactSizeIterator<Item = &Popup> {
        self.entries.iter().map(|entry| &entry.popup)
    }
}

/// Places popups of the given sizes in the corner of `area`, first one nearest the corner.
///
/// Returns the top-left point of each popup, in the coordinates of `area`.
pub fn place_popups(
    area: Rectangle<f64, Logical>,
    sizes: &[Size<f64, Logical>],
) -> Vec<Point<f64, Logical>> {
    let right = area.loc.x + area.size.w - POPUP_MARGIN;
    let mut y = area.loc.y + POPUP_MARGIN;

    sizes
        .iter()
        .map(|size| {
            let point = Point::from((right - size.w, y));
            y += size.h + POPUP_GAP;
            point
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const TIMEOUT: Option<Duration> = Some(Duration::from_millis(5000));

    fn notification(summary: &str, body: &str) -> Notification {
        Notification {
            summary: summary.to_owned(),
            body: body.to_owned(),
        }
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
    fn popups_stack_downward_from_the_top_right_corner_of_the_area() {
        // An output of 1920×1080 with a 30 px bar on top.
        let area = Rectangle::new(Point::from((0., 30.)), Size::from((1920., 1050.)));
        let sizes = [Size::from((300., 60.)), Size::from((200., 40.))];

        // 8 px from the edges of the area, and 8 px between popups.
        assert_eq!(
            place_popups(area, &sizes),
            [Point::from((1612., 38.)), Point::from((1712., 106.))]
        );
    }
}
