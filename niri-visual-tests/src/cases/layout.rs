use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use niri::animation::Clock;
use niri::layout::{
    ActivateWindow, AddWindowTarget, DrawerPlace, LayoutElement as _, Options, SizingMode,
};
use niri::render_helpers::background_image::BackgroundImage;
use niri::render_helpers::memory::MemoryBuffer;
use niri::render_helpers::{RenderCtx, RenderTarget};
use niri::scene::render::SceneTarget;
use niri::scene::{self, example, reader};
use niri_config::{Color, Config, OutputName, PresetSize};
use smithay::backend::allocator::Fourcc;
use smithay::backend::renderer::element::utils::{
    Relocate, RelocateRenderElement, RescaleRenderElement,
};
use smithay::backend::renderer::element::RenderElement;
use smithay::backend::renderer::gles::GlesRenderer;
use smithay::desktop::layer_map_for_output;
use smithay::output::{Mode, Output, PhysicalProperties, Subpixel};
use smithay::utils::{Physical, Point, Size, Transform};

use super::{Args, TestCase};
use crate::test_window::TestWindow;

type DynStepFn = Box<dyn FnOnce(&mut Layout)>;

pub struct Layout {
    output: Output,
    windows: Vec<TestWindow>,
    clock: Clock,
    layout: niri::layout::Layout<TestWindow>,
    start_time: Duration,
    steps: HashMap<Duration, DynStepFn>,
    draw_backgrounds: bool,
    /// The Scene that is drawn behind the workspaces, and what the output last drew of it.
    scene: Option<(scene::State, SceneTarget)>,
    /// The dimming and the fog of the Scene.
    scene_config: niri_config::Scene,
}

/// Makes an opaque image with stripes of two colors, `period` pixels apart.
fn striped_image(name: &str, colors: [[u8; 3]; 2], period: i32, slope: i32) -> Rc<BackgroundImage> {
    let (w, h) = (320, 180);
    let mut data = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let stripe = (x + y * slope).rem_euclid(period * 2) < period;
            let [r, g, b] = colors[usize::from(stripe)];
            data.extend([r, g, b, 255]);
        }
    }

    let pixels = MemoryBuffer::new(data, Fourcc::Abgr8888, (w, h), 1., Transform::Normal);
    Rc::new(BackgroundImage::from_memory(name.into(), pixels))
}

impl Layout {
    pub fn new(args: Args) -> Self {
        let Args { size, clock } = args;

        let output = Output::new(
            String::new(),
            PhysicalProperties {
                size: Size::from((size.w, size.h)),
                subpixel: Subpixel::Unknown,
                make: String::new(),
                model: String::new(),
                serial_number: String::new(),
            },
        );
        let mode = Some(Mode {
            size: size.to_physical(1),
            refresh: 60000,
        });
        output.change_current_state(mode, None, None, None);
        output.user_data().insert_if_missing(|| OutputName {
            connector: String::new(),
            make: None,
            model: None,
            serial: None,
        });

        let options = Options {
            layout: niri_config::Layout {
                focus_ring: niri_config::FocusRing {
                    off: true,
                    ..Default::default()
                },
                border: niri_config::Border {
                    off: false,
                    width: 4.,
                    active_color: Color::from_rgba8_unpremul(255, 163, 72, 255),
                    inactive_color: Color::from_rgba8_unpremul(50, 50, 50, 255),
                    urgent_color: Color::from_rgba8_unpremul(155, 0, 0, 255),
                    active_gradient: None,
                    inactive_gradient: None,
                    urgent_gradient: None,
                },
                ..Default::default()
            },
            ..Default::default()
        };
        let mut layout = niri::layout::Layout::with_options(clock.clone(), options);
        layout.add_output(output.clone(), None);

        let start_time = clock.now_unadjusted();

        Self {
            output,
            windows: Vec::new(),
            clock,
            layout,
            start_time,
            steps: HashMap::new(),
            draw_backgrounds: false,
            scene: None,
            scene_config: niri_config::Scene::default(),
        }
    }

