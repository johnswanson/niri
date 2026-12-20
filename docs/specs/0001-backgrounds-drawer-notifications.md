# Positional backgrounds, the Drawer, and built-in notifications

Terms in bold are defined in `GLOSSARY.md`. Two decisions have records in `docs/adr/`: 0001 (the notification server lives inside the compositor) and 0002 (a background belongs to a position).

## Problem Statement

I use niri on one screen at a time: a 57-inch ultrawide at my desk, or the laptop panel. Three things get in my way.

1. I lose track of where I am. Every workspace looks the same behind its windows, so nothing tells me which one I am on or where I left a piece of work.
2. A notification does not lead anywhere. A popup appears, and then I have to hunt for the window that sent it. Niri cannot help, because it never sees notifications: they go to a separate daemon.
3. Apps that I consult all day, such as Slack and my notes, have no good home. On a workspace they are far from the work they relate to. I want to read a message, go to the workspace it is about, do the work there, and answer the message, without the message app being part of any workspace.

## Solution

Three features in a personal fork of niri, each in its own module and behind config.

1. **Positional backgrounds.** Each workspace position on an output shows its own image, taken from one ordered list. A named workspace can set an image of its own.
2. **The Drawer.** One global area at the left or right screen edge that holds windows kept out of every workspace. A bind opens and closes it. When it opens, the workspace's visible strip narrows and no window is resized. The Drawer is a second **focus target**: one bind moves focus between it and the workspace, and navigation binds work the same in both.
3. **Built-in notifications.** Niri owns the notification bus name and draws the popups. It matches each notification to a window and marks that window urgent. A bind focuses the most recently marked urgent window, wherever it is, including inside the closed Drawer.

## User Stories

### Positional backgrounds

1. As a niri user, I want to list background images in my config, so that each workspace position shows a different picture.
2. As a niri user, I want position 1 to take the first image, position 2 the second, and so on, so that the picture tells me which position I am on.
3. As a niri user, I want positions past the end of my list to start again from the first image, so that every position has a picture.
4. As a niri user, I want one list shared by all outputs, so that I configure it once.
5. As a niri user, I want a workspace that moves up a position to take that position's image, so that images always follow positions.
6. As a niri user, I want that change to crossfade, so that I can see that the position changed and not be startled.
7. As a niri user, I want to turn the crossfade off in the animations config, so that I can have an instant change.
8. As a niri user, I want a named workspace to set its own image, so that a workspace with a lasting identity keeps its picture wherever it moves.
9. As a niri user, I want a named workspace without its own image to take the positional one, so that nothing is left blank.
10. As a niri user, I want each image scaled to cover the output and cropped, so that it fills the screen at any resolution. PNG and JPEG files are accepted.
11. As a niri user, I want the image to move with its workspace during a workspace switch and in the overview, so that it reads as part of the workspace.
12. As a niri user, I want a missing or unreadable image to fall back to the background color and raise a notice that names the image as the problem, so that a typo does not break my session and I know what to fix.
13. As a niri user, I want a config reload to pick up changes to the list, so that I can adjust it without restarting.
14. As a niri user who lists no images, I want niri to behave exactly as before, so that the feature costs nothing when unused.

### The Drawer: shape and appearance

