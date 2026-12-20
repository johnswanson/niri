# Glass: a background effect that bends light at its edge

Terms in bold are defined in `GLOSSARY.md`. ADR 0005 records why **Glass** is an effect of its own, built on blur, drawn only on rounded rectangles, and non-xray by default. The look was agreed against a WebGL prototype that runs niri's blur passes beside a glass panel; the prototype's shader is quoted under Implementation Decisions.

## Problem Statement

Background blur makes a translucent surface readable, but it reads as frosted plastic: a flat, soft-edged patch with nothing at its border to say that it is a thing in front of the world. Apple's liquid glass shows that a few cheap optical cues at the edge (light bending in, a thin highlight, a slight split of colors) make a panel read as a physical sheet of glass. The Drawer, notifications, bars and launchers in my setup would look better with that material, and today niri cannot draw it.

## Solution

niri gains a background effect, **Glass**, that any surface with a `background-effect {}` block can turn on with `glass true`. Glass draws niri's existing blur and adds five things inside the surface's rounded rectangle: refraction in a band along the edge, a rim highlight lit from one global direction, chromatic aberration in the bend, a frost amount that mixes the sharp backdrop with the blurred one, and a tint toward white. A new top-level `glass {}` section sets the defaults and the light direction; window and layer rules, the Drawer and notifications can override the five amounts and the edge width. Glass works in non-xray mode, which it uses by default, so it bends the Scene and Positional backgrounds rather than a flat color; `xray true` remains available over a plain wallpaper.

## User Stories

### Turning glass on

1. As a niri user, I want to write `glass true` in a window rule's `background-effect {}`, so that the matching windows get glass behind them.
2. As a niri user, I want to write `glass true` in a layer rule's `background-effect {}`, so that a bar or a launcher gets glass.
3. As a niri user, I want to turn glass on for the Drawer in its own `background-effect {}` block, so that the Drawer reads as a sheet of glass over the workspace.
4. As a niri user, I want to turn glass on for notifications in their `background-effect {}` block, so that notifications match the Drawer.
5. As a niri user, I want glass on a window's pop-ups through the existing `popups` block of a rule, so that a menu matches its window.
6. As a niri user, I want `glass true` to turn blur on for that surface without my also writing `blur true`, so that one line gives me the whole effect.
7. As a niri user, I want surfaces without `glass true` to look exactly as they do today, so that adding the feature changes nothing I did not ask for.
8. As a niri user, I want a niri config with no glass in it to behave exactly as today, so that the feature costs nothing when unused.
9. As a niri user, I want an unset `glass` to mean off, so that no client can turn glass on behind my back.
10. As a niri user, I want `glass false` in a later rule to turn off glass that an earlier rule turned on, so that rules combine as they do for blur.

### What glass looks like

11. As a niri user, I want the backdrop near the edge of a glass surface to bend inward, so that the surface reads as a lens and not as a flat patch.
12. As a niri user, I want the bend to happen only in a band along the edge, whose width I set, so that the middle of the surface stays undistorted and readable.
13. As a niri user, I want to set how far the backdrop bends at the very edge, so that I can choose between a subtle and a strong lens.
14. As a niri user, I want a thin highlight along the rim, brightest on the edges that face the light and on the edges opposite them, so that the surface catches light like glass.
15. As a niri user, I want red and blue to split slightly in the bend, by an amount I set, so that the edge has the color fringe of real glass, and I want to be able to set it to zero.
16. As a niri user, I want a frost amount that goes from clear glass (the sharp backdrop) to full blur, so that I can choose how much the glass hides what is behind it.
17. As a niri user, I want a tint toward white, by an amount I set, so that text on the glass stays legible over a dark backdrop.
18. As a niri user, I want glass to use the same saturation and noise as blur, set in `blur {}`, so that one setting does the same thing for both effects.
19. As a niri user, I want glass to use the blur passes and offset of `blur {}`, so that the frosted part of glass matches plain blur.
20. As a niri user, I want glass to follow the window's `geometry-corner-radius`, so that the glass has the same rounded corners as the window.
21. As a niri user, I want sensible defaults (refraction 28 px, edge width 26 px, chromatic aberration 0.35, rim 0.7, frost 0.3, tint 0.08), so that `glass true` alone looks like the prototype I approved.