    pub fn background_crossfade(args: Args) -> Self {
        let mut rv = Self::new(args);
        rv.draw_backgrounds = true;

        rv.layout.set_background_images(vec![
            striped_image("red", [[150, 40, 40], [200, 80, 60]], 20, 1),
            striped_image("blue", [[30, 60, 150], [60, 110, 200]], 30, -1),
            striped_image("green", [[30, 120, 60], [90, 170, 90]], 40, 0),
        ]);

        // One window on each of the first three workspaces, so that none of them is removed.
        for id in 0..3 {
            rv.layout.switch_workspace(id, false);
            rv.add_window(TestWindow::freeform(id), Some(PresetSize::Proportion(0.3)));
        }
        rv.layout.switch_workspace(0, false);

        // The first workspace moves to the second position and back.
        rv.add_step(500, |l| l.layout.move_workspace_down());
        rv.add_step(1500, |l| l.layout.move_workspace_up());

        // It turns back in the middle of a crossfade.
        rv.add_step(2500, |l| l.layout.move_workspace_down());
        rv.add_step(2650, |l| l.layout.move_workspace_up());

        // It moves on to the third position in the middle of a crossfade.
        rv.add_step(3500, |l| l.layout.move_workspace_down());
        rv.add_step(3650, |l| l.layout.move_workspace_down());

        rv
    }

    /// Shows the example hall as niri shows a Scene, in the fog that suits it.
    fn show_hall(&mut self) {
        let hall = reader::read(&example::hall()).unwrap();
        // No file is loaded, so the results of the loads are not needed.
        let (mut scene, _loads) = scene::State::new();
        // No list: the positions take the hall's Viewpoints in the order of the file.
        let names = scene.show(hall, &Config::default());
        self.layout.set_scene_viewpoints(names);
        self.scene = Some((scene, SceneTarget::new()));
        self.scene_config.fog = example::hall_fog();
    }

    /// The example hall behind six workspaces with one window each. The view travels between the
    /// hall's Viewpoints as the workspaces switch.
    pub fn scene(args: Args) -> Self {
        let mut rv = Self::new(args);

        rv.show_hall();

        // One window on each of the first six workspaces, so that none of them is removed.
        for id in 0..6 {
            rv.layout.switch_workspace(id, false);
            rv.add_window(TestWindow::freeform(id), Some(PresetSize::Proportion(0.3)));
        }
        rv.layout.switch_workspace(0, false);

        // Down the nave, one workspace at a time.
        rv.add_step(1000, |l| l.layout.switch_workspace_down(true));
        rv.add_step(2500, |l| l.layout.switch_workspace_down(true));

        // It turns back in the middle of a switch.
        rv.add_step(4000, |l| l.layout.switch_workspace_down(true));
        rv.add_step(4150, |l| l.layout.switch_workspace_up(true));

        // Across several workspaces, through each Viewpoint in between, and back.
        rv.add_step(5500, |l| l.layout.switch_workspace(5, true));
        rv.add_step(8000, |l| l.layout.switch_workspace(0, true));

        rv
    }

    /// The example hall behind the overview. The Scene fills the output, each workspace is a
    /// tinted pane over it, and the view travels as the workspaces switch inside the overview.
    pub fn scene_overview(args: Args) -> Self {
        let mut rv = Self::new(args);

        rv.show_hall();

        // One window on each of the first six workspaces, so that none of them is removed.
        for id in 0..6 {
            rv.layout.switch_workspace(id, false);
            rv.add_window(TestWindow::freeform(id), Some(PresetSize::Proportion(0.3)));
        }
        rv.layout.switch_workspace(0, false);

        // The overview opens without moving the view, and the tint appears.
        rv.add_step(1000, |l| l.layout.toggle_overview());

        // Down the nave inside the overview.
        rv.add_step(2500, |l| l.layout.switch_workspace_down(true));
        rv.add_step(4000, |l| l.layout.switch_workspace(4, true));

        // The overview closes in the middle of a switch, and opens again.
        rv.add_step(6000, |l| l.layout.switch_workspace(1, true));
        rv.add_step(6300, |l| l.layout.toggle_overview());
        rv.add_step(8000, |l| l.layout.toggle_overview());

        rv
    }

    pub fn open_in_between(args: Args) -> Self {
        let mut rv = Self::new(args);

        rv.add_window(TestWindow::freeform(0), Some(PresetSize::Proportion(0.3)));
        rv.add_window(TestWindow::freeform(1), Some(PresetSize::Proportion(0.3)));
        rv.layout.activate_window(&0);

        rv.add_step(500, |l| {
            let win = TestWindow::freeform(2);
            l.add_window(win.clone(), Some(PresetSize::Proportion(0.3)));
            l.layout.start_open_animation_for_window(win.id());
        });

        rv
    }

