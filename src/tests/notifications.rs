use std::thread::sleep;
use std::time::Duration;

use niri_config::Config;

use super::*;
use crate::notifications::core::Notification;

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
    drop(other);
    assert!(!has_owner());

    // With the server on and the name free, niri owns the name.
    let conn = start_notifications(&event_loop, &on).expect("the server must start");
    assert!(has_owner());

    // An app makes the three standard calls while niri's loop runs.
    let app = thread::spawn(|| {
        let call = |method: &str, args: &[&str]| {
            let output = Command::new("gdbus")
                .args(["call", "--session", "--dest", NAME])
                .args(["--object-path", "/org/freedesktop/Notifications"])
                .args(["--method", &format!("{NAME}.{method}")])
                .args(args)
                .output()
                .unwrap();
            assert!(output.status.success(), "{output:?}");
            String::from_utf8(output.stdout).unwrap().trim().to_owned()
        };

        let replies = [
            call("GetCapabilities", &[]),
            call("GetServerInformation", &[]),
            call(
                "Notify",
                &["app", "0", "", "Hello", "<b>body</b>", "[]", "{}", "5000"],
            ),
        ];

        // A real client too.
        let status = Command::new("notify-send")
            .args(["From notify-send", "second body"])
            .status()
            .unwrap();
        assert!(status.success());

        replies
    });
    while !app.is_finished() {
        f.state.server.dispatch();
        sleep(Duration::from_millis(5));
    }
    let [capabilities, information, id] = app.join().unwrap();

    assert_eq!(capabilities, "(['body'],)");
    let version = crate::utils::version();
    assert_eq!(information, format!("('niri', 'niri', '{version}', '1.2')"));

    let popups: Vec<_> = f.niri().notifications.core.popups().cloned().collect();
    assert_eq!(popups.len(), 2);
    assert_eq!(id, format!("(uint32 {},)", popups[0].id));
    assert_eq!(popups[0].summary, "Hello");
    assert_eq!(popups[0].body, "<b>body</b>");
    assert_eq!(popups[1].summary, "From notify-send");
    assert_eq!(popups[1].body, "second body");

    // Dropping the connection gives the name back.
    drop(conn);
    assert!(!has_owner());
}
