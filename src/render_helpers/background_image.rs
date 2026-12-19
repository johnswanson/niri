//! Background images for workspaces.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::SystemTime;
use std::{fmt, fs};

use anyhow::{anyhow, ensure, Context as _};
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder as _, ImageFormat, ImageReader};
use smithay::backend::allocator::Fourcc;
use smithay::backend::renderer::element::{Id, Kind};
use smithay::backend::renderer::gles::GlesTexture;
use smithay::utils::{Logical, Point, Rectangle, Size, Transform};

use super::memory::MemoryBuffer;
use super::primary_gpu_texture::PrimaryGpuTextureRenderElement;
use super::renderer::NiriRenderer;
use super::texture::{TextureBuffer, TextureRenderElement};

/// A background image named in the config, decoded once and shared by every workspace and output
/// that shows it.
///
/// An image that could not be loaded is still a `BackgroundImage`, so that it keeps its place in
/// the list of images. It draws nothing, and the workspace shows its background color.
pub struct BackgroundImage {
    path: PathBuf,
    pixels: Result<MemoryBuffer, String>,
    opaque: bool,
    modified: Option<SystemTime>,
    // The outer `None` means that the import was not tried yet, the inner one that it failed.
    texture: RefCell<Option<Option<TextureBuffer<GlesTexture>>>>,
}

/// Decodes the PNG or JPEG file at `path` into premultiplied RGBA pixels.
pub fn decode(path: &Path) -> anyhow::Result<MemoryBuffer> {
    let _span = tracy_client::span!("background_image::decode");

    let reader = ImageReader::open(path)
        .context("error opening the file")?
        .with_guessed_format()
        .context("error reading the file")?;
    ensure!(
        matches!(
            reader.format(),
            Some(ImageFormat::Png) | Some(ImageFormat::Jpeg)
        ),
        "the file is not a PNG or JPEG image"
    );

    // The image crate's errors print their own cause, so they are not kept as the source.
    let decoding = |err| anyhow!("error decoding the image: {err}");
    let mut decoder = reader.into_decoder().map_err(decoding)?;
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut image = DynamicImage::from_decoder(decoder).map_err(decoding)?;
    image.apply_orientation(orientation);

    let mut image = image.into_rgba8();
    let size = (
        i32::try_from(image.width()).context("the image is too wide")?,
        i32::try_from(image.height()).context("the image is too tall")?,
    );
    ensure!(size.0 > 0 && size.1 > 0, "the image is empty");

    for pixel in image.pixels_mut() {
        let [r, g, b, a] = &mut pixel.0;
        if *a != 255 {
            for c in [r, g, b] {
                *c = ((u16::from(*c) * u16::from(*a) + 127) / 255) as u8;
            }
        }
    }

    // RGBA bytes in memory order are ABGR in the little-endian naming of DRM formats.
    let pixels = MemoryBuffer::new(
        image.into_raw(),
        Fourcc::Abgr8888,
        size,
        1.,
        Transform::Normal,
    );
    Ok(pixels)
}

/// Loads the images at `paths`, in order.
///
/// A path that occurs more than once gives the same `BackgroundImage` each time. An image in
/// `previous` is reused when it was loaded from the same path and the file was not modified
/// since.
pub fn load_all<'a>(
    paths: impl IntoIterator<Item = &'a PathBuf>,
    previous: &[Rc<BackgroundImage>],
) -> Vec<Rc<BackgroundImage>> {
    let mut images: Vec<Rc<BackgroundImage>> = Vec::new();

    for path in paths {
        let image = if let Some(image) = images.iter().find(|image| image.path == *path) {
            image.clone()
        } else if let Some(image) = previous
            .iter()
            .find(|image| image.path == *path && image.is_current())
        {
            image.clone()
        } else {
            Rc::new(BackgroundImage::load(path))
        };
        images.push(image);
    }

    images
}

/// Returns the part of an image of size `image` that covers a view of size `view`: the largest
/// centered rectangle with the aspect ratio of the view.
pub fn cover_src(image: Size<f64, Logical>, view: Size<f64, Logical>) -> Rectangle<f64, Logical> {
    // The side that fits exactly keeps the image's own length, so that rounding cannot push the
    // rectangle outside the image.
    let size = if image.w * view.h > image.h * view.w {
        Size::from((image.h * view.w / view.h, image.h))
    } else {
        Size::from((image.w, image.w * view.h / view.w))
    };
    let loc = Point::from(((image.w - size.w) / 2., (image.h - size.h) / 2.));
    Rectangle::new(loc, size)
}

// Whether every pixel is opaque. Errs towards false for a format that it does not know.
fn is_opaque(pixels: &MemoryBuffer) -> bool {
    matches!(pixels.format(), Fourcc::Abgr8888 | Fourcc::Argb8888)
        && pixels
            .data()
            .iter()
            .skip(3)
            .step_by(4)
            .all(|alpha| *alpha == 255)
}

