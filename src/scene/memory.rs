//! How much memory a Scene takes while niri shows it.

use super::reader::{Scene, Texture, TextureData, Vertex};

/// The memory that a Scene takes, in bytes.
///
/// niri holds a Scene twice: once on the GPU, to draw it, and once in main memory, to upload it
/// again when the GPU context is replaced.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Memory {
    /// The copy on the GPU: the vertices, the indices, and the textures with their mipmaps.
    pub gpu: u64,
    /// The copy in main memory: the vertices, the indices, and the textures, without mipmaps
    /// where the GPU makes them and with them where the file brings them.
    pub main: u64,
}

impl Memory {
    /// Both copies together, which is what the Scene takes of the main memory on a GPU that
    /// shares it, as an integrated GPU does.
    pub fn total(&self) -> u64 {
        self.gpu + self.main
    }
}

/// Returns the memory that `scene` takes while niri shows it.
///
/// Every texture counts at the size that the file gives it. A GPU whose largest texture is
/// smaller holds a shrunk copy, so that there the GPU figure is too high.
pub fn estimate(scene: &Scene) -> Memory {
    let vertices: usize = scene.meshes.iter().map(|mesh| mesh.vertices.len()).sum();
    let indices: usize = scene.meshes.iter().map(|mesh| mesh.indices.len()).sum();
    let geometry = (vertices * size_of::<Vertex>() + indices * size_of::<u32>()) as u64;

    let mut memory = Memory {
        gpu: geometry,
        main: geometry,
    };
    for texture in &scene.textures {
        let texture = texture.memory();
        memory.gpu += texture.gpu;
        memory.main += texture.main;
    }
    memory
}

impl Texture {
    /// Returns the memory that the texture takes while niri shows it, at the size that the file
    /// gives it.
    pub fn memory(&self) -> Memory {
        match &self.data {
            // The GPU makes the mipmaps, and main memory holds the picture alone.
            TextureData::Rgba8(_) => Memory {
                gpu: pixels_with_mipmaps(self) * 4,
                main: pixels(self) * 4,
            },
            // Both copies are the blocks of the file, with the mip levels that it has.
            TextureData::Compressed { levels, .. } => {
                let blocks: u64 = levels.iter().map(|level| level.len() as u64).sum();
                Memory {
                    gpu: blocks,
                    main: blocks,
                }
            }
        }
    }
}

fn pixels(texture: &Texture) -> u64 {
    u64::from(texture.width) * u64::from(texture.height)
}

/// Returns the number of pixels of a texture and of all its mipmaps, each of which halves the
/// width and the height of the one before it, down to one pixel.
fn pixels_with_mipmaps(texture: &Texture) -> u64 {
    let (mut width, mut height) = (u64::from(texture.width), u64::from(texture.height));
    let mut pixels = width * height;
    while width > 1 || height > 1 {
        width = (width / 2).max(1);
        height = (height / 2).max(1);
        pixels += width * height;
    }
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::example;
    use crate::scene::ktx2::BlockFormat;
    use crate::scene::reader::{self, Mesh, Wrap};

    #[test]
    fn tiles_take_their_known_memory() {
        let scene = reader::read(&example::tiles()).unwrap();

        // The floor and the wall have 4 vertices and 6 indices each, and the block has 24 and
        // 36. A vertex is 36 bytes and an index is 4.
        let geometry = 32 * 36 + 48 * 4;
        // The pictures are 32 × 32 and 32 × 16 pixels of 4 bytes.
        let pictures = 32 * 32 * 4 + 32 * 16 * 4;
        // Their mipmaps, down to one pixel: 16 × 16, 8 × 8, 4 × 4, 2 × 2, and 1 × 1, then
        // 16 × 8, 8 × 4, 4 × 2, 2 × 1, and 1 × 1.
        let mipmaps = (256 + 64 + 16 + 4 + 1) * 4 + (128 + 32 + 8 + 2 + 1) * 4;

        let memory = estimate(&scene);
        assert_eq!(memory.main, geometry + pictures);
        assert_eq!(memory.gpu, geometry + pictures + mipmaps);
        assert_eq!(memory.total(), 17024);
    }

    #[test]
    fn large_texture_takes_one_third_more_on_the_gpu() {
        let texture = Texture {
            width: 4096,
            height: 4096,
            wrap: [Wrap::Repeat; 2],
            // The estimate goes by the stated size, so the test need not hold the pixels.
            data: TextureData::Rgba8(Vec::new()),
        };
        let scene = Scene {
            meshes: vec![Mesh::default()],
            textures: vec![texture],
            viewpoints: Vec::new(),
            fallbacks: Vec::new(),
        };

        let memory = estimate(&scene);
        assert_eq!(memory.main, 64 << 20);
        // 85.3 MiB.
        assert_eq!(memory.gpu, 89_478_484);
    }

    #[test]
    fn compressed_texture_takes_the_bytes_of_its_levels_in_both_copies() {
        // 4096 × 4096 in BC7 is 1024 × 1024 blocks of 16 bytes, and each level down to
        // 4 × 4 pixels has a quarter of the blocks of the one before it: 1 398 101 blocks.
        // The levels of 2 × 2 and of 1 × 1 pixels take one block each.
        let levels: Vec<Vec<u8>> = (0..13)
            .map(|level| vec![0; ((1024usize >> level).max(1)).pow(2) * 16])
            .collect();
        let texture = Texture {
            width: 4096,
            height: 4096,
            wrap: [Wrap::Repeat; 2],
            data: TextureData::Compressed {
                format: BlockFormat::Bc7,
                levels,
            },
        };
        let scene = Scene {
            meshes: vec![Mesh::default()],
            textures: vec![texture],
            viewpoints: Vec::new(),
            fallbacks: Vec::new(),
        };

        let memory = estimate(&scene);
        // 21.3 MiB, a quarter of what the texture takes on the GPU when it is not compressed.
        assert_eq!(memory.gpu, 1_398_103 * 16);
        assert_eq!(memory.main, 1_398_103 * 16);
    }

    #[test]
    fn compressed_tiles_take_their_known_memory() {
        let scene = reader::read(&example::compressed_tiles()).unwrap();

        let geometry = 32 * 36 + 48 * 4;
        // The floor is 8 × 8 blocks of 16 bytes, with the levels of 4 × 4 and of 2 × 2 blocks
        // and three more of one block. The painting is 8 × 4 blocks, and has no other level.
        let textures = (64 + 16 + 4 + 1 + 1 + 1) * 16 + 32 * 16;

        let memory = estimate(&scene);
        assert_eq!(memory.gpu, geometry + textures);
        assert_eq!(memory.main, geometry + textures);
        assert_eq!(memory.total(), 6496);
    }
}
