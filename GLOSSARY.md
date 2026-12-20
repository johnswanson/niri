# Niri (personal fork)

The language of the features this fork adds to niri. Terms that upstream niri already defines (workspace, output, column, urgent) keep their upstream meaning.

## Language

**Drawer**:
The single, global area at the left or right screen edge that holds windows kept out of every workspace, laid out as its own scrolling strip of columns. It is open or closed, and it stays as it is when the workspace or the focused output changes.
_Avoid_: HUD, sidebar, panel, scratchpad

**Focus target**:
The place that navigation binds act on: the current workspace or the **Drawer**. Exactly one has focus at a time.

**Notification history**:
The list of past notifications, shown on demand. Planned for later, and separate from the **Drawer**.
_Avoid_: Notification drawer

**Positional background**:
The background image that belongs to a workspace's position on its output, not to the workspace. A workspace that moves to another position takes the background of that position. A named workspace may set its own image in place of it.
_Avoid_: Workspace wallpaper

**Scene**:
The single 3D world that every output shows behind its workspaces in place of **Positional backgrounds**. Either the Scene or the images are shown, never both.
_Avoid_: World, mesh, 3D wallpaper

**Viewpoint**:
A place in the **Scene** from which an output looks at it. Like a **Positional background**, a Viewpoint belongs to a workspace's position on its output, and a named workspace may set its own. Changing workspace moves the view from one Viewpoint to another.
_Avoid_: Location, pose, camera (the **Camera** is what moves between Viewpoints)

**Camera**:
The eye through which an output looks at the **Scene**. It rests at the **Viewpoint** of the active workspace, and travels from one Viewpoint to another when the workspace changes, so it can be anywhere on the way between them. Each output has its own.
_Avoid_: Viewpoint (a Viewpoint is a fixed place)

**Glass**:
A background effect that draws blur behind a surface and, within the surface's rounded rectangle, bends the backdrop along the edge and lights the rim. It is turned on per surface with `glass true`, and is set globally in `glass {}`.
_Avoid_: Liquid glass, lens, frosted glass (frost is one setting of Glass)