15. As a niri user, I want one global Drawer, so that I never have a second, different Drawer on another output.
16. As a niri user, I want to choose the left or right edge in config, so that the Drawer sits where I want it.
17. As a niri user, I want to set the Drawer's width as a proportion of the output width, defaulting to one third, so that it suits my screen.
18. As a niri user, I want opening the Drawer to narrow the workspace's visible strip without resizing any window, so that my windows keep their sizes.
19. As a niri user, I want the view to scroll when the Drawer opens only as far as needed to keep the focused workspace column visible, and not at all when that column is already clear of the Drawer, so that the Drawer never hides what I am working in and the focused window does not move without need.
20. As a niri user, I want the Drawer to slide in and out, so that I can see where it comes from.
21. As a niri user, I want the Drawer's windows to stay inside the working area, and its panel to run behind my bar over the full height of the output, so that the Drawer's windows never cover my bar and the panel leaves no gap above or below itself.
22. As a niri user, I want the Drawer to stay open or closed when I switch workspaces, so that Slack stays beside whatever I go to.
23. As a niri user with two outputs, I want the open Drawer to move to the output that has focus, so that it follows me.
24. As a niri user, I want the Drawer to have its own background color, opacity, and background effect, so that I can make it a blurred glass panel.
25. As a niri user, I want the default Drawer background to be an opaque color slightly different from the workspace background, so that its boundary is visible.
26. As a niri user, I want an open Drawer with no windows to show as an empty panel, so that I can see that it is open.
27. As a niri user, I want the Drawer hidden while a fullscreen workspace window has focus, as the bar is, and shown over that window for as long as the Drawer itself has focus, so that a fullscreen video is undisturbed and Slack is still one key away.
28. As a niri user, I want floating workspace windows to draw above the Drawer and stay where they are, so that a floating window is never hidden by it and I can still move it.
28a. As a niri user, I want closing the Drawer to scroll the view back to where it was before opening, provided that I did not scroll or change the focused column in between, so that opening and closing the Drawer does not make the view drift.
28b. As a niri user, I want columns that extend past the visible area on the Drawer's side to pass under the Drawer unclipped, so that a translucent Drawer shows what is beneath it.
28c. As a niri user, I want a column wider than the narrowed view to keep its width, with its left edge at the left edge of the visible area, so that no window is resized and the start of its content stays visible.
28d. As a niri user, I want a Drawer that was open when a fullscreen window took focus to be hidden and not closed, so that it is back when that window loses focus or leaves fullscreen.

### The Drawer: layout inside

29. As a niri user, I want the Drawer to hold a scrolling strip of columns, so that it works like a small workspace.
30. As a niri user, I want to set the default column width for the Drawer, defaulting to its full width, so that I can show one column or two on a wide screen.
31. As a niri user, I want the usual column and window binds (resize, consume, expel, tabbed display, move column left and right) to work on Drawer columns, so that I do not learn a second set.
32. As a niri user, I want a dialog from a Drawer window to float above the Drawer, centered on its parent, so that a small dialog is not stretched into a column.
33. As a niri user, I want a Drawer window that asks for fullscreen to get windowed fullscreen inside its column, so that a call's fullscreen view works and nothing in the Drawer covers the output.

### The Drawer: focus

34. As a niri user, I want a bind that toggles the Drawer open and closed, so that I can call it up at any time.
35. As a niri user, I want a config option that decides whether opening the Drawer focuses it, defaulting to off, so that I can try both behaviors.
36. As a niri user, I want a bind that moves focus between the workspace and the Drawer, so that I choose where my keys go.
37. As a niri user, I want that focus bind to open and focus the Drawer when it is closed, so that one key takes me to Slack.
38. As a niri user, I want that focus bind to do nothing when the Drawer holds no windows, so that focus is never sent to nothing.
39. As a niri user, I want focus to return to the workspace window I left when I toggle focus back, so that I resume where I was.
40. As a niri user, I want the Drawer to remember its focused window while focus is on the workspace, so that I return to the same conversation.
41. As a niri user, I want left and right binds to move between Drawer columns while the Drawer has focus, so that navigation is the same in both focus targets.
42. As a niri user, I want workspace-switch binds, pressed while the Drawer has focus, to change the workspace behind it and leave focus in the Drawer, so that I can look at other workspaces while I stay in Slack.
43. As a niri user, I want output-switch binds, pressed while the Drawer has focus, to move the Drawer to that output and leave focus in it, so that the same rule holds across outputs.
44. As a niri user, I want closing the Drawer while it has focus to return focus to the workspace, so that my keys always go somewhere visible.
45. As a niri user, I want a click on a Drawer window to focus the Drawer, and a click on a workspace window to focus the workspace, so that the mouse works as expected.
46. As a niri user, I want any action that focuses a named window (focus by id, the recent-windows switcher, the urgent-window bind) to open the Drawer when that window is in it, so that such an action always reaches its window.
47. As a niri user, I want Drawer windows to appear in the recent-windows switcher, so that I can reach them the way I reach any window.

### The Drawer: getting windows in and out