fn modified(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).and_then(|m| m.modified()).ok()
}

impl BackgroundImage {
    /// Loads the image at `path`.
    ///
    /// A failure is logged and kept in the result, see [`BackgroundImage::error()`].
    pub fn load(path: &Path) -> Self {
        // Take the time first: if the file changes during the decoding, the next load sees a
        // newer time and decodes it again.
        let modified = modified(path);

        let pixels = decode(path).map_err(|err| {
            warn!("error loading background image {path:?}: {err:#}");
            format!("{err:#}")
        });

        Self {
            path: path.to_owned(),
            opaque: pixels.as_ref().is_ok_and(is_opaque),
            pixels,
            modified,
            texture: RefCell::new(None),
        }
    }

    /// Makes an image from pixels that are already in memory.
    pub fn from_memory(path: PathBuf, pixels: MemoryBuffer) -> Self {
        Self {
            path,
            opaque: is_opaque(&pixels),
            pixels: Ok(pixels),
            modified: None,
            texture: RefCell::new(None),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The reason why the image could not be loaded, if it could not.
    pub fn error(&self) -> Option<&str> {
        self.pixels.as_ref().err().map(|e| &**e)
    }

    /// The size of the image in pixels, if it was loaded.
    pub fn size(&self) -> Option<Size<f64, Logical>> {
        self.pixels.as_ref().ok().map(|p| p.logical_size())
    }

    /// Whether the image was loaded and hides everything below it.
    pub fn is_opaque(&self) -> bool {
        self.opaque
    }

    // Whether the image was loaded and its file was not modified since.
    fn is_current(&self) -> bool {
        self.pixels.is_ok() && self.modified.is_some() && self.modified == modified(&self.path)
    }

    /// Renders the image scaled to cover `view_size` and cropped to it, with its top left corner
    /// at the origin.
    ///
    /// The element takes `id`, so that the same image can be drawn in several places on one
    /// output. Returns `None` for an image that could not be loaded.
    pub fn render<R: NiriRenderer>(
        &self,
        renderer: &mut R,
        id: Id,
        view_size: Size<f64, Logical>,
        alpha: f32,
    ) -> Option<PrimaryGpuTextureRenderElement> {
        let pixels = self.pixels.as_ref().ok()?;

        let mut texture = self.texture.borrow_mut();
        let buffer = texture.get_or_insert_with(|| {
            let _span = tracy_client::span!("BackgroundImage::render import");

            // No opaque regions: TextureRenderElement computes them for the size of the texture,
            // and this texture is drawn at the size of the view.
            TextureBuffer::from_memory(
                renderer.as_gles_renderer(),
                pixels.data(),
                pixels.format(),
                pixels.size(),
                false,
                pixels.scale(),
                pixels.transform(),
                Vec::new(),
            )
            .map_err(|err| {
                warn!(
                    "error importing background image {:?} as a texture: {err:?}",
                    self.path
                );
            })
            .ok()
        });
        let buffer = buffer.clone()?.with_id(id);

        let src = cover_src(buffer.logical_size(), view_size);
        let elem = TextureRenderElement::from_texture_buffer(
            buffer,
            Point::new(0., 0.),
            alpha,
            Some(src),
            Some(view_size),
            Kind::Unspecified,
        );
        Some(PrimaryGpuTextureRenderElement(elem))
    }
}

// Two images are equal only when they are the same decoded image.
impl PartialEq for BackgroundImage {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}

impl fmt::Debug for BackgroundImage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BackgroundImage")
            .field("path", &self.path)
            .field("error", &self.error())
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
pub(crate) mod testing {
    use std::fs;
    use std::path::PathBuf;

    /// A directory for the image files of one test, removed when dropped.
    pub struct TempDir(PathBuf);

    impl TempDir {
        /// `name` must differ between the tests of one test binary.
        pub fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "niri-background-image-test-{}-{name}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        pub fn path(&self, name: &str) -> PathBuf {
            self.0.join(name)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use image::{ImageFormat, Rgb, RgbImage, Rgba, RgbaImage};

    use super::testing::TempDir;
    use super::*;

    fn size(w: f64, h: f64) -> Size<f64, Logical> {
        Size::from((w, h))
    }

    #[test]
    fn png_loads() {
        let dir = TempDir::new("png");
        let path = dir.path("image.png");
        let mut image = RgbImage::new(2, 1);
        image.put_pixel(0, 0, Rgb([255, 0, 0]));
        image.put_pixel(1, 0, Rgb([0, 0, 255]));
        image.save_with_format(&path, ImageFormat::Png).unwrap();

        let pixels = decode(&path).unwrap();
        assert_eq!(pixels.size(), (2, 1).into());
        assert_eq!(pixels.data(), [255, 0, 0, 255, 0, 0, 255, 255]);
    }

    #[test]
    fn translucent_png_is_premultiplied() {
        let dir = TempDir::new("png-alpha");
        let path = dir.path("image.png");
        let mut image = RgbaImage::new(1, 1);
        image.put_pixel(0, 0, Rgba([255, 0, 0, 51]));
        image.save_with_format(&path, ImageFormat::Png).unwrap();

        let pixels = decode(&path).unwrap();
        assert_eq!(pixels.data(), [51, 0, 0, 51]);
    }

    #[test]
    fn jpeg_loads() {
        let dir = TempDir::new("jpeg");
        // The format is taken from the content, not from the extension.
        let path = dir.path("image.picture");
        let image = RgbImage::from_pixel(16, 8, Rgb([0, 0, 255]));
        image.save_with_format(&path, ImageFormat::Jpeg).unwrap();

        let pixels = decode(&path).unwrap();
        assert_eq!(pixels.size(), (16, 8).into());
        let [r, g, b, a] = pixels.data()[..4] else {
            unreachable!()
        };
        assert!(r < 10 && g < 10 && b > 245 && a == 255, "{r} {g} {b} {a}");
    }

    #[test]
    fn missing_and_unreadable_files_fail() {
        let dir = TempDir::new("bad");

        assert!(decode(&dir.path("missing.png")).is_err());

        let garbage = dir.path("garbage.png");
        fs::write(&garbage, b"not an image").unwrap();
        assert!(decode(&garbage).is_err());

        // A format other than PNG and JPEG.
        let gif = dir.path("image.gif");
        fs::write(&gif, b"GIF89a\x01\x00\x01\x00\x00\x00\x00;").unwrap();
        assert!(decode(&gif).is_err());

        let image = BackgroundImage::load(&garbage);
        assert_eq!(image.path(), garbage);
        assert!(image.error().is_some_and(|e| !e.is_empty()));
        assert_eq!(image.size(), None);
    }

    #[test]
    fn load_all_shares_an_image_listed_twice() {
        let dir = TempDir::new("share");
        let a = dir.path("a.png");
        let b = dir.path("b.png");
        RgbImage::new(4, 2).save(&a).unwrap();
        RgbImage::new(2, 2).save(&b).unwrap();

        let images = load_all([&a, &b, &a], &[]);
        assert_eq!(images.len(), 3);
        assert!(Rc::ptr_eq(&images[0], &images[2]));
        assert!(!Rc::ptr_eq(&images[0], &images[1]));
        assert_eq!(images[0].size(), Some(size(4., 2.)));
        assert_eq!(images[1].size(), Some(size(2., 2.)));
    }

    #[test]
    fn load_all_keeps_a_failed_image_in_its_place() {
        let dir = TempDir::new("failed");
        let a = dir.path("a.png");
        let missing = dir.path("missing.png");
        RgbImage::new(4, 2).save(&a).unwrap();

        let images = load_all([&missing, &a], &[]);
        assert_eq!(images.len(), 2);
        assert!(images[0].error().is_some());
        assert_eq!(images[0].path(), missing);
        assert!(images[1].error().is_none());
    }

    #[test]
    fn load_all_reuses_unmodified_images() {
        let dir = TempDir::new("reuse");
        let a = dir.path("a.png");
        let b = dir.path("b.png");
        let missing = dir.path("missing.png");
        RgbImage::new(4, 2).save(&a).unwrap();
        RgbImage::new(2, 2).save(&b).unwrap();

        let old = load_all([&a, &b, &missing], &[]);

        // Replace b with a different image, and create the one that was missing.
        RgbImage::new(8, 8).save(&b).unwrap();
        let modified = fs::metadata(&b).unwrap().modified().unwrap();
        fs::File::open(&b)
            .unwrap()
            .set_modified(modified + std::time::Duration::from_secs(5))
            .unwrap();
        RgbImage::new(3, 3).save(&missing).unwrap();

        let new = load_all([&b, &a, &missing], &old);
        assert!(Rc::ptr_eq(&new[1], &old[0]), "a must be reused");
        assert_eq!(new[0].size(), Some(size(8., 8.)), "b must be reloaded");
        assert_eq!(new[2].size(), Some(size(3., 3.)), "missing must be retried");
    }

    #[test]
    fn cover_crops_the_longer_side() {
        // A wide image on a square view loses its left and right.
        assert_eq!(
            cover_src(size(4000., 2000.), size(1000., 1000.)),
            Rectangle::new((1000., 0.).into(), size(2000., 2000.)),
        );
        // A square image on a wide view loses its top and bottom, and is scaled up.
        assert_eq!(
            cover_src(size(1000., 1000.), size(1920., 1080.)),
            Rectangle::new((0., 218.75).into(), size(1000., 562.5)),
        );
        // The same aspect ratio uses the whole image, at any view size.
        assert_eq!(
            cover_src(size(3840., 2160.), size(1280., 720.)),
            Rectangle::from_size(size(3840., 2160.)),
        );
        assert_eq!(
            cover_src(size(3840., 2160.), size(2560., 1440.)),
            Rectangle::from_size(size(3840., 2160.)),
        );
    }
}
