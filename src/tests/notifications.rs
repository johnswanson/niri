use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use niri_config::{Action, Config, PopupPosition};
use smithay::backend::input::InputTime;
use smithay::utils::Point;
use smithay::wayland::xdg_activation::XdgActivationToken;
use wayland_client::protocol::wl_pointer;

use super::*;
use crate::notifications::core::{CloseReason, Notification, Timeout};
use crate::utils::with_toplevel_role;
use crate::window::Mapped;

/// Sets the time that niri reads until the end of its next loop iteration.
fn set_time(f: &mut Fixture, ms: u64) {
    f.niri().clock.set_unadjusted(Duration::from_millis(ms));
}

/// Runs one iteration of niri's loop at the given time.
fn dispatch_at(f: &mut Fixture, ms: u64) {
    set_time(f, ms);
    // Dispatch niri's own loop: the fixture's loop does not wake up for niri's timers.
    f.state.server.dispatch();
}

fn notification(summary: &str) -> Notification {
    Notification {
        summary: summary.to_owned(),
        ..Default::default()
    }
}

#[test]
fn notification_shows_popup_until_default_timeout() {
    let mut config = Config::default();
    config.notifications.default_timeout_ms = 50;
    let mut f = Fixture::with_config(config);
    f.add_output(1, (1920, 1080));

    set_time(&mut f, 1000);
    let id = f.niri_state().notify(notification("hello"));
    dispatch_at(&mut f, 1049);

    let popups: Vec<_> = f.niri().notifications.core.popups().cloned().collect();
    assert_eq!(popups.len(), 1);
    assert_eq!(popups[0].id, id);
    assert_eq!(popups[0].summary, "hello");

    dispatch_at(&mut f, 1050);

    assert_eq!(f.niri().notifications.core.popups().len(), 0);
}

#[test]
fn zero_default_timeout_keeps_popup() {
    let mut config = Config::default();
    config.notifications.default_timeout_ms = 0;
    let mut f = Fixture::with_config(config);
    f.add_output(1, (1920, 1080));

    set_time(&mut f, 1000);
    f.niri_state().notify(notification("hello"));
    // An hour later.
    dispatch_at(&mut f, 3_601_000);

    assert_eq!(f.niri().notifications.core.popups().len(), 1);
    assert_eq!(f.niri().notifications.expiry_wakeup(), None);
}

fn popup_summaries(f: &mut Fixture) -> Vec<String> {
    let popups = f.niri().notifications.core.popups();
    popups.map(|popup| popup.summary.clone()).collect()
}

/// Records what niri would tell the apps about closed notifications.
fn record_closed(f: &mut Fixture) -> Rc<RefCell<Vec<(u32, CloseReason)>>> {
    let closed = Rc::new(RefCell::new(Vec::new()));
    let record = closed.clone();
    f.niri()
        .notifications
        .set_on_closed(move |id, reason| record.borrow_mut().push((id, reason)));
    closed
}

#[test]
fn app_is_told_when_its_notification_expires() {
    let mut config = Config::default();
    config.notifications.default_timeout_ms = 50;
    let mut f = Fixture::with_config(config);
    f.add_output(1, (1920, 1080));
    let closed = record_closed(&mut f);

    set_time(&mut f, 1000);
    let id = f.niri_state().notify(notification("hello"));
    assert_eq!(*closed.borrow(), []);

    dispatch_at(&mut f, 1100);

    assert_eq!(*closed.borrow(), [(id, CloseReason::Expired)]);
}

#[test]
fn app_closes_its_notification() {
    let mut f = Fixture::new();
    f.add_output(1, (1920, 1080));
    let closed = record_closed(&mut f);

    let first = f.niri_state().notify(notification("first"));
    let second = f.niri_state().notify(notification("second"));

    assert!(f.niri_state().close_notification(first));
    assert_eq!(popup_summaries(&mut f), ["second"]);
    assert_eq!(*closed.borrow(), [(first, CloseReason::Closed)]);

    // A close of an id that is not in use tells no one anything.
    assert!(!f.niri_state().close_notification(first));
    assert!(!f.niri_state().close_notification(second + 1));
    assert_eq!(closed.borrow().len(), 1);
}

