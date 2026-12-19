//! The `org.freedesktop.Notifications` interface. It only passes values to the notification core
//! and back: see `crate::notifications`.

use std::collections::HashMap;

use anyhow::Context as _;
use zbus::blocking::object_server::InterfaceRef;
use zbus::blocking::Connection;
use zbus::fdo::{self, RequestNameFlags};
use zbus::interface;
use zbus::message::Header;
use zbus::names::BusName;
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{OwnedValue, Value};

use super::Start;
use crate::notifications::core::{CloseReason, Notification, Timeout, Urgency, CAPABILITIES};
use crate::utils::version;

const NAME: &str = "org.freedesktop.Notifications";
pub const PATH: &str = "/org/freedesktop/Notifications";
/// The version of the Desktop Notifications Specification that the interface follows.
const SPEC_VERSION: &str = "1.2";
/// The key of the action that a click on a notification invokes.
const DEFAULT_ACTION: &str = "default";

pub struct Notifications {
    to_niri: calloop::channel::Sender<NotificationsToNiri>,
}

pub enum NotificationsToNiri {
    Notify {
        notification: Notification,
        /// Where niri sends the id of the notification.
        id: async_channel::Sender<u32>,
    },
    Close {
        id: u32,
    },
}

#[interface(name = "org.freedesktop.Notifications")]
impl Notifications {
    #[allow(clippy::too_many_arguments)]
    async fn notify(
        &self,
        #[zbus(header)] hdr: Header<'_>,
        #[zbus(connection)] conn: &zbus::Connection,
        app_name: String,
        replaces_id: u32,
        _app_icon: String,
        summary: String,
        body: String,
        actions: Vec<String>,
        hints: HashMap<String, OwnedValue>,
        expire_timeout: i32,
    ) -> fdo::Result<u32> {
        let (urgency, desktop_entry) = read_hints(&hints);
        let notification = Notification {
            summary,
            body,
            replaces_id,
            timeout: Timeout::from_expire_timeout(expire_timeout),
            urgency,
            app_name,
            desktop_entry,
            sender_pid: sender_pid(conn, &hdr).await,
            has_default_action: has_default_action(&actions),
        };

        let (tx, rx) = async_channel::bounded(1);
        let msg = NotificationsToNiri::Notify {
            notification,
            id: tx,
        };

        if let Err(err) = self.to_niri.send(msg) {
            warn!("error sending message to niri: {err:?}");
            return Err(fdo::Error::Failed("internal error".to_owned()));
        }

        rx.recv().await.map_err(|err| {
            warn!("error receiving message from niri: {err:?}");
            fdo::Error::Failed("internal error".to_owned())
        })
    }

    async fn close_notification(&self, id: u32) -> fdo::Result<()> {
        if let Err(err) = self.to_niri.send(NotificationsToNiri::Close { id }) {
            warn!("error sending message to niri: {err:?}");
            return Err(fdo::Error::Failed("internal error".to_owned()));
        }

        Ok(())
    }

