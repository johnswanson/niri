# The Scene: a 3D world behind the workspaces

Terms in bold are defined in `GLOSSARY.md`. Two decisions have records in `docs/adr/`: 0002 (a background belongs to a position) and 0003 (the Scene is rendered inside the compositor). This spec builds on `docs/specs/0001-backgrounds-drawer-notifications.md`.

This spec covers stage one: the **Scene** as a background. Stage two, in which windows are drawn inside the Scene during a workspace switch, has its own design session after stage one runs.

## Problem Statement

**Positional backgrounds** tell me which workspace I am on, but each one is a separate flat picture. Nothing connects one workspace to the next, so a switch does not feel like going anywhere, and I have no sense of where a workspace is in relation to the others.

## Solution

niri can show a **Scene** behind the workspaces in place of Positional backgrounds: one 3D world, loaded from a file and shown on every output. Each workspace position has a **Viewpoint** in the Scene. A workspace switch moves the view from one Viewpoint to the next, in step with the switch animation and with a touchpad gesture, so that changing workspace reads as moving through a place.

niri ships a generator for an example Scene, a hall of columns and colored windows with six Viewpoints, so that the feature can be tried without an authored file.

## User Stories

### Showing a Scene

1. As a niri user, I want to name a Scene file in my config, so that every output shows a 3D world behind its workspaces.
2. As a niri user, I want the Scene to replace the Positional background images on every output, so that the two never fight for the same space.
3. As a niri user, I want one Scene shared by all my outputs, so that the file is loaded once and two monitors look into the same world.
4. As a niri user, I want niri without a Scene in its config to behave exactly as it does today, so that the feature costs me nothing when I do not use it.
5. As a niri user, I want to darken the Scene by an amount I set, so that a bright or busy Scene does not hurt the legibility of my windows.
6. As a niri user, I want the Scene drawn with smooth edges, so that fine geometry does not shimmer when the view moves.
7. As a niri user, I want the Scene to keep its proportions on any output shape, so that an ultrawide monitor shows more of the world and not a stretched one.
8. As a niri user, I want a background layer-shell client to draw above the Scene, as it does above a Positional background today, so that the stacking rules do not change. A client that I place within the backdrop is the exception: the Scene stands where the backdrop is, and hides it.

### Viewpoints

9. As a niri user, I want to list Viewpoint names in order in my config, so that position 1 on each output looks from the first, position 2 from the second, and so on.
10. As a niri user, I want positions past the end of the list to start again from the first Viewpoint, so that every workspace has one however many I open.
11. As a niri user, I want a named workspace to set its own Viewpoint, so that the view follows that workspace wherever it moves.
12. As a niri user, I want a workspace that moves to another position to take the Viewpoint of that position, so that Viewpoints follow the same rule as Positional backgrounds.
13. As a niri user, I want the view to travel to the new Viewpoint when a workspace's position changes without a switch, so that the change reads as motion and not as a cut.

### Moving through the Scene

14. As a niri user, I want a workspace switch to move the view from the old Viewpoint to the new one, so that a switch feels like moving through a place.
15. As a niri user, I want the view to follow a touchpad workspace gesture finger for finger, so that a half-finished swipe leaves me halfway along the route.
16. As a niri user, I want a switch across several workspaces to pass through each Viewpoint in between, so that the route through the Scene matches the order of my workspaces.
17. As a niri user, I want the route between Viewpoints to be a smooth curve, so that the view does not turn sharply at each one.
18. As a niri user, I want the view to move with the same timing as the workspace switch, with no settings of its own, so that the view and the windows never fall out of step.
19. As a niri user, I want the Scene to stay fixed to the screen while the windows slide over it, so that the Scene reads as the world and the windows as things in front of it.
20. As a niri user, I want the Scene to be completely still when no switch is in progress, so that it costs no GPU time and no battery at rest.
21. As a niri user, I want the view to stay still when I scroll between columns, so that ordinary work does not redraw the Scene.

### The overview

