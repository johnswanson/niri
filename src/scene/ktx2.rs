//! The KTX2 container, as far as a Scene needs it: one 2D picture in a block format that a GPU
//! samples as it is, with its mip levels. Uses no GL, and unpacks nothing.

use std::fmt;

/// The twelve bytes that every KTX2 file starts with.
const IDENTIFIER: [u8; 12] = *b"\xABKTX 20\xBB\r\n\x1A\n";

const VK_FORMAT_BC7_UNORM_BLOCK: u32 = 145;
const VK_FORMAT_BC7_SRGB_BLOCK: u32 = 146;

/// The length of the header and of the index that follows it, before the index of the levels.
const HEADER_LEN: usize = 80;
/// The length of the entry of one level in the index of the levels.
const LEVEL_ENTRY_LEN: usize = 24;

/// A block format in which a GPU can hold a texture without unpacking it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockFormat {
    /// BC7, which is also called BPTC: blocks of 4 × 4 pixels in 16 bytes, which is one byte per
    /// pixel.
    Bc7,
}

impl BlockFormat {
    /// Returns the number of bytes of a picture of the given size in this format. A picture
    /// whose width or height is not a multiple of four has whole blocks at its edges.
    pub fn len(self, width: u32, height: u32) -> u64 {
        let Self::Bc7 = self;
        u64::from(width.div_ceil(4)) * u64::from(height.div_ceil(4)) * 16
    }
}

impl fmt::Display for BlockFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Bc7 => write!(f, "BC7"),
        }
    }
}

/// The picture of a KTX2 file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture<'a> {
    pub format: BlockFormat,
    /// The width and the height of the first level in pixels.
    pub width: u32,
    pub height: u32,
    /// The mip levels, the largest first. Each halves the width and the height of the one before
    /// it, rounded down, and is never less than one pixel wide or high. There is at least one.
    pub levels: Vec<&'a [u8]>,
}

/// Returns the size of the mip level `level` of a picture whose first level, level 0, has the
/// given size.
pub fn level_size(width: u32, height: u32, level: u32) -> (u32, u32) {
    let halve = |length: u32| length.checked_shr(level).unwrap_or(0).max(1);
    (halve(width), halve(height))
}

/// Returns the number of mip levels of a picture of the given size that has all of them, down to
/// the level of one pixel.
pub fn full_level_count(width: u32, height: u32) -> u32 {
    width.max(height).max(1).ilog2() + 1
}

/// What [`read`] says of bytes that are not a KTX2 file.
pub const NOT_KTX2: &str = "is not a KTX2 file";

/// Whether the bytes start as a KTX2 file does.
pub fn is_ktx2(bytes: &[u8]) -> bool {
    bytes.starts_with(&IDENTIFIER)
}

