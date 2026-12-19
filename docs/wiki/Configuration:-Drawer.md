### Overview

<sup>Since: next release</sup>

The Drawer is one global area at the left or right screen edge that holds windows kept out of every workspace, such as a chat app or a notes window.
It slides in over the edge of the focused output and slides out again, and it stays open or closed when you switch workspaces.
While it is open, it is drawn above the windows of the workspace.

Windows in the Drawer are laid out as a scrolling strip of columns, each as wide as the Drawer unless you set [`default-column-width`](#default-column-width).
An open Drawer with no windows shows as an empty panel.

A window gets into the Drawer in two ways: you move it there with an [action](#actions), or it opens there because of the [`open-in-drawer`](./Configuration:-Window-Rules.md#open-in-drawer) window rule.

Keyboard focus stays on the workspace: a window in the Drawer takes pointer input, and it does not take keyboard input.

Here is the `drawer {}` section with its default values:

```kdl
drawer {
    edge "right"
    width 0.33333
    background-color "#333333"
    opacity 1.0

    background-effect {
        // xray false
        // blur true
        // noise 0.05
        // saturation 3
    }

    default-column-width { proportion 1.0; }
}
```

The Drawer has no default binds.
See [Actions](#actions) for the binds to add.

### `edge`

The screen edge that the Drawer slides in from: `"left"` or `"right"`.

```kdl
drawer {
    edge "left"
}
```

### `width`

The width of the Drawer as a proportion of the output width.
The value must be greater than 0 and at most 1.
The default is one third of the output.

```kdl
drawer {
    width 0.25
}
```

The Drawer stays inside the area that bars and other layer-shell surfaces with an exclusive zone leave free.
If that area is narrower than the configured width, the Drawer is as wide as the area.

### `background-color`

The color of the Drawer's panel, which shows behind the Drawer's windows and in the gaps between them.
The default is an opaque gray that is slightly darker than the default workspace background.

```kdl
drawer {
    background-color "#1e1e2e"
}
```

The color can have an alpha value, such as `"#1e1e2e80"`, which makes the panel translucent as `opacity` does.

### `opacity`

The opacity of the Drawer's panel, from 0 (invisible) to 1 (opaque).
It applies to the panel only: the windows in the Drawer keep their own opacity.

```kdl
drawer {
    opacity 0.6
}
```

Workspace columns pass under the Drawer, so a translucent panel shows the windows beneath it.

### `background-effect`

What niri draws behind the Drawer's panel.
The effect shows only through a translucent panel: set `opacity` below 1, or give `background-color` an alpha value.
Niri does not draw the effect behind an opaque panel.

The block takes the same properties as the [`background-effect`](./Configuration:-Window-Rules.md#background-effect) window rule:

- `blur`: set to `true` to blur the background behind the panel.
- `xray`: set to `false` to blur the workspace windows under the Drawer.
With an effect on and `xray` unset, niri uses the cheaper xray effect, which shows only the wallpaper and the workspace background behind the panel, see [the window effects page](./Window-Effects.md#xray).
- `noise`: amount of pixel noise added to the background.
- `saturation`: color saturation of the background.

The global [`blur {}`](./Configuration:-Miscellaneous.md#blur) section sets the strength of the blur.

```kdl
// A glass Drawer that blurs the windows under it.
drawer {
    opacity 0.6

    background-effect {
        blur true
        xray false
    }
}
```

### `default-column-width`

The width of a column that a window gets when it enters the Drawer.
It takes the same values as [`default-column-width`](./Configuration:-Layout.md#default-column-width) in the `layout {}` section, and it replaces that setting inside the Drawer.

- `proportion`: a proportion of the Drawer's width, not of the output's width.
- `fixed`: a width in logical pixels.

The default is `proportion 1.0`: each column is as wide as the Drawer.

```kdl
// Two columns side by side in a wide Drawer.
drawer {
    width 0.5
    default-column-width { proportion 0.5; }
}
```

With empty brackets, a window keeps the width that it has when it enters the Drawer.

```kdl
drawer {
    default-column-width {}
}
```

Windows that are already in the Drawer keep their widths when you change this setting.

### Actions

These actions work in binds and through `niri msg action`.

| Action | What it does |
| --- | --- |
| `toggle-drawer` | Opens the Drawer if it is closed, and closes it if it is open. |
| `open-drawer` | Opens the Drawer. |
| `close-drawer` | Closes the Drawer. |
| `move-window-to-drawer` | Moves the focused workspace window into the Drawer. Focus stays on the workspace, and the Drawer stays open or closed as it was. |
| `move-window-out-of-drawer` | Moves the Drawer's active window to a new column on the focused workspace, and focuses it. The Drawer's active window is the one that was moved in or that opened there last, unless you have removed it since. |

```kdl
binds {
    Mod+Z { toggle-drawer; }
    Mod+Shift+Z { move-window-to-drawer; }
    Mod+Ctrl+Z { move-window-out-of-drawer; }
}
```

Through `niri msg action`, the two move actions take an `--id` flag that names the window to move.
A window that `move-window-out-of-drawer --id` moves out is not focused.

```sh
niri msg action move-window-to-drawer --id 12
niri msg action move-window-out-of-drawer --id 12
```

A window that leaves the Drawer gets the default column width of its workspace.

### Animations

The Drawer slides with the [`drawer-open`](./Configuration:-Animations.md#drawer-open) and [`drawer-close`](./Configuration:-Animations.md#drawer-close) animations.

### IPC

The Drawer is visible over [IPC](./IPC.md).

`niri msg drawer-state` prints whether the Drawer is open.
The Drawer counts as closed from the moment it starts to slide out.

```sh
$ niri msg --json drawer-state
{"is_open":true}
```

The [event stream](./IPC.md#event-stream) sends a `DrawerOpenedOrClosed` event with the current state when you connect, and again each time the Drawer opens or closes.

```sh
$ niri msg --json event-stream
{"DrawerOpenedOrClosed":{"is_open":false}}
```

Every window has an `is_in_drawer` field, in `niri msg windows` and in the `WindowOpenedOrChanged` event.
A window in the Drawer is on no workspace, so its `workspace_id` is `null`.
A window that moves into or out of the Drawer sends a `WindowOpenedOrChanged` event.

> [!NOTE]
> A `null` `workspace_id` alone does not mean that a window is in the Drawer: a window that you are dragging with the mouse also has none.
> Check `is_in_drawer`.
