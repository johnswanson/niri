use std::path::PathBuf;

use knuffel::errors::DecodeError;

use crate::utils::expand_home_path;
use crate::{Color, FloatOrInt};

/// The Scene: a 3D world that every output shows behind its workspaces in place of the workspace
/// background images.
///
/// Without a file the feature is off.
#[derive(knuffel::Decode, Debug, Clone, PartialEq)]
pub struct Scene {
    #[knuffel(child, unwrap(argument))]
    pub file: Option<ScenePath>,
    /// How far the Scene is darkened: 0 leaves its colors as authored, and 1 makes it black.
    #[knuffel(child, unwrap(argument), default)]
    pub dimming: FloatOrInt<0, 1>,
    #[knuffel(child, default)]
    pub fog: Fog,
    /// The names of the Viewpoints of the workspace positions on each output, in order: the
    /// first position looks from the first one, and positions past the end of the list start
    /// again from the first.
    ///
    /// With an empty list, the positions take the Viewpoints of the file in the file's order.
    #[knuffel(children(name = "viewpoint"), unwrap(argument))]
    pub viewpoints: Vec<String>,
    /// The memory in MiB above which `niri validate` warns about the Scene.
    #[knuffel(child, unwrap(argument), default = Self::default().memory_limit_mib)]
    pub memory_limit_mib: u32,
}

impl Default for Scene {
    fn default() -> Self {
        Self {
            file: None,
            dimming: FloatOrInt(0.),
            fog: Fog::default(),
            viewpoints: Vec::new(),
            memory_limit_mib: 1024,
        }
    }
}

impl Scene {
    /// The memory limit in bytes.
    pub fn memory_limit_bytes(&self) -> u64 {
        u64::from(self.memory_limit_mib) << 20
    }
}

/// Fog in the Scene: the color of a surface goes toward the fog's color with the distance of the
/// surface from the camera.
#[derive(knuffel::Decode, Debug, Clone, Copy, PartialEq)]
pub struct Fog {
    /// The color that far surfaces take, and that shows where the view meets no surface. Its
    /// alpha is not used.
    #[knuffel(child, default = Self::default().color)]
    pub color: Color,
    /// How fast surfaces fade, per unit of the Scene file: at a distance of `d` units a surface
    /// keeps `exp(-density * d)` of its own color. With 0 there is no fog.
    #[knuffel(child, unwrap(argument), default)]
    pub density: FloatOrInt<0, 100>,
}

impl Default for Fog {
    fn default() -> Self {
        Self {
            color: Color::from_rgba8_unpremul(0, 0, 0, 255),
            density: FloatOrInt(0.),
        }
    }
}

/// Path to a Scene file, with `~` expanded and a relative path resolved against the directory of
/// the config file that contains it.
///
/// The file is not read during parsing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScenePath(pub PathBuf);

impl<S: knuffel::traits::ErrorSpan> knuffel::DecodeScalar<S> for ScenePath {
    fn type_check(
        type_name: &Option<knuffel::span::Spanned<knuffel::ast::TypeName, S>>,
        ctx: &mut knuffel::decode::Context<S>,
    ) {
        if let Some(type_name) = &type_name {
            ctx.emit_error(DecodeError::unexpected(
                type_name,
                "type name",
                "no type name expected for this node",
            ));
        }
    }

    fn raw_decode(
        value: &knuffel::span::Spanned<knuffel::ast::Literal, S>,
        ctx: &mut knuffel::decode::Context<S>,
    ) -> Result<Self, DecodeError<S>> {
        let path = PathBuf::raw_decode(value, ctx)?;
        if path.as_os_str().is_empty() {
            return Err(DecodeError::conversion(
                value,
                "Scene file path must not be empty",
            ));
        }

        expand_home_path(path, value, ctx).map(Self)
    }
}
