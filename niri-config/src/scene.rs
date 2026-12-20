use std::path::PathBuf;

use knuffel::errors::DecodeError;

use crate::utils::expand_home_path;
use crate::FloatOrInt;

/// The Scene: a 3D world that every output shows behind its workspaces in place of the workspace
/// background images.
///
/// Without a file the feature is off.
#[derive(knuffel::Decode, Debug, Default, Clone, PartialEq)]
pub struct Scene {
    #[knuffel(child, unwrap(argument))]
    pub file: Option<ScenePath>,
    /// How far the Scene is darkened: 0 leaves its colors as authored, and 1 makes it black.
    #[knuffel(child, unwrap(argument), default)]
    pub dimming: FloatOrInt<0, 1>,
    /// The names of the Viewpoints of the workspace positions on each output, in order: the
    /// first position looks from the first one, and positions past the end of the list start
    /// again from the first.
    ///
    /// With an empty list, the positions take the Viewpoints of the file in the file's order.
    #[knuffel(children(name = "viewpoint"), unwrap(argument))]
    pub viewpoints: Vec<String>,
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