    #[zbus(signal)]
    async fn notification_closed(
        ctxt: &SignalEmitter<'_>,
        id: u32,
        reason: u32,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn activation_token(
        ctxt: &SignalEmitter<'_>,
        id: u32,
        activation_token: &str,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn action_invoked(
        ctxt: &SignalEmitter<'_>,
        id: u32,
        action_key: &str,
    ) -> zbus::Result<()>;

    async fn get_capabilities(&self) -> Vec<String> {
        CAPABILITIES.iter().map(|&cap| cap.to_owned()).collect()
    }

    async fn get_server_information(&self) -> (String, String, String, String) {
        (
            "niri".to_owned(),
            "niri".to_owned(),
            version(),
            SPEC_VERSION.to_owned(),
        )
    }
}

impl Notifications {
    pub fn new(to_niri: calloop::channel::Sender<NotificationsToNiri>) -> Self {
        Self { to_niri }
    }
}

/// Tells every app on the bus that a notification was closed.
pub fn emit_closed(iface: &InterfaceRef<Notifications>, id: u32, reason: CloseReason) {
    let ctxt = iface.signal_emitter();
    async_io::block_on(async {
        if let Err(err) = Notifications::notification_closed(ctxt, id, reason.code()).await {
            warn!("error emitting NotificationClosed: {err:?}");
        }
    });
}

/// Tells every app on the bus that the user invoked the default action of a notification.
///
/// The token lets the app that sent the notification activate its window.
pub fn emit_default_action_invoked(
    iface: &InterfaceRef<Notifications>,
    id: u32,
    activation_token: &str,
) {
    let ctxt = iface.signal_emitter();
    async_io::block_on(async {
        // The token goes first: an app reads it when the action arrives.
        if let Err(err) = Notifications::activation_token(ctxt, id, activation_token).await {
            warn!("error emitting ActivationToken: {err:?}");
        }
        if let Err(err) = Notifications::action_invoked(ctxt, id, DEFAULT_ACTION).await {
            warn!("error emitting ActionInvoked: {err:?}");
        }
    });
}

/// Whether the `actions` argument of `Notify` has the default action: the argument is a list of
/// pairs, each the key of an action and then its label.
fn has_default_action(actions: &[String]) -> bool {
    actions.chunks(2).any(|pair| pair[0] == DEFAULT_ACTION)
}

/// Reads the hints that niri uses: the urgency and the desktop entry.
fn read_hints(hints: &HashMap<String, OwnedValue>) -> (Urgency, Option<String>) {
    let urgency = match hints.get("urgency").map(|value| &**value) {
        Some(Value::U8(level)) => Some(*level),
        Some(Value::I32(level)) => u8::try_from(*level).ok(),
        Some(Value::U32(level)) => u8::try_from(*level).ok(),
        _ => None,
    };
    let urgency = urgency.map_or(Urgency::Normal, Urgency::from_hint);

    let desktop_entry = match hints.get("desktop-entry").map(|value| &**value) {
        Some(Value::Str(name)) => Some(name.to_string()),
        _ => None,
    };

    (urgency, desktop_entry)
}

/// Asks the bus for the process id of the sender of a message.
async fn sender_pid(conn: &zbus::Connection, hdr: &Header<'_>) -> Option<u32> {
    let sender = hdr.sender()?;
    let proxy = fdo::DBusProxy::new(conn).await.ok()?;
    proxy
        .get_connection_unix_process_id(BusName::Unique(sender.to_owned()))
        .await
        .ok()
}

impl Start for Notifications {
    /// Unlike the other services, this one never takes the name from another owner, at startup
    /// or later: `monitor` is ignored.
    fn start(self, _monitor: bool) -> anyhow::Result<Connection> {
        let conn = Connection::session()?;
        conn.object_server().at(PATH, self)?;

        // No ReplaceExisting: a notification daemon that is already running keeps the name.
        // No AllowReplacement: popups do not silently move to a daemon that starts later.
        match conn.request_name_with_flags(NAME, RequestNameFlags::DoNotQueue.into()) {
            Ok(_) => Ok(conn),
            Err(zbus::Error::NameTaken) => Err(anyhow::anyhow!(
                "the name is taken: another notification daemon is running"
            )),
            Err(err) => Err(err).context("error requesting the name"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hints(entries: Vec<(&str, Value<'static>)>) -> HashMap<String, OwnedValue> {
        entries
            .into_iter()
            .map(|(name, value)| (name.to_owned(), value.try_into().unwrap()))
            .collect()
    }

    #[test]
    fn server_reports_the_body_and_actions_capabilities() {
        let (to_niri, _from_dbus) = calloop::channel::channel();
        let notifications = Notifications { to_niri };

        let capabilities = async_io::block_on(notifications.get_capabilities());

        // Apps built on Chromium attach their default action only when the server reports
        // `actions`.
        assert_eq!(capabilities, ["body", "actions"]);
    }

    #[test]
    fn no_hints_is_normal_urgency_and_no_desktop_entry() {
        assert_eq!(read_hints(&HashMap::new()), (Urgency::Normal, None));
    }

    #[test]
    fn urgency_and_desktop_entry_are_read_from_the_hints() {
        let hints = hints(vec![
            ("urgency", Value::U8(2)),
            ("desktop-entry", Value::from("org.example.Chat")),
            ("sound-file", Value::from("/usr/share/sounds/ding.oga")),
        ]);

        assert_eq!(
            read_hints(&hints),
            (Urgency::Critical, Some("org.example.Chat".to_owned()))
        );

        assert_eq!(
            read_hints(&self::hints(vec![("urgency", Value::U8(0))])).0,
            Urgency::Low
        );
    }

    #[test]
    fn default_action_is_found_among_the_keys_and_not_among_the_labels() {
        let actions = |list: &[&str]| list.iter().map(|&s| s.to_owned()).collect::<Vec<_>>();

        assert!(has_default_action(&actions(&["default", "Open"])));
        assert!(has_default_action(&actions(&[
            "reply", "Reply", "default", ""
        ])));
        assert!(!has_default_action(&actions(&[])));
        assert!(!has_default_action(&actions(&["reply", "default"])));
        assert!(!has_default_action(&actions(&["Default", "Open"])));
        // A list with a key and no label.
        assert!(has_default_action(&actions(&["reply", "Reply", "default"])));
    }

    #[test]
    fn hints_of_the_wrong_type_are_ignored() {
        let hints = hints(vec![
            ("urgency", Value::from("critical")),
            ("desktop-entry", Value::U32(7)),
        ]);

        assert_eq!(read_hints(&hints), (Urgency::Normal, None));
    }

    #[test]
    fn urgency_sent_as_a_wider_integer_is_read() {
        // The specification asks for a byte, and some apps send an int32 or a uint32.
        let int32 = hints(vec![("urgency", Value::I32(2))]);
        let uint32 = hints(vec![("urgency", Value::U32(2))]);

        assert_eq!(read_hints(&int32).0, Urgency::Critical);
        assert_eq!(read_hints(&uint32).0, Urgency::Critical);
        // Out of a byte's range: not a known level.
        assert_eq!(
            read_hints(&hints(vec![("urgency", Value::I32(258))])).0,
            Urgency::Normal
        );
    }
}
