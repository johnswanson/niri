use crate::appearance::{BackgroundEffect, BackgroundEffectRule, BlockOutFrom};
use crate::utils::MergeWith;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Notifications {
    pub off: bool,
    pub default_timeout_ms: u32,
    pub max_visible: u32,
    /// The corner of the working area where popups show.
    pub position: PopupPosition,
    pub opacity: f32,
    pub background_effect: BackgroundEffect,
    pub block_out_from: Option<BlockOutFrom>,
}

impl Default for Notifications {
    fn default() -> Self {
        Self {
            off: false,
            default_timeout_ms: 5000,
            max_visible: 5,
            position: PopupPosition::default(),
            opacity: 1.,
            background_effect: BackgroundEffect::default(),
            block_out_from: None,
        }
    }
}

#[derive(knuffel::DecodeScalar, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum PopupPosition {
    TopLeft,
    #[default]
    TopRight,
    BottomLeft,
    BottomRight,
}

#[derive(knuffel::Decode, Debug, Default, Clone, Copy, PartialEq)]
pub struct NotificationsPart {
    #[knuffel(child)]
    pub on: bool,
    #[knuffel(child)]
    pub off: bool,
    #[knuffel(child, unwrap(argument))]
    pub default_timeout_ms: Option<u32>,
    #[knuffel(child, unwrap(argument))]
    pub max_visible: Option<u32>,
    #[knuffel(child, unwrap(argument))]
    pub position: Option<PopupPosition>,
    #[knuffel(child, unwrap(argument))]
    pub opacity: Option<f32>,
    #[knuffel(child, default)]
    pub background_effect: BackgroundEffectRule,
    #[knuffel(child)]
    pub block_out_from: Option<BlockOutFrom>,
}

impl MergeWith<NotificationsPart> for Notifications {
    fn merge_with(&mut self, part: &NotificationsPart) {
        self.off |= part.off;
        if part.on {
            self.off = false;
        }

        merge_clone!(
            (self, part),
            default_timeout_ms,
            max_visible,
            position,
            opacity
        );
        merge_clone_opt!((self, part), block_out_from);
        self.background_effect.merge_with(&part.background_effect);
    }
}

#[cfg(test)]
mod tests {
    use insta::assert_debug_snapshot;

    use super::*;
    use crate::appearance::BlockOutTarget;
    use crate::{Config, FloatOrInt};