#[test]
fn timeout_given_by_the_app_expires_its_popup() {
    let mut config = Config::default();
    // Popups stay by default.
    config.notifications.default_timeout_ms = 0;
    let mut f = Fixture::with_config(config);
    f.add_output(1, (1920, 1080));
    let closed = record_closed(&mut f);

    let timed = Notification {
        timeout: Timeout::After(Duration::from_millis(50)),
        ..notification("timed")
    };
    set_time(&mut f, 1000);
    let id = f.niri_state().notify(timed);
    f.niri_state().notify(notification("stays"));

    dispatch_at(&mut f, 1100);

    assert_eq!(popup_summaries(&mut f), ["stays"]);
    assert_eq!(*closed.borrow(), [(id, CloseReason::Expired)]);
}

#[test]
fn max_visible_limits_popups_and_queued_ones_follow() {
    let mut config = Config::default();
    config.notifications.max_visible = 2;
    let mut f = Fixture::with_config(config);
    f.add_output(1, (1920, 1080));

    let a = f.niri_state().notify(notification("a"));
    f.niri_state().notify(notification("b"));
    f.niri_state().notify(notification("c"));
    f.niri_state().notify(notification("d"));
    assert_eq!(popup_summaries(&mut f), ["a", "b"]);

    f.niri_state().close_notification(a);
    assert_eq!(popup_summaries(&mut f), ["b", "c"]);
}

#[test]
fn queued_popup_expires_after_its_own_time_on_screen() {
    let mut config = Config::default();
    config.notifications.max_visible = 1;
    config.notifications.default_timeout_ms = 300;
    let mut f = Fixture::with_config(config);
    f.add_output(1, (1920, 1080));

    set_time(&mut f, 1000);
    f.niri_state().notify(notification("a"));
    f.niri_state().notify(notification("b"));

    // "a" expires and "b" takes its place.
    dispatch_at(&mut f, 1350);
    assert_eq!(popup_summaries(&mut f), ["b"]);

    // "b" has been on screen since then, so it is not due 300 ms after it was received.
    dispatch_at(&mut f, 1649);
    assert_eq!(popup_summaries(&mut f), ["b"]);
    dispatch_at(&mut f, 1650);
    assert_eq!(popup_summaries(&mut f), [""; 0]);
}

#[test]
fn loop_is_woken_at_the_next_expiry() {
    let mut config = Config::default();
    config.notifications.max_visible = 1;
    config.notifications.default_timeout_ms = 300;
    let mut f = Fixture::with_config(config);
    f.add_output(1, (1920, 1080));
    let wakeup = |f: &mut Fixture| f.niri().notifications.expiry_wakeup();
    assert_eq!(wakeup(&mut f), None);

    set_time(&mut f, 1000);
    f.niri_state().notify(notification("a"));
    f.niri_state().notify(notification("b"));
    assert_eq!(wakeup(&mut f), Some(Duration::from_millis(1300)));

    // "a" expires and "b" takes its place: the wake-up moves to the time when "b" is due.
    dispatch_at(&mut f, 1350);
    assert_eq!(wakeup(&mut f), Some(Duration::from_millis(1650)));

    dispatch_at(&mut f, 1650);
    assert_eq!(wakeup(&mut f), None);
}

#[test]
fn config_reload_applies_max_visible() {
    let mut config = Config::default();
    config.notifications.max_visible = 1;
    let mut f = Fixture::with_config(config);
    f.add_output(1, (1920, 1080));

    f.niri_state().notify(notification("a"));
    f.niri_state().notify(notification("b"));
    f.niri_state().notify(notification("c"));
    assert_eq!(popup_summaries(&mut f), ["a"]);

    // Zero is no limit.
    let mut config = Config::default();
    config.notifications.max_visible = 0;
    f.niri_state().reload_config(Ok(config));
    assert_eq!(popup_summaries(&mut f), ["a", "b", "c"]);
}

/// Opens a window with this app id. It gets the focus.
fn open_window(f: &mut Fixture, app_id: &str) {
    open_window_of_size(f, app_id, (100, 100));
}

