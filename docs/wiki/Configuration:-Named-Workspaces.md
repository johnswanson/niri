### Overview

<sup>Since: 0.1.6</sup>

You can declare named workspaces at the top level of the config:

```kdl
workspace "browser"

workspace "chat" {
    open-on-output "Some Company CoolMonitor 1234"
}
```

Contrary to normal dynamic workspaces, named workspaces always exist, even when they have no windows.
Otherwise, they behave like any other workspace: you can move them around, move to a different monitor, and so on.

Actions like `focus-workspace` or `move-column-to-workspace` can refer to workspaces by name.
Also, you can use an `open-on-workspace` window rule to make a window open on a specific named workspace:

```kdl
// Declare a workspace named "chat" that opens on the "DP-2" output.
workspace "chat" {
    open-on-output "DP-2"
}

// Open Fractal on the "chat" workspace, if it runs at niri startup.
window-rule {
    match at-startup=true app-id=r#"^org\.gnome\.Fractal$"#
    open-on-workspace "chat"
}
```

Named workspaces initially appear in the order they are declared in the config file.
When editing the config while niri is running, newly declared named workspaces will appear at the very top of a monitor.

If you delete some named workspace from the config, the workspace will become normal (unnamed), and if there are no windows on it, it will be removed (as any other normal workspace).
There's no way to give a name to an already existing workspace, but you can simply move windows that you want to a new, empty named workspace.

<sup>Since: 0.1.9</sup> `open-on-output` can now use monitor manufacturer, model, and serial.
Before, it could only use the connector name.

<sup>Since: 25.01</sup> You can use `set-workspace-name` and `unset-workspace-name` actions to change workspace names dynamically.

<sup>Since: 25.02</sup> Named workspaces no longer update/forget their original output when opening a new window on them (unnamed workspaces will keep doing that).
This means that named workspaces "stick" to their original output in more cases, reflecting their more permanent nature.
Explicitly moving a named workspace to a different monitor will still update its original output.

<sup>Since: next release</sup> You can now write multiple `open-on-output` lines.
If the first output is not connected, the workspace will open on the second output, and so on.

```kdl
workspace "browser" {
    open-on-output "DP-9"
    open-on-output "DP-4"
}
```

The output order is reevaluated whenever outputs connect or disconnect.
Connecting a higher-priority output will move the workspace there.

### Layout config overrides

<sup>Since: 25.11</sup>

You can customize layout settings for named workspaces with a `layout {}` block:

```kdl
workspace "aesthetic" {
    // Layout config overrides just for this named workspace.
    layout {
        gaps 32

        struts {
            left 64
            right 64
            bottom 64
            top 64
        }

        border {
            on
            width 4
        }

        // ...any other setting.
    }
}
```

It accepts all the same options as [the top-level `layout {}` block](./Configuration:-Layout.md), except:

- `empty-workspace-above-first`: this is an output-level setting, doesn't make sense on a workspace.
- `insert-hint`: currently we always draw these at the output level, so it's not customizable per-workspace.

In order to unset a flag, write it with `false`, e.g.:

```kdl
layout {
    // Enabled globally.
    always-center-single-column
}

workspace "uncentered" {
    layout {
        // Unset on this workspace.
        always-center-single-column false
    }
}
```

### Background image

<sup>Since: next release</sup>

A named workspace can set its own background image with `background-image`:

```kdl
workspace "chat" {
    background-image "~/Pictures/Backgrounds/chat.png"
}
```

The workspace shows this image at every position and on every output that it moves to, in place of the image that [`workspace-backgrounds`](./Configuration:-Miscellaneous.md#workspace-backgrounds) gives for its position.
A named workspace without `background-image` shows the image for its position, like an unnamed workspace.

A named workspace with its own image still counts as a position.
With two images in `workspace-backgrounds` and a named workspace with its own image at the top of an output, the workspace below it is the second workspace and shows the second image.

The image is drawn in the same way as the images of `workspace-backgrounds`: it must be a PNG or JPEG file, it covers the whole output, and niri reads it at startup and when it reloads the config.
If the image cannot be loaded, the workspace shows the [background color](./Configuration:-Layout.md#background-color), not the image for its position, and niri shows the same notice that names the image.

The image belongs to the name.
A workspace that you give the name `chat` with the `set-workspace-name` action shows the image of the `workspace "chat"` block, and stops showing it when it loses the name.

### Viewpoint

<sup>Since: next release</sup>

With a [Scene](./Configuration:-Miscellaneous.md#scene), a named workspace can set its own Viewpoint with `viewpoint`:

```kdl
workspace "chat" {
    viewpoint "apse"
}
```

The workspace looks at the Scene from this Viewpoint at every position and on every output that it moves to, in place of the Viewpoint that the [`viewpoint` list](./Configuration:-Miscellaneous.md#viewpoints) of the `scene` section gives for its position.
A named workspace without `viewpoint` looks from the Viewpoint of its position, like an unnamed workspace.
The name is the name of a camera in the Scene file, and it need not be in the list.
Names are compared exactly, with upper and lower case kept apart.

A named workspace with its own Viewpoint still counts as a position.
With the Viewpoints `entrance` and `nave` in the list and the workspace `chat` at the top of an output, the workspace below `chat` is the second workspace and looks from `nave`.

During a workspace switch the view travels through the own Viewpoint when it passes that workspace, so the Viewpoints of the workspaces above and below it are its neighbors on the path.
When the workspace moves, the path changes with it.

If the Scene file does not contain the Viewpoint, niri shows no Scene, on any workspace, and shows a notice that names the Viewpoint.

The Viewpoint belongs to the name.
A workspace that you give the name `chat` with the `set-workspace-name` action looks from the Viewpoint of the `workspace "chat"` block, and stops looking from it when it loses the name.
