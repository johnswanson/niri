This page documents all top-level options that don't otherwise have dedicated pages.

Here are all of these options at a glance:

```kdl
spawn-at-startup "waybar"
spawn-at-startup "alacritty"
spawn-sh-at-startup "qs -c ~/source/qs/MyAwesomeShell"

prefer-no-csd

screenshot-path "~/Pictures/Screenshots/Screenshot from %Y-%m-%d %H-%M-%S.png"

workspace-backgrounds {
    image "~/Pictures/Backgrounds/first.png"
    image "~/Pictures/Backgrounds/second.jpg"
}

scene {
    file "~/Scenes/hall.glb"
}

environment {
    QT_QPA_PLATFORM "wayland"
    DISPLAY null
}

cursor {
    xcursor-theme "breeze_cursors"
    xcursor-size 48

    hide-when-typing
    hide-after-inactive-ms 1000
}

overview {
    zoom 0.5
    backdrop-color "#262626"

    workspace-shadow {
        // off
        softness 40
        spread 10
        offset x=0 y=10
        color "#00000050"
    }
}

xwayland-satellite {
    // off
    path "xwayland-satellite"
}

clipboard {
    disable-primary
}

hotkey-overlay {
    skip-at-startup
    hide-not-bound
}

config-notification {
    disable-failed
}

blur {
    // off
    passes 3
    offset 3.0
    noise 0.02
    saturation 1.5
}

glass {
    // off
    refraction 28
    edge-width 26
    chromatic-aberration 0.35
    rim 0.7
    frost 0.3
    tint 0.08
    light-angle 315
}
```

### `spawn-at-startup`

Add lines like this to spawn processes at niri startup.

`spawn-at-startup` accepts a path to the program binary as the first argument, followed by arguments to the program.