22. As a niri user, I want the Scene to fill the whole output behind the workspace miniatures in the overview, so that the overview looks like panes floating in the world.
23. As a niri user, I want the overview to show the Scene from the Viewpoint of the active workspace, so that opening the overview does not move me.
24. As a niri user, I want each miniature to carry a faint tint, so that I can see where a workspace's bounds are over the Scene.
25. As a niri user, I want the view to move as I change workspace inside the overview, so that the overview and the normal view behave alike.

### Window effects

26. As a niri user, I want a window with background blur and `xray false` to show the blurred Scene, so that blur works over a Scene as it does over a Positional background.
27. As a niri user, I want the xray effect to show the workspace background color, as it does over a Positional background, so that the two kinds of background follow one rule.

### Loading and failure

28. As a niri user, I want niri to start at once and show my Positional backgrounds while the Scene loads, so that a large file never delays my session.
29. As a niri user, I want the Scene to fade in when it is ready, so that its arrival is not a flash.
30. As a niri user, I want niri to keep my Positional backgrounds and show a notice that names the file when the Scene cannot be loaded, so that a bad file costs me only the Scene.
31. As a niri user, I want a notice when my config names a Viewpoint that the file does not contain, so that I can fix the name.
32. As a niri user, I want a config reload that changes the Scene file to keep the old Scene on screen until the new one is ready, so that a reload never shows a blank background.
33. As a niri user, I want a config reload that changes only Viewpoints or dimming to apply without loading the file again, so that tuning is quick.
34. As a niri user, I want `niri validate` to warn about a Scene file that cannot be read or that lacks a named Viewpoint, so that I learn of a mistake before I reload.
35. As a niri user, I want `niri validate` to warn when a Scene needs more memory than a limit I set, so that an oversized file does not quietly eat the RAM that my integrated GPU shares.

### The Scene file

36. As a Scene author, I want one wiki page that states exactly what niri accepts, so that I can build a file that works without reading niri's code.
37. As a Scene author, I want to deliver one binary glTF file, so that the mesh, its textures, and its cameras travel together.
38. As a Scene author, I want to bake lighting into textures or into vertex colors, so that the Scene looks the way I lit it and niri needs no lights.
39. As a Scene author, I want to place Viewpoints as named cameras in the file, so that I frame each view in my 3D tool and the config refers to it by name.
40. As a Scene author, I want niri to load my file exactly as given, so that what I see in my tool is what niri shows.
41. As a Scene author, I want the wiki page to say that neighboring Viewpoints need a clear line between them and that the list repeats, so that I author the route as a loop that passes through no walls.

### The example

42. As a niri user, I want a ready-made example Scene with six Viewpoints, so that I can set the feature up before I have a Scene of my own.
43. As a niri developer, I want the example generated and not stored as a binary, so that the repo stays small and the example can change with the renderer.
44. As a niri developer, I want the example to be the Scene of the visual tests, so that the thing I check by eye is the thing a user sets up.

### Fog

45. As a niri user, I want to set a fog color and a fog density, so that a deep Scene reads as deep and its far edge is hidden.
46. As a niri user, I want a config reload that changes only the fog to apply without loading the file again, so that I can tune the fog while I look at it.
47. As a Scene author, I want the wiki page to say what fog does to the look of my file, so that I know that a user's fog can hide what is far and can stand in for a sky.

### Compressed textures

48. As a niri user, I want a Scene with large textures to take about a quarter of the memory on the GPU, so that a detailed Scene fits in the RAM that my integrated GPU shares.
49. As a Scene author, I want to deliver textures as blocks that the GPU draws without unpacking them, with their mip levels, so that niri holds them at the size that I gave them.
50. As a Scene author, I want niri to name what is wrong with a compressed texture that it cannot use, so that I know whether to transcode it, to write it without supercompression, or to add its mip levels.
51. As a niri user, I want a notice, and no broken picture, when my GPU cannot draw the compressed textures of a Scene, so that I know why the Scene is missing.
52. As a niri user, I want `niri validate` to count a compressed texture at its real size and to warn of one without all its mip levels, so that the memory warning is true and a flickering texture is explained.
53. As a Scene author, I want the wiki page to say which compressed form niri accepts and how to make it, so that I can compress the textures of a file that already works.

