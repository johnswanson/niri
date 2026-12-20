use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use niri_config::Config;
use ordered_float::NotNan;
use pangocairo::cairo::{self, ImageSurface};
use pangocairo::pango::{glib, FontDescription};
use smithay::backend::renderer::element::Kind;
use smithay::backend::renderer::gles::{GlesRenderer, GlesTexture};
use smithay::output::Output;
use smithay::reexports::gbm::Format as Fourcc;
use smithay::utils::{Point, Transform};

use crate::animation::{Animation, Clock};
use crate::render_helpers::primary_gpu_texture::PrimaryGpuTextureRenderElement;
use crate::render_helpers::renderer::NiriRenderer;
use crate::render_helpers::texture::{TextureBuffer, TextureRenderElement};
use crate::utils::{output_size, to_physical_precise_round};

const PADDING: i32 = 8;
const FONT: &str = "sans 14px";
const BORDER: i32 = 4;

pub struct ConfigErrorNotification {
    state: State,
    buffers: RefCell<HashMap<NotNan<f64>, Option<TextureBuffer<GlesTexture>>>>,

    content: Content,

    clock: Clock,
    config: Rc<RefCell<Config>>,
}

/// What the notification says.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Content {
    /// The config file failed to parse.
    ConfigError,
    /// A default config file was created at this path.
    Created(PathBuf),
    /// The background image at this path failed to load.
    BackgroundImageError(PathBuf),
    /// The Scene file at this path failed to load.
    SceneError(PathBuf),
    /// The Scene of the file at this path could not be uploaded to the GPU.
    SceneDrawError(PathBuf),
    /// The config names a Viewpoint that the Scene file at `path` does not contain.
    UnknownViewpoint { name: String, path: PathBuf },
}

enum State {
    Hidden,
    Showing(Animation),
    Shown(Duration),
    Hiding(Animation),
}

impl ConfigErrorNotification {
    pub fn new(clock: Clock, config: Rc<RefCell<Config>>) -> Self {
        Self {
            state: State::Hidden,
            buffers: RefCell::new(HashMap::new()),
            content: Content::ConfigError,
            clock,
            config,
        }
    }

    fn animation(&self, from: f64, to: f64) -> Animation {
        let c = self.config.borrow();
        Animation::new(
            self.clock.clone(),
            from,
            to,
            0.,
            c.animations.config_notification_open_close.0,
        )
    }

    fn set_content(&mut self, content: Content) {
        if self.content != content {
            self.content = content;
            self.buffers.borrow_mut().clear();
        }
    }

    pub fn show_created(&mut self, created_path: &Path) {
        self.set_content(Content::Created(created_path.to_owned()));

        self.state = State::Showing(self.animation(0., 1.));
    }

    pub fn show(&mut self) {
        self.show_error(Content::ConfigError);
    }

    /// Shows a notice that the background image at `path` failed to load.
    pub fn show_background_image_error(&mut self, path: &Path) {
        self.show_error(Content::BackgroundImageError(path.to_owned()));
    }

    /// Shows a notice that the Scene file at `path` failed to load.
    ///
    /// Does nothing while the notice of a config that failed to parse is on screen.
    pub fn show_scene_error(&mut self, path: &Path) {
        self.show_scene_notice(Content::SceneError(path.to_owned()));
    }

    /// Shows a notice that the Scene of the file at `path` loaded and cannot be drawn.
    ///
    /// Does nothing while the notice of a config that failed to parse is on screen.
    pub fn show_scene_draw_error(&mut self, path: &Path) {
        self.show_scene_notice(Content::SceneDrawError(path.to_owned()));
    }

    /// Shows a notice that the config names the Viewpoint `name`, which the Scene file at `path`
    /// does not contain.
    ///
    /// Does nothing while the notice of a config that failed to parse is on screen.
    pub fn show_unknown_viewpoint(&mut self, name: &str, path: &Path) {
        self.show_scene_notice(Content::UnknownViewpoint {
            name: name.to_owned(),
            path: path.to_owned(),
        });
    }

    fn show_scene_notice(&mut self, content: Content) {
        // A config that failed to parse is not in use, and the Scene is that of an older config,
        // so the config error is the one to fix first.
        let config_error_on_screen = self.content == Content::ConfigError
            && matches!(self.state, State::Showing(_) | State::Shown(_));
        if config_error_on_screen {
            return;
        }

        self.show_error(content);
    }

    fn show_error(&mut self, content: Content) {
        if self.config.borrow().config_notification.disable_failed {
            return;
        }

        self.set_content(content);

        // Show from scratch even if already showing to bring attention.
        self.state = State::Showing(self.animation(0., 1.));
    }

