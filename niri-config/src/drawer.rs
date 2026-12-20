use knuffel::errors::DecodeError;

use crate::appearance::{BackgroundEffect, BackgroundEffectRule, Shadow, ShadowOffset, ShadowRule};
use crate::layout::{DefaultPresetSize, PresetSize};
use crate::utils::{Flag, MergeWith};
use crate::{Color, FloatOrInt};

/// Default color of the Drawer's panel: slightly darker than the default workspace background.
pub const DEFAULT_BACKGROUND_COLOR: Color = Color::from_array_unpremul([0.2, 0.2, 0.2, 1.]);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Drawer {
    /// Screen edge that the Drawer slides in from.
    pub edge: DrawerEdge,
    /// Width of the Drawer as a proportion of the output width.
    pub width: f64,
    /// Color of the Drawer's panel.
    pub background_color: Color,
    /// Opacity of the Drawer's panel, multiplied with the alpha of `background_color`.
    pub opacity: f32,
    /// Effect drawn behind the Drawer's panel, visible when the panel is not opaque.
    pub background_effect: BackgroundEffect,
    /// Shadow drawn around the Drawer's panel. With a bright color, it is a glow.
    pub shadow: Shadow,
    /// Width of a new column in the Drawer, where a proportion is of the Drawer's width.
    ///
    /// `None` leaves the width to the window.
    pub default_column_width: Option<PresetSize>,
    /// Whether opening the Drawer with the open and toggle actions gives it focus.
    pub focus_on_open: bool,
}

