### Overview

<sup>Since: next release</sup>

The Drawer is one global area at the left or right screen edge that holds windows kept out of every workspace, such as a chat app or a notes window.
It slides in over the edge of the focused output and slides out again, and it stays open or closed when you switch workspaces.
While it is open, it is drawn above the tiled windows of the workspace and below its floating windows.
See [Stacking](#stacking) for the details.

Windows in the Drawer are laid out as a scrolling strip of columns, each as wide as the Drawer unless you set [`default-column-width`](#default-column-width).
An open Drawer with no windows shows as an empty panel.

A window gets into the Drawer in two ways: you move it there with an [action](#actions), or it opens there because of the [`open-in-drawer`](./Configuration:-Window-Rules.md#open-in-drawer) window rule.

Keyboard focus is either on the workspace or in the Drawer.
See [Focus](#focus) for how it moves between the two.

A window in the Drawer never covers the output.
When it asks for fullscreen, or you use a fullscreen action on it, it gets [windowed fullscreen](./Fullscreen-and-Maximize.md#windowed-fullscreen): the app is told that it is fullscreen and draws its fullscreen interface, and it stays inside its column.
A fullscreen workspace window that you move into the Drawer leaves fullscreen first.
A Drawer window in windowed fullscreen that you move out to a workspace stays in windowed fullscreen.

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

    shadow {
        // on
        softness 30
        spread 5
        offset x=0 y=0
        draw-behind-window false
        color "#00000077"
        // inactive-color "#00000059"
    }

    default-column-width { proportion 1.0; }
    // focus-on-open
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

The Drawer's windows stay inside the area that bars and other layer-shell surfaces with an exclusive zone leave free.
If that area is narrower than the configured width, the Drawer is as wide as the area.

The Drawer's panel has the full height of the output, so it runs behind a bar at the top or bottom edge.
A bar on the top or overlay layer is drawn above the panel, and a translucent bar shows the panel behind it.
A bar on the bottom or background layer is drawn below the panel, so an opaque panel hides the part of the bar at the Drawer's edge.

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
- `glass`: set to `true` to draw [glass](./Window-Effects.md#glass) behind the panel.
- `refraction`, `edge-width`, `chromatic-aberration`, `rim`, `frost`, `tint`: override the [glass options](./Configuration:-Miscellaneous.md#glass) for the panel.
An option that is not set here comes from `glass {}`.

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

### `shadow`

A shadow around the Drawer's panel.
It falls on the workspace beside the Drawer.
It slides with the Drawer, and it fades in as the Drawer opens and out as the Drawer closes.
It is off by default: set `on` to draw it.

With a bright `color`, the shadow is a glow that marks the Drawer.

```kdl
// A blue glow that gets stronger while the Drawer has focus.
drawer {
    shadow {
        on
        color "#7fc8ffaa"
        inactive-color "#7fc8ff55"
        softness 40
        spread 4
    }
}
```

The block takes the same properties as the [`shadow`](./Configuration:-Layout.md#shadow) of windows in the `layout {}` section:

- `softness`: how far the shadow fades out, in logical pixels.
- `spread`: how far the shadow reaches beyond the panel before it starts to fade, in logical pixels.
- `offset`: moves the shadow relative to the panel. Unlike the shadow of windows, the default is no offset.
- `color`: the color and opacity of the shadow while the Drawer has focus.
- `inactive-color`: the color while the workspace has focus. By default, this is `color` at three quarters of its opacity.
- `draw-behind-window`: set to `true` to draw the shadow behind the panel too, where it shows through a translucent panel.

The shadow has the height of the panel.
It does not reach over a bar that has an exclusive zone at the left or right edge of the output.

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

### `focus-on-open`

Set this flag to give the Drawer keyboard focus when the `open-drawer` or `toggle-drawer` action opens it.
By default, focus stays on the workspace.

```kdl
drawer {
    focus-on-open
}
```

A Drawer with no windows takes no focus, with or without this flag.
The `focus-drawer-toggle` action focuses the Drawer whatever this flag says.

### Focus

Either the workspace or the Drawer has keyboard focus, never both.
The Drawer can have focus only while it is open and holds a window.

While the Drawer has focus:

- The focus ring is on the Drawer's focused window, and that window gets the keys you type.
- Binds that act on the focused window or column act on the Drawer's columns: the focus binds such as `focus-column-left` and `focus-window-down`, the move binds such as `move-column-right`, the resize binds such as `set-column-width`, `consume-window-into-column`, `expel-window-from-column`, `toggle-column-tabbed-display`, and the others of these families.
- Binds that switch the workspace, such as `focus-workspace-down` and `focus-workspace 2`, change the workspace behind the Drawer, and focus stays in the Drawer.
- Binds that switch the focused output, such as `focus-monitor-left`, move the Drawer to that output, and focus stays in the Drawer. See [Outputs](#outputs).
- A new window opens on the workspace, and focus stays in the Drawer. A window with the [`open-in-drawer`](./Configuration:-Window-Rules.md#open-in-drawer) rule opens in the Drawer and becomes its focused window.
- A dialog of the Drawer's focused window opens in the Drawer and takes focus. See [Dialogs](#dialogs).
- Binds that move the focused column to a workspace or an output take the Drawer's focused column out of the Drawer. See [Moving a column out](#moving-a-column-out).
- Binds that move the focused window (and not its column) to another workspace or output do nothing.

The Drawer and the workspace each remember their own focused window while the other has focus.

Focus moves from one to the other in these ways:

- The `focus-drawer-toggle` action moves it to the other one.
- A click on a window focuses the one that holds this window.
- Closing the Drawer while it has focus returns focus to the workspace.
- Closing or moving out the last window of the Drawer while it has focus returns focus to the workspace.
- `move-window-out-of-drawer` without `--id` takes focus to the workspace together with the window.
- Opening the Drawer gives it focus if `focus-on-open` is set.
- An action that focuses a window by name reaches a window in the Drawer: `focus-window --id`, the [recent-windows switcher](./Configuration:-Recent-Windows.md), `focus-window-previous`, [`focus-urgent-window`](./Configuration:-Key-Bindings.md#focus-urgent-window), an activation request from the window's app, and a click on the popup of a notification from the window. If the Drawer is closed, it opens first, with or without `focus-on-open`.

Windows in the Drawer are in the recent-windows switcher in every scope, because the Drawer goes with you to every workspace and output.

### Outputs

The Drawer is on the focused output.
When another output gets focus, the Drawer moves there and stays open or closed as it was.
It takes its width from the output that it is on, so its windows change size when the outputs differ.

This holds however the focused output changes:

- A `focus-monitor-*` bind, or a `focus-workspace` bind that names a workspace on another output.
- A click on another output, or the pointer moving to another output with [`focus-follows-mouse`](./Configuration:-Input.md#focus-follows-mouse) set.
- Disconnecting the output that the Drawer is on.

If the Drawer had focus, it keeps focus on the new output.
The exception is a click on a workspace window, or `focus-follows-mouse` onto one: this focuses the workspace, as it does on a single output.

### Stacking

In the normal view the order, from bottom to top, is: the tiled windows of the workspace, the Drawer with its columns, the floating windows of the workspace.
A floating window that overlaps the Drawer stays where it is and gets the clicks there.
During a workspace switch, the floating windows of both workspaces pass above the Drawer and the tiled windows pass under it.
A click goes to whatever is drawn on top at that point.

A fullscreen workspace window that has focus hides the Drawer, as it hides your bar.
The hidden Drawer is still open: it shows again when that window loses focus or leaves fullscreen.
The `open-drawer` and `toggle-drawer` actions over such a window open the Drawer without showing it, unless `focus-on-open` is set.

While the Drawer has focus, it is drawn over the fullscreen window at its usual place and size, and the window stays fullscreen.
So `focus-drawer-toggle` brings the Drawer up over a fullscreen window, and a second press hides it again.

In the [overview](./Overview.md), the Drawer is not zoomed out.
It is drawn at full size on its edge, above the workspaces and their floating windows, also when the focused workspace window is fullscreen.
A click on a Drawer window goes to that window and focuses the Drawer, and the overview stays open.
While the Drawer has focus in the overview, its focused window gets the keys you type.

### Dialogs

A window whose parent is a Drawer window, such as a dialog, opens in the Drawer, with or without the [`open-in-drawer`](./Configuration:-Window-Rules.md#open-in-drawer) rule.
It opens as it does next to a parent on a workspace:

- A window that would float on a workspace floats above the Drawer's columns, centered on its parent. It keeps its own size, and the part of it outside the Drawer is not drawn.
- A window that would not float, for example under `open-floating false`, becomes the column after its parent.
- It takes focus if its parent has focus. Closing it returns focus to the Drawer's column that had it.

A floating dialog is shown and hidden with the Drawer.
`focus-floating`, `focus-tiling` and `switch-focus-between-floating-and-tiling` move focus between the dialogs and the columns of the Drawer while the Drawer has focus.

Dialogs are the only floating windows of the Drawer: `toggle-window-floating` does nothing there.

### Actions

These actions work in binds and through `niri msg action`.

| Action | What it does |
| --- | --- |
| `toggle-drawer` | Opens the Drawer if it is closed, and closes it if it is open. |
| `open-drawer` | Opens the Drawer. |
| `close-drawer` | Closes the Drawer. |
| `focus-drawer-toggle` | Moves keyboard focus from the workspace to the Drawer, or from the Drawer back to the workspace window that had focus before. Opens the Drawer first if it is closed. Does nothing if the Drawer has no windows. |
| `move-window-to-drawer` | Moves the focused workspace window into the Drawer. Focus stays on the workspace, and the Drawer stays open or closed as it was. |
| `move-window-out-of-drawer` | Moves the Drawer's active window to a new column on the focused workspace, and focuses it. The Drawer's active window is the one that was moved in or that opened there last, unless you have removed it since. |

```kdl
binds {
    Mod+Z { toggle-drawer; }
    Mod+Alt+Z { focus-drawer-toggle; }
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

#### Moving a column out

While the Drawer has focus, the actions that move the focused column to a workspace or an output take the Drawer's focused column, with all of its windows, out of the Drawer:

- `move-column-to-workspace`, `move-column-to-workspace-up`, `move-column-to-workspace-down`, `move-column-to-new-workspace-above` and `move-column-to-new-workspace-below` put it on that workspace. Up and down count from the workspace behind the Drawer.
- `move-column-to-monitor` and its directional variants put it on the active workspace of that output.
- `move-column-left-or-to-monitor-left` and `move-column-right-or-to-monitor-right` move the column inside the Drawer, and take it out to that output from the Drawer's first or last column.

Focus follows the column to its workspace, unless the action has `focus=false`. In that case focus stays in the Drawer for as long as the Drawer holds a window.

A window or column that leaves the Drawer gets the default column width of its workspace.

### Dragging windows

You can drag a tiled window into the open Drawer with the mouse or with touch, the same way as you drag it within a workspace.
While you hold the window over the Drawer, the insert hint shows where it will go: between two columns of the Drawer, or into one of them.
The dropped window has focus in the Drawer, and a window that comes from a workspace gets the Drawer's [`default-column-width`](#default-column-width).

To drop a window into the closed Drawer, hold the dragged window at the Drawer's screen edge: the Drawer opens after a short delay.
If you then drop the window in the Drawer, the Drawer stays open.
If you drop the window anywhere else, or the drag is cancelled, the Drawer closes again.
The width of the area at the screen edge and the delay are the `trigger-width` and the `delay-ms` of [`dnd-edge-view-scroll`](./Configuration:-Gestures.md#dnd-edge-view-scroll), and a `trigger-width` of 0 turns this off.
While the Drawer is closed, a window held at that edge opens the Drawer and does not scroll the workspace.

You can drag a window of the Drawer out the same way, and drop it on a workspace as a new column or into a column.
It has focus there, and gets the default column width of that workspace.

All of this works in the [overview](./Overview.md) too, where the Drawer keeps its full size.
There, a plain press on a workspace window starts the drag, and a Drawer window is dragged as in the normal view.

A floating window that you drag stays floating on its workspace, also when you drop it over the Drawer.
A floating [dialog](#dialogs) of a Drawer window cannot be dragged.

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