/// Reads a KTX2 file.
///
/// The error says what is wrong with the file, in words that follow the name of the file: "is
/// cut short".
pub fn read(bytes: &[u8]) -> Result<Picture<'_>, String> {
    const CUT_SHORT: &str = "is a KTX2 file that is cut short";

    if !is_ktx2(bytes) {
        return Err(NOT_KTX2.to_owned());
    }
    let u32_at = |offset: usize| -> Result<u32, String> {
        let bytes = bytes.get(offset..offset + 4).ok_or(CUT_SHORT)?;
        Ok(u32::from_le_bytes(bytes.try_into().unwrap()))
    };
    let u64_at = |offset: usize| -> Result<u64, String> {
        let bytes = bytes.get(offset..offset + 8).ok_or(CUT_SHORT)?;
        Ok(u64::from_le_bytes(bytes.try_into().unwrap()))
    };

    let vk_format = u32_at(12)?;
    let width = u32_at(20)?;
    let height = u32_at(24)?;
    let depth = u32_at(28)?;
    let layer_count = u32_at(32)?;
    let face_count = u32_at(36)?;
    let level_count = u32_at(40)?;
    let supercompression = u32_at(44)?;

    // What a Basis Universal file is known by: such a file names no format of a GPU, since its
    // data is made into one when it is loaded.
    if supercompression == 1 || vk_format == 0 {
        let kind = if supercompression == 1 {
            "ETC1S"
        } else {
            "UASTC"
        };
        return Err(format!(
            "holds Basis Universal data ({kind}), which niri does not transcode: \
             transcode it to BC7, for example with `ktx transcode --target bc7`"
        ));
    }
    let format = match vk_format {
        VK_FORMAT_BC7_UNORM_BLOCK | VK_FORMAT_BC7_SRGB_BLOCK => BlockFormat::Bc7,
        other => {
            return Err(format!(
                "is a KTX2 file of the Vulkan format {other}, and niri accepts only BC7 (145 \
                 and 146)"
            ))
        }
    };
    match supercompression {
        0 => (),
        2 => {
            return Err(
                "is a KTX2 file that is packed with Zstandard, which niri does not unpack: \
                 write it without supercompression"
                    .to_owned(),
            )
        }
        3 => {
            return Err(
                "is a KTX2 file that is packed with zlib, which niri does not unpack: \
                 write it without supercompression"
                    .to_owned(),
            )
        }
        other => {
            return Err(format!(
                "is a KTX2 file with the unknown supercompression scheme {other}"
            ))
        }
    }

    if width == 0 || height == 0 {
        return Err("is an empty KTX2 file".to_owned());
    }
    if depth != 0 || layer_count != 0 || face_count != 1 {
        return Err(
            "is a KTX2 file that is not one flat picture: it is a 3D texture, an array, or a \
             cube map"
                .to_owned(),
        );
    }
    // A count of zero asks the reader to make the smaller levels, which nothing can do from
    // blocks: such a file has one level.
    let level_count = level_count.max(1);
    let full = full_level_count(width, height);
    if level_count > full {
        return Err(format!(
            "is a KTX2 file with {level_count} mip levels, and a picture of {width} × {height} \
             has at most {full}"
        ));
    }

    let mut levels = Vec::new();
    for level in 0..level_count {
        let entry = HEADER_LEN + level as usize * LEVEL_ENTRY_LEN;
        let offset = u64_at(entry)?;
        let len = u64_at(entry + 8)?;

        let (level_width, level_height) = level_size(width, height, level);
        let expected = format.len(level_width, level_height);
        if len != expected {
            return Err(format!(
                "is a KTX2 file whose mip level {level} has {len} bytes, and {format} blocks of \
                 {level_width} × {level_height} pixels take {expected}"
            ));
        }

        let data = usize::try_from(offset)
            .ok()
            .zip(usize::try_from(len).ok())
            .and_then(|(offset, len)| bytes.get(offset..offset.checked_add(len)?));
        levels.push(data.ok_or(CUT_SHORT)?);
    }

    Ok(Picture {
        format,
        width,
        height,
        levels,
    })
}