## Implementation Decisions

### General

- The work lands on the `scene` branch, which starts from `backgrounds-drawer-notifications`, in a module that upstream does not have.
- niri renders the Scene itself. See ADR 0003.
- The Scene module has a core with no GL in it, and a thin renderer on that core. The core holds three things: the reader that turns the bytes of a Scene file into meshes, textures, and Viewpoints; the assignment of a Viewpoint to a workspace; and the camera path. The renderer uploads what the reader produced and draws it.

### The Scene file

- The file is one binary glTF file (`.glb`).
- The renderer draws textured triangles: the base color texture multiplied by the vertex color and by the base color factor of the material, where each may be absent. It has no lights, no shadows, and no other material properties. Lighting is baked by the author.
- Textures are PNG or JPEG, decoded with the image library that Positional backgrounds already use, and uploaded uncompressed with mipmaps. The renderer honors the wrap modes of a texture and not its filters. A picture is decoded once, however many textures of the file use it.
- A texture can instead be a KTX2 file of BC7 blocks, which the GPU draws without unpacking them: 1 byte per pixel in place of 4. The reader takes the blocks and the mip levels out of the KTX2 container as they are, with a parser of its own and no new library, and the renderer uploads them as they are, in the sRGB form of the format. ADR 0004 records why the blocks are BC7 and not Basis Universal data, which would need a transcoder.
- A texture names its KTX2 file through the glTF extension `KHR_texture_basisu` or as its plain picture. Both are a convention of niri: the extension allows only Basis Universal data. When a texture names a KTX2 file through the extension and another picture beside it, the reader takes the KTX2 file if it can use it and the other picture if it cannot. In the second case niri says so, since the texture then takes the memory of an uncompressed one: a warning in the log when the file is loaded, and a warning of `niri validate`, each with the number of the texture and the fault of the KTX2 file. The reader refuses a KTX2 file of Basis Universal data, of another format, with supercompression, or with levels of the wrong length, and says which.
- The mip levels of a compressed texture come from its file, since the GPU cannot make them. A texture with fewer levels than a full chain is drawn from the levels that it has, and `niri validate` warns of it.
- The reader does not ask whether a GPU can draw BC7: the renderer asks the GL context at upload. Where the context cannot, the upload fails, the Scene is not shown, and the notice of a Scene that cannot be uploaded is raised. niri has no decoder for the blocks and does not fall back to one: a fallback would take the memory that the author meant to save, on the machine with the least of it.
- A compressed texture that is larger than the GPU allows is drawn from its largest mip level that fits. If none fits, the upload fails.
- On a GL context that has only OpenGL ES 2 without support for textures of any size, a texture whose width or height is not a power of two gets no mipmaps and does not repeat.
- A Viewpoint is a named perspective camera in the file. Its position, its direction, and its vertical field of view come from the file. The horizontal extent follows the shape of the output. The clip planes do not come from the file: niri draws what lies between 0.1 and 1000 units in front of the camera.
- The reader refuses a file with a Viewpoint from which no picture can be drawn, and names the camera: one that looks in no direction, one whose field of view is not between 0° and 180°, and one whose position is not a finite number.
- niri does not reduce, repair, or re-bake a file, with one exception: a texture that is larger than the GPU allows is shrunk to fit, with a warning in the log. A compressed texture is not shrunk: its largest levels are left out.
- The reader refuses a file whose meshes have more than 16 million vertices or 48 million indices together, where a mesh counts once for each node that uses it. A small file can use one mesh in very many nodes, and without the bound such a file could take all the memory.
- The reader accepts a tree of nodes of any depth.
- A wiki page states this contract in full. It is the instruction for whoever authors a Scene, person or agent.

### Viewpoints and the camera path

