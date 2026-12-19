### Overview

<sup>Since: next release</sup>

Niri is the desktop notification server: it owns the `org.freedesktop.Notifications` name on the session D-Bus and draws the notification popups itself.
A popup shows the summary and the body of a notification in the top right corner of the focused output, above windows.
Popups are not shown on the lock screen.

Here is the `notifications {}` section with its default values:

```kdl
notifications {
    // off
    default-timeout-ms 5000
}
```

Niri supports the summary and the plain-text body of a notification.
Markup in a body is shown as it is, and action buttons, icons, images, and sounds are ignored.
Niri reports this to apps: the only capability in its `GetCapabilities` reply is `body`.

Niri does not serve notifications when it runs nested in a window, unless the [`dbus-interfaces-in-non-session-instances`](./Configuration:-Debug-Options.md#dbus-interfaces-in-non-session-instances) debug flag is set.

### `off`

Set `off` to run another notification daemon, such as [mako](https://github.com/emersion/mako).
With `off`, niri does not request the `org.freedesktop.Notifications` name.

```kdl
notifications {
    off
}
```

Niri reads this flag when it starts: restart niri after you change it.

Without `off`, if another notification daemon already owns the name when niri starts, niri logs a warning and leaves notifications to that daemon.

### `default-timeout-ms`

How long a popup stays on screen, in milliseconds.
Set it to 0 to keep popups on screen.

```kdl
notifications {
    default-timeout-ms 10000
}
```

A change of this setting applies to notifications that arrive after the config reload.