fn open_window_of_size(f: &mut Fixture, app_id: &str, (width, height): (u16, u16)) {
    let id = f.add_client();
    let window = f.client(id).create_window();
    let surface = window.surface.clone();
    window.xdg_toplevel.set_app_id(app_id.to_owned());
    window.commit();
    f.roundtrip(id);

    let window = f.client(id).window(&surface);
    window.attach_new_buffer();
    window.set_size(width, height);
    window.ack_last_and_commit();
    f.double_roundtrip(id);
}

fn app_id(mapped: &Mapped) -> String {
    with_toplevel_role(mapped.toplevel(), |role| role.app_id.clone()).unwrap_or_default()
}

/// The app ids of the windows for which `pred` holds, in order.
fn app_ids_where(f: &mut Fixture, pred: impl Fn(&Mapped) -> bool) -> Vec<String> {
    let windows = f.niri().layout.windows();
    let mut app_ids: Vec<_> = windows
        .filter(|(_, mapped)| pred(mapped))
        .map(|(_, mapped)| app_id(mapped))
        .collect();
    app_ids.sort();
    app_ids
}

fn urgent_app_ids(f: &mut Fixture) -> Vec<String> {
    app_ids_where(f, |mapped| mapped.is_urgent())
}

/// The app id of the window that each popup was matched to.
fn popup_window_app_ids(f: &mut Fixture) -> Vec<Option<String>> {
    let niri = f.niri();
    let popups = niri.notifications.core.popups();
    popups
        .map(|popup| {
            let mut windows = niri.layout.windows();
            let id = popup.window?;
            let (_, mapped) = windows.find(|(_, mapped)| mapped.id().get() == id)?;
            Some(app_id(mapped))
        })
        .collect()
}

fn with_desktop_entry(desktop_entry: &str) -> Notification {
    Notification {
        desktop_entry: Some(desktop_entry.to_owned()),
        ..notification("hello")
    }
}

/// A fixture with windows `mail`, `chat`, `chat`, and `editor`, opened in this order: the editor
/// has the focus, and the second chat window had it before.
fn set_up_windows() -> Fixture {
    let mut f = Fixture::new();
    f.add_output(1, (1920, 1080));
    for app_id in ["mail", "chat", "chat", "editor"] {
        open_window(&mut f, app_id);
    }
    assert_eq!(app_ids_where(&mut f, Mapped::is_focused), ["editor"]);
    assert_eq!(urgent_app_ids(&mut f), [""; 0]);
    f
}

#[test]
fn notification_marks_its_window_urgent() {
    let mut f = set_up_windows();

    f.niri_state().notify(with_desktop_entry("mail"));

    assert_eq!(urgent_app_ids(&mut f), ["mail"]);
    assert_eq!(popup_summaries(&mut f), ["hello"]);
    assert_eq!(popup_window_app_ids(&mut f), [Some("mail".to_owned())]);
}

#[test]
fn notification_received_while_the_session_is_locked_marks_its_window_and_shows_no_popup() {
    let mut f = set_up_windows();
    let id = f.add_client();
    let _lock = f.client(id).state.lock_session();
    f.double_roundtrip(id);
    assert!(!matches!(
        f.niri().lock_state,
        crate::niri::LockState::Unlocked
    ));

    f.niri_state().notify(with_desktop_entry("mail"));

    assert_eq!(urgent_app_ids(&mut f), ["mail"]);
    assert_eq!(popup_summaries(&mut f), [""; 0]);
}

#[test]
fn notification_marks_only_the_most_recently_focused_of_its_windows() {
    let mut f = set_up_windows();
    let last_focused_chat = {
        let mut chats = f.niri().layout.windows().map(|(_, mapped)| mapped);
        let chats = chats.by_ref().filter(|mapped| app_id(mapped) == "chat");
        let last = chats.max_by_key(|mapped| mapped.get_focus_timestamp());
        last.unwrap().id()
    };

    f.niri_state().notify(with_desktop_entry("chat"));

    let urgent: Vec<_> = {
        let windows = f.niri().layout.windows();
        let urgent = windows.filter(|(_, mapped)| mapped.is_urgent());
        urgent.map(|(_, mapped)| mapped.id()).collect()
    };
    assert_eq!(urgent, [last_focused_chat]);
}