- The Viewpoint of a workspace is a function of (its own Viewpoint if it is named and has one, otherwise its position on its output, taken modulo the length of the list). This is the rule of ADR 0002.
- The camera path of an output is a smooth curve through the Viewpoints of its positions, in position order. The curve passes through each Viewpoint exactly. Position and direction are both interpolated.
- The camera's place on the path is the fractional workspace position that the monitor already computes for drawing a switch, so an animation, a gesture, and a spring overshoot all move the camera with no further work.
- A workspace's position can change without a switch, for example when niri removes an empty workspace above it. The camera's place on the path then carries a correction that starts at the old place and animates to zero with the workspace-switch animation settings, so that the view travels and does not cut.
- Such a change can also take away the part of the path where the camera was, as when a named workspace brings its own Viewpoint to the position where the camera was. The camera then travels in a straight line from the spot where it was to the place where it belongs, with the same animation settings. The straight line is not part of the path, so it can pass through geometry.
- The camera does not travel when it would show the same picture without: the Viewpoints around its new place are the ones that were around its old place, as when the active workspace takes its own Viewpoint along to another position.
- The camera cuts when the workspace-switch animation is off, when a config change gives its place another Viewpoint, and when a workspace gets or loses the name that carries an own Viewpoint.
- The travel is not one of the layout's animations. It keeps an output drawing only while a Scene is on screen, and nothing that waits for the layout's animations or for the transitions of the windows waits for it.
- Scrolling between columns does not move the camera.

### Rendering

- The Scene is drawn once per output into an offscreen target with a depth buffer, and the result is placed behind all workspaces, fixed to the screen. While the Scene is shown, a workspace draws no background of its own.
- The offscreen target is redrawn only when the camera, the output size, the dimming, the fog, or the Scene changes. At rest the output reuses it, and niri's damage tracking sees an unchanged element.
- The target uses 4× antialiasing where the GL context supports it, and none where it does not.
- The depth of the last drawn frame stays available after drawing. Stage one does not read it. Stage two uses it to hide windows behind geometry.
- Dimming multiplies the Scene's color toward black by the configured amount. The color is multiplied as the screen holds it, sRGB-encoded, so the result is that of a black surface of that opacity over the Scene.
- Fog is off unless the config gives it a density above 0. With fog, a surface at the distance d from the camera keeps exp(-density × d) of its own color and takes the rest from the fog color. Where the view meets no triangle, the picture has the fog color, so the far edge of a Scene does not show as a cut. Without fog that place is black.
- The distance of the fog is the length of the straight line from the camera to the surface, not the depth in the view. The fog on a surface therefore stays as it is while the camera turns.
- The fog mixes linear colors: the surface's color before it is encoded to sRGB, and the fog color converted from the sRGB in which the config writes it. That is how the light of a surface and the light of a haze mix, and it is what a 3D tool shows an author. Dimming comes after the fog and the encoding, so it darkens the fogged picture as a whole, fog color included.
- The Scene shader is compiled twice, with the fog and without it, and a Scene without fog is drawn by the program without it. So a Scene without fog pays nothing for the fog in a frame, and its picture is that of the shader as it was before fog existed, whatever a GPU computes for a fog of density 0. The cost that remains without fog is the second compilation, once for each upload of a Scene.
- Fog changes only what the offscreen target holds. The overview tint, the fade-in, blur, and xray work on that target as they do without fog.
- In the overview, the Scene fills the output from the Viewpoint of the active workspace, in the place where the backdrop is drawn today. Each workspace miniature draws the workspace background color at partial opacity as its tint.
- Background effects in xray mode keep showing the workspace's background color, not the Scene, as they do with Positional backgrounds. The docs say that `xray false` shows the Scene through a translucent surface.
- A background layer-shell client draws above the Scene. The Scene stands in the place of the backdrop on every output, also outside the overview, so it hides the backdrop color and every layer-shell surface that a layer rule places within the backdrop.

### Loading

