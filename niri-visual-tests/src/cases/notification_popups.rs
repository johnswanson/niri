use std::time::Duration;

use niri::notifications::core::{Notification, Notifications};
use niri::notifications::popups::PopupRenderer;
use niri::render_helpers::{RenderCtx, RenderTarget};
use niri_config::{BlockOutFrom, BlockOutKind, BlockOutTarget, PopupPosition};
use smithay::backend::renderer::element::RenderElement;
use smithay::backend::renderer::gles::GlesRenderer;
use smithay::utils::{Physical, Rectangle, Size};

use super::{Args, TestCase};

pub struct NotificationPopups {
    notifications: Notifications,
    renderer: PopupRenderer,
    config: niri_config::Notifications,
    target: RenderTarget,
}

impl NotificationPopups {
    pub fn new(args: Args) -> Self {
        Self::with_config(args, niri_config::Notifications::default())
    }

    pub fn bottom_left_translucent(args: Args) -> Self {
        let config = niri_config::Notifications {
            position: PopupPosition::BottomLeft,
            opacity: 0.5,
            ..Default::default()
        };
        Self::with_config(args, config)
    }

    /// The popups as a screencast shows them when they are blocked out of it.
    pub fn blocked_out(args: Args) -> Self {
        let config = niri_config::Notifications {
            block_out_from: Some(BlockOutFrom {
                target: BlockOutTarget::Screencast,
                kind: BlockOutKind::Fill,
            }),
            ..Default::default()
        };
        let mut rv = Self::with_config(args, config);
        rv.target = RenderTarget::Screencast;
        rv
    }

    fn with_config(_args: Args, config: niri_config::Notifications) -> Self {
        let mut notifications = Notifications::new();
        for (summary, body) in [
            ("Summary only", ""),
            ("Summary and body", "The body is on its own line."),
            (
                "Markup & <i>plain text</i>",
                "<b>Tags</b> show as they are, and a long body wraps onto the next line when it \
                 reaches the edge of the popup.",
            ),
        ] {
            let notification = Notification {
                summary: summary.to_owned(),
                body: body.to_owned(),
                ..Default::default()
            };
            notifications.receive(notification, &[], false, Duration::ZERO, None);
        }

        Self {
            notifications,
            renderer: PopupRenderer::new(),
            config,
            target: RenderTarget::Output,
        }
    }
}

impl TestCase for NotificationPopups {
    fn render(
        &mut self,
        renderer: &mut GlesRenderer,
        size: Size<i32, Physical>,
    ) -> Vec<Box<dyn RenderElement<GlesRenderer>>> {
        let area = Rectangle::from_size(size.to_f64().to_logical(1.));

        let mut rv: Vec<Box<dyn RenderElement<GlesRenderer>>> = Vec::new();
        let ctx = RenderCtx {
            renderer,
            target: self.target,
            xray: None,
        };
        self.renderer.render(
            ctx,
            1.,
            area,
            &self.config,
            niri_config::Blur::default(),
            niri_config::Glass::default(),
            self.notifications.popups(),
            &mut |elem| rv.push(Box::new(elem)),
        );
        rv
    }
}