    pub fn open_multiple_quickly(args: Args) -> Self {
        let mut rv = Self::new(args);

        for delay in [100, 200, 300] {
            rv.add_step(delay, move |l| {
                let win = TestWindow::freeform(delay as usize);
                l.add_window(win.clone(), Some(PresetSize::Proportion(0.3)));
                l.layout.start_open_animation_for_window(win.id());
            });
        }

        rv
    }

    pub fn open_multiple_quickly_big(args: Args) -> Self {
        let mut rv = Self::new(args);

        for delay in [100, 200, 300] {
            rv.add_step(delay, move |l| {
                let win = TestWindow::freeform(delay as usize);
                l.add_window(win.clone(), Some(PresetSize::Proportion(0.5)));
                l.layout.start_open_animation_for_window(win.id());
            });
        }

        rv
    }

    pub fn open_to_the_left(args: Args) -> Self {
        let mut rv = Self::new(args);

        rv.add_window(TestWindow::freeform(0), Some(PresetSize::Proportion(0.3)));
        rv.add_window(TestWindow::freeform(1), Some(PresetSize::Proportion(0.3)));

        rv.add_step(500, |l| {
            let win = TestWindow::freeform(2);
            let right_of = l.windows[0].clone();
            l.add_window_right_of(&right_of, win.clone(), Some(PresetSize::Proportion(0.3)));
            l.layout.start_open_animation_for_window(win.id());
        });

        rv
    }

    pub fn open_to_the_left_big(args: Args) -> Self {
        let mut rv = Self::new(args);

        rv.add_window(TestWindow::freeform(0), Some(PresetSize::Proportion(0.3)));
        rv.add_window(TestWindow::freeform(1), Some(PresetSize::Proportion(0.8)));

        rv.add_step(500, |l| {
            let win = TestWindow::freeform(2);
            let right_of = l.windows[0].clone();
            l.add_window_right_of(&right_of, win.clone(), Some(PresetSize::Proportion(0.5)));
            l.layout.start_open_animation_for_window(win.id());
        });

        rv
    }

    pub fn drawer_open_close(args: Args) -> Self {
        let mut rv = Self::new(args);

        rv.add_window(TestWindow::freeform(0), Some(PresetSize::Proportion(0.5)));
        rv.add_window(TestWindow::freeform(1), Some(PresetSize::Proportion(0.5)));
        rv.add_window(TestWindow::freeform(2), Some(PresetSize::Proportion(0.3)));

        // Open the empty Drawer, move a window into it, close it, and open it again.
        rv.add_step(500, |l| l.layout.toggle_drawer());
        rv.add_step(1500, |l| {
            l.layout.move_window_to_drawer(Some(&2));
            l.communicate();
        });
        rv.add_step(2500, |l| l.layout.toggle_drawer());
        rv.add_step(3500, |l| l.layout.toggle_drawer());

        rv
    }

    /// Lets every window take the size that the layout requested.
    fn communicate(&mut self) {
        for win in &self.windows {
            if win.communicate() {
                self.layout.update_window(win.id(), None);
            }
        }
    }

    fn add_window(&mut self, mut window: TestWindow, width: Option<PresetSize>) {
        let ws = self.layout.active_workspace().unwrap();
        let min_size = window.min_size();
        let max_size = window.max_size();
        window.request_size(
            ws.new_window_size(width, None, false, window.rules(), (min_size, max_size)),
            SizingMode::Normal,
            false,
            None,
        );
        window.communicate();

        self.layout.add_window(
            window.clone(),
            AddWindowTarget::Auto,
            width,
            None,
            false,
            false,
            ActivateWindow::default(),
        );
        self.windows.push(window);
    }

    fn add_window_right_of(
        &mut self,
        right_of: &TestWindow,
        mut window: TestWindow,
        width: Option<PresetSize>,
    ) {
        let ws = self.layout.active_workspace().unwrap();
        let min_size = window.min_size();
        let max_size = window.max_size();
        window.request_size(
            ws.new_window_size(width, None, false, window.rules(), (min_size, max_size)),
            SizingMode::Normal,
            false,
            None,
        );
        window.communicate();

        self.layout.add_window(
            window.clone(),
            AddWindowTarget::NextTo(right_of.id()),
            width,
            None,
            false,
            false,
            ActivateWindow::default(),
        );
        self.windows.push(window);
    }