### The light

22. As a niri user, I want to set the direction of the light once, as `light-angle` in degrees in `glass {}`, so that every glass surface on screen is lit from the same side.
23. As a niri user, I want the angle to count clockwise from the top, with 315 (the top-left) as the default, so that it reads like a CSS gradient angle.
24. As a niri user, I want rules unable to set their own light direction, so that two neighboring glass surfaces never have highlights on different sides.

### Tuning per surface

25. As a niri user, I want a window or layer rule to override refraction, edge width, chromatic aberration, rim, frost and tint, so that a terminal can be more frosted than a launcher.
26. As a niri user, I want the Drawer's and notifications' `background-effect {}` blocks to override the same six options, so that they can differ from my windows.
27. As a niri user, I want an option that no rule sets to fall back to `glass {}`, and then to the built-in default, so that I only write what I change.
28. As a niri user, I want later rules to override earlier ones option by option, so that glass options merge like blur's noise and saturation.

### Turning glass off globally

29. As a niri user, I want `glass { off }` to turn glass off everywhere, with surfaces that had `glass true` falling back to plain blur, so that I can compare the two or rule glass out of a rendering bug with one line.
30. As a niri user, I want a later config part to turn glass back on with `glass { on }`, so that included config files combine as they do for `blur {}`.

### Xray and the backgrounds of this fork

31. As a niri user, I want glass to default to non-xray when `xray` is unset, so that glass bends the Scene or the Positional background behind it, not a flat color.
32. As a niri user, I want `xray true` to still work with glass, so that I can choose the cheaper mode over a plain wallpaper.
33. As a niri user, I want glass in xray mode to bend the wallpaper, including what lies just outside the surface, so that xray glass has the same look as non-xray glass.
34. As a niri user, I want non-xray glass to bend in what lies just outside the surface, so that the edge shows the world beyond it and not a smeared copy of its own border.
35. As a niri user, I want a glass surface near the edge of the output to clamp at the output's edge, so that nothing undefined appears in the bend.

### Shapes

36. As a niri user, I want glass drawn only on the rounded rectangle of a rule or of the Drawer and notifications, so that the edge distance that refraction needs is always well defined.
37. As a niri user, I want a client that sends its own blur region through `ext-background-effect` to get plain blur on that region even when a rule says `glass true`, so that glass never covers parts the client meant to leave clear.
38. As a niri user, I want a client's blur region to keep working exactly as today, so that apps with custom shapes are not broken by the feature.

### Config errors and conflicts

39. As a niri user, I want `glass true` with `blur false` in the same `background-effect {}` block to be a config error that names the block, so that a contradiction I wrote is caught when the config loads.
40. As a niri user, I want `blur false` from one rule and `glass true` from another to give glass on the windows that both match, with no warning, so that "no blur in general, glass on this app" works.
41. As a niri user, I want an out-of-range glass value to be a config error, as an out-of-range blur value is, so that a typo does not silently produce a strange look.
42. As a niri user, I want an unknown key in `glass {}` to be a config error, so that a misspelled option does not silently do nothing.

### Motion, zoom and animation

43. As a niri user, I want refraction and edge width in logical pixels that shrink with the surface when the overview zooms out, so that a small window does not look like a thick lens.
44. As a niri user, I want glass to follow a window as it moves and resizes with no stale pixels left behind, including in the band just outside the surface that the bend reads from, so that moving a window never leaves trails.
45. As a niri user, I want glass to accept the gaps that non-xray blur has today (it disappears during open and close animations and while a tiled window is dragged), so that v1 ships without waiting for upstream's refactor of offscreen rendering.
46. As a niri user, I want glass to cost no GPU time when nothing behind or on the surface changes, so that a glass bar at rest costs nothing.

