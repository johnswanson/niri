use knuffel::errors::DecodeError;

use crate::utils::{Flag, MergeWith};
use crate::Color;

/// Default color of the Drawer's panel: slightly darker than the default workspace background.
pub const DEFAULT_BACKGROUND_COLOR: Color = Color::from_array_unpremul([0.2, 0.2, 0.2, 1.]);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Drawer {
    /// Screen edge that the Drawer slides in from.
    pub edge: DrawerEdge,
    /// Width of the Drawer as a proportion of the output width.
    pub width: f64,
    /// Whether opening the Drawer with the open and toggle actions gives it focus.
    pub focus_on_open: bool,
}

impl Default for Drawer {
    fn default() -> Self {
        Self {
            edge: DrawerEdge::Right,
            width: 1. / 3.,
            focus_on_open: false,
        }
    }
}

#[derive(knuffel::DecodeScalar, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum DrawerEdge {
    Left,
    #[default]
    Right,
}

/// Proportion of the output width: greater than 0 and at most 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DrawerWidth(pub f64);

#[derive(knuffel::Decode, Debug, Default, Clone, Copy, PartialEq)]
pub struct DrawerPart {
    #[knuffel(child, unwrap(argument))]
    pub edge: Option<DrawerEdge>,
    #[knuffel(child, unwrap(argument))]
    pub width: Option<DrawerWidth>,
    #[knuffel(child)]
    pub focus_on_open: Option<Flag>,
}

impl MergeWith<DrawerPart> for Drawer {
    fn merge_with(&mut self, part: &DrawerPart) {
        merge_clone!((self, part), edge);
        merge!((self, part), focus_on_open);

        if let Some(DrawerWidth(width)) = part.width {
            self.width = width;
        }
    }
}

impl<S: knuffel::traits::ErrorSpan> knuffel::DecodeScalar<S> for DrawerWidth {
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
        val: &knuffel::span::Spanned<knuffel::ast::Literal, S>,
        ctx: &mut knuffel::decode::Context<S>,
    ) -> Result<Self, DecodeError<S>> {
        let default = Self(Drawer::default().width);

        let value: Result<f64, String> = match &**val {
            knuffel::ast::Literal::Int(value) => i32::try_from(value)
                .map(f64::from)
                .map_err(|err| err.to_string()),
            knuffel::ast::Literal::Decimal(value) => {
                f64::try_from(value).map_err(|err| err.to_string())
            }
            _ => {
                ctx.emit_error(DecodeError::unsupported(
                    val,
                    "Unsupported value, only numbers are recognized",
                ));
                return Ok(default);
            }
        };

        match value {
            Ok(value) if value > 0. && value <= 1. => Ok(Self(value)),
            Ok(_) => {
                ctx.emit_error(DecodeError::conversion(
                    val,
                    "value must be greater than 0 and at most 1",
                ));
                Ok(default)
            }
            Err(e) => {
                ctx.emit_error(DecodeError::conversion(val, e));
                Ok(default)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use insta::assert_debug_snapshot;

    use super::*;
    use crate::Config;

    #[track_caller]
    fn do_parse(text: &str) -> Drawer {
        Config::parse_mem(text)
            .map_err(miette::Report::new)
            .unwrap()
            .drawer
    }

    #[track_caller]
    fn parse_error(text: &str) -> String {
        let err = match Config::parse_mem(text) {
            Ok(_) => panic!("expected a parse error for:\n{text}"),
            Err(err) => err,
        };
        format!("{err:?}")
    }

    #[test]
    fn parse_absent() {
        assert_debug_snapshot!(do_parse(""), @"
        Drawer {
            edge: Right,
            width: 0.3333333333333333,
            focus_on_open: false,
        }
        ");
    }

    #[test]
    fn parse_edge_and_width() {
        let parsed = do_parse(
            r#"
            drawer {
                edge "left"
                width 0.25
            }
            "#,
        );
        assert_debug_snapshot!(parsed, @"
        Drawer {
            edge: Left,
            width: 0.25,
            focus_on_open: false,
        }
        ");
    }

    #[test]
    fn parse_full_width_as_integer() {
        assert_debug_snapshot!(do_parse("drawer { width 1; }"), @"
        Drawer {
            edge: Right,
            width: 1.0,
            focus_on_open: false,
        }
        ");
    }

    #[test]
    fn parse_focus_on_open() {
        assert_debug_snapshot!(do_parse("drawer { focus-on-open; }"), @"
        Drawer {
            edge: Right,
            width: 0.3333333333333333,
            focus_on_open: true,
        }
        ");
    }

    #[test]
    fn parse_focus_on_open_false() {
        assert!(!do_parse("drawer { focus-on-open false; }").focus_on_open);
    }

    #[test]
    fn reject_non_boolean_focus_on_open() {
        let err = parse_error(r#"drawer { focus-on-open "yes"; }"#);
        assert_debug_snapshot!(err, @r#""ConfigIncludeError { main: Error { source_code: NamedSource { name: \"config.kdl\", source: \"<redacted>\", errors: [  × expected boolean scalar, found string\n] }, includes: [] }""#);
    }

    #[test]
    fn reject_unknown_edge() {
        let err = parse_error(r#"drawer { edge "top"; }"#);
        assert_debug_snapshot!(err, @r#""ConfigIncludeError { main: Error { source_code: NamedSource { name: \"config.kdl\", source: \"<redacted>\", errors: [  × expected one of `left`, `right`\n  ╰─▶ expected one of `left`, `right`\n] }, includes: [] }""#);
    }

    #[test]
    fn reject_zero_width() {
        let err = parse_error("drawer { width 0; }");
        assert_debug_snapshot!(err, @r#""ConfigIncludeError { main: Error { source_code: NamedSource { name: \"config.kdl\", source: \"<redacted>\", errors: [  × value must be greater than 0 and at most 1\n  ╰─▶ value must be greater than 0 and at most 1\n] }, includes: [] }""#);
    }

    #[test]
    fn reject_width_above_one() {
        let err = parse_error("drawer { width 1.5; }");
        assert_debug_snapshot!(err, @r#""ConfigIncludeError { main: Error { source_code: NamedSource { name: \"config.kdl\", source: \"<redacted>\", errors: [  × value must be greater than 0 and at most 1\n  ╰─▶ value must be greater than 0 and at most 1\n] }, includes: [] }""#);
    }

    #[test]
    fn reject_non_numeric_width() {
        let err = parse_error(r#"drawer { width "wide"; }"#);
        assert_debug_snapshot!(err, @r#""ConfigIncludeError { main: Error { source_code: NamedSource { name: \"config.kdl\", source: \"<redacted>\", errors: [  × Unsupported value, only numbers are recognized\n] }, includes: [] }""#);
    }

    #[test]
    fn reject_unknown_key() {
        let err = parse_error("drawer { height 3; }");
        assert_debug_snapshot!(err, @r#""ConfigIncludeError { main: Error { source_code: NamedSource { name: \"config.kdl\", source: \"<redacted>\", errors: [  × unexpected node `height`\n] }, includes: [] }""#);
    }
}