#[test]
fn focus_urgent_window_goes_to_the_window_of_the_latest_notification_first() {
    let mut f = set_up_windows();
    // The second notification for `mail` makes it the newest mark again.
    for desktop_entry in ["mail", "chat", "mail"] {
        f.niri_state().notify(with_desktop_entry(desktop_entry));
    }
    assert_eq!(urgent_app_ids(&mut f), ["chat", "mail"]);

    let focus_urgent_window = |f: &mut Fixture| {
        let action = Action::FocusUrgentWindow;
        f.niri_state().do_action(action, false, InputTime::now());
        f.niri_state().refresh_and_flush_clients();
        app_ids_where(f, Mapped::is_focused)
    };

    assert_eq!(focus_urgent_window(&mut f), ["mail"]);
    assert_eq!(focus_urgent_window(&mut f), ["chat"]);
    assert_eq!(urgent_app_ids(&mut f), [""; 0]);
}

#[test]
fn notification_without_a_window_shows_its_popup_and_marks_nothing() {
    let mut f = set_up_windows();

    f.niri_state().notify(with_desktop_entry("browser"));

    assert_eq!(urgent_app_ids(&mut f), [""; 0]);
    assert_eq!(popup_summaries(&mut f), ["hello"]);
    assert_eq!(popup_window_app_ids(&mut f), [None]);
}

#[test]
fn notification_for_the_focused_window_shows_its_popup_and_marks_nothing() {
    let mut f = set_up_windows();

    f.niri_state().notify(with_desktop_entry("editor"));

    assert_eq!(urgent_app_ids(&mut f), [""; 0]);
    assert_eq!(popup_summaries(&mut f), ["hello"]);
    assert_eq!(popup_window_app_ids(&mut f), [Some("editor".to_owned())]);
}

#[test]
fn notification_is_matched_by_the_process_of_its_sender() {
    let mut f = set_up_windows();

    // Every window of the fixture belongs to this process, so the focused one is chosen, although
    // the desktop entry names another.
    let from_this_process = Notification {
        sender_pid: Some(std::process::id()),
        ..with_desktop_entry("mail")
    };
    f.niri_state().notify(from_this_process);
    assert_eq!(popup_window_app_ids(&mut f), [Some("editor".to_owned())]);

    // No window belongs to this process.
    let from_another_process = Notification {
        sender_pid: Some(u32::MAX),
        ..with_desktop_entry("mail")
    };
    f.niri_state().notify(from_another_process);
    assert_eq!(
        popup_window_app_ids(&mut f),
        [Some("editor".to_owned()), Some("mail".to_owned())]
    );
}

#[test]
fn notification_marks_its_window_in_the_drawer_urgent() {
    let mut f = Fixture::new();
    f.add_output(1, (1920, 1080));
    open_window(&mut f, "mail");
    let action = Action::MoveWindowToDrawer;
    f.niri_state().do_action(action, false, InputTime::now());
    open_window(&mut f, "editor");
    assert!(f
        .niri()
        .layout
        .drawer()
        .windows()
        .any(|m| app_id(m) == "mail"));
    assert_eq!(app_ids_where(&mut f, Mapped::is_focused), ["editor"]);

    f.niri_state().notify(with_desktop_entry("mail"));

    assert_eq!(urgent_app_ids(&mut f), ["mail"]);
    assert_eq!(popup_window_app_ids(&mut f), [Some("mail".to_owned())]);
}

#[test]
fn click_on_popup_of_a_window_in_the_closed_drawer_opens_the_drawer_and_focuses_the_window() {
    let mut f = Fixture::new();
    f.add_output(1, (1920, 1080));
    open_window(&mut f, "mail");
    let action = Action::MoveWindowToDrawer;
    f.niri_state().do_action(action, false, InputTime::now());
    open_window(&mut f, "editor");
    assert!(!f.niri().layout.drawer().is_open());
    assert_eq!(app_ids_where(&mut f, Mapped::is_focused), ["editor"]);
    f.niri_state().notify(with_desktop_entry("mail"));
    assert_eq!(popup_window_app_ids(&mut f), [Some("mail".to_owned())]);

    click(&mut f, IN_FIRST_POPUP);

    assert!(f.niri().layout.drawer().is_open());
    assert!(f.niri().layout.drawer_has_focus());
    assert_eq!(app_ids_where(&mut f, Mapped::is_focused), ["mail"]);
    assert_eq!(popup_summaries(&mut f), [""; 0]);
}

