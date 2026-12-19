//! The `org.freedesktop.Notifications` interface. It only passes values to the notification core
//! and back: see `crate::notifications`.

use std::collections::HashMap;

use anyhow::Context as _;
use zbus::blocking::Connection;
use zbus::fdo::{self, RequestNameFlags};
use zbus::interface;
use zbus::zvariant::OwnedValue;

use super::Start;
use crate::notifications::core::{Notification, CAPABILITIES};
use crate::utils::version;

const NAME: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";
/// The version of the Desktop Notifications Specification that the interface follows.
const SPEC_VERSION: &str = "1.2";

pub struct Notifications {
    to_niri: calloop::channel::Sender<NotificationsToNiri>,
}

pub enum NotificationsToNiri {
    Notify {
        notification: Notification,
        /// Where niri sends the id of the notification.
        id: async_channel::Sender<u32>,
    },
}

#[interface(name = "org.freedesktop.Notifications")]
impl Notifications {
    #[allow(clippy::too_many_arguments)]
    async fn notify(
        &self,
        _app_name: String,
        _replaces_id: u32,
        _app_icon: String,
        summary: String,
        body: String,
        _actions: Vec<String>,
        _hints: HashMap<String, OwnedValue>,
        _expire_timeout: i32,
    ) -> fdo::Result<u32> {
        let (tx, rx) = async_channel::bounded(1);
        let msg = NotificationsToNiri::Notify {
            notification: Notification { summary, body },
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
