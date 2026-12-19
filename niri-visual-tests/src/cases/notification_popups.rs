use std::time::Duration;

use niri::notifications::core::{Notification, Notifications};
use niri::notifications::popups::PopupRenderer;
use smithay::backend::renderer::element::RenderElement;
use smithay::backend::renderer::gles::GlesRenderer;
use smithay::utils::{Physical, Rectangle, Size};

use super::{Args, TestCase};

pub struct NotificationPopups {
    notifications: Notifications,
    renderer: PopupRenderer,
}

impl NotificationPopups {
    pub fn new(_args: Args) -> Self {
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
        self.renderer.render(
            renderer,
            1.,
            area,
            self.notifications.popups(),
            &mut |elem| rv.push(Box::new(elem)),
        );
        rv
    }
}
