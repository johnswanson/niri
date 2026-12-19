### Overview

<sup>Since: next release</sup>

The Drawer is one global area at the left or right screen edge that holds windows kept out of every workspace, such as a chat app or a notes window.
It slides in over the edge of the focused output and slides out again, and it stays open or closed when you switch workspaces.
While it is open, it is drawn above the windows of the workspace.

Windows in the Drawer are laid out as a scrolling strip of columns, each as wide as the Drawer.
An open Drawer with no windows shows as an empty panel.

A window gets into the Drawer in two ways: you move it there with an [action](#actions), or it opens there because of the [`open-in-drawer`](./Configuration:-Window-Rules.md#open-in-drawer) window rule.

Keyboard focus stays on the workspace: a window in the Drawer takes pointer input, and it does not take keyboard input.

Here is the `drawer {}` section with its default values:

```kdl
drawer {
    edge "right"
    width 0.33333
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
