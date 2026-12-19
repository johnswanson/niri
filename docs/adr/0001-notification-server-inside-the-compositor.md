# The notification server lives inside the compositor

This fork owns `org.freedesktop.Notifications` and draws notification popups itself, where upstream niri leaves both to a separate daemon such as mako. A notification is useful to us mainly as a pointer to a window: niri matches the sender to a window, marks that window urgent, and can focus it. Only the compositor knows the windows, their processes, and where they are drawn, so the link is made there.

## Considered options

- **A separate daemon that tells niri over IPC which window to mark.** Rejected: only one process can own the bus name, so this daemon would replace mako anyway, and it would still depend on niri to show anything tied to a window.

## Consequences

- No other notification daemon can run alongside niri unless `notifications { off }` is set.
- Upstream is unlikely to accept this, so the feature stays in its own module to keep rebases cheap.