/// Records what niri would tell the apps about invoked default actions: the id of the
/// notification and the activation token.
fn record_default_actions(f: &mut Fixture) -> Rc<RefCell<Vec<(u32, String)>>> {
    let invoked = Rc::new(RefCell::new(Vec::new()));
    let record = invoked.clone();
    f.niri()
        .notifications
        .set_on_default_action(move |id, token| record.borrow_mut().push((id, token.to_owned())));
    invoked
}

fn with_default_action(notification: Notification) -> Notification {
    Notification {
        has_default_action: true,
        ..notification
    }
}

/// A point inside the first popup on a 1920 × 1080 output: popups are in the top right corner.
const IN_FIRST_POPUP: (u32, u32) = (1800, 20);

/// Presses and releases the left mouse button at this point of a 1920 × 1080 output.
fn click(f: &mut Fixture, (x, y): (u32, u32)) {
    let id = f.add_client();
    let pointer = f.client(id).state.virtual_pointer();
    pointer.motion_absolute(0, x, y, 1920, 1080);
    pointer.frame();
    // BTN_LEFT.
    pointer.button(0, 0x110, wl_pointer::ButtonState::Pressed);
    pointer.frame();
    pointer.button(0, 0x110, wl_pointer::ButtonState::Released);
    pointer.frame();
    f.roundtrip(id);
    // Let the keyboard focus follow the layout.
    f.dispatch();
}

#[test]
fn click_on_popup_focuses_its_window_invokes_the_default_action_and_dismisses() {
    let mut f = set_up_windows();
    let closed = record_closed(&mut f);
    let invoked = record_default_actions(&mut f);
    let id = f
        .niri_state()
        .notify(with_default_action(with_desktop_entry("mail")));
    f.niri_state().notify(notification("other"));

    click(&mut f, IN_FIRST_POPUP);

    assert_eq!(app_ids_where(&mut f, Mapped::is_focused), ["mail"]);
    assert_eq!(popup_summaries(&mut f), ["other"]);
    assert_eq!(*closed.borrow(), [(id, CloseReason::Dismissed)]);

    // The app gets a token that niri accepts for activating a window.
    let invoked = invoked.borrow();
    assert_eq!(invoked.len(), 1);
    assert_eq!(invoked[0].0, id);
    let token = XdgActivationToken::from(invoked[0].1.clone());
    assert!(f.niri().activation_state.data_for_token(&token).is_some());
}

#[test]
fn click_on_popup_without_a_window_invokes_the_default_action_and_dismisses() {
    let mut f = set_up_windows();
    let closed = record_closed(&mut f);
    let invoked = record_default_actions(&mut f);
    let id = f
        .niri_state()
        .notify(with_default_action(notification("hello")));

    click(&mut f, IN_FIRST_POPUP);

    assert_eq!(app_ids_where(&mut f, Mapped::is_focused), ["editor"]);
    assert_eq!(popup_summaries(&mut f), [""; 0]);
    assert_eq!(*closed.borrow(), [(id, CloseReason::Dismissed)]);
    assert_eq!(invoked.borrow().len(), 1);
    assert_eq!(invoked.borrow()[0].0, id);
}

#[test]
fn click_on_popup_without_a_default_action_invokes_none() {
    let mut f = set_up_windows();
    let closed = record_closed(&mut f);
    let invoked = record_default_actions(&mut f);
    let id = f.niri_state().notify(with_desktop_entry("mail"));

    click(&mut f, IN_FIRST_POPUP);

    assert_eq!(app_ids_where(&mut f, Mapped::is_focused), ["mail"]);
    assert_eq!(*closed.borrow(), [(id, CloseReason::Dismissed)]);
    assert_eq!(*invoked.borrow(), []);
}

