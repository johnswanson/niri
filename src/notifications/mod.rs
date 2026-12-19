//! Built-in desktop notifications.
//!
//! [`core`] decides everything and knows nothing about D-Bus or rendering. The D-Bus interface
//! (`crate::dbus::freedesktop_notifications`) and the popup renderer ([`popups`]) are thin layers
//! on it.

pub mod core;
