use std::path::PathBuf;

use knuffel::errors::DecodeError;

use crate::utils::expand_home_path;

/// Background images for workspaces, by workspace position.
///
/// Position 1 on an output shows the first image, position 2 the second, and positions past the
/// end of the list start again from the first image. An empty list turns the feature off.
#[derive(knuffel::Decode, Debug, Default, Clone, PartialEq, Eq)]
pub struct WorkspaceBackgrounds {
    #[knuffel(children(name = "image"), unwrap(argument))]
    pub images: Vec<BackgroundImagePath>,
}

/// Path to a background image, with `~` expanded and a relative path resolved against the
/// directory of the config file that contains it.
///
/// The file is not read during parsing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackgroundImagePath(pub PathBuf);

impl WorkspaceBackgrounds {
    pub fn paths(&self) -> impl Iterator<Item = &PathBuf> {
        self.images.iter().map(|image| &image.0)
    }
}

impl<S: knuffel::traits::ErrorSpan> knuffel::DecodeScalar<S> for BackgroundImagePath {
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
                "image path must not be empty",
            ));
        }

        expand_home_path(path, value, ctx).map(Self)
    }
}