#[test]
fn click_finds_the_popup_in_the_configured_corner() {
    let mut config = Config::default();
    config.notifications.position = PopupPosition::BottomLeft;
    let mut f = Fixture::with_config(config);
    f.add_output(1, (1920, 1080));
    let closed = record_closed(&mut f);
    let id = f.niri_state().notify(notification("hello"));

    // Nothing is in the top right corner.
    click(&mut f, IN_FIRST_POPUP);
    assert_eq!(*closed.borrow(), []);

    click(&mut f, (100, 1060));
    assert_eq!(*closed.borrow(), [(id, CloseReason::Dismissed)]);
}

#[test]
fn config_reload_moves_the_popups_on_screen() {
    let mut f = Fixture::new();
    f.add_output(1, (1920, 1080));
    let closed = record_closed(&mut f);
    let id = f.niri_state().notify(notification("hello"));

    let mut config = Config::default();
    config.notifications.position = PopupPosition::BottomLeft;
    f.niri_state().reload_config(Ok(config));

    // The popup left the top right corner for the bottom left one.
    click(&mut f, IN_FIRST_POPUP);
    assert_eq!(*closed.borrow(), []);

    click(&mut f, (100, 1060));
    assert_eq!(*closed.borrow(), [(id, CloseReason::Dismissed)]);
}

#[test]
fn click_outside_the_popups_leaves_them() {
    let mut f = set_up_windows();
    let closed = record_closed(&mut f);
    let invoked = record_default_actions(&mut f);
    f.niri_state()
        .notify(with_default_action(with_desktop_entry("mail")));

    // Left of the popup, in the margin above it, and far below it.
    for point in [(1500, 20), (1800, 3), (1800, 900)] {
        click(&mut f, point);
    }

    assert_eq!(popup_summaries(&mut f), ["hello"]);
    assert_eq!(*closed.borrow(), []);
    assert_eq!(*invoked.borrow(), []);
    assert_eq!(app_ids_where(&mut f, Mapped::is_focused), ["editor"]);
}

#[test]
fn popup_keeps_the_pointer_from_the_window_under_it() {
    let mut f = Fixture::new();
    f.add_output(1, (1920, 1080));
    // The window covers the corner with the popups.
    open_window_of_size(&mut f, "editor", (1920, 1080));
    f.niri_complete_animations();

    let in_popup = Point::from((1800., 20.));
    let beside_popup = Point::from((1500., 20.));
    assert!(f.niri().window_under(in_popup).is_some());
    assert!(f.niri().contents_under(in_popup).window.is_some());

    f.niri_state().notify(notification("hello"));

    assert!(f.niri().window_under(in_popup).is_none());
    let contents = f.niri().contents_under(in_popup);
    assert!(contents.window.is_none());
    assert!(contents.surface.is_none());
    // Beside the popup, the window is still there.
    assert!(f.niri().window_under(beside_popup).is_some());
    assert!(f.niri().contents_under(beside_popup).window.is_some());
}

#[test]
fn dismiss_action_removes_the_popups_and_the_queue() {
    let mut config = Config::default();
    config.notifications.max_visible = 2;
    let mut f = Fixture::with_config(config);
    f.add_output(1, (1920, 1080));
    let closed = record_closed(&mut f);
    let invoked = record_default_actions(&mut f);

    let ids = ["a", "b", "c"].map(|summary| {
        f.niri_state()
            .notify(with_default_action(notification(summary)))
    });
    assert_eq!(popup_summaries(&mut f), ["a", "b"]);

    f.niri_state()
        .do_action(Action::DismissNotifications, false, InputTime::now());

    assert_eq!(popup_summaries(&mut f), [""; 0]);
    assert_eq!(*closed.borrow(), ids.map(|id| (id, CloseReason::Dismissed)));
    assert_eq!(*invoked.borrow(), []);

    // The queue is empty: nothing shows later.
    f.niri_state().close_notification(ids[2]);
    assert_eq!(popup_summaries(&mut f), [""; 0]);
    assert_eq!(closed.borrow().len(), 3);
}

