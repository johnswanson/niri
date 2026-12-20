### Overview

<sup>Since: next release</sup>

Niri is the desktop notification server: it owns the `org.freedesktop.Notifications` name on the session D-Bus and draws the notification popups itself.
A popup shows the summary and the body of a notification in a corner of the focused output, above windows.
Popups are not shown on the lock screen.

Here is the `notifications {}` section with its default values:

```kdl
notifications {
    // off
    default-timeout-ms 5000
    max-visible 5
    position "top-right"
    opacity 1.0

    background-effect {
        // xray true
        // blur true
        // noise 0.05
        // saturation 3
    }

    // block-out-from "screencast"
}
```

Niri supports the summary and the plain-text body of a notification.
Markup in a body is shown as it is, and action buttons, icons, images, and sounds are ignored.
The capabilities in niri's `GetCapabilities` reply are `body` and `actions`.
Niri reports `actions` although it shows no action buttons, because some apps, those built on Chromium among them, offer their default action only to a server that reports it.
An app may therefore expect buttons that niri does not show: of the actions of a notification, only the default one can be invoked.

An app can replace its notification: the popup keeps its place, shows the new text, and its timeout starts again.
An app can also close its notification, which removes the popup.
When a popup expires, its app closes it, or you dismiss it, niri sends the `NotificationClosed` signal with the reason.

Niri matches each notification to a window and marks that window [urgent](./Configuration:-Window-Rules.md#is-urgent), so that you can see which window wants you.
It looks for a window of the process that sent the notification.
When that process has no window, niri looks for a window whose app ID is the `desktop-entry` hint of the notification, and then for one whose app ID is the app name of the notification.
App IDs are compared without regard to case and to a `.desktop` suffix.
When several windows match, niri marks only the one that had focus most recently.
The focused window is never marked, and the popup shows whether or not a window was found.
The [`focus-urgent-window`](./Configuration:-Key-Bindings.md#focus-urgent-window) action takes you to the window that was marked last.

While the session is locked, a notification still marks its window, but it gets no popup, not even after you unlock.

Niri does not serve notifications when it runs nested in a window, unless the [`dbus-interfaces-in-non-session-instances`](./Configuration:-Debug-Options.md#dbus-interfaces-in-non-session-instances) debug flag is set.

### Clicking and dismissing popups

A click on a popup, with the left mouse button, a touch, or a tablet stylus, does three things:

1. It focuses the window that the notification was matched to, if there is one, as the `focus-window` action does.
1. It invokes the default action of the notification, if the app offered one, so that the app can show the right content, such as the conversation that a message belongs to.
   Niri sends the `ActivationToken` signal with a fresh [xdg-activation](https://wayland.app/protocols/xdg-activation-v1) token, and then the `ActionInvoked` signal with the `default` action key.
   The token lets the app focus a window of its own.
1. It dismisses the popup.

A popup takes pointer input only within its own area: a click beside a popup goes to whatever is there.
A click on a popup never reaches the window under it.

Niri invokes only the default action, and only when the notification has one.
A click on a popup whose notification has no default action focuses the matched window and dismisses the popup.

The `dismiss-notifications` action dismisses all notifications at once: those that show a popup, and those that wait in the queue for `max-visible`.
It invokes no default action.

```kdl
binds {
    Mod+N { dismiss-notifications; }
}
```

You can also run it over IPC with `niri msg action dismiss-notifications`.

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

How long a popup stays on screen when the app does not say, in milliseconds.
Set it to 0 to keep such popups on screen.

A timeout that the app gives takes precedence: the app can ask for a time of its own, or for a popup that does not expire.
A notification of critical urgency never expires, whatever the app and this setting say.
It stays until its app closes or replaces it.

```kdl
notifications {
    default-timeout-ms 10000
}
```

A change of this setting applies to notifications that arrive after the config reload.

### `max-visible`

How many popups show at once.
Further notifications wait in a queue and show in the order of their arrival as popups go away.
The timeout of a queued notification starts when its popup appears.
Set it to 0 for no limit.

```kdl
notifications {
    max-visible 3
}
```

When a config reload raises the limit, queued notifications show right away.
When it lowers the limit, the popups on screen stay, and the queue waits until their number is below the new limit.

### `position`

The corner of the focused output where popups show: `"top-left"`, `"top-right"`, `"bottom-left"`, or `"bottom-right"`.

Popups stay inside the working area: the part of the output that bars and other layer-shell surfaces with an exclusive zone leave free.
The first popup is the one nearest the corner.
In a top corner the next popups stack downward, and in a bottom corner they stack upward.

```kdl
notifications {
    position "bottom-right"
}
```

### `opacity`

The opacity of popups, from 0 (invisible) to 1 (opaque).
It applies to the whole popup: the background, the border, and the text.

```kdl
notifications {
    opacity 0.9
}
```

### `background-effect`

What niri draws behind popups.
The effect shows through a popup only when `opacity` is below 1.

The block takes the same properties as the [`background-effect`](./Configuration:-Window-Rules.md#background-effect) window rule:

- `blur`: set to `true` to blur the background behind popups.
- `xray`: set to `false` to blur the windows under a popup.
With an effect on and `xray` unset, niri uses the cheaper xray effect, which shows only the wallpaper behind a popup, see [the window effects page](./Window-Effects.md#xray).
- `noise`: amount of pixel noise added to the background.
- `saturation`: color saturation of the background.
- `glass`: set to `true` to draw [glass](./Window-Effects.md#glass) behind popups.
- `refraction`, `edge-width`, `chromatic-aberration`, `rim`, `frost`, `tint`: override the [glass options](./Configuration:-Miscellaneous.md#glass) for popups.
An option that is not set here comes from `glass {}`.

The global [`blur {}`](./Configuration:-Miscellaneous.md#blur) section sets the strength of the blur.

```kdl
// Translucent popups that blur the windows under them.
notifications {
    opacity 0.8

    background-effect {
        blur true
        xray false
    }
}
```

### `block-out-from`

By default, popups appear in screencasts and screenshots like everything else on screen.
Set `block-out-from` to keep the text of your notifications out of them.
It takes the same values as the [`block-out-from`](./Configuration:-Window-Rules.md#block-out-from) window rule.

To hide popups from screencasts, set `block-out-from "screencast"`.
A screencast then shows a solid black rectangle in place of each popup.
Screenshots still show the popups.

```kdl
// Hide notification popups from screencasts.
notifications {
    block-out-from "screencast"
}
```

Add `kind="hide"` to leave popups out of the screencast with no rectangle in their place:

```kdl
notifications {
    block-out-from "screencast" kind="hide"
}
```

To block popups out of every kind of screen capture, set `block-out-from "screen-capture"`.
This covers screencasts, third-party screenshot tools, and niri's automatic screenshot actions, such as `screenshot-screen`.
The interactive screenshot UI still shows the popups, as it does for a window with this rule: see the [window rule](./Configuration:-Window-Rules.md#block-out-from) for the reasoning.

```kdl
notifications {
    block-out-from "screen-capture"
}
```

To check the result on your own screen, use the [`preview-render`](./Configuration:-Debug-Options.md#preview-render) debug option.

### Config reload

A change of `position`, `opacity`, `background-effect`, or `block-out-from` applies to the popups on screen as soon as niri reloads the config.
