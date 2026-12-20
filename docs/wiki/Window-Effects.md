### Overview

<sup>Since: 26.04</sup>

You can apply background effects to windows and layer-shell surfaces.
These include blur, xray, saturation, noise, and glass.
They can be enabled in the `background-effect {}` section of [window](./Configuration:-Window-Rules.md#background-effect) or [layer](./Configuration:-Layer-Rules.md#background-effect) rules.

![Screenshot with blur](./img/blur.png)

The window needs to be semitransparent for you to see the background effect (otherwise it's fully covered by the opaque window).
Focus ring and border can also cover the background effect, see [this FAQ entry](./FAQ.md#why-are-transparent-windows-tinted-why-is-the-borderfocus-ring-showing-up-through-semitransparent-windows) for how to change this.

### Blur

Windows and layer surfaces can request their background to be blurred via the [`ext-background-effect` protocol](https://wayland.app/protocols/ext-background-effect-v1).
In this case, the application will usually offer some "background blur" setting that you'll need to enable in its configuration.

You can also enable blur on the niri side with the `blur true` background effect window rule:

```kdl
// Enable blur behind the Alacritty terminal.
window-rule {
    match app-id="^Alacritty$"

    background-effect {
        blur true
    }
}

// Enable blur behind the fuzzel launcher.
layer-rule {
    match namespace="^launcher$"

    background-effect {
        blur true
    }
}
```

Blur enabled via the window rule will follow the window corner radius set via [`geometry-corner-radius`](./Configuration:-Window-Rules.md#geometry-corner-radius).
On the other hand, blur enabled through `ext-background-effect` will exactly follow the shape requested by the window.
If the window or layer has clientside rounded corners or other complex shape, it should set a corresponding blur shape through `ext-background-effect`, then it will get correctly shaped background blur without any manual niri configuration.

Windows can also blur their pop-up menus using `ext-background-effect`.
On the niri side, you can do it with a `popups` block inside [`window-rule`](./Configuration:-Window-Rules.md#popups) and [`layer-rule`](./Configuration:-Layer-Rules.md#popups).
See those wiki pages for examples and limitations.

Global blur settings are configured in the [`blur {}` config section](./Configuration:-Miscellaneous.md#blur) and apply to all background blur.

### Xray

Xray makes the window background "see through" to your wallpaper, ignoring any other windows below.
You can enable it with `xray true` background effect [window](./Configuration:-Window-Rules.md#background-effect) or [layer](./Configuration:-Layer-Rules.md#background-effect) rule.

Xray is automatically enabled by default if any other background effect (like blur) is active.
This is because it's much more efficient: with xray active, niri only needs to blur the background once, and then can reuse this blurred version with no extra work (since the wallpaper changes very rarely).

If you have an animated wallpaper, xray will still have to recompute blur every frame, but that happens once and shared among all windows, rather than recomputed separately for each window.

Xray does not see the images of [`workspace-backgrounds`](./Configuration:-Miscellaneous.md#workspace-backgrounds): it shows the workspace background color in their place.
Set `xray false` to show such an image through a translucent surface.

Xray does not see the [Scene](./Configuration:-Miscellaneous.md#scene) either: it shows the workspace background color in its place.
Set `xray false` to show the Scene through a translucent surface.

#### Non-xray effects (experimental)

You can disable xray with `xray false` background effect window rule.
This gives you the normal kind of blur where everything below a window is blurred.
Keep in mind that non-xray blur and other non-xray effects are more expensive as niri has to recompute them any time you move the window, or the contents underneath change.

> [!WARNING]
> Non-xray effects are currently experimental because they have some known limitations.
>
> - They disappear during window open/close animations and while dragging a tiled window.
> Fixing this requires a refactor to the niri rendering code to defer offscreen rendering, and possibly other refactors.

### Glass

Glass draws blur behind a surface and, inside the surface's rounded rectangle, makes it look like a sheet of glass:

- the backdrop bends inward in a band along the edge, so that what lies just beyond the edge shows inside it;
- a thin rim highlight is lit from one direction, the top-left by default, and from the opposite side;
- red and blue split slightly in the bend;
- frost mixes the sharp backdrop with the blurred one;
- a tint mixes the result slightly toward white.

Turn it on with `glass true` in a `background-effect {}` block.

```kdl
window-rule {
    match app-id="^Alacritty$"

    background-effect {
        glass true
    }
}
```

Unlike the other effects, glass defaults to non-xray when `xray` is unset.
Xray sees neither the [Scene](./Configuration:-Miscellaneous.md#scene) nor the images of [`workspace-backgrounds`](./Configuration:-Miscellaneous.md#workspace-backgrounds), so xray glass over either would bend a flat color.
Non-xray glass bends what is really behind the surface, including what lies just outside it, and it clamps at the edge of the output.
It costs what non-xray blur costs, and it has the same [known limitations](#non-xray-effects-experimental).
Set `xray true` to get the cheaper xray glass over a plain wallpaper.

`glass true` turns blur on for the surface, so you do not need `blur true` too.
A later rule with `glass false` turns glass off again.

Glass follows the window's [`geometry-corner-radius`](./Configuration:-Window-Rules.md#geometry-corner-radius).
It uses the passes, offset, saturation and noise of the [`blur {}` config section](./Configuration:-Miscellaneous.md#blur).
The bend and the width of its band are in logical pixels, so in the overview they shrink with the window.

The amounts of glass and the direction of the light are set for all surfaces in the [`glass {}` config section](./Configuration:-Miscellaneous.md#glass), which can also turn glass off everywhere.

A `background-effect {}` block can override `refraction`, `edge-width`, `chromatic-aberration`, `rim`, `frost` and `tint` for its surfaces.
This works in window rules, layer rules, the `popups {}` block of a rule, the [Drawer](./Configuration:-Drawer.md#background-effect) and [notifications](./Configuration:-Notifications.md#background-effect).
Rules merge option by option: a later rule overrides only the options that it sets, and an option that no rule sets comes from `glass {}`.
`light-angle` cannot be overridden, so that all glass surfaces are lit from the same side.

```kdl
// More frosted glass on terminals than on other windows.
window-rule {
    background-effect {
        glass true
    }
}

window-rule {
    match app-id="^Alacritty$"

    background-effect {
        frost 0.8
        rim 0.4
    }
}
```

### Implementation notes

The `ext-background-effect` protocol supports any wl_surface.
We currently implement it only for toplevels, layer surfaces, and pop-ups, which should cover the vast majority of what's actually used by applications.

For pop-ups, effects default to *non-xray* because pop-ups generally appear on top of windows.

In particular, the following surface types don't support `ext-background-effect`.
They can be implemented as the need arises.

- Subsurfaces. Would require implementing `clip-to-geometry` support for background effects.
- Lock surfaces. Not useful as it would just show our red locked session background.
- Cursor and drag-and-drop icon.
The main challenge here will be screencasts where the cursor is rendered separately.
This is problematic because non-xray effects require rendering the whole scene in one go rather than separately.