48. As a niri user, I want a window rule that opens matching windows in the Drawer, so that Slack and my notes start there.
49. As a niri user, I want that rule to be a default and not a lock, so that I can still move such a window out.
50. As a niri user, I want an action that moves the focused workspace window into the Drawer, so that I can put any window there.
51. As a niri user, I want an action that moves the focused Drawer window out, landing as a new column on the current workspace, so that I can take a window back.
52. As a niri user, I want the move-column-to-workspace and move-column-to-output actions, used on a Drawer column, to take it out to that target, so that the existing binds give me a way out too.
53. As a niri user, I want a new window without the rule to open on the workspace even when the Drawer has focus, so that a link clicked in Slack does not put a browser in the Drawer.
54. As a niri user, I want to drag a tiled window into the open Drawer and see the usual insert hint between its columns, so that dragging works as it does on a workspace. A floating window that I drag stays floating on its workspace and rests above the Drawer.
55. As a niri user, I want holding a dragged window at the closed Drawer's edge to open the Drawer, so that I can drop a window into a closed Drawer.
56. As a niri user, I want a Drawer that a drag opened to close again when I drop the window elsewhere, so that an aborted drag leaves things as they were.
57. As a niri user, I want to drag a Drawer window out onto the workspace, so that the mouse works in both directions.
58. As a niri user, I want all of this dragging to work in the normal view and in the overview, so that it never silently fails in one of them.
59. As a niri user, I want the Drawer to behave in the overview as the bar does: at full size on its edge, open or closed as it was, drawn above the workspace miniatures and their floating windows, with its windows still taking clicks and keys, so that I can answer a message without leaving the overview.

### The Drawer: urgency and IPC

60. As a niri user, I want a thin line in the urgent color along the closed Drawer's screen edge while a window inside it is urgent, so that I know something in the Drawer wants me.
61. As a script or bar author, I want each window in IPC to say whether it is in the Drawer, so that a bar can show what is there.
62. As a script or bar author, I want to read whether the Drawer is open and to receive an event when that changes, so that a bar can reflect it.
63. As a script author, I want every Drawer bind to exist as an IPC action, so that I can drive the Drawer from scripts.

### Notifications

64. As a niri user, I want niri to act as the notification server, so that notifications can be tied to windows.
65. As a niri user, I want a popup with the summary and plain-text body in one corner of the focused output, so that I can read it.
66. As a niri user, I want to choose the corner, so that popups do not cover what matters to me.
67. As a niri user, I want a popup to expire after the app's timeout, or my default when the app gives none, so that popups do not pile up.
68. As a niri user, I want critical notifications never to expire, so that I cannot miss them.
69. As a niri user, I want a limit on visible popups with the rest queued, so that a burst does not fill my screen.
70. As a niri user, I want an app that replaces or closes its own notification to update or remove the popup, so that what I see is current.
71. As a niri user, I want niri to match a notification to a window by the sender's process id, then by its desktop-entry hint or app name against window app ids, so that the right window is found for most apps.
72. As a niri user, I want only the most recently focused window to be chosen when several match, so that one message does not light up six browser windows.
73. As a niri user, I want the matched window marked urgent, so that I can see which window wants me.
74. As a niri user, I want a popup with no matching window still to show, so that I lose no notification.
75. As a niri user, I want the popup to show even when the matched window has focus, so that I see a message from another channel of the app I am in.
76. As a niri user, I want a bind that focuses the most recently marked urgent window, whether an app's own request or a notification marked it, so that one key takes me to whatever wants me.
77. As a niri user, I want repeated presses of that bind to step back through older urgent windows, so that I can work through them.
78. As a niri user, I want that bind to open the Drawer and focus the window when the window is in the Drawer, whatever my focus-on-open setting, so that a Slack notification is one key away.
79. As a niri user, I want a click on a popup to focus the matched window and invoke the app's default action, so that the app opens the right conversation.
80. As a niri user, I want a click on a popup with no matched window to invoke the default action and dismiss it, so that clicking always does something sensible.
81. As a niri user, I want a bind that dismisses all popups, so that I can clear the corner at once.
82. As a niri user, I want to set popup opacity and a background effect such as blur, so that popups match the rest of my desktop.
83. As a niri user, I want a config key that blocks popups out of screencasts, off by default as it is for other surfaces, so that I can hide message previews when I share my screen.
84. As a niri user, I want no popups while the session is locked, with the matched window still marked urgent, so that nothing is readable on the lock screen and I can still find the window afterward.
85. As a niri user, I want to turn the built-in server off in config, so that I can run another notification daemon.
86. As an application, I want niri to report which notification capabilities it supports, so that I know what it will do with my notification. Niri reports `actions` although it shows no buttons, because some apps attach their default action only to a server that reports it (see story 79).

## Implementation Decisions

### General

- The work lands in a personal fork, in three modules that upstream does not have, so that rebasing onto upstream stays cheap.
- Build order: positional backgrounds, then the Drawer, then notifications. Each is usable before the next starts. Notifications depend on the Drawer for the closed-Drawer urgency line and for the urgent-window bind opening the Drawer.