    #[track_caller]
    fn do_parse(text: &str) -> Notifications {
        Config::parse_mem(text)
            .map_err(miette::Report::new)
            .unwrap()
            .notifications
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
            notifications {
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
        merged.merge_with(&NotificationsPart {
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
        Notifications {
            off: false,
            default_timeout_ms: 5000,
            max_visible: 5,
            position: TopRight,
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
            block_out_from: None,
        }
        ");
    }

    #[test]
    fn parse_off_and_timeout() {
        let parsed = do_parse(
            r#"
            notifications {
                off
                default-timeout-ms 8000
            }
            "#,
        );
        assert!(parsed.off);
        assert_eq!(parsed.default_timeout_ms, 8000);
    }

    #[test]
    fn on_in_a_later_block_undoes_off() {
        // `on` exists so that an included file can undo an earlier `off`.
        let mut merged = do_parse("notifications { off; }");
        assert!(merged.off);

        merged.merge_with(&NotificationsPart {
            on: true,
            ..Default::default()
        });
        assert!(!merged.off);
    }

    #[test]
    fn reject_negative_timeout() {
        let err = parse_error("notifications { default-timeout-ms -1; }");
        assert_debug_snapshot!(err, @r#""ConfigIncludeError { main: Error { source_code: NamedSource { name: \"config.kdl\", source: \"<redacted>\", errors: [  × invalid digit found in string\n  ╰─▶ invalid digit found in string\n] }, includes: [] }""#);
    }

    #[test]
    fn reject_non_numeric_timeout() {
        let err = parse_error(r#"notifications { default-timeout-ms "soon"; }"#);
        assert_debug_snapshot!(err, @r#""ConfigIncludeError { main: Error { source_code: NamedSource { name: \"config.kdl\", source: \"<redacted>\", errors: [  × expected string scalar, found string\n] }, includes: [] }""#);
    }

    #[test]
    fn reject_unknown_key() {
        let err = parse_error("notifications { volume 3; }");
        assert_debug_snapshot!(err, @r#""ConfigIncludeError { main: Error { source_code: NamedSource { name: \"config.kdl\", source: \"<redacted>\", errors: [  × unexpected node `volume`\n] }, includes: [] }""#);
    }

    #[test]
    fn parse_max_visible() {
        assert_eq!(do_parse("notifications { max-visible 3; }").max_visible, 3);
    }

    #[test]
    fn parse_max_visible_zero() {
        // Zero is no limit.
        assert_eq!(do_parse("notifications { max-visible 0; }").max_visible, 0);
    }

    #[test]
    fn reject_negative_max_visible() {
        let err = parse_error("notifications { max-visible -1; }");
        assert_debug_snapshot!(err, @r#""ConfigIncludeError { main: Error { source_code: NamedSource { name: \"config.kdl\", source: \"<redacted>\", errors: [  × invalid digit found in string\n  ╰─▶ invalid digit found in string\n] }, includes: [] }""#);
    }

    #[test]
    fn reject_fractional_max_visible() {
        let err = parse_error("notifications { max-visible 2.5; }");
        assert_debug_snapshot!(err, @r#""ConfigIncludeError { main: Error { source_code: NamedSource { name: \"config.kdl\", source: \"<redacted>\", errors: [  × expected string scalar, found decimal\n] }, includes: [] }""#);
    }

    #[test]
    fn reject_max_visible_without_a_value() {
        let err = parse_error("notifications { max-visible; }");
        assert_debug_snapshot!(err, @r#""ConfigIncludeError { main: Error { source_code: NamedSource { name: \"config.kdl\", source: \"<redacted>\", errors: [  × additional argument `max_visible` is required\n] }, includes: [] }""#);
    }

    #[test]
    fn parse_position() {
        for (text, expected) in [
            ("top-left", PopupPosition::TopLeft),
            ("top-right", PopupPosition::TopRight),
            ("bottom-left", PopupPosition::BottomLeft),
            ("bottom-right", PopupPosition::BottomRight),
        ] {
            let parsed = do_parse(&format!(r#"notifications {{ position "{text}"; }}"#));
            assert_eq!(parsed.position, expected);
        }
    }

    #[test]
    fn parse_appearance() {
        let parsed = do_parse(
            r#"
            notifications {
                position "bottom-left"
                opacity 0.8
                background-effect {
                    xray false
                    blur true
                    noise 0.1
                    saturation 2
                }
                block-out-from "screencast"
            }
            "#,
        );
        assert_debug_snapshot!(parsed, @"
        Notifications {
            off: false,
            default_timeout_ms: 5000,
            max_visible: 5,
            position: BottomLeft,
            opacity: 0.8,
            background_effect: BackgroundEffect {
                xray: Some(
                    false,
                ),
                blur: Some(
                    true,
                ),
                noise: Some(
                    0.1,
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
            block_out_from: Some(
                BlockOutFrom {
                    target: Screencast,
                    kind: Fill,
                },
            ),
        }
        ");
    }

    #[test]
    fn parse_block_out_from_screen_capture_hide() {
        let parsed = do_parse(r#"notifications { block-out-from "screen-capture" kind="hide"; }"#);
        assert_debug_snapshot!(parsed.block_out_from, @"
        Some(
            BlockOutFrom {
                target: ScreenCapture,
                kind: Hide,
            },
        )
        ");
    }

    #[test]
    fn included_block_keeps_appearance_that_it_does_not_set() {
        // An included file merges its block into the one before it.
        let mut merged = do_parse(
            r#"
            notifications {
                position "bottom-right"
                opacity 0.5
                background-effect {
                    blur true
                }
                block-out-from "screencast"
            }
            "#,
        );
        merged.merge_with(&NotificationsPart {
            background_effect: BackgroundEffectRule {
                xray: Some(false),
                ..Default::default()
            },
            ..Default::default()
        });

        assert_eq!(merged.position, PopupPosition::BottomRight);
        assert_eq!(merged.opacity, 0.5);
        assert_eq!(
            merged.background_effect,
            BackgroundEffect {
                xray: Some(false),
                blur: Some(true),
                noise: None,
                saturation: None,
                glass: None,
                glass_overrides: Default::default(),
            }
        );
        assert_eq!(
            merged.block_out_from.map(|rule| rule.target),
            Some(BlockOutTarget::Screencast)
        );
    }

    #[test]
    fn reject_unknown_position() {
        let err = parse_error(r#"notifications { position "center"; }"#);
        assert_debug_snapshot!(err, @r#""ConfigIncludeError { main: Error { source_code: NamedSource { name: \"config.kdl\", source: \"<redacted>\", errors: [  × expected `top-left`, `top-right`, or one of 2 others\n  ╰─▶ expected `top-left`, `top-right`, or one of 2 others\n] }, includes: [] }""#);
    }

    #[test]
    fn reject_position_without_a_value() {
        let err = parse_error("notifications { position; }");
        assert_debug_snapshot!(err, @r#""ConfigIncludeError { main: Error { source_code: NamedSource { name: \"config.kdl\", source: \"<redacted>\", errors: [  × additional argument `position` is required\n] }, includes: [] }""#);
    }

    #[test]
    fn reject_non_numeric_opacity() {
        let err = parse_error(r#"notifications { opacity "half"; }"#);
        assert_debug_snapshot!(err, @r#""ConfigIncludeError { main: Error { source_code: NamedSource { name: \"config.kdl\", source: \"<redacted>\", errors: [  × expected string scalar, found string\n] }, includes: [] }""#);
    }

    #[test]
    fn reject_unknown_block_out_target() {
        let err = parse_error(r#"notifications { block-out-from "everything"; }"#);
        assert_debug_snapshot!(err, @r#""ConfigIncludeError { main: Error { source_code: NamedSource { name: \"config.kdl\", source: \"<redacted>\", errors: [  × expected one of `screencast`, `screen-capture`\n  ╰─▶ expected one of `screencast`, `screen-capture`\n] }, includes: [] }""#);
    }

    #[test]
    fn reject_unknown_background_effect_key() {
        let err = parse_error(
            r#"
            notifications {
                background-effect {
                    glow true
                }
            }
            "#,
        );
        assert_debug_snapshot!(err, @r#""ConfigIncludeError { main: Error { source_code: NamedSource { name: \"config.kdl\", source: \"<redacted>\", errors: [  × unexpected node `glow`\n] }, includes: [] }""#);
    }
}