    fn add_step(&mut self, delay_ms: u64, f: impl FnOnce(&mut Self) + 'static) {
        self.steps
            .insert(Duration::from_millis(delay_ms), Box::new(f) as _);
    }
}

impl TestCase for Layout {
    fn resize(&mut self, width: i32, height: i32) {
        let mode = Some(Mode {
            size: Size::from((width, height)),
            refresh: 60000,
        });
        self.output.change_current_state(mode, None, None, None);
        layer_map_for_output(&self.output).arrange();
        self.layout.update_output_size(&self.output);
        for win in &self.windows {
            if win.communicate() {
                self.layout.update_window(win.id(), None);
            }
        }
    }

    fn are_animations_ongoing(&self) -> bool {
        self.layout.are_animations_ongoing(Some(&self.output)) || !self.steps.is_empty()
    }

    fn advance_animations(&mut self, _current_time: Duration) {
        let now_unadjusted = self.clock.now_unadjusted();
        let run = self
            .steps
            .keys()
            .copied()
            .filter(|delay| self.start_time + *delay <= now_unadjusted)
            .collect::<Vec<_>>();
        for delay in &run {
            let now = self.start_time + *delay;
            self.clock.set_unadjusted(now);
            self.layout.advance_animations();

            let f = self.steps.remove(delay).unwrap();
            f(self);
        }

        self.clock.set_unadjusted(now_unadjusted);
        self.layout.advance_animations();
    }

    fn render(
        &mut self,
        renderer: &mut GlesRenderer,
        size: Size<i32, Physical>,
    ) -> Vec<Box<dyn RenderElement<GlesRenderer>>> {
        self.layout.update_render_elements(Some(&self.output));

        let mut rv = Vec::new();
        let mut ctx = RenderCtx {
            renderer,
            target: RenderTarget::Output,
            xray: None,
        };
        // Front to back: floating windows, the Drawer, tiled windows.
        let monitor = self.layout.monitor_for_output(&self.output).unwrap();
        monitor.render_workspaces_floating(ctx.r(), true, &mut |elem| rv.push(Box::new(elem) as _));
        self.layout.render_drawer_for_output(
            ctx.r(),
            &self.output,
            DrawerPlace::BelowFloating,
            true,
            &mut |elem| rv.push(Box::new(elem) as _),
        );
        monitor.render_workspaces_scrolling(ctx, true, &mut |elem| rv.push(Box::new(elem) as _));

        if self.draw_backgrounds {
            let scale = self.output.current_scale().fractional_scale();
            for (ws, geo) in monitor.workspaces_with_render_geo() {
                let loc = geo.loc.to_physical_precise_round(scale);
                ws.render_background(renderer, &mut |elem| {
                    let elem = RelocateRenderElement::from_element(elem, loc, Relocate::Relative);
                    rv.push(Box::new(elem) as _);
                });
            }
        }

        // The Scene is behind everything, fixed to the screen.
        if let Some((scene, target)) = &self.scene {
            let scale = self.output.current_scale().fractional_scale();
            let frame = scene.frame(
                renderer,
                target,
                |viewpoints| monitor.scene_camera(viewpoints),
                monitor.workspace_tint_opacity(),
                size,
                scale.into(),
                &self.scene_config,
            );

            // In the overview each workspace is a tinted pane over the Scene.
            if frame.tint > 0. {
                let zoom = monitor.overview_zoom();
                for (ws, geo) in monitor.workspaces_with_render_geo() {
                    let elem = ws.render_tint(frame.tint);
                    let elem = RescaleRenderElement::from_element(elem, Point::new(0, 0), zoom);
                    let loc = geo.loc.to_physical_precise_round(scale);
                    let elem = RelocateRenderElement::from_element(elem, loc, Relocate::Relative);
                    rv.push(Box::new(elem) as _);
                }
                monitor
                    .render_workspace_shadows(renderer, &mut |elem| rv.push(Box::new(elem) as _));
            }

            if let Some(elem) = frame.scene {
                rv.push(Box::new(elem) as _);
            }
        }

        rv
    }
}