### Positional backgrounds

- Config: a top-level ordered list of image paths, and an image key on a named workspace. An empty list disables the feature.
- Each workspace already owns its background as a solid-color buffer. The image replaces what that buffer draws, so it moves with the workspace in a switch and in the overview with no further work.
- The image for a workspace is a function of (its own image if it is named and has one, otherwise its position on its output, taken modulo the list length). It is recomputed whenever positions change.
- Images are PNG or JPEG, decoded through the `image` crate with only those two features enabled. A decoded image is cached per path and shared across workspaces and outputs. Each output scales it to cover and crops.
- Background effects in xray mode keep showing the workspace's background color, not the image. The docs say that `xray false` shows the image through a translucent surface.
- A change of image on a live workspace crossfades. The crossfade has its own entry in the animations config.
- A background layer-shell client draws above the image, as it does above the color today. The docs say to stop running one.
- A load failure falls back to the color and raises the config error notice with a text of its own that names the image. `niri validate` warns about an image that cannot be read. A wiki example that names a file that does not exist must still parse.

### The Drawer

- The Drawer is owned by the layout as a whole, beside the monitors, and not by any monitor or workspace. It is drawn on the active output.
- It reuses the scrolling-space type that workspaces use for its strip of columns, and the floating-space type for its dialog layer.
- Before the Drawer is added, a prefactor with no change in behavior routes three kinds of code through shared lookups: actions on the focused window or column, lookups of the workspace that holds a given window (which today assume that one exists), and visits of all windows that go by way of the workspaces.
- The layout holds which **focus target** has focus. Every layout action that acts on "the focused window or column" resolves through it. The Drawer and the workspace each keep their own focused window while the other has focus.
- Rule for binds while the Drawer has focus: binds that change what is behind it (workspace switch, output switch) leave focus in it. Focus leaves only by the focus toggle, closing the Drawer, a mouse click on the workspace, or an action that focuses a named workspace window.
- Niri uses one area per workspace both to size columns and to place the view. The Drawer gives view placement its own area, the visible area: the working area less the Drawer's width, on every workspace of the Drawer's output while the Drawer is open. Sizing keeps the full working area, so no window is resized, and a window that opens while the Drawer is open is sized against the full width, as are preset widths.
- When the Drawer opens, the view scrolls only as far as needed to keep the focused column inside the visible area. Closing restores the earlier view position under niri's existing rule for a remembered view position (one per workspace, forgotten on a focus change or a scroll).
- A column wider than the visible area keeps niri's existing rule for a column wider than the view: its left edge lines up with the left edge of the area.
- Workspace content is not clipped at the Drawer's inner edge. Columns pass under the Drawer.
- Centering the focused column centers it within the visible area. Floating windows keep the full working area.
- Render order on the Drawer's output in the normal view, bottom to top: workspace tiled windows, the Drawer and its columns, the Drawer's dialogs, floating workspace windows. Layer-shell surfaces keep their present places. Pointer hit-testing follows the same order.
- Over a focused fullscreen workspace window the Drawer follows niri's rule for floating windows: it is hidden unless it has focus. When shown there it has the same geometry as in the normal view, and the fullscreen window stays fullscreen with the bar's layer hidden.
- In the overview the Drawer is not zoomed. It is drawn above all workspace content, floating windows included, and its windows receive real input.
- A fullscreen request from a Drawer window is answered with the existing windowed-fullscreen state. True fullscreen is never applied to a Drawer window, whether the request comes from the app, from a window that maps already fullscreen, from the open-fullscreen rule, or from the fullscreen bind. Moving a fullscreen workspace window into the Drawer takes it out of fullscreen first.
- Config: a Drawer block with edge, width, default column width, focus-on-open, background color, opacity, and the existing background-effect block. A window rule key opens matching windows in the Drawer. New animation entries cover open and close.
- Actions: toggle, open, and close the Drawer; toggle focus between the Drawer and the workspace; move a window into the Drawer; move a window out of it. The existing move-column-to-workspace and move-column-to-output actions take a Drawer column out.
- Interactive move of a tiled window treats the Drawer as a drop target with the existing insert hint. A dragged floating window stays floating on its workspace. Holding a drag at the closed Drawer's edge opens it after a short delay, and it closes again if the drop lands elsewhere.
- The closed Drawer draws an urgent-color line on its edge while any window in it is urgent.
- IPC: a window field for Drawer membership, a readable Drawer open state, and an event on change. All new actions are IPC actions.
- Drawer state is not saved across a niri restart.