### Documentation

47. As a niri user, I want a Glass section in the Window Effects page of the wiki, so that I can find how to turn glass on and what each option does.
48. As a niri user, I want the `glass {}` section described beside `blur {}` in the configuration reference, so that both global sections are in one place.
49. As a niri user, I want the wiki to state that glass wins over `blur false` from another rule, and that a client's own blur region gets plain blur, so that neither surprises me.

## Implementation Decisions

### Config

- A new top-level `glass {}` section, decoded and merged like `blur {}`: an `off` flag that a later part can clear with `on`, and the options `refraction`, `edge-width`, `chromatic-aberration`, `rim`, `frost`, `tint` and `light-angle`. Defaults: refraction 28, edge width 26, chromatic aberration 0.35, rim 0.7, frost 0.3, tint 0.08, light angle 315.
- Refraction and edge width are logical pixels. Chromatic aberration, rim, frost and tint are amounts. The light angle is in degrees, clockwise from the top. Ranges are the implementer's to choose, in the style of the existing bounded floats. The prototype allowed a negative refraction (a bend the other way); whether the config allows it was not discussed.
- The shared background-effect type, and its rule part, gain a `glass` flag (unset, true or false) and optional overrides of the six options other than the light angle. They merge option by option, later over earlier, by the same pattern as blur's noise and saturation. Because the Drawer and notifications reuse the same type, they get glass with no code of their own.
- `glass true` together with `blur false` in one decoded block is a decode error. The check runs where the block is decoded, so it cannot see conflicts between rules.
- The light angle exists only in `glass {}`; the rule part has no light key.

### Resolving the effect of a surface

The effective effect of a surface is computed once from the merged rule, the client's request and the global sections:

1. Glass is on when the merged `glass` is true and `glass {}` is not off.
2. If glass is on, blur is on, whatever the merged `blur` says.
3. If glass is on and the merged `xray` is unset, xray is off. With glass off, xray keeps its present default (on when any effect is active).
4. If the client sent its own blur region, glass is dropped and the region gets plain blur.
5. Each glass option is the rule's override, else the `glass {}` value, else the default.

### Rendering

- Glass is drawn by a new shader program, beside the program that today applies saturation, noise and the rounded clip to the blurred texture. The glass program takes two textures, the sharp copy of what is behind and the blurred copy, because frost mixes them. Both modes already keep both copies: the non-xray framebuffer effect keeps its blit after blurring, and the xray buffer keeps its offscreen texture beside its blurred one. Because the existing single-texture draw call cannot bind a second texture, the glass draw binds its textures itself, as the blur passes do.
- The shape is the surface's clip rectangle and corner radius, as a signed distance. The edge normal is the gradient of the distance, by central differences.
- Refraction and edge width are converted to physical pixels with the scale at which the surface is drawn, including the zoom of the overview, as the corner radius is.
- The non-xray framebuffer capture grows by the refraction distance on each side, so that the bend reads real pixels from outside the surface, and is clamped to the output as the capture is today. The damage that the effect reports grows by the same margin.
- In xray mode the shader samples the backdrop texture by its position in the whole backdrop, so that the bend reaches outside the surface's own part of it.
- To keep merges from upstream small, the glass code lives in new modules and a new shader file. Upstream's blur, post-processing and framebuffer-effect code gain only the hooks that select the glass program and widen the capture.

The prototype's glass shader encodes the look that was approved. Trimmed to its decisions (`g` is the outward edge normal, `e` the distance inside the edge, `L` the light direction, and the three samples are taken from the mix of sharp and blurred that frost sets):