impl Default for Drawer {
    fn default() -> Self {
        Self {
            edge: DrawerEdge::Right,
            width: 1. / 3.,
            background_color: DEFAULT_BACKGROUND_COLOR,
            opacity: 1.,
            background_effect: BackgroundEffect::default(),
            // The panel spans the height of the output, so a shadow shifted down would only
            // be uneven at the top and the bottom.
            shadow: Shadow {
                offset: ShadowOffset {
                    x: FloatOrInt(0.),
                    y: FloatOrInt(0.),
                },
                ..Shadow::default()
            },
            default_column_width: Some(PresetSize::Proportion(1.)),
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
    pub background_color: Option<Color>,
    #[knuffel(child, unwrap(argument))]
    pub opacity: Option<f32>,
    #[knuffel(child, default)]
    pub background_effect: BackgroundEffectRule,
    #[knuffel(child, default)]
    pub shadow: ShadowRule,
    #[knuffel(child)]
    pub default_column_width: Option<DefaultPresetSize>,
    #[knuffel(child)]
    pub focus_on_open: Option<Flag>,
}

impl MergeWith<DrawerPart> for Drawer {
    fn merge_with(&mut self, part: &DrawerPart) {
        merge_clone!((self, part), edge, background_color, opacity);
        merge!((self, part), focus_on_open);
        self.background_effect.merge_with(&part.background_effect);
        self.shadow.merge_with(&part.shadow);

        if let Some(DrawerWidth(width)) = part.width {
            self.width = width;
        }

        if let Some(DefaultPresetSize(width)) = part.default_column_width {
            self.default_column_width = width;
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
    fn background_effect_overrides_glass_options_and_a_later_part_merges_option_by_option() {
        let mut merged = do_parse(
            r#"
            drawer {
                background-effect {
                    glass true
                    refraction 10
                    edge-width 12
                    chromatic-aberration 0.1
                    rim 0.2
                    frost 0.3
                    tint 0.4
                }
            }
            "#,
        );
        merged.merge_with(&DrawerPart {
            background_effect: BackgroundEffectRule {
                frost: Some(FloatOrInt(1.)),
                ..Default::default()
            },
            ..Default::default()
        });

        assert_eq!(merged.background_effect.glass, Some(true));
        assert_debug_snapshot!(merged.background_effect.glass_overrides, @"
        GlassOverrides {
            refraction: Some(
                10.0,
            ),
            edge_width: Some(
                12.0,
            ),
            chromatic_aberration: Some(
                0.1,
            ),
            rim: Some(
                0.2,
            ),
            frost: Some(
                1.0,
            ),
            tint: Some(
                0.4,
            ),
        }
        ");
    }

    #[test]
    fn parse_absent() {
        assert_debug_snapshot!(do_parse(""), @"
        Drawer {
            edge: Right,
            width: 0.3333333333333333,
            background_color: Color {
                r: 0.2,
                g: 0.2,
                b: 0.2,
                a: 1.0,
            },
            opacity: 1.0,
            background_effect: BackgroundEffect {
                xray: None,
                blur: None,
                noise: None,
                saturation: None,
                glass: None,
                glass_overrides: GlassOverrides {
                    refraction: None,
                    edge_width: None,
                    chromatic_aberration: None,
                    rim: None,
                    frost: None,
                    tint: None,
                },
            },
            shadow: Shadow {
                on: false,
                offset: ShadowOffset {
                    x: FloatOrInt(
                        0.0,
                    ),
                    y: FloatOrInt(
                        0.0,
                    ),
                },
                softness: 30.0,
                spread: 5.0,
                draw_behind_window: false,
                color: Color {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.46666667,
                },
                inactive_color: None,
            },
            default_column_width: Some(
                Proportion(
                    1.0,
                ),
            ),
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
        assert_eq!(parsed.edge, DrawerEdge::Left);
        assert_eq!(parsed.width, 0.25);
    }

    #[test]
    fn parse_full_width_as_integer() {
        assert_eq!(do_parse("drawer { width 1; }").width, 1.);
    }

    #[test]
    fn parse_shadow_as_a_glow() {
        let parsed = do_parse(
            r##"
            drawer {
                shadow {
                    on
                    color "#00ff0080"
                    softness 40
                    spread 4
                }
            }
            "##,
        );
        assert!(parsed.shadow.on);
        assert_eq!(
            parsed.shadow.color,
            Color::from_rgba8_unpremul(0, 255, 0, 0x80)
        );
        assert_eq!(parsed.shadow.softness, 40.);
        assert_eq!(parsed.shadow.spread, 4.);
        // Unlike a window's shadow, the Drawer's shadow is not shifted down by default.
        assert_eq!(
            (parsed.shadow.offset.x.0, parsed.shadow.offset.y.0),
            (0., 0.)
        );
    }

    #[test]
    fn parse_focus_on_open() {
        assert!(do_parse("drawer { focus-on-open; }").focus_on_open);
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

    #[test]
    fn parse_appearance_and_default_column_width() {
        let parsed = do_parse(
            r##"
            drawer {
                background-color "#10203080"
                opacity 0.8
                background-effect {
                    xray false
                    blur true
                    noise 0.05
                    saturation 2
                }
                default-column-width { proportion 0.5; }
            }
            "##,
        );
        assert_debug_snapshot!(parsed, @"
        Drawer {
            edge: Right,
            width: 0.3333333333333333,
            background_color: Color {
                r: 0.0627451,
                g: 0.1254902,
                b: 0.1882353,
                a: 0.5019608,
            },
            opacity: 0.8,
            background_effect: BackgroundEffect {
                xray: Some(
                    false,
                ),
                blur: Some(
                    true,
                ),
                noise: Some(
                    0.05,
                ),
                saturation: Some(
                    2.0,
                ),
                glass: None,
                glass_overrides: GlassOverrides {
                    refraction: None,
                    edge_width: None,
                    chromatic_aberration: None,
                    rim: None,
                    frost: None,
                    tint: None,
                },
            },
            shadow: Shadow {
                on: false,
                offset: ShadowOffset {
                    x: FloatOrInt(
                        0.0,
                    ),
                    y: FloatOrInt(
                        0.0,
                    ),
                },
                softness: 30.0,
                spread: 5.0,
                draw_behind_window: false,
                color: Color {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.46666667,
                },
                inactive_color: None,
            },
            default_column_width: Some(
                Proportion(
                    0.5,
                ),
            ),
            focus_on_open: false,
        }
        ");
    }

    #[test]
    fn parse_fixed_default_column_width() {
        let parsed = do_parse("drawer { default-column-width { fixed 400; }; }");
        assert_eq!(parsed.default_column_width, Some(PresetSize::Fixed(400)));
    }

    #[test]
    fn parse_empty_default_column_width() {
        let parsed = do_parse("drawer { default-column-width {}; }");
        assert_eq!(parsed.default_column_width, None);
    }

    #[test]
    fn merged_part_keeps_keys_it_does_not_set() {
        let mut merged = do_parse(
            r#"
            drawer {
                opacity 0.5
                background-effect { blur true; }
                default-column-width { proportion 0.5; }
            }
            "#,
        );
        merged.merge_with(&DrawerPart {
            background_effect: BackgroundEffectRule {
                xray: Some(false),
                ..Default::default()
            },
            ..Default::default()
        });

        assert_eq!(merged.opacity, 0.5);
        assert_eq!(merged.background_effect.blur, Some(true));
        assert_eq!(merged.background_effect.xray, Some(false));
        assert_eq!(
            merged.default_column_width,
            Some(PresetSize::Proportion(0.5))
        );
    }

    #[test]
    fn reject_invalid_background_color() {
        let err = parse_error(r#"drawer { background-color "glass"; }"#);
        assert_debug_snapshot!(err, @r#""ConfigIncludeError { main: Error { source_code: NamedSource { name: \"config.kdl\", source: \"<redacted>\", errors: [  × invalid unknown format\n  ╰─▶ invalid unknown format\n] }, includes: [] }""#);
    }

    #[test]
    fn reject_non_numeric_opacity() {
        let err = parse_error(r#"drawer { opacity "half"; }"#);
        assert_debug_snapshot!(err, @r#""ConfigIncludeError { main: Error { source_code: NamedSource { name: \"config.kdl\", source: \"<redacted>\", errors: [  × expected string scalar, found string\n] }, includes: [] }""#);
    }

    #[test]
    fn reject_unknown_background_effect_key() {
        let err = parse_error("drawer { background-effect { glow true; }; }");
        assert_debug_snapshot!(err, @r#""ConfigIncludeError { main: Error { source_code: NamedSource { name: \"config.kdl\", source: \"<redacted>\", errors: [  × unexpected node `glow`\n] }, includes: [] }""#);
    }

    #[test]
    fn reject_default_column_width_as_argument() {
        let err = parse_error("drawer { default-column-width 0.5; }");
        assert_debug_snapshot!(err, @r#""ConfigIncludeError { main: Error { source_code: NamedSource { name: \"config.kdl\", source: \"<redacted>\", errors: [  × no arguments expected for this node\n] }, includes: [] }""#);
    }

    #[test]
    fn reject_default_column_width_with_two_sizes() {
        let err = parse_error("drawer { default-column-width { proportion 0.5; fixed 400; }; }");
        assert_debug_snapshot!(err, @r#""ConfigIncludeError { main: Error { source_code: NamedSource { name: \"config.kdl\", source: \"<redacted>\", errors: [  × expected no more than one child\n] }, includes: [] }""#);
    }
}