### Notifications

- Niri requests the `org.freedesktop.Notifications` name on the session bus unless the config turns the server off. See ADR 0001.
- The module has a core with no D-Bus and no rendering in it. The core takes a notification (sender process id, app name, hints, summary, body, timeout, replaces id) and a view of the windows, and yields the popup queue and the window to mark. The D-Bus interface and the renderer are thin layers on it.
- Supported: summary, plain-text body, expiry timeout, replacement by id, close, the three urgency levels, and the default action. The capabilities reply lists `body` and `actions`. `actions` is reported for the default action alone: apps built on Chromium attach a default action only when the server reports it, and without it a click on their popup cannot open the right content. An app may then send further actions, which niri does not show.
- Not supported: other action buttons, inline reply, images and icons, sounds, markup, persistence, do-not-disturb.
- Matching: sender process id against window process ids, then the desktop-entry hint, then the app name, against window app ids. Among several matches, the most recently focused. The match is made once, when the notification arrives.
- The matched window is marked with the existing urgent flag, which already refuses a focused window and clears on focus. Nothing else is stored on the window.
- Niri keeps the order in which windows became urgent, from any source, for the urgent-window bind.
- Popups are drawn by niri in a corner of the focused output, above windows, with text rendered as niri's other built-in overlays render it.
- While the session is locked, a notification marks its window and creates no popup.
- Config: a notifications block with off, position, default timeout, maximum visible, opacity, the background-effect block, and block-out-from (default: not blocked).
- Actions: focus the most recently marked urgent window; dismiss all popups.

## Testing Decisions

A good test here states a behavior that a user can observe (which window has focus, which image a position shows, which window is marked) and does not assert on private fields or call order. Each test must be able to fail: it is checked against the behavior being absent before it is trusted.

- **Layout operation tests (existing seam, primary).** The layout has a test harness that applies a sequence of operations to a layout of test windows and verifies invariants after each one, plus a property test that runs random sequences. The Drawer adds operations for each of its actions and extends the invariant check (exactly one focus target; a Drawer window is on no workspace; no Drawer window is fullscreen). Targeted sequences cover the focus stories. Positional backgrounds are tested here too: after any sequence, each workspace's image equals the function of its name and position.
- **Compositor fixture tests (existing seam).** The fixture runs the whole compositor with test clients and snapshot output. It covers what needs a real client: the open-in-Drawer window rule, a dialog of a Drawer window, a fullscreen request from a Drawer window, and focus after a client-driven change. Prior art: the existing window-opening, floating, and fullscreen fixture tests.
- **Config parse tests (existing seam).** Snapshot tests of parsed config cover every new block and key, including the rejected cases. Prior art: the config crate's existing parse snapshots.
- **Notification core tests (one new seam).** The core is tested directly with plain values: matching in each of its cases (process id, hint, name, several matches, none), replacement, close, expiry, the visible limit and queue, critical urgency, and the locked session. The D-Bus layer and the popup renderer have no automated tests, because they hold no decisions.
- **Visual test cases (existing, manual).** The visual-tests app gets cases for the image crossfade, the Drawer opening and closing, and a popup, for checking by eye.

## Out of Scope

- **Notification history**, and a do-not-disturb mode.
- Action buttons, inline reply, images, icons, sounds, and markup in notifications.
- Notification text drawn beside its window. The design does not prevent it, and nothing is built for it.
- Marking every window of an app on one notification.
- Backgrounds chosen per output, and fit modes other than cover.
- A Drawer on the top or bottom edge, more than one Drawer, and Drawer contents saved across a restart.
- Acceptance by upstream niri.

## Further Notes

- Emptying a workspace changes the image of every workspace below it, through ordinary use, because niri removes an empty workspace when the user leaves it. This was accepted. See ADR 0002.
- Matching by process id fails for Flatpak apps (the portal sends the notification) and for a notification sent from a terminal by a short-lived process. The name fallback covers some of these cases. An unmatched notification still shows its popup.
- The names of config keys and actions were not all fixed in discussion. Agreed names: `open-in-drawer`, `move-window-to-drawer`, `move-window-out-of-drawer`, `focus-drawer-toggle`, `focus-on-open`, `focus-urgent-window`, and the `notifications` block with `off`, `position`, `default-timeout-ms`, `max-visible`, and `block-out-from`. The remaining names are the implementer's to choose in niri's existing style.
