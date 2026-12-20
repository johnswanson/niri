# Compressed Scene textures are BC7 blocks in KTX2, with no transcoder

A Scene file may carry a texture as a KTX2 file of BC7 blocks. niri reads the container with a small parser of its own and hands the blocks and their mip levels to the GPU as they are. The glTF extension for KTX2 textures, `KHR_texture_basisu`, allows only Basis Universal data (ETC1S or UASTC), which every reader must transcode at load into a format of its GPU. niri does not do that: the only transcoder is a large C++ library, and the Scene runs on two known machines, whose integrated Intel and AMD graphics both draw BC7 with Mesa. A texture names its KTX2 file in the `KHR_texture_basisu` slot or as its plain picture, and either way a niri Scene with compressed textures is not standard glTF.

## Considered options

- **Basis Universal in KTX2, as `KHR_texture_basisu` defines it.** The file would be standard, would work on any GPU, and comes straight out of glTF Transform. Rejected: it needs the Basis Universal transcoder, a C++ library built through `cc` (the `basis-universal` and `basisu_c_sys` crates; no transcoder in Rust was found), and for UASTC a Zstandard decoder as well. That is a heavy thing to maintain in a compositor for portability that this fork does not need.
- **BC7 in a DDS file through `MSFT_texture_dds`.** That vendor extension is meant for native blocks. Rejected: it is no more widely read than niri's convention, DDS marks sRGB only in an optional header, and the Khronos tools that make the blocks write KTX2.
- **Unpacking BC7 on the CPU where the GPU cannot draw it.** Rejected: it needs a BC7 decoder, and it gives the full uncompressed size on exactly the machine that could not afford it. niri shows no Scene and raises a notice.
- **More formats (ASTC, ETC2, BC1, BC3).** Left out. Mesa unpacks ETC2 and, on newer Intel and on AMD, ASTC in software on desktop GPUs, which saves nothing. BC1 and BC3 would be one row each in the table of formats if a Scene needs them.

## Consequences

- The author must transcode: `ktx create --encode uastc --generate-mipmap`, then `ktx transcode --target bc7`. No exporter writes such a file into a `.glb`, and other glTF programs do not show its textures. The author keeps the PNG version as the source.
- A Scene with compressed textures does not show on a GPU without `GL_EXT_texture_compression_bptc`, which means phone-class GPUs.
- The reader refuses a real Basis Universal file by name, with the command that transcodes it. If such files ever have to load, the transcoder goes behind the same `TextureData::Compressed` value, and the file convention stays valid.
- niri cannot make mip levels for blocks, so the file brings them, and `niri validate` warns when it does not.