- The file is read and its textures are decoded on a separate thread. Upload to the GPU happens on the main thread, when the first frame draws the Scene.
- Every load ends in a result, also when the reader fails in a way that it did not foresee.
- Until the Scene is ready, Positional backgrounds are shown. When the Scene becomes ready it fades in with the existing background crossfade animation settings. A Scene that takes the place of another Scene appears at once, without a fade.
- A failed load keeps the Positional backgrounds and raises the config error notice with a text of its own that names the file, as a failed background image does. So does a Scene that loads and then cannot be uploaded to the GPU.
- A Viewpoint name that the file does not contain raises the same kind of notice, and the Scene is not shown. niri decides this when a Scene becomes ready and when the config changes, not in each frame.
- niri looks at the file only when it loads the config. A reload that changes the file path, or after which the file has another modification time, loads the new Scene in the background and replaces the old one when ready. Until then the old Scene stays on screen, seen from the Viewpoints of the old config. When the new file fails to load, the old Scene goes too, and the Positional backgrounds are shown.
- A reload that changes only Viewpoints, dimming, or fog does not read the file.
- The Scene is loaded once and shared by all outputs. Each output has its own camera and its own offscreen target.

### Config

- A top-level `scene` block holds: the file path (resolved as a background image path is), the ordered list of Viewpoint names, the dimming amount, the fog, and the memory limit for the validate warning, which is 1024 MiB by default. The fog is a block with a color, written as other colors of the config are, and a density from 0 to 100 per unit of the file. The default density is 0, which is no fog, and the default color is black. The alpha of the color is not used. Without the block, or without a path, the feature is off.
- Without a list of Viewpoint names, the positions take the Viewpoints of the file in the order in which the file holds them.
- A named workspace may name its own Viewpoint.
- `niri validate` warns when the file cannot be read, when a named Viewpoint is missing from it, when a compressed texture lacks mip levels, when a texture is drawn from its PNG or JPEG picture because its KTX2 file cannot be used, and when the estimated memory of the loaded Scene exceeds the limit. The estimate counts the two copies that niri holds, one on the GPU and one in main memory: 72 bytes for a vertex, 8 bytes for an index, and about 9.3 bytes for a pixel of a PNG or JPEG texture, which is the pixel twice and its share of the mipmaps once. A compressed texture counts the bytes of the mip levels that its file has, twice: about 2.7 bytes for a pixel of a BC7 texture with all its levels.
- A wiki example that names a file that does not exist must still parse.

### The example Scene

- A generator in this repo builds the example: a hall with a tiled floor, two rows of columns, side walls with tall colored windows, and an apse, colored by vertex colors with baked shading and no textures. Its six Viewpoints form a loop: down the nave, around the apse, and back along the aisles.
- The generator is the source. The file is not stored in the repo. A user runs the generator with the `niri example-scene` subcommand, which writes the file to a path and prints the names of the Viewpoints.
- A second generated Scene, a floor of textured tiles, exists only for the tests of the textures.
- The hall's geometry and Viewpoints come from the prototype at `.scratch/scene-prototype/overview-prototype.html`. Its shader computes shading and a color tint per frame; the generator bakes both into the vertex colors. The prototype's fog is not in the file: fog is a setting of the config. The commented `scene` example of the default config and the visual-tests cases give the hall a dark blue fog of density 0.025. The prototype's density was 0.014, on sRGB values; on linear colors the greater density gives about the same look.

## Testing Decisions

A good test here states a behavior that a user can observe (which Viewpoint a position has, where the view is halfway through a switch, which notice a bad file raises) and does not assert on private fields or call order. Each test must be able to fail: it is checked against the behavior being absent before it is trusted.

