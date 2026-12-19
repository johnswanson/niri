use std::cell::RefCell;
use std::rc::Rc;
use std::thread::sleep;
use std::time::Duration;

use niri_config::Config;

use super::*;
use crate::notifications::core::{CloseReason, Notification, Timeout};
use crate::utils::with_toplevel_role;
use crate::window::Mapped;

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

    let id = f.niri_state().notify(notification("hello"));
    f.dispatch();

    let popups: Vec<_> = f.niri().notifications.core.popups().cloned().collect();
    assert_eq!(popups.len(), 1);
    assert_eq!(popups[0].id, id);
    assert_eq!(popups[0].summary, "hello");

    sleep(Duration::from_millis(100));
    // Dispatch niri's own loop: the fixture's loop does not wake up for niri's timers.
    f.state.server.dispatch();

    assert_eq!(f.niri().notifications.core.popups().len(), 0);
}

#[test]
fn zero_default_timeout_keeps_popup() {
    let mut config = Config::default();
    config.notifications.default_timeout_ms = 0;
    let mut f = Fixture::with_config(config);
    f.add_output(1, (1920, 1080));

    f.niri_state().notify(notification("hello"));
    sleep(Duration::from_millis(50));
    f.state.server.dispatch();

    assert_eq!(f.niri().notifications.core.popups().len(), 1);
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

    let id = f.niri_state().notify(notification("hello"));
    assert_eq!(*closed.borrow(), []);

    sleep(Duration::from_millis(100));
    f.state.server.dispatch();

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
fn timeout_given_by_the_app_runs_through_the_timer() {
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
    let id = f.niri_state().notify(timed);
    f.niri_state().notify(notification("stays"));

    sleep(Duration::from_millis(100));
    f.state.server.dispatch();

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

    f.niri_state().notify(notification("a"));
    f.niri_state().notify(notification("b"));

    // "a" expires and "b" takes its place.
    sleep(Duration::from_millis(350));
    f.state.server.dispatch();
    assert_eq!(popup_summaries(&mut f), ["b"]);

    // The timer was set again for "b".
    sleep(Duration::from_millis(350));
    f.state.server.dispatch();
    assert_eq!(popup_summaries(&mut f), [""; 0]);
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

/// Checks the D-Bus layer against the real session bus, with `gdbus` as the app.
///
/// Ignored because it owns `org.freedesktop.Notifications` on the session bus for a moment, and
/// fails when a notification daemon is running. Run it by hand:
///
/// ```sh
/// cargo test --lib tests::notifications::session_bus -- --ignored
/// ```
#[cfg(feature = "dbus")]
/// Opens a window with this app id. It gets the focus.
fn open_window(f: &mut Fixture, app_id: &str) {
    let id = f.add_client();
    let window = f.client(id).create_window();
    let surface = window.surface.clone();
    window.xdg_toplevel.set_app_id(app_id.to_owned());
    window.commit();
    f.roundtrip(id);

    let window = f.client(id).window(&surface);
    window.attach_new_buffer();
    window.set_size(100, 100);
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
    drop(other);
    assert!(!has_owner());

    // With the server on and the name free, niri owns the name.
    let conn = start_notifications(&event_loop, &on).expect("the server must start");
    assert!(has_owner());

    // Someone on the bus listens for the closed signal.
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface(NAME)
        .unwrap()
        .member("NotificationClosed")
        .unwrap()
        .build();
    let signals = zbus::blocking::MessageIterator::for_match_rule(rule, &observer, None).unwrap();
    let listener = thread::spawn(move || {
        let closed = signals.take(2).map(|msg| {
            let msg = msg.unwrap();
            msg.body().deserialize::<(u32, u32)>().unwrap()
        });
        closed.collect::<Vec<_>>()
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

        [capabilities, information, first, replaced, short, to_close].map(|reply| reply.to_owned())
    });
    let start = std::time::Instant::now();
    while !(app.is_finished() && listener.is_finished()) {
        assert!(start.elapsed() < Duration::from_secs(20), "timed out");
        f.state.server.dispatch();
        sleep(Duration::from_millis(5));
    }
    let [capabilities, information, first, replaced, short, to_close] = app.join().unwrap();
    let closed = listener.join().unwrap();

    assert_eq!(capabilities, "(['body'],)");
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
    assert_eq!(closed, [(id(&short), 1), (id(&to_close), 3)]);

    // The name goes back when niri lets go of the connection. The closed-signal hook in niri's
    // state holds it too.
    drop(conn);
    drop(f);
    assert!(!has_owner());
}
