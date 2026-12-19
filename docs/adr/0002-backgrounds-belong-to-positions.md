# A background belongs to a workspace position, not to a workspace

Dynamic workspaces have no lasting identity: they are created and removed as windows come and go, and the ones below a removed workspace move up. A background image is therefore assigned to a position on the output, from one ordered list that repeats past its end. A workspace that moves to another position takes the image of that position, with a crossfade. A named workspace does have a lasting identity, so it may set its own image, which follows it.

## Considered options

- **Backgrounds on named workspaces only.** Rejected: dynamic workspaces are the ones in daily use, and they are where the cue for "where was I" is wanted.

## Consequences

- Emptying a workspace changes the image of every workspace below it. This happens through ordinary use: niri removes an empty workspace when the user leaves it.