This option works the same way as the [`spawn` key binding action](./Configuration:-Key-Bindings.md#spawn), so please read about all its subtleties there.

```kdl
spawn-at-startup "waybar"
spawn-at-startup "alacritty"
```

Note that running niri as a systemd session supports xdg-desktop-autostart out of the box, which may be more convenient to use.
Thanks to this, apps that you configured to autostart in GNOME will also "just work" in niri, without any manual `spawn-at-startup` configuration.

### `spawn-sh-at-startup`

<sup>Since: 25.08</sup>

Add lines like this to run shell commands at niri startup.

The argument is a single string that is passed verbatim to `sh`.
You can use shell variables, pipelines, `~` expansion and everything else as expected.

See detailed description in the docs for the [`spawn-sh` key binding action](./Configuration:-Key-Bindings.md#spawn-sh).

```kdl
// Pass all arguments in the same string.
spawn-sh-at-startup "qs -c ~/source/qs/MyAwesomeShell"
```

### `prefer-no-csd`

This flag will make niri ask the applications to omit their client-side decorations.

If an application will specifically ask for CSD, the request will be honored.
Additionally, clients will be informed that they are tiled, removing some rounded corners.

With `prefer-no-csd` set, applications that negotiate server-side decorations through the xdg-decoration protocol will have focus ring and border drawn around them *without* a solid colored background.

> [!NOTE]
> Unlike most other options, changing `prefer-no-csd` will not entirely affect already running applications.
> It will make some windows rectangular, but won't remove the title bars.
> This mainly has to do with niri working around a [bug in SDL2](https://github.com/libsdl-org/SDL/issues/8173) that prevents SDL2 applications from starting.
>
> Restart applications after changing `prefer-no-csd` in the config to fully apply it.

```kdl
prefer-no-csd
```

### `screenshot-path`

Set the path where screenshots are saved.
A `~` at the front will be expanded to the home directory.

The path is formatted with `strftime(3)` to give you the screenshot date and time.

Niri will create the last folder of the path if it doesn't exist.

```kdl
screenshot-path "~/Pictures/Screenshots/Screenshot from %Y-%m-%d %H-%M-%S.png"
```

You can also set this option to `null` to disable saving screenshots to disk.

```kdl
screenshot-path null
```

### `workspace-backgrounds`

<sup>Since: next release</sup>

Give each workspace a background image according to its position on its output.
The first workspace of an output shows the first image in the list, the second workspace shows the second image, and so on.
A workspace past the end of the list starts again from the first image: with two images, the third workspace shows the first image.

```kdl
workspace-backgrounds {
    image "~/Pictures/Backgrounds/first.png"
    image "~/Pictures/Backgrounds/second.jpg"
    image "/usr/share/backgrounds/third.png"
}
```

An image belongs to a position, not to a workspace.
A workspace that moves to another position, for example because the workspace above it was removed, shows the image of its new position.
The old image crossfades to the new one; see the [`workspace-background-crossfade`](./Configuration:-Animations.md#workspace-background-crossfade) animation.
A named workspace can set [its own image](./Configuration:-Named-Workspaces.md#background-image), which it shows at every position in place of the image from this list.
The empty workspace at the end of every output counts as a position, and so does the empty workspace at the start with [`empty-workspace-above-first`](./Configuration:-Layout.md#empty-workspace-above-first).

The list is the same for all outputs.
You may list the same image more than once; niri loads it only once.
With no `image`, or without the section, niri draws only the [background color](./Configuration:-Layout.md#background-color).

Images must be PNG or JPEG files.
A `~` at the front of a path is expanded to the home directory, and a relative path is relative to the directory of the config file that contains it.
A `workspace-backgrounds` section in a file that you [`include`](./Configuration:-Include.md) is replaced as a whole by a later section; the two lists are not joined.

Each image is scaled to cover the whole output, keeping its aspect ratio, and the parts that do not fit are cropped evenly from both sides.
Where an image is translucent, the workspace background color shows through it.
The image moves together with its workspace during a workspace switch and in the [overview](./Overview.md).

Niri reads the images at startup and when it reloads the config.
A changed image file is picked up at the next config reload.

If an image cannot be loaded, niri shows the background color for its position, and shows a notice at the top of the screen that names the image.
The other images keep their positions.
Run `niri validate` to see why an image cannot be loaded: it prints a warning for each such image.
The `disable-failed` flag of [`config-notification`](#config-notification) turns this notice off too.

> [!IMPORTANT]
> Do not run a wallpaper tool like swaybg together with `workspace-backgrounds`.
> A wallpaper tool draws a layer-shell surface above the workspace background, so it hides the images.
> A wallpaper tool that you put [into the overview backdrop](./Overview.md#backdrop-customization) with `place-within-backdrop true` is not in the way: it is drawn behind the workspaces, and shows around them in the overview.

Windows and layer-shell surfaces with a [background effect](./Window-Effects.md#xray) such as blur see the workspace background color, not the image, while xray is on (the default for these effects).
Set `xray false` in the `background-effect` rule to show the image through a translucent surface.

### `scene`

<sup>Since: next release</sup>

Show a Scene behind the workspaces: a 3D world that niri loads from a file and draws itself.

```kdl
scene {
    file "~/Scenes/hall.glb"
}
```

`file` is the path to a binary glTF file (`.glb`).
[Scene Files](./Scene-Files.md) states what niri accepts as this file, for whoever builds one.
A `~` at the front of the path is expanded to the home directory, and a relative path is relative to the directory of the config file that contains it.
Without `file`, or without the section, niri shows no Scene.
A `scene` section in a file that you [`include`](./Configuration:-Include.md) is replaced as a whole by a later section.

To try the feature without a file of your own, run `niri example-scene ~/Scenes/hall.glb`.
It writes [an example Scene](./Scene-Files.md#the-example-scene) to that path: a hall of columns and colored windows.

Every output shows the same Scene, and each output has its own view of it.
The view is fixed to the screen: the windows slide over it, and it does not move when you scroll between columns.
It moves only with a workspace switch, from one [Viewpoint](#viewpoints) of the Scene to another.
The vertical field of view is the Viewpoint's, and a wider output shows more of the Scene to the left and right.

While the Scene is shown, it takes the place of the [`workspace-backgrounds`](#workspace-backgrounds) images and of the workspace [background color](./Configuration:-Layout.md#background-color) on every output.
niri draws the Scene's triangles with their textures and vertex colors and without lights, so the file must hold its lighting baked into the colors.
The Scene is drawn again only when its view changes, so a still Scene costs no GPU time.

In the [Overview](./Overview.md), the Scene fills the whole output behind the workspaces, in the place of the backdrop.
Opening and closing the overview does not move the view, and a workspace switch inside the overview moves it as it does outside.
Each workspace is drawn as a pane over the Scene, tinted with the workspace [background color](./Configuration:-Layout.md#background-color) at 30% opacity, so that you can see where the workspace ends.
The tint appears as the overview opens, and outside the overview a workspace has none.
While the Scene is shown, the [`backdrop-color`](#backdrop-color) and a layer-shell surface that you put [into the backdrop](./Overview.md#backdrop-customization) with `place-within-backdrop true` are behind the Scene and do not show.

Windows and layer-shell surfaces with a [background effect](./Window-Effects.md#xray) such as blur see the workspace background color, not the Scene, while xray is on (the default for these effects).
Set `xray false` in the `background-effect` rule to show the Scene through a translucent surface: a blurred window then shows the blurred Scene.

Niri reads the file in the background, so neither startup nor a config reload waits for it.
Until the Scene is ready, niri shows the workspace background images and the background color.
The Scene then fades in with the [`workspace-background-crossfade`](./Configuration:-Animations.md#workspace-background-crossfade) animation, and appears at once when that animation is off.

`dimming` darkens the Scene, so that a bright or busy Scene does not make the windows harder to read.
It is a number from 0 to 1: at 0, the default, the Scene has the colors of its file, and at 1 it is black.
In between, every color of the Scene is multiplied by one minus the number, which looks like a black sheet of that opacity over the Scene.
Only the Scene is dimmed: windows, layer-shell surfaces, and the workspace background images are not.

```kdl
scene {
    file "~/Scenes/hall.glb"
    dimming 0.4
}
```

A changed file is picked up at the next config reload.
When a reload names another file, or the file has changed, the Scene on screen stays until the new one is ready, and the new one takes its place without a fade.
A reload that changes other settings, `viewpoint`, `dimming`, and `fog` among them, does not read the file again.
If the file cannot be loaded, niri shows the workspace background images and the background color as it does without a Scene, and shows a notice at the top of the screen that names the file.
The notice returns at each config reload until the file loads.
Run `niri validate` to see why the file cannot be loaded.
The `disable-failed` flag of [`config-notification`](#config-notification) turns the notices of the Scene off too.

`memory-limit-mib` sets how much memory the Scene may take before `niri validate` warns about it, in MiB.
The default is 1024.
niri holds a Scene once on the GPU and once in main memory, with its PNG and JPEG textures uncompressed, and `niri validate` counts both: [Scene Files](./Scene-Files.md#memory) says what each vertex and each texture takes.
The limit changes only this warning: niri loads and shows a Scene that is over it.

```kdl
scene {
    file "~/Scenes/hall.glb"
    memory-limit-mib 512
}
```

> [!IMPORTANT]
> A wallpaper tool like swaybg draws a layer-shell surface above the Scene and hides it, as it hides the `workspace-backgrounds` images.
> A wallpaper tool that is placed within the backdrop does not: it is behind the Scene.

#### Fog

`fog` makes the Scene fade into one color with distance, so that a deep Scene reads as deep and its far edge is hidden.
It is off by default.

```kdl
scene {
    file "~/Scenes/hall.glb"

    fog {
        color "#0a0a12"
        density 0.025
    }
}
```

`color` is the color that far surfaces take, written as other colors are, for example `"#0a0a12"` or `"rgb(10 10 18)"`.
The default is black.
Its alpha is not used.

`density` sets how fast surfaces fade.
It is a number from 0 to 100, per unit of length of the Scene file: at a distance of `d` units from the view, a surface keeps `exp(-density × d)` of its own color and takes the rest from the fog color.
At 0, the default, there is no fog, whatever the `color`.
With the 0.025 of the example, a surface keeps half of its color at about 28 units and a tenth at about 92, which suits the example hall, whose nave is about 110 units long.
A Scene at another scale needs another density.

Where the view meets no surface, the screen shows the fog color in place of black.
`dimming` darkens the fogged Scene as a whole, fog color included.
[Scene Files](./Scene-Files.md#fog) says how the fog is computed.

#### Viewpoints

A Viewpoint is a [perspective camera in the file that has a name](./Scene-Files.md#viewpoints).
Each workspace position on an output looks at the Scene from one Viewpoint, and a workspace switch moves the view from one Viewpoint to the next.

```kdl
scene {
    file "~/Scenes/hall.glb"
    viewpoint "entrance"
    viewpoint "nave"
    viewpoint "choir"
}
```

List the Viewpoints with `viewpoint`, one name each, in the order of the workspaces.
The first workspace of every output looks from the first Viewpoint, the second workspace from the second, and so on.
Workspaces past the end of the list start again from the first Viewpoint, and a name may be in the list more than once.
A workspace that moves to another position takes the Viewpoint of that position.
A named workspace can set [its own Viewpoint](./Configuration:-Named-Workspaces.md#viewpoint), from which it looks at every position in place of the Viewpoint from this list.
Names are compared exactly, with upper and lower case kept apart.

Without any `viewpoint`, the workspaces take all Viewpoints of the file, in the order in which the file holds them.
The example Scene has six: `entrance`, `nave`, `choir`, `apse`, `right-aisle`, and `left-aisle`.

If the list has a name that the file does not contain, niri shows no Scene, and shows a notice at the top of the screen that names the Viewpoint.
The same holds for a named workspace's own Viewpoint.
Run `niri validate` to see every such name, and the names of the Viewpoints that the file does contain.

During a workspace switch the view travels along a smooth curve through the Viewpoints, in step with the windows.
It follows a touchpad gesture finger for finger, and it uses the [`workspace-switch`](./Configuration:-Animations.md#workspace-switch) animation with no settings of its own.
A switch across several workspaces passes through each Viewpoint in between.
Nothing keeps the view out of walls, so place neighboring Viewpoints with a clear path between them.
Because the list starts again after its end, the last Viewpoint and the first are neighbors too.

A workspace can come to another position without a switch: niri removes an empty workspace above it, a new workspace appears above it, or you move it up or down.
The view does not cut to the Viewpoint of the new position: it travels there from where it was, with the same animation.
A named workspace with its own Viewpoint takes that Viewpoint along, so the view stays where it is.
When such a workspace takes the position where the view of another workspace was, that view travels in a straight line to its new Viewpoint, [off the path](./Scene-Files.md#off-the-route).
With the animation off, the view cuts.

### `environment`

Override environment variables for processes spawned by niri.

```kdl
environment {
    // Set a variable like this:
    // QT_QPA_PLATFORM "wayland"

    // Remove a variable by using null as the value:
    // DISPLAY null
}
```

Note that these variables do not propagate to the systemd global environment, so tools and applications started by systemd do not see them.
In particular, if you start a desktop shell like Dux Modular Shell through systemd, then use its built-in application launcher, the apps won't see these environment variables.

If you want all processes to see the environment variables, you can set them in your login shell config instead (i.e. `~/.bash_profile`).
The `niri-session` shell script runs through the login shell and imports all environment variables to systemd before starting niri.
Keep in mind that all compositors will see variables set in the login shell, not just niri.

### `cursor`

Change the theme and size of the cursor as well as set the `XCURSOR_THEME` and `XCURSOR_SIZE` environment variables.

```kdl
cursor {
    xcursor-theme "breeze_cursors"
    xcursor-size 48
}
```

#### `hide-when-typing`

<sup>Since: 0.1.10</sup>

If set, hides the cursor when pressing a key on the keyboard.

> [!NOTE]
> This setting might interfere with games running in Wine in native Wayland mode that use mouselook, such as first-person games.
> If your character's point of view jumps down when you press a key and move the mouse simultaneously, try disabling this setting.

```kdl
cursor {
    hide-when-typing
}
```

#### `hide-after-inactive-ms`

<sup>Since: 0.1.10</sup>

If set, the cursor will automatically hide once this number of milliseconds passes since the last cursor movement.

```kdl
cursor {
    // Hide the cursor after one second of inactivity.
    hide-after-inactive-ms 1000
}
```

### `overview`

<sup>Since: 25.05</sup>

Settings for the [Overview](./Overview.md).

#### `zoom`

Control how much the workspaces zoom out in the overview.
`zoom` ranges from 0 to 0.75 where lower values make everything smaller.

```kdl
// Make workspaces four times smaller than normal in the overview.
overview {
    zoom 0.25
}
```

#### `backdrop-color`

Set the backdrop color behind workspaces in the overview.
The backdrop is also visible between workspaces when switching.

The alpha channel for this color will be ignored.

```kdl
// Make the backdrop light.
overview {
    backdrop-color "#777777"
}
```

You can also set the color per-output [in the output config](./Configuration:-Outputs.md#backdrop-color).

#### `workspace-shadow`

Control the shadow behind workspaces visible in the overview.

Settings here mirror the normal [`shadow` config in the layout section](./Configuration:-Layout.md#shadow), so check the documentation there.

Workspace shadows are configured for a workspace size normalized to 1080 pixels tall, then zoomed out together with the workspace.
Practically, this means that you'll want bigger spread, offset, and softness compared to window shadows.

```kdl
// Disable workspace shadows in the overview.
overview {
    workspace-shadow {
        off
    }
}
```

### `xwayland-satellite`

<sup>Since: 25.08</sup>

Settings for integration with [xwayland-satellite](https://github.com/Supreeeme/xwayland-satellite).

When a recent enough xwayland-satellite is detected, niri will create the X11 sockets and set `DISPLAY`, then automatically spawn `xwayland-satellite` when an X11 client tries to connect.
If Xwayland dies, niri will keep watching the X11 socket and restart `xwayland-satellite` as needed.
This is very similar to how built-in Xwayland works in other compositors.

`off` disables the integration: niri won't create an X11 socket and won't set the `DISPLAY` environment variable.

`path` sets the path to the `xwayland-satellite` binary.
By default, it's just `xwayland-satellite`, so it's looked up like any other non-absolute program name.

```kdl
// Use a custom build of xwayland-satellite.
xwayland-satellite {
    path "~/source/rs/xwayland-satellite/target/release/xwayland-satellite"
}
```

### `clipboard`

<sup>Since: 25.02</sup>

Clipboard settings.

Set the `disable-primary` flag to disable the primary clipboard (middle-click paste).
Toggling this flag will only apply to applications started afterward.

```kdl
clipboard {
    disable-primary
}
```

### `hotkey-overlay`

Settings for the "Important Hotkeys" overlay.

#### `skip-at-startup`

Set the `skip-at-startup` flag if you don't want to see the hotkey help at niri startup.

```kdl
hotkey-overlay {
    skip-at-startup
}
```

#### `hide-not-bound`

<sup>Since: 25.08</sup>

By default, niri will show the most important actions even if they aren't bound to any key, to prevent confusion.
Set the `hide-not-bound` flag if you want to hide all actions not bound to any key.

```kdl
hotkey-overlay {
    hide-not-bound
}
```

You can customize which binds the hotkey overlay shows using the [`hotkey-overlay-title` property](./Configuration:-Key-Bindings.md#custom-hotkey-overlay-titles).

### `config-notification`

<sup>Since: 25.08</sup>

Settings for the config created/failed notification.

Set the `disable-failed` flag to disable the "Failed to parse the config file" notification.
For example, if you have a custom one.
The flag also disables the notification for a [workspace background image](#workspace-backgrounds) that cannot be loaded.

```kdl
config-notification {
    disable-failed
}
```

### `blur`

<sup>Since: 26.04</sup>

Blur configuration that affects all background blur.

See the [window effects page](./Window-Effects.md) for an overview of background effects.

```kdl
// These are the default values:
blur {
    // off
    passes 3
    offset 3
    noise 0.02
    saturation 1.5
}
```

#### `off`

By default, blur is available on request by a window or layer surface (via the `ext-background-effect` protocol).
You can also enable it manually with the `blur true` background effect [window](./Configuration:-Window-Rules.md#background-effect) or [layer](./Configuration:-Layer-Rules.md#background-effect) rule.

Setting the `off` flag will disable all blur, both requested by the window, and configured in window rules.

```kdl
blur {
    off
}
```

#### `passes` and `offset`

`passes` controls the number of downsample/upsample passes for dual kawase blur.
More passes produce a larger, smoother blur, but cost more GPU resources.

`offset` is the pixel offset multiplier for each pass.
Offset `1` is the original dual kawase blur.
Larger values produce a smoother blur, at no additional GPU cost.

However, setting `offset` too big will produce visual artifacts.
You will need to increase `passes` to be able to use a bigger `offset` without artifacts.

When configuring blur, try increasing `offset` first (since it doesn't cause any extra GPU load) until you start getting artifacts.
Then, if you still need smoother blur, increase `passes` by 1.
Keep doing this until you get the desired visuals. 

```kdl
blur {
    passes 3
    offset 3.0
}
```

#### `noise`

Amount of noise to add on top of the blur.

This is helpful to reduce color banding artifacts.

```kdl
blur {
    noise 0.02
}
```

#### `saturation`

Color saturation applied to the blurred background.

Values above `1` increase saturation; values below `1` reduce it.

```kdl
blur {
    saturation 1.5
}
```

### `glass`

<sup>Since: next release</sup>

Defaults for [glass](./Window-Effects.md#glass), which a surface turns on with `glass true` in its `background-effect {}` block.
Glass uses the passes, offset, noise and saturation of [`blur {}`](#blur).
Every option except `light-angle` can be overridden per surface in a `background-effect {}` block, see [the window effects page](./Window-Effects.md#glass).

```kdl
// These are the default values:
glass {
    // off
    refraction 28
    edge-width 26
    chromatic-aberration 0.35
    rim 0.7
    frost 0.3
    tint 0.08
    light-angle 315
}
```

#### `off`

Setting the `off` flag turns glass off everywhere: surfaces with `glass true` get plain blur instead.
This is useful to compare glass with plain blur, or to rule glass out when looking for a rendering bug.

A later config part, such as an [included file](./Configuration:-Include.md), can turn glass back on with `on`.

```kdl
glass {
    off
}
```

#### `refraction` and `edge-width`

Inside a band along the edge of the surface, the backdrop bends inward, so that what lies just beyond the edge shows inside the surface.
`edge-width` is the width of that band, and `refraction` is how far the backdrop bends at the very edge.
Both are in logical pixels, from `0` to `200`, and shrink with the window in the overview.

`refraction 0` turns the bend off.

```kdl
glass {
    refraction 28
    edge-width 26
}
```

#### `chromatic-aberration`

How far red and blue split in the bend, as a fraction of the bend, from `0` (no split) to `1`.

```kdl
glass {
    chromatic-aberration 0.35
}
```

#### `rim`

Brightness of the thin highlight along the rim, from `0` (no highlight) to `1`.

```kdl
glass {
    rim 0.7
}
```

#### `frost`

Mix from the sharp backdrop (`0`, clear glass) to the blurred backdrop (`1`, the same as plain blur).

```kdl
glass {
    frost 0.3
}
```

#### `tint`

Mix toward white, from `0` to `1`.
A little tint keeps text on the glass legible over a dark backdrop.

```kdl
glass {
    tint 0.08
}
```

#### `light-angle`

Direction of the light that the rim catches, in degrees clockwise from the top, from `0` to `360`, like the angle of a CSS gradient.
The default `315` lights the glass from the top-left.

The rim is brightest on the edges that face the light and on the edges opposite them.
The direction is the same for every glass surface, so neighboring surfaces are lit from the same side.

```kdl
glass {
    // Light from the top.
    light-angle 0
}
```