/// Checks the D-Bus layer against the real session bus, with `gdbus` as the app.
///
/// Ignored because it owns `org.freedesktop.Notifications` on the session bus for a moment, and
/// fails when a notification daemon is running. Run it by hand:
///
/// ```sh
/// cargo test --lib tests::notifications::session_bus -- --ignored
/// ```
#[cfg(feature = "dbus")]
#[test]
#[ignore = "owns org.freedesktop.Notifications on the session bus"]
fn session_bus() {
    use std::process::Command;
    use std::thread;

    use zbus::blocking::fdo::DBusProxy;
    use zbus::blocking::Connection;
    use zbus::fdo::RequestNameFlags;
    use zbus::names::BusName;

    use crate::dbus::start_notifications;

    const NAME: &str = "org.freedesktop.Notifications";

    let observer = Connection::session().unwrap();
    let bus = DBusProxy::new(&observer).unwrap();
    let has_owner = || {
        bus.name_has_owner(BusName::try_from(NAME).unwrap())
            .unwrap()
    };
    assert!(!has_owner(), "a notification daemon is running: stop here");

    let mut f = Fixture::new();
    f.add_output(1, (1920, 1080));
    let event_loop = f.niri().event_loop.clone();

    // With `off`, niri does not request the name.
    let off = niri_config::Notifications {
        off: true,
        ..Default::default()
    };
    assert!(start_notifications(&event_loop, &off).is_none());
    assert!(!has_owner());

    // When another daemon owns the name, niri does not start the server and does not take the
    // name from it, even though the daemon allows replacement.
    let other = Connection::session().unwrap();
    other
        .request_name_with_flags(NAME, RequestNameFlags::AllowReplacement.into())
        .unwrap();
    let other_name = other.unique_name().unwrap().to_owned();
    let on = niri_config::Notifications::default();
    assert!(start_notifications(&event_loop, &on).is_none());
    let owner = bus
        .get_name_owner(BusName::try_from(NAME).unwrap())
        .unwrap();
    assert_eq!(owner.as_str(), other_name.as_str());
    // The bus answers this call after it has released the name. Dropping the connection alone
    // releases the name too, but only when the bus notices that the connection is gone, which
    // can be after it answers the next question.
    assert!(other.release_name(NAME).unwrap());
    drop(other);
    assert!(!has_owner());

    // With the server on and the name free, niri owns the name.
    let conn = start_notifications(&event_loop, &on).expect("the server must start");
    assert!(has_owner());

    // Someone on the bus listens for the signals: each is recorded as its name, the id of the
    // notification, and the rest of its arguments.
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface(NAME)
        .unwrap()
        .build();
    let signals = zbus::blocking::MessageIterator::for_match_rule(rule, &observer, None).unwrap();
    let listener = thread::spawn(move || {
        let signals = signals.take(5).map(|msg| {
            let msg = msg.unwrap();
            let member = msg.header().member().unwrap().to_string();
            let body = msg.body();
            let (id, rest) = match body.deserialize::<(u32, u32)>() {
                Ok((id, reason)) => (id, reason.to_string()),
                Err(_) => body.deserialize::<(u32, String)>().unwrap(),
            };
            (member, id, rest)
        });
        signals.collect::<Vec<_>>()
    });

    // An app makes the standard calls while niri's loop runs.
    let app = thread::spawn(|| {
        let call = |method: &str, args: &[&str]| {
            let output = Command::new("gdbus")
                .args(["call", "--session", "--dest", NAME])
                .args(["--object-path", "/org/freedesktop/Notifications"])
                .args(["--method", &format!("{NAME}.{method}")])
                // So that "-1" is read as an argument of the method.
                .arg("--")
                .args(args)
                .output()
                .unwrap();
            assert!(output.status.success(), "{output:?}");
            String::from_utf8(output.stdout).unwrap().trim().to_owned()
        };
        let id_of = |reply: &str| {
            let id = reply.trim_start_matches("(uint32 ").trim_end_matches(",)");
            id.to_owned()
        };

        let capabilities = call("GetCapabilities", &[]);
        let information = call("GetServerInformation", &[]);
        let first = call(
            "Notify",
            &["app", "0", "", "Hello", "<b>body</b>", "[]", "{}", "-1"],
        );

        // A real client too.
        let status = Command::new("notify-send")
            .args(["From notify-send", "second body"])
            .status()
            .unwrap();
        assert!(status.success());

        // The app replaces its notification: same id.
        let replaced = call(
            "Notify",
            &[
                "app",
                &id_of(&first),
                "",
                "Hello again",
                "",
                "[]",
                "{'urgency': <byte 2>, 'desktop-entry': <'org.example.App'>}",
                "1000",
            ],
        );

        // A notification with its own short timeout expires, and one is closed by its app.
        let short = call("Notify", &["app", "0", "", "Short", "", "[]", "{}", "100"]);
        thread::sleep(Duration::from_millis(300));
        let to_close = call("Notify", &["app", "0", "", "Closed", "", "[]", "{}", "-1"]);
        call("CloseNotification", &[&id_of(&to_close)]);
        // Closing an id that is not in use is not an error.
        call("CloseNotification", &["12345"]);

        // A notification with a default action and one without, for the user to click.
        let actions = "['open', 'Open', 'default', 'Show']";
        let with_action = call(
            "Notify",
            &["app", "0", "", "With action", "", actions, "{}", "-1"],
        );
        let without_action = call(
            "Notify",
            &[
                "app",
                "0",
                "",
                "No action",
                "",
                "['open', 'Open']",
                "{}",
                "-1",
            ],
        );

        [
            capabilities,
            information,
            first,
            replaced,
            short,
            to_close,
            with_action,
            without_action,
        ]
        .map(|reply| reply.to_owned())
    });
    let start = std::time::Instant::now();
    let mut clicked = false;
    while !(app.is_finished() && listener.is_finished()) {
        assert!(start.elapsed() < Duration::from_secs(20), "timed out");
        f.state.server.dispatch();
        thread::sleep(Duration::from_millis(5));

        // Once the app is done, the user clicks the last two popups.
        if app.is_finished() && !clicked {
            clicked = true;
            f.state.server.dispatch();
            let popups: Vec<_> = f.niri().notifications.core.popups().cloned().collect();
            let id_of = |summary: &str| {
                let popup = popups.iter().find(|popup| popup.summary == summary);
                popup.unwrap().id
            };
            f.niri_state().click_notification(id_of("No action"));
            f.niri_state().click_notification(id_of("With action"));
        }
    }
    let [capabilities, information, first, replaced, short, to_close, with_action, without_action] =
        app.join().unwrap();
    let signals = listener.join().unwrap();

    assert_eq!(capabilities, "(['body', 'actions'],)");
    let version = crate::utils::version();
    assert_eq!(information, format!("('niri', 'niri', '{version}', '1.2')"));

    // The replaced popup kept its id and its place. The short and the closed ones are gone.
    assert_eq!(replaced, first);
    let popups: Vec<_> = f.niri().notifications.core.popups().cloned().collect();
    assert_eq!(popups.len(), 2);
    assert_eq!(first, format!("(uint32 {},)", popups[0].id));
    assert_eq!(popups[0].summary, "Hello again");
    assert_eq!(popups[0].body, "");
    assert_eq!(popups[1].summary, "From notify-send");
    assert_eq!(popups[1].body, "second body");

    // Reason 1 is expired, 3 is closed by a call.
    let id = |reply: &str| -> u32 {
        let id = reply.trim_start_matches("(uint32 ").trim_end_matches(",)");
        id.parse().unwrap()
    };
    let closed = |reply: &str, reason: u32| {
        let name = "NotificationClosed".to_owned();
        (name, id(reply), reason.to_string())
    };
    assert_eq!(signals[0], closed(&short, 1));
    assert_eq!(signals[1], closed(&to_close, 3));

    // A click without a default action only dismisses: reason 2. A click with one sends the
    // token, then the action, then dismisses.
    assert_eq!(signals[2], closed(&without_action, 2));
    assert_eq!(signals[3].0, "ActivationToken");
    assert_eq!(signals[3].1, id(&with_action));
    let token = XdgActivationToken::from(signals[3].2.clone());
    assert!(f.niri().activation_state.data_for_token(&token).is_some());
    let invoked = ("ActionInvoked".to_owned(), id(&with_action), "default");
    assert_eq!(signals[4], (invoked.0, invoked.1, invoked.2.to_owned()));

    // The name goes back when niri lets go of the connection. The closed-signal hook in niri's
    // state holds it too.
    drop(conn);
    drop(f);
    assert!(!has_owner());
}