    /// The text of the notification without markup, or `None` when no notification is shown.
    #[cfg(test)]
    pub fn shown_text(&self) -> Option<String> {
        if matches!(self.state, State::Hidden) {
            return None;
        }

        Some(self.content.text(false))
    }

    pub fn hide(&mut self) {
        if matches!(self.state, State::Hidden) {
            return;
        }

        self.state = State::Hiding(self.animation(1., 0.));
    }

    pub fn advance_animations(&mut self) {
        match &mut self.state {
            State::Hidden => (),
            State::Showing(anim) => {
                if anim.is_done() {
                    let duration = if matches!(self.content, Content::Created(_)) {
                        // Make this quite a bit longer because it comes with a monitor modeset
                        // (can take a while) and an important hotkeys popup diverting the
                        // attention.
                        Duration::from_secs(8)
                    } else {
                        Duration::from_secs(4)
                    };
                    self.state = State::Shown(self.clock.now_unadjusted() + duration);
                }
            }
            State::Shown(deadline) => {
                if self.clock.now_unadjusted() >= *deadline {
                    self.hide();
                }
            }
            State::Hiding(anim) => {
                if anim.is_clamped_done() {
                    self.state = State::Hidden;
                }
            }
        }
    }

    pub fn are_animations_ongoing(&self) -> bool {
        !matches!(self.state, State::Hidden)
    }

    pub fn render<R: NiriRenderer>(
        &self,
        renderer: &mut R,
        output: &Output,
    ) -> Option<PrimaryGpuTextureRenderElement> {
        if matches!(self.state, State::Hidden) {
            return None;
        }

        let scale = output.current_scale().fractional_scale();
        let output_size = output_size(output);
        let content = &self.content;

        let mut buffers = self.buffers.borrow_mut();
        let buffer = buffers
            .entry(NotNan::new(scale).unwrap())
            .or_insert_with(move || render(renderer.as_gles_renderer(), scale, content).ok());
        let buffer = buffer.clone()?;

        let size = buffer.logical_size();
        let y_range = size.h + f64::from(PADDING) * 2.;

        let x = (output_size.w - size.w).max(0.) / 2.;
        let y = match &self.state {
            State::Hidden => unreachable!(),
            State::Showing(anim) | State::Hiding(anim) => -size.h + anim.value() * y_range,
            State::Shown(_) => f64::from(PADDING) * 2.,
        };

        let location = Point::from((x, y));
        let location = location.to_physical_precise_round(scale).to_logical(scale);

        let elem = TextureRenderElement::from_texture_buffer(
            buffer,
            location,
            1.,
            None,
            None,
            Kind::Unspecified,
        );
        Some(PrimaryGpuTextureRenderElement(elem))
    }
}

fn render(
    renderer: &mut GlesRenderer,
    scale: f64,
    content: &Content,
) -> anyhow::Result<TextureBuffer<GlesTexture>> {
    let _span = tracy_client::span!("config_error_notification::render");

    let padding: i32 = to_physical_precise_round(scale, PADDING);

    let text = content.text(true);
    let border_color = match content {
        Content::Created(_) => (0.5, 1., 0.5),
        Content::ConfigError
        | Content::BackgroundImageError(_)
        | Content::SceneError(_)
        | Content::SceneDrawError(_)
        | Content::UnknownViewpoint { .. } => (1., 0.3, 0.3),
    };

    let mut font = FontDescription::from_string(FONT);
    font.set_absolute_size(to_physical_precise_round(scale, font.size()));

    let surface = ImageSurface::create(cairo::Format::ARgb32, 0, 0)?;
    let cr = cairo::Context::new(&surface)?;
    let layout = pangocairo::functions::create_layout(&cr);
    layout.context().set_round_glyph_positions(false);
    layout.set_font_description(Some(&font));
    layout.set_markup(&text);

    let (mut width, mut height) = layout.pixel_size();
    width += padding * 2;
    height += padding * 2;

    let surface = ImageSurface::create(cairo::Format::ARgb32, width, height)?;
    let cr = cairo::Context::new(&surface)?;
    cr.set_source_rgb(0.1, 0.1, 0.1);
    cr.paint()?;

    cr.move_to(padding.into(), padding.into());
    let layout = pangocairo::functions::create_layout(&cr);
    layout.context().set_round_glyph_positions(false);
    layout.set_font_description(Some(&font));
    layout.set_markup(&text);

    cr.set_source_rgb(1., 1., 1.);
    pangocairo::functions::show_layout(&cr, &layout);

    cr.move_to(0., 0.);
    cr.line_to(width.into(), 0.);
    cr.line_to(width.into(), height.into());
    cr.line_to(0., height.into());
    cr.line_to(0., 0.);
    cr.set_source_rgb(border_color.0, border_color.1, border_color.2);
    // Keep the border width even to avoid blurry edges.
    cr.set_line_width((f64::from(BORDER) / 2. * scale).round() * 2.);
    cr.stroke()?;
    drop(cr);

    let data = surface.take_data().unwrap();
    let buffer = TextureBuffer::from_memory(
        renderer,
        &data,
        Fourcc::Argb8888,
        (width, height),
        false,
        scale,
        Transform::Normal,
        Vec::new(),
    )?;

    Ok(buffer)
}