- **Scene core tests (one new seam).** The core is tested directly with plain values and bytes, with no GL. The reader: the example Scene yields its meshes and six named Viewpoints; a file with textures yields them decoded; a truncated file, a file that is not glTF, and a file with no cameras each yield the right error. The camera path: at a whole position the camera is exactly at that Viewpoint; between two positions it is between them and the curve is continuous across a Viewpoint; a list shorter than the number of positions repeats. The memory estimate: a known file gives a known figure, and so does a file with compressed textures. The KTX2 parser: a file written out byte by byte after the KTX 2.0 specification yields its size and its block, and each thing that niri cannot use is refused by name. Prior art: the notification core tests.
- **Layout operation tests (existing seam).** After any sequence of operations, each workspace's Viewpoint equals the function of its name and position, as the existing test does for Positional backgrounds. A targeted sequence covers a position change without a switch: the camera's place starts at the old Viewpoint and ends at the new one.
- **Compositor fixture tests (existing seam).** The fixture runs the whole compositor and can inspect what an output draws. It covers: with a ready Scene, an output draws the Scene and no workspace background; a file that fails to load leaves the Positional backgrounds and raises the notice. Prior art: the existing background and Drawer render fixture tests.
- **Config parse tests (existing seam).** Snapshot tests of parsed config cover the `scene` block and the named-workspace key, including the rejected cases.
- **Visual test cases (existing, manual).** The visual-tests app gets a case that shows the example Scene and switches between Viewpoints, and a case for the overview, for checking by eye. The fixture can also render an output with a real GL renderer and read back its pixels, so fixture tests check the renderer itself: the colors of the example hall, which way up the picture is, the field of view, the depth test, and the GL state that a draw must leave as it found it. A compressed texture is generated in code, as the other test files are: a BC7 block of one color is written by hand. The pixel tests show its colors on screen through the real upload, show that the mip levels on screen are those of the file, and show the notice on a GL context that is made to report no BC7. On a machine whose GL context cannot draw BC7 the pixel tests say that they are skipped.

## Out of Scope

- **Stage two:** windows drawn inside the Scene during a workspace switch. It has its own design session. Stage one only keeps the depth information that it will need.
- Compressed textures other than BC7 in KTX2: Basis Universal data, which needs a transcoder, the formats of phone GPUs (ASTC, ETC2), the older desktop formats (BC1, BC3), supercompressed KTX2 files, and DDS files. ADR 0004 gives the reasons.
- Compressing a texture in niri, and unpacking a compressed texture on a GPU that cannot draw it.
- Fog other than one color and one density for the whole Scene: fog that begins at a distance, fog that thins with height, and fog that the file sets.
- Camera movement when scrolling between columns, and any motion at rest.
- Lights, shadows, animation inside the Scene, and Scenes published as Gaussian splats.
- Finding, licensing, and preparing a scan of a real place. niri's part is the file contract.
- Building Scene files. Another agent does that from the wiki page.
- A separate Scene per output, a list of Viewpoints per output, and turning the Scene off for one output. Positional backgrounds have no per-output setting either.
- The Scene seen through the xray effect.
- Acceptance by upstream niri.

## Further Notes

- A 4096×4096 PNG or JPEG texture takes about 149 MiB of the RAM that an integrated GPU shares: 85 MiB on the GPU with its mipmaps, and 64 MiB in main memory. A detailed Scene of such textures can take 1 GB or more. The validate warning exists for this. The same texture as BC7 with all its mip levels takes 21 MiB in each copy, 43 MiB together. Compressed textures were first left out for the weight of a Basis Universal transcoder, and were built without one.
- niri keeps the main-memory copy of a compressed texture, as it keeps that of every texture, to upload the Scene again when the GL context is replaced. Dropping it after upload would halve what a compressed texture takes, and would mean reading the file again for a new context. This was not built.
- BC7 was run on the AMD integrated graphics of the development machine, and was not run on the Intel graphics of the target laptop. Mesa's list of features gives the desktop OpenGL extension for BC7 as done for its Intel drivers; it does not list the OpenGL ES extension that niri asks for. ADR 0004 has the wording of the list.
- Fog was first left out, to be decided after seeing the hall in niri without it. The hall looked flatter than in the prototype, part of whose depth comes from fog, and fog was built.
- niri removes an empty workspace when the user leaves it, and every workspace below moves up one position. With a Scene this shows as motion: after a switch away from an empty workspace, the view travels to the next Viewpoint and then back by one. This follows from ADR 0002 and was accepted in discussion. How it feels in use is not yet known.
- In stage one the windows slide vertically while the camera moves along its own route, so the two motions do not agree. This was accepted, and stage two exists to remove it.
- The names of config keys were not fixed in discussion, beyond the `scene` block itself. They are the implementer's to choose in niri's existing style.
- The target laptop has integrated graphics. No frame rate was measured for this design. The estimate that 1 to 2 million unlit triangles hold 60 fps on it rests on general knowledge of that class of GPU, and the first build on the laptop should check it.
