<sup>Since: next release</sup>

A Scene is a 3D world that niri shows behind the workspaces.
niri loads it from one file that you name in the [`scene` section](./Configuration:-Miscellaneous.md#scene) of the config.
This page states what niri accepts as that file, what it takes from the file, and what it leaves out.
It is written for whoever builds the file in a 3D tool, and it does not assume that you know niri.

In short:

- The file is one binary glTF 2.0 file (`.glb`) that holds all of its data.
- niri draws its triangles with a base color texture, vertex colors, or both, and with nothing else.
- niri has no lights, so the lighting must be baked into those colors.
- Every perspective camera with a name is a Viewpoint, a place from which an output looks at the Scene.
- A workspace switch moves the view from one Viewpoint to the next along a curve, so the Viewpoints form a route.
- niri draws the file as it is: it does not reduce, repair, or re-bake it.

## The example Scene

niri can write an example Scene: a hall of columns and colored windows with six Viewpoints.
The directory that you name must exist.

```
$ niri example-scene ~/Scenes/hall.glb
Wrote the example Scene to "/home/user/Scenes/hall.glb".
Its Viewpoints, in order: entrance, nave, choir, apse, right-aisle, left-aisle.
```

This config shows the hall and gives the first six workspaces of every output one Viewpoint each, in the order of a walk around the hall.

```kdl
scene {
    file "~/Scenes/hall.glb"
    viewpoint "entrance"
    viewpoint "nave"
    viewpoint "choir"
    viewpoint "apse"
    viewpoint "right-aisle"
    viewpoint "left-aisle"
}
```

The hall is a small model of the rules on this page, and you can open it in a 3D tool.
The file is about 250 KB: one mesh with a color per vertex, no texture, and its lighting baked into those colors.

## The file

The file must be a binary glTF 2.0 file, the form that has the extension `.glb`.
niri does not read the text form of glTF (`.gltf`).

All data must be inside the file.
niri refuses a file when a mesh that it draws, or a texture that such a mesh uses, has its data in another file or in a URI.

niri reads one scene of the file: the one that the file names as its default, or the first scene when the file names none.
It reads every node of that scene with the node's position, rotation, and scale applied, and those of the node's parents.
Nodes outside that scene are not read.

niri refuses a file that is not valid glTF, also when the fault is in a part that niri does not draw.
It refuses a file that lists an extension under `extensionsRequired`, with two exceptions: `KHR_materials_unlit`, and `KHR_texture_basisu`, through which a texture names a [compressed picture](#compressed-textures).
A file that requires an extension for mesh compression, such as Draco or meshopt, is therefore refused.
An extension that the file lists only under `extensionsUsed` does not stand in the way: niri does not read its data.

### Geometry

niri draws the primitives that are lists of triangles (glTF mode 4, `TRIANGLES`).
It leaves out, without a warning, a primitive of another mode (points, lines, triangle strips, triangle fans) and a primitive without positions.

From a primitive niri reads the following.

| Data | Accepted types |
| --- | --- |
| `POSITION` | `VEC3` of floats |
| Indices | unsigned bytes, unsigned shorts, or unsigned ints. A primitive without indices is accepted too. |
| `COLOR_0` | `VEC3` or `VEC4` of floats, normalized unsigned bytes, or normalized unsigned shorts |
| The texture coordinates of the base color texture | `VEC2` of floats, normalized unsigned bytes, or normalized unsigned shorts |

niri refuses the file when one of these has another type, is a sparse accessor, is empty, reaches past the end of its data, or when an index names a vertex that the primitive does not have.

niri refuses a file whose meshes have more than 16 million vertices together, or more than 48 million indices, which are 16 million triangles.
A mesh that several nodes use counts once for each of those nodes, since niri stores it once for each.
The bound keeps a small file that uses one mesh in very many nodes from taking all the memory, and it is far above what a GPU draws smoothly.

niri draws both sides of every triangle.
It does not read the `doubleSided` setting of a material, and the winding order of a triangle does not matter.

### Color

The color of a point of a surface is the product of three things, each of which may be absent:

- the vertex color (`COLOR_0`),
- the base color texture of the material,
- the base color factor of the material.

The vertex colors and the base color factor are linear values, as glTF defines them.
A texture holds sRGB values, as PNG and JPEG store them.
niri multiplies the three as linear values, limits the result to the range from 0 to 1, and shows it in sRGB.
A surface with none of the three is white.

niri has no lights, no shadows, no reflections, and no sky.
What the file's colors and textures hold is what the screen shows, so the lighting must be baked into them by the author.
niri draws every material unlit, whether or not the material has the `KHR_materials_unlit` extension.

Every surface is opaque.
niri does not read the alpha of a vertex color, of a texture, or of the base color factor, and it does not read the alpha mode of a material.
A transparent part of a texture is drawn with the color that its pixels hold.

Where the view meets no triangle, the screen is black, or has the color of the fog if the user has set [fog](#fog).
Close the world around the Viewpoints, or give it a sky of triangles.

### Fog

The file holds no fog.
A user can set fog in the [`scene` section](./Configuration:-Miscellaneous.md#fog) of the config: one color and one density for the whole Scene.
With fog, a surface goes toward the fog color the farther it is from the view.
At a distance of `d` units it keeps `exp(-density × d)` of its own color, so a density of 0.025 leaves a surface half of its color at about 28 units and a tenth at about 92.
The distance is that of the straight line from the view to the surface.
The two colors are mixed as linear colors, before niri encodes the picture to sRGB.

Fog changes the look of a file in three ways:

- What is far is hidden, so a Scene that ends in the distance needs no wall there: its far edge fades into the fog color.
- Where the view meets no triangle the screen has the fog color, which then serves as a plain sky.
- A sky of triangles, a far wall, or any other far surface that should keep its colors is fogged like everything else. niri has no way to exempt a surface.

State the fog that a file was made for, color and density, beside its Viewpoint names when you hand the file over.
The density is per unit of the file, so a file at another scale needs another density.

### Textures

A texture's picture must be a PNG, a JPEG, or a KTX2 file of BC7 blocks, and it must be stored inside the file.
niri decodes a PNG or a JPEG and holds its pixels uncompressed.
It hands the blocks of a KTX2 file to the GPU as they are: see [Compressed textures](#compressed-textures).
niri tells the format from the picture's data, not from the type that the file states.
It refuses the file when a texture that a drawn mesh uses has a picture in another format, has a picture that cannot be decoded, or has no picture that niri reads, as a texture has whose only picture is given by an extension such as `EXT_texture_webp`.
A picture that no drawn mesh uses is not looked at.

niri reads only the base color texture of a material.
It honors the texture coordinate set that the material names for that texture.
If the mesh lacks that set, niri draws the mesh without the texture.

Of the sampler, niri honors the two wrap modes (repeat, mirrored repeat, clamp to edge).
It does not read the filters: every texture is drawn with mipmaps and trilinear filtering, and it is magnified with linear filtering.
niri uses no anisotropic filtering, so a texture on a surface that the view meets at a flat angle, such as a floor, looks blurred in the distance.

A picture with 16 bits per channel is reduced to 8 bits.
niri does not read the EXIF orientation of a JPEG, and it does not read the `KHR_texture_transform` extension.

A PNG or JPEG texture that is wider or taller than the GPU allows is shrunk in proportion to fit, and niri logs a warning.
The limit depends on the GPU, and every GPU with OpenGL ES 3 allows at least 2048 pixels.
niri refuses a picture that needs more than 512 MiB to decode, which a picture with 8 bits per channel and an alpha channel reaches at about 11,500 × 11,500 pixels.

On a GPU that has only OpenGL ES 2 without the `GL_OES_texture_npot` extension, a PNG or JPEG texture whose width or height is not a power of two is drawn without mipmaps and does not repeat.
A power of two for both avoids this.

### Compressed textures

A PNG or a JPEG is small in the file and large in memory: niri must unpack it, and a 4096 × 4096 picture then takes 85 MiB on the GPU.
A GPU can instead draw from blocks of 4 × 4 pixels that stay packed in its memory.
The same picture in BC7 blocks takes 21 MiB there, and looks nearly the same.
[Memory](#memory) has the figures.

niri accepts one such form: a KTX2 file whose format is BC7, which KTX2 calls `VK_FORMAT_BC7_SRGB_BLOCK` or `VK_FORMAT_BC7_UNORM_BLOCK`.
niri reads the colors of both as sRGB, as it does those of a PNG.
The KTX2 file must hold one flat picture and must not be supercompressed, with Zstandard or otherwise.
niri names the fault when it refuses a KTX2 file for any of this.

BC7 is a format of desktop GPUs.
niri draws it where the GPU's driver has the OpenGL ES extension `GL_EXT_texture_compression_bptc`, and asks the driver for that when it uploads the Scene.

- On the integrated graphics of AMD with Mesa, BC7 was tested and is drawn.
- On Intel graphics, BC7 was not tested.
  Mesa's [list of features](https://docs.mesa3d.org/features.txt) gives the desktop OpenGL extension for BC7, `GL_ARB_texture_compression_bptc`, as done for both of its Intel drivers: `iris`, and `crocus` from what the list calls gen7 on.
  The list does not have the OpenGL ES extension that niri asks for, so it does not settle whether niri draws BC7 there.
  Load a Scene with a compressed texture on the machine to find out: niri raises the notice below if it cannot draw it.

On a GPU that cannot draw BC7, niri does not unpack the blocks itself: it shows no Scene, and raises the notice `Failed to draw the Scene "…"`, as [Checking a file](#checking-a-file) describes.
`niri validate` uses no GPU and cannot warn of this.
A compressed texture also needs OpenGL ES 3.

#### Mip levels

niri cannot make the mipmaps of a compressed texture, so the KTX2 file must bring them as its mip levels.
niri draws a texture from the levels that its file has.
A texture without the smaller levels flickers where it is drawn small, as a far wall is while the view moves, and `niri validate` warns of it.
A compressed texture may have any width and height, and it repeats whatever they are.

A compressed texture that is wider or taller than the GPU allows cannot be shrunk.
niri draws it from the largest of its mip levels that fits, and logs a warning.
If no level fits, which is so when the file has no smaller levels, niri shows no Scene and raises the notice.

#### How a texture names a KTX2 file

A texture names a KTX2 picture in one of two places:

- In its `KHR_texture_basisu` extension, as `"extensions": { "KHR_texture_basisu": { "source": 3 } }`, where 3 is the index of the image.
  The texture may name a PNG or a JPEG in its plain `source` as well, for other programs.
  niri takes the KTX2 file if it can use it, and the plain picture if it cannot.
  The plain picture is not compressed, so niri then warns in its log when it loads the file, and `niri validate` warns too: both name the texture and say why the KTX2 file cannot be used.
- In its plain `source`, where a PNG would be.

Both are a convention of niri and not standard glTF.
`KHR_texture_basisu` is the glTF extension for KTX2 pictures, but it allows only Basis Universal data in them, which every program must transcode for its GPU when it loads the file.
niri has no transcoder, so it takes blocks that are already in the form of the GPU.
Other glTF programs therefore do not show the compressed textures of a niri Scene, and niri refuses a KTX2 file of Basis Universal data, with a message that says to transcode it.
Keep the file with the PNG pictures as the one that you edit.

#### Making a KTX2 file

The `ktx` tool of the [KTX-Software](https://github.com/KhronosGroup/KTX-Software) package of Khronos makes such a file from a PNG in two steps.
The first writes Basis Universal data with all mip levels, and the second transcodes it to BC7:

```sh
ktx create --format R8G8B8A8_SRGB --encode uastc --generate-mipmap wall.png wall-uastc.ktx2
ktx transcode --target bc7 wall-uastc.ktx2 wall.ktx2
```

Do not pass `--zstd` or `--zlib` to either step: they supercompress the file, and niri refuses it.
`niri validate` tells whether niri can use the result, once the file is in a Scene.

No exporter writes the KTX2 file into the `.glb` for you.
One way that should work, and that was not tested, is [glTF Transform](https://gltf-transform.dev/cli): its `uastc` command converts every picture of a `.glb` to Basis Universal data in a `KHR_texture_basisu` extension, and its `copy` command unpacks a `.glb` into a `.gltf` file with the pictures beside it, and packs it again.
Between the two `copy` runs, transcode each `.ktx2` file in place with `ktx transcode --target bc7`.

Not all of this was tested:

- The two `ktx` commands were run, with version 4.4.2 of the tool.
- The manual of the current version of the tool gives `uastc` as a deprecated name of the codec `uastc-ldr-4x4`. The command was not run with the new name.
- The way through glTF Transform was not tested, in whole or in part.
- No test of niri loads a file that these tools made. The tests of niri draw KTX2 files that they write themselves, after the KTX 2.0 specification.

### What niri does not read

niri does not read the following, and a file may contain them:

- normals, tangents, vertex colors other than `COLOR_0`, and texture coordinate sets that the base color texture does not use,
- every property of a material other than its base color texture and base color factor: metallic and roughness values and textures, normal, occlusion, and emissive textures, the emissive factor, the alpha mode, and `doubleSided`,
- animations, skins, and morph targets: the geometry is drawn where the nodes place it in the file,
- lights,
- orthographic cameras, cameras without a name, and of a perspective camera its aspect ratio and its near and far planes.

## Viewpoints

A Viewpoint is a perspective camera of the file that has a name.
Each workspace position on an output looks at the Scene from one Viewpoint.

The name of a Viewpoint is the name of the node that holds the camera, which is the name that a 3D tool shows for the camera object.
If the node has no name, the name is that of the camera itself.
A camera with neither name is not a Viewpoint, and neither is an orthographic camera.
The config refers to a Viewpoint by this name and compares names exactly, so give every Viewpoint its own name.
Of two Viewpoints with the same name, niri uses the one that comes first in the file.

niri refuses a file that has no Viewpoint.
It also refuses a file with a Viewpoint from which no picture can be drawn, and names the camera:

- a Viewpoint that looks in no direction, which is the case when its node or a parent of its node has a scale of zero along the axis of the view,
- a Viewpoint whose vertical field of view is not more than 0 and less than π radians (180°),
- a Viewpoint whose position is not a finite number.

A camera that is not a Viewpoint is not checked.

niri takes three things from a Viewpoint:

- its position,
- the direction in which it looks, which is the camera node's own -Z axis, as glTF defines it,
- its vertical field of view (`yfov`).

niri does not take the camera's roll: the view is always upright, with the +Y axis of the Scene up.
A Viewpoint may look straight up or straight down.

The horizontal extent of the view comes from the output and not from the file.
The view is as tall as the vertical field of view, and as wide as the shape of the output makes it: a wider output shows more of the Scene to the left and right, and a tall, narrow output shows less.
Compose each Viewpoint for the tallest and the widest output that will show it.

niri sets the clip planes itself and does not read the camera's.
It draws what lies between 0.1 and 1000 units in front of the view.
A surface nearer than 0.1 units is cut open, and nothing farther than 1000 units is drawn.
The place of a surface that is not drawn is black, or has the color of the [fog](#fog) if the user has set one.

### Scale and axes

glTF defines the +Y axis as up and one unit as one meter.
niri relies on the +Y axis to keep the view upright.
It gives the unit no meaning beyond the clip planes, so any scale serves at which the world lies between 0.1 and 1000 units from every Viewpoint and from the route between them.
A 3D tool in which another axis is up, such as Blender, converts the axes when it exports glTF.

## The route

The config lists Viewpoint names in the order of the workspaces: the first workspace of an output looks from the first name, the second from the second, and so on.
Without a list in the config, the order is that in which the file holds the Viewpoints: the order of its nodes, with the children of a node directly after it.
The order of the nodes is hard to control in a 3D tool, so name the Viewpoints and list them in the config.

During a workspace switch the view travels from the Viewpoint of the one workspace to the Viewpoint of the other.
It passes through the Viewpoint of every workspace in between, and it is exactly at a Viewpoint when the switch ends.
Two Viewpoints that are next to each other in the list are therefore neighbors, and the view travels between them.

niri does not check what lies between two neighbors: the view passes through any wall, column, or floor on its way.
Lay out the Viewpoints so that the way between each two neighbors is clear.

The way is a curve, not a straight line.
The view passes through a Viewpoint in the direction of the line from the neighbor before it to the neighbor after it, so the curve bends away from the straight line between two neighbors, more so where the route turns sharply.
Leave room beside the straight line.

The direction of the view turns from the one Viewpoint's direction to the other's, the short way around, and stays upright.
The vertical field of view changes evenly from the one value to the other.
Each leg between two neighbors takes the same share of a switch, however long it is, so the view moves faster on a long leg.
Legs of similar lengths give an even pace.

Make the route a loop: the last Viewpoint of the list and the first one are neighbors too.
An output with more workspaces than the list has names starts the list again, so the workspace after the last Viewpoint looks from the first.
A touchpad gesture or a springy animation can also push the view a little past the first or the last workspace of an output, and the view then moves on along the route toward the Viewpoint that the list gives there: before the first workspace that is the last name of the list.

### Off the route

The view can leave the route in one case.
A workspace can come to another position without a switch, for example when niri removes an empty workspace above it, and the view then travels along the route to the Viewpoint of the new position.
But when the change puts another Viewpoint where the view was, the route no longer passes that spot, and the view travels in a straight line from where it was to the Viewpoint where it belongs.
This happens only when the config gives a [named workspace its own Viewpoint](./Configuration:-Named-Workspaces.md#viewpoint) and that workspace moves.

The two ends of the straight line need not be neighbors in the list, and the view passes through whatever lies between them.
If the Scene is meant for own Viewpoints, give every Viewpoint a clear line to every other one, as an open hall does and a row of closed rooms does not.

## Memory

niri holds the geometry of a Scene and its PNG and JPEG textures uncompressed.
The size of the `.glb` file says little about the memory that such a Scene takes, since PNG and JPEG are compressed and niri stores every vertex in one fixed form.
A [compressed texture](#compressed-textures) is the exception: it takes in memory what it takes in the file.

- A vertex takes 36 bytes, whatever the file stores for it: 12 for the position, 16 for the color, and 8 for the texture coordinates.
- An index takes 4 bytes, whatever its type in the file, and a primitive without indices gets one index per vertex.
- A PNG or JPEG texture takes its width × its height × 4 bytes, and one third more with its mipmaps.
- A BC7 texture takes its width × its height × 1 byte, and one third more with all its mip levels.

| Texture | PNG or JPEG, without mipmaps | PNG or JPEG, with mipmaps | BC7, with all mip levels |
| --- | --- | --- | --- |
| 1024 × 1024 | 4 MiB | 5.3 MiB | 1.3 MiB |
| 2048 × 2048 | 16 MiB | 21.3 MiB | 5.3 MiB |
| 4096 × 4096 | 64 MiB | 85.3 MiB | 21.3 MiB |
| 8192 × 8192 | 256 MiB | 341.3 MiB | 85.3 MiB |

niri holds the Scene twice: once on the GPU, and once in main memory, to upload it again when the GPU context is replaced.
A PNG or JPEG texture has its mipmaps on the GPU and not in main memory.
A BC7 texture has the mip levels of its file in both.
On a GPU that shares the main memory, as an integrated GPU does, both copies come out of the same RAM.
For such a machine, count 72 bytes per vertex, 8 bytes per index, for each PNG or JPEG texture its width × its height × 9.3 bytes, and for each BC7 texture with all its mip levels its width × its height × 2.7 bytes.
A 4096 × 4096 texture is then 149 MiB as a PNG and 43 MiB as BC7.

What counts is what niri draws:

- A mesh that several nodes use is stored once for each of those nodes.
- A picture is stored once however many meshes and however many glTF textures use it.
  The exception is a picture whose textures have different wrap modes: it is stored once for each combination of wrap modes.
- A picture that no drawn mesh uses takes no memory.
- A texture that niri had to shrink for the GPU still takes its full size in main memory, and so does a compressed texture of which the GPU holds only the smaller mip levels.

niri does not make a Scene smaller.
It draws every triangle of the file each time it draws the Scene, with no levels of detail and no culling, and it uploads every texture at its full size up to the GPU's limit.
It does not compress a texture: a PNG stays uncompressed in memory.
The budget of triangles and of texture sizes is the author's to keep.
`niri validate` warns when the Scene takes more than the [`memory-limit-mib`](./Configuration:-Miscellaneous.md#scene) of the config, which is 1024 MiB by default.
It counts both copies, and every texture at the size that the file gives it, also where the GPU holds a shrunk one.
It counts a compressed texture at the bytes of its blocks.
niri draws the Scene again only while the view moves, so a heavy Scene costs time during a workspace switch and none at rest.

## Checking a file

To check a file, name it in the config and run `niri validate`.
It reads the file as niri does, decoding every PNG and JPEG texture, and prints a warning for each thing that is wrong.
A running niri is not needed, and nothing changes on screen.

| Warning | Meaning |
| --- | --- |
| `Scene "…" cannot be loaded: error reading the file: …` | The file is missing or cannot be opened. |
| `Scene "…" cannot be loaded: the file is not a binary glTF (.glb) file` | The file is something else, for example glTF in its text form. |
| `Scene "…" cannot be loaded: the file is cut short: …` | The file ends before the length that its header states. |
| `Scene "…" cannot be loaded: the file has no named perspective camera` | The file has no Viewpoint. |
| `Scene "…" cannot be loaded: the glTF file cannot be used: …` | The file breaks a rule of this page. The rest of the line names the accessor, the image, the camera, or the fault. |
| `Scene "…" has no Viewpoint named "…", which the scene section lists, …` | The `scene` section of the config lists a name that the file does not contain. The rest of the line gives the names that it does contain. |
| `Scene "…" has no Viewpoint named "…", which the workspace "…" names, …` | A named workspace of the config has an own Viewpoint that the file does not contain. |
| `Scene "…" draws texture … from its PNG or JPEG picture, …` | A texture names a KTX2 file that niri cannot use, and a PNG or a JPEG [beside it](#how-a-texture-names-a-ktx2-file). niri shows the Scene and draws the texture from that picture, uncompressed. The rest of the line names the image of the KTX2 file and its fault. |
| `Scene "…" has … compressed texture(s) without all mip levels, …` | KTX2 pictures of the file lack some of their [mip levels](#mip-levels). niri shows the Scene, and those textures flicker where they are drawn small. |
| `Scene "…" takes about … MiB of memory, which is more than the memory-limit-mib of …` | The Scene is over the limit of the config. niri shows it all the same. The rest of the line gives the size of each [copy](#memory). |

With no such warning, the file loads, and `niri validate` ends with `config is valid`.
The warnings do not make the config invalid: with any of the first seven, niri runs and shows no Scene.

Then look at the result.
niri reads the file when it loads the config, in the background.
niri reads a changed file at the next load of the config: after you export the file again, run `niri msg action load-config-file`.

If the Scene does not appear, niri shows a notice at the top of the screen that names the file or the Viewpoint, and its log has the reason.
The log has the line of the table in the same words.
The log also has the line of a texture that is drawn from its PNG or JPEG picture, although niri shows such a Scene.
When niri runs as a systemd service, the log is in the journal: `journalctl -ef /usr/bin/niri`.

A file that loads can still fail on the GPU, which `niri validate` does not use.
niri then shows the notice `Failed to draw the Scene "…"` and keeps the workspace backgrounds.
Its log has the line `Scene "…" cannot be uploaded to the GPU`, and before it the line `error uploading the Scene: …` with the reason, for example a GPU that cannot draw the BC7 blocks of a [compressed texture](#compressed-textures), or a GPU with only OpenGL ES 2 that has no 32-bit indices.

When a Scene loads and looks wrong, check these causes first:

- The colors are pale and washed out: the vertex colors were written as sRGB values, and glTF defines them as linear.
- The Scene is evenly lit, without shading: the lighting was not baked, and niri has none of its own.
- Parts are missing: they are not triangle lists, they are in a scene of the file that is not its default, or they lie beyond the clip planes.
- A surface shows stripes that crawl while the view moves: two surfaces lie in the same plane, or nearly so, and one of them must move or go.
- The screen is black, or has the one color of the fog: the Viewpoint looks at nothing, or the Scene is at a scale that puts it beyond the clip planes.