/// Writes a KTX2 file that holds one flat sRGB picture in `format`, with the given mip levels,
/// the largest first.
///
/// # Panics
///
/// Panics if there is no level, or if a level has not the length of its size in `format`.
#[cfg(test)]
pub fn write(format: BlockFormat, width: u32, height: u32, levels: &[Vec<u8>]) -> Vec<u8> {
    assert!(!levels.is_empty());
    for (level, data) in levels.iter().enumerate() {
        let (level_width, level_height) = level_size(width, height, level as u32);
        assert_eq!(data.len() as u64, format.len(level_width, level_height));
    }

    let BlockFormat::Bc7 = format;

    // The data format descriptor, which says for a reader that does not know the format what
    // the blocks hold: BC7, with the primaries and the transfer function of sRGB, in blocks of
    // 4 × 4 pixels and 16 bytes, with one sample of 128 bits.
    let mut dfd = Vec::new();
    dfd.extend(44u32.to_le_bytes());
    dfd.extend(0u32.to_le_bytes());
    dfd.extend(2u16.to_le_bytes());
    dfd.extend(40u16.to_le_bytes());
    dfd.extend([134, 1, 2, 0]);
    dfd.extend([3, 3, 0, 0]);
    dfd.extend([16, 0, 0, 0, 0, 0, 0, 0]);
    dfd.extend(0u16.to_le_bytes());
    dfd.extend([127, 0]);
    dfd.extend([0; 4]);
    dfd.extend(0u32.to_le_bytes());
    dfd.extend(u32::MAX.to_le_bytes());

    let dfd_offset = HEADER_LEN + levels.len() * LEVEL_ENTRY_LEN;
    // The levels lie in the file with the smallest first, each at a multiple of the 16 bytes of
    // a block.
    let mut offset = (dfd_offset + dfd.len()).next_multiple_of(16);
    let mut offsets = vec![0; levels.len()];
    for (level, data) in levels.iter().enumerate().rev() {
        offsets[level] = offset;
        offset = (offset + data.len()).next_multiple_of(16);
    }

    let mut file = Vec::new();
    file.extend(IDENTIFIER);
    let type_size = 1u32;
    let (depth, layer_count, face_count, supercompression) = (0u32, 0u32, 1u32, 0u32);
    for value in [
        VK_FORMAT_BC7_SRGB_BLOCK,
        type_size,
        width,
        height,
        depth,
        layer_count,
        face_count,
        levels.len() as u32,
        supercompression,
        dfd_offset as u32,
        dfd.len() as u32,
        // No key and value data.
        0,
        0,
    ] {
        file.extend(value.to_le_bytes());
    }
    // No supercompression global data.
    file.extend([0; 16]);
    for (data, offset) in levels.iter().zip(&offsets) {
        file.extend((*offset as u64).to_le_bytes());
        file.extend((data.len() as u64).to_le_bytes());
        file.extend((data.len() as u64).to_le_bytes());
    }
    file.extend(dfd);
    for (data, offset) in levels.iter().zip(&offsets).rev() {
        file.resize(*offset, 0);
        file.extend(data);
    }
    file
}