impl Content {
    fn text(&self, markup: bool) -> String {
        match self {
            Content::ConfigError => error_text(markup),
            Content::Created(path) => {
                let path = format_path(path, markup);
                format!("Created a default config file at {path}")
            }
            Content::BackgroundImageError(path) => background_image_error_text(path, markup),
            Content::SceneError(path) => scene_error_text(path, markup),
            Content::SceneDrawError(path) => scene_draw_error_text(path, markup),
            Content::UnknownViewpoint { name, path } => unknown_viewpoint_text(name, path, markup),
        }
    }
}

fn format_path(path: &Path, markup: bool) -> String {
    format_quoted(format!("{path:?}"), markup)
}

/// Formats text that the user wrote and that is already in quotes.
fn format_quoted(quoted: String, markup: bool) -> String {
    if markup {
        let quoted = glib::markup_escape_text(&quoted);
        format!("<span face='monospace' bgcolor='#000000'>{quoted}</span>")
    } else {
        quoted
    }
}

fn format_command(markup: bool) -> &'static str {
    if markup {
        "<span face='monospace' bgcolor='#000000'>niri validate</span>"
    } else {
        "niri validate"
    }
}

/// The text of the notice for a background image that failed to load.
pub fn background_image_error_text(path: &Path, markup: bool) -> String {
    let path = format_path(path, markup);
    let command = format_command(markup);
    format!("Failed to load the background image {path}. Please run {command} to see the error.")
}

/// The text of the notice for a Scene file that failed to load.
pub fn scene_error_text(path: &Path, markup: bool) -> String {
    let path = format_path(path, markup);
    let command = format_command(markup);
    format!("Failed to load the Scene {path}. Please run {command} to see the error.")
}

/// The text of the notice for a Scene that loaded and could not be uploaded to the GPU.
///
/// `niri validate` uses no GPU, so the error is in the log alone.
pub fn scene_draw_error_text(path: &Path, markup: bool) -> String {
    let path = format_path(path, markup);
    format!("Failed to draw the Scene {path}. Please see the log of niri for the error.")
}

/// The text of the notice for a Viewpoint name that the Scene file at `path` does not contain.
pub fn unknown_viewpoint_text(name: &str, path: &Path, markup: bool) -> String {
    let name = format_quoted(format!("{name:?}"), markup);
    let path = format_path(path, markup);
    let command = format_command(markup);
    format!(
        "The Scene {path} has no Viewpoint named {name}, so it is not shown. \
         Please run {command} to see the names."
    )
}

pub fn error_text(markup: bool) -> String {
    let command = format_command(markup);

    format!("Failed to parse the config file. Please run {command} to see the errors.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn background_image_error_names_the_image() {
        let path = Path::new("/home/me/pictures/a&b.png");

        assert_eq!(
            background_image_error_text(path, false),
            "Failed to load the background image \"/home/me/pictures/a&b.png\". \
             Please run niri validate to see the error.",
        );

        // With markup, the characters that are special in markup are escaped.
        let markup = background_image_error_text(path, true);
        assert!(
            markup.contains("&quot;/home/me/pictures/a&amp;b.png&quot;"),
            "{markup}"
        );
    }

    #[test]
    fn scene_error_names_the_file() {
        let path = Path::new("/home/me/scenes/a&b.glb");

        assert_eq!(
            scene_error_text(path, false),
            "Failed to load the Scene \"/home/me/scenes/a&b.glb\". \
             Please run niri validate to see the error.",
        );

        let markup = scene_error_text(path, true);
        assert!(
            markup.contains("&quot;/home/me/scenes/a&amp;b.glb&quot;"),
            "{markup}"
        );
    }

    #[test]
    fn unknown_viewpoint_names_the_viewpoint_and_the_file() {
        let path = Path::new("/home/me/scenes/hall.glb");

        assert_eq!(
            unknown_viewpoint_text("<crypt>", path, false),
            "The Scene \"/home/me/scenes/hall.glb\" has no Viewpoint named \"<crypt>\", \
             so it is not shown. Please run niri validate to see the names.",
        );

        let markup = unknown_viewpoint_text("<crypt>", path, true);
        assert!(markup.contains("&quot;&lt;crypt&gt;&quot;"), "{markup}");
    }
}
