# Glass is an effect of its own, built on blur

Glass needs everything that blur already computes (the copy of what is behind a surface, and its blurred version) and adds a bend at the edge, a rim highlight, a split of colors and a tint. It is a separate background effect, turned on with `glass true`, that turns blur on for its surface. Plain `blur true` draws exactly what it drew before. Glass is drawn only on a rounded rectangle: refraction needs the distance to the edge, and a rounded rectangle gives it from its size and corner radius. When a client sends its own blur region, that region gets plain blur. Glass defaults to non-xray, because xray shows a flat color in place of the Scene and Positional background images, and glass over them would bend a flat color.

## Considered options

- **Glass as options of blur.** Every blurred surface would gain refraction and rim settings. Rejected: plain blur and glass could not be used side by side, for example plain blur on a terminal and glass on the Drawer, and blur's behavior from upstream would change.
- **Glass on any shape, including a client's region.** Rejected for now: an arbitrary region needs a distance-field pass to know where its edge is.
- **Glass in xray mode by default, as blur is.** Rejected: cheaper, but over the Scene or a background image it shows nothing worth the effect.

## Consequences

- `glass true` and `blur false` in one block contradict each other and are a config error. From two different rules, glass wins.
- A window whose rule says `glass true` and that also sends a blur region gets plain blur, with no warning.
- Non-xray glass redraws whenever anything behind the surface changes, like non-xray blur, and its capture is larger by the refraction distance on each side.