/// Makes a KTX2 file one of Basis Universal data (UASTC), which niri does not use: such a file
/// names no Vulkan format.
#[cfg(test)]
pub fn as_basis_universal(mut file: Vec<u8>) -> Vec<u8> {
    file[12..16].copy_from_slice(&0u32.to_le_bytes());
    file
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A KTX2 file of one BC7 block, written out byte by byte after the KTX 2.0 specification:
    /// a 4 × 4 picture with one level, whose block is the bytes 1 to 16. It has no data format
    /// descriptor, which niri does not read.
    fn one_block() -> Vec<u8> {
        let mut file = Vec::new();
        file.extend([
            0xAB, 0x4B, 0x54, 0x58, 0x20, 0x32, 0x30, 0xBB, 0x0D, 0x0A, 0x1A, 0x0A,
        ]);
        // vkFormat 146 (BC7 sRGB), typeSize 1, pixelWidth 4, pixelHeight 4, pixelDepth 0,
        // layerCount 0, faceCount 1, levelCount 1, supercompressionScheme 0.
        for value in [146u32, 1, 4, 4, 0, 0, 1, 1, 0] {
            file.extend(value.to_le_bytes());
        }
        // The offsets and the lengths of the data format descriptor and of the key and value
        // data (32 bits each), and of the supercompression global data (64 bits each).
        file.extend([0; 32]);
        // The one level: 16 bytes at the offset 104, and 16 bytes when unpacked.
        for value in [104u64, 16, 16] {
            file.extend(value.to_le_bytes());
        }
        assert_eq!(file.len(), 104);
        file.extend(1..=16);
        file
    }

    /// Sets the field of 32 bits at `offset`.
    fn with_u32(mut file: Vec<u8>, offset: usize, value: u32) -> Vec<u8> {
        file[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        file
    }

    #[test]
    fn a_file_of_one_block_yields_its_size_and_its_block() {
        let file = one_block();
        let block: Vec<u8> = (1..=16).collect();

        assert_eq!(
            read(&file),
            Ok(Picture {
                format: BlockFormat::Bc7,
                width: 4,
                height: 4,
                levels: vec![&block[..]],
            })
        );
    }

    #[test]
    fn a_file_that_is_cut_short_anywhere_is_refused() {
        let file = one_block();
        for len in 12..file.len() {
            let reason = read(&file[..len]).unwrap_err();
            assert!(reason.contains("cut short"), "{len}: {reason}");
        }
        assert_eq!(read(&file[..11]).unwrap_err(), "is not a KTX2 file");
    }

    #[test]
    fn a_written_file_is_read_back_with_its_levels_in_order() {
        // 10 × 6 pixels: 3 × 2 blocks, then 5 × 3 pixels in 2 × 1, then 2 × 1 and 1 × 1 pixels
        // in one block each.
        let levels: Vec<Vec<u8>> = [(1u8, 6), (2, 2), (3, 1), (4, 1)]
            .map(|(byte, blocks)| vec![byte; blocks * 16])
            .to_vec();
        let file = write(BlockFormat::Bc7, 10, 6, &levels);

        let picture = read(&file).unwrap();
        assert_eq!((picture.width, picture.height), (10, 6));
        assert_eq!(picture.levels, levels);

        // The smallest level lies first in the file, as KTX2 wants it.
        let at = |level: usize| picture.levels[level].as_ptr() as usize;
        assert!(at(3) < at(2) && at(2) < at(1) && at(1) < at(0));
    }

    #[test]
    fn a_file_may_stop_before_its_smallest_level_and_may_not_go_past_it() {
        let levels = vec![vec![0; 64], vec![0; 16]];
        let file = write(BlockFormat::Bc7, 8, 8, &levels);
        assert_eq!(read(&file).unwrap().levels.len(), 2);
        assert_eq!(full_level_count(8, 8), 4);

        let reason = read(&with_u32(one_block(), 40, 4)).unwrap_err();
        assert!(reason.contains("at most 3"), "{reason}");
    }

    #[test]
    fn a_level_of_the_wrong_length_is_refused() {
        let mut file = one_block();
        file[HEADER_LEN + 8] = 32;
        file.extend([0; 16]);

        let reason = read(&file).unwrap_err();
        assert!(
            reason.contains("mip level 0 has 32 bytes") && reason.contains("take 16"),
            "{reason}"
        );
    }

    #[test]
    fn basis_universal_data_is_refused_with_what_to_do() {
        // BasisLZ supercompression, which ETC1S has.
        let reason = read(&with_u32(as_basis_universal(one_block()), 44, 1)).unwrap_err();
        assert!(reason.contains("Basis Universal data (ETC1S)"), "{reason}");
        assert!(reason.contains("ktx transcode --target bc7"), "{reason}");

        // No Vulkan format, which UASTC has, with Zstandard or without.
        for scheme in [0, 2] {
            let reason = read(&with_u32(as_basis_universal(one_block()), 44, scheme)).unwrap_err();
            assert!(reason.contains("Basis Universal data (UASTC)"), "{reason}");
        }
    }

    #[test]
    fn what_niri_cannot_upload_as_it_is_is_refused_by_name() {
        // BC3 in sRGB.
        let reason = read(&with_u32(one_block(), 12, 138)).unwrap_err();
        assert!(reason.contains("Vulkan format 138"), "{reason}");

        let reason = read(&with_u32(one_block(), 44, 2)).unwrap_err();
        assert!(reason.contains("Zstandard"), "{reason}");

        // A cube map has six faces.
        let reason = read(&with_u32(one_block(), 36, 6)).unwrap_err();
        assert!(reason.contains("cube map"), "{reason}");

        let reason = read(&with_u32(one_block(), 20, 0)).unwrap_err();
        assert!(reason.contains("empty"), "{reason}");
    }

    #[test]
    fn both_bc7_formats_are_accepted() {
        assert!(read(&with_u32(one_block(), 12, 145)).is_ok());
    }
}
