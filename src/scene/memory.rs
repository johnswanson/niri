//! How much memory a Scene takes while niri shows it.

use super::reader::{Scene, Texture, Vertex};

/// The memory that a Scene takes, in bytes.
///
/// niri holds a Scene twice: once on the GPU, to draw it, and once in main memory, to upload it
/// again when the GPU context is replaced.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Memory {
    /// The copy on the GPU: the vertices, the indices, and the textures with their mipmaps.
    pub gpu: u64,
    /// The copy in main memory: the vertices, the indices, and the textures without mipmaps.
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

    let pictures: u64 = scene.textures.iter().map(pixels).sum();
    let with_mipmaps: u64 = scene.textures.iter().map(pixels_with_mipmaps).sum();

    Memory {
        gpu: geometry + with_mipmaps * 4,
        main: geometry + pictures * 4,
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
    use crate::scene::reader::{self, Mesh, TextureData, Wrap};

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
        };

        let memory = estimate(&scene);
        assert_eq!(memory.main, 64 << 20);
        // 85.3 MiB.
        assert_eq!(memory.gpu, 89_478_484);
    }
}
