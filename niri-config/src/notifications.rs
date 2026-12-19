use crate::utils::MergeWith;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Notifications {
    pub off: bool,
    pub default_timeout_ms: u32,
    pub max_visible: u32,
}

impl Default for Notifications {
    fn default() -> Self {
        Self {
            off: false,
            default_timeout_ms: 5000,
            max_visible: 5,
        }
    }
}

#[derive(knuffel::Decode, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct NotificationsPart {
    #[knuffel(child)]
    pub on: bool,
    #[knuffel(child)]
    pub off: bool,
    #[knuffel(child, unwrap(argument))]
    pub default_timeout_ms: Option<u32>,
    #[knuffel(child, unwrap(argument))]
    pub max_visible: Option<u32>,
}

impl MergeWith<NotificationsPart> for Notifications {
    fn merge_with(&mut self, part: &NotificationsPart) {
        self.off |= part.off;
        if part.on {
            self.off = false;
        }

        merge_clone!((self, part), default_timeout_ms, max_visible);
    }
}

#[cfg(test)]
mod tests {
    use insta::assert_debug_snapshot;

    use super::*;
    use crate::Config;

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
    fn parse_absent() {
        assert_debug_snapshot!(do_parse(""), @"
        Notifications {
            off: false,
            default_timeout_ms: 5000,
            max_visible: 5,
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
        assert_debug_snapshot!(parsed, @"
        Notifications {
            off: true,
            default_timeout_ms: 8000,
            max_visible: 5,
        }
        ");
    }

    #[test]
    fn parse_on() {
        // `on` exists so that an included file can undo an earlier `off`.
        assert_debug_snapshot!(do_parse("notifications { on; }"), @"
        Notifications {
            off: false,
            default_timeout_ms: 5000,
            max_visible: 5,
        }
        ");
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
        assert_debug_snapshot!(do_parse("notifications { max-visible 3; }"), @"
        Notifications {
            off: false,
            default_timeout_ms: 5000,
            max_visible: 3,
        }
        ");
    }

    #[test]
    fn parse_max_visible_zero() {
        // Zero is no limit.
        assert_debug_snapshot!(do_parse("notifications { max-visible 0; }"), @"
        Notifications {
            off: false,
            default_timeout_ms: 5000,
            max_visible: 0,
        }
        ");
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
}
