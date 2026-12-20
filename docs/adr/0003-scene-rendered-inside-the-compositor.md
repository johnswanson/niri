# The Scene is rendered inside the compositor

niri draws the Scene itself, with a small mesh renderer of its own, and not through a separate wallpaper program that listens to niri's IPC. Only the compositor knows how far a workspace switch has progressed at each frame, so only the compositor can move the view between Viewpoints in step with the switch animation and with a touchpad gesture. Only the compositor can later draw windows inside the Scene, hidden behind its geometry.

## Considered options

- **A wallpaper program on the background layer.** It needs no change to niri and could use a full 3D engine. Rejected: IPC reports that a switch happened and not its progress, so the view would move on its own clock, out of step with the windows, and windows could never join the Scene.

## Consequences

- niri contains a mesh renderer, which upstream niri does not have and which this fork maintains.
- The renderer stays small: it draws meshes whose lighting is already baked into their textures or vertex colors, and has no lights or shadows of its own.
- The Scene is drawn once per output, fixed to the screen, behind all workspaces. While the Scene is shown, a workspace has no background of its own, unlike a workspace with a Positional background.
- The Scene keeps its depth information, so that windows can later be hidden behind its geometry.