```glsl
float t = clamp(1. - e / edgeW, 0., 1.);       // 1 at the edge, 0 past the band
float bend = refr * t * t;                     // px; sample further out near the edge
vec2 q = (p + g * bend) / res;
vec2 dc = g * bend * chroma * .5 / res;        // red out, blue in
vec3 c = vec3(src(q + dc).r, src(q).g, src(q - dc).b);
c = mix(c, vec3(1.), tint);
float spec = pow(abs(dot(g, L)), 3.);          // lit edges and the edges opposite them
float line = 1. - smoothstep(0., 1.6 * dpr, e); // the rim line, about 1.6 px
c += rim * (line * .85 + .12 * t) * (.2 + .8 * spec);
```

The prototype scaled saturation by 0.6 for glass. The implementation drops that factor and uses `blur.saturation` as it is.

## Testing Decisions

A good test states what a user can see (the color of a pixel near the edge, an error on a config) and does not assert on private fields, uniform values or call order. Each test is checked against the behavior being absent before it is trusted: a pixel test must fail with glass turned off, and a damage test must fail with the margin not added.

The tests use the seams that exist; glass adds none.

- **Config parse tests (existing seam).** Snapshot tests of parsed config cover `glass {}` with each option, `off` and `on` across parts, the rule overrides, the Drawer's and notifications' blocks, the error for `glass true` with `blur false` in one block, out-of-range values and an unknown key. Merge tests cover later rules over earlier ones, option by option. Prior art: the Drawer's background-effect parse and merge tests in niri-config.
- **Compositor fixture pixel tests (existing seam).** The fixture runs the whole compositor, renders an output with the real GL renderer and reads back pixels, as the tests of blur over the Scene do. A transparent window with glass stands over a backdrop of two flat colors split at a known line. The tests cover:
  - With glass off, the window shows plain blur (the control).
  - With refraction set and frost 0, a pixel just inside the edge shows the color from beyond the edge, and a pixel in the middle shows the sharp backdrop.
  - With every glass amount at zero and frost 1, glass draws the same pixels as plain blur.
  - The rim on the edge that faces the light is brighter than the rim on an edge at right angles to it, and moving `light-angle` swaps them.
  - Tint moves a pixel in the middle toward white by the set amount.
  - Glass defaults to non-xray: over the Scene, the window shows the Scene and not the workspace background color.
  - A client blur region gets plain blur even under `glass true`.
  - `glass { off }` gives plain blur on a surface with `glass true`.
  - Damage: after a glass window moves, the rendered output equals a fresh render of the same state, including the margin outside the window. This is the test most likely to catch a quiet regression.
  - The overview: zoomed out, the band of refraction shrinks with the window.

  Prior art: the tests of blur over the Scene, and the Drawer render tests.
- **Visual test case (existing, manual).** The visual-tests app gets a case that shows glass over stripes and text, to compare by eye with the prototype.

## Out of Scope

- A tint that adapts to the brightness of what is behind. Seen in the prototype and left out of v1. In niri it could change only the tint, not the color of an app's text.
- Glass shapes that merge and morph into each other, and highlights that react to motion or the pointer. Seen in the prototype and not wanted.
- Glass on a client's own blur region, or on any shape other than a rounded rectangle.
- A way for a client to request glass. No protocol exists for it.
- A light direction per surface, a tint color other than white, and more than one light.
- Fixing the disappearance of non-xray effects during open and close animations and tiled drags.
- Glass on subsurfaces, lock surfaces, the cursor and drag icons, which do not support background effects today.
- Acceptance by upstream niri.

## Further Notes

- The prototype is a claude.ai artifact, "Liquid glass prototype", owned by the user. Its blur panel runs the same down and up passes as niri's blur, so the comparison with plain blur is faithful; its glass panel is a single full-screen pass over a sample backdrop, not niri's render path.
- In non-xray mode glass costs what non-xray blur costs, plus a capture that is larger by the refraction margin on each side, plus one more texture fetch per sample for frost. No frame rate was measured.
- The sign of refraction in the prototype samples outward, so the world beyond the edge bends into the glass. Whether the config should allow the opposite sign was not decided.
- Glass in xray mode over the Scene or a Positional background image shows a bent flat color, because xray does not see either. The default of non-xray for glass exists for this; the wiki should say so.
