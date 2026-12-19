use std::path::{Path, PathBuf};
use std::time::Duration;

use image::{Rgba, RgbaImage};
use niri_config::animations::{Curve, EasingParams, Kind};
use niri_config::workspace::WorkspaceName;
use niri_config::{BackgroundImagePath, Color, Config, FloatOrInt};
use smithay::backend::allocator::Fourcc;
use smithay::utils::{Logical, Point, Rectangle, Scale, Transform};

use super::*;
use crate::niri::Niri;
use crate::render_helpers::background_image::testing::TempDir;
use crate::render_helpers::{render_to_vec, RenderCtx, RenderTarget};

const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
// The workspace background color in these tests.
const GRAY: [u8; 4] = [51, 51, 51, 255];

fn write_solid(path: &Path, size: (u32, u32), color: [u8; 4]) {
    RgbaImage::from_pixel(size.0, size.1, Rgba(color))
        .save(path)
        .unwrap();
}

/// Makes a config with the given background images and two named workspaces, `a` above `b`.
///
/// With the empty workspace that is always last, an output then has three workspace positions.
fn config_with_images(images: &[PathBuf]) -> Config {
    let mut config = Config::default();
    config.hotkey_overlay.skip_at_startup = true;
    config.layout.background_color = Color::from_rgba8_unpremul(GRAY[0], GRAY[1], GRAY[2], 255);
    config.workspace_backgrounds.images = images.iter().cloned().map(BackgroundImagePath).collect();
    for name in ["a", "b"] {
        config.workspaces.push(niri_config::Workspace {
            name: WorkspaceName(name.to_owned()),
            open_on_output: vec![],
            layout: None,
            background_image: None,
        });
    }
    config
}

fn set_up(config: Config, output_size: (u16, u16)) -> Fixture {
    let mut f = Fixture::with_config(config);
    f.niri_state().backend.headless().add_renderer().unwrap();
    f.add_output(1, output_size);
    f
}

struct Screen {
    pixels: Vec<u8>,
    width: usize,
    /// How many render elements the output had.
    elements: usize,
}

impl Screen {
    /// The color of the pixel at the given position, as RGBA.
    fn at(&self, x: usize, y: usize) -> [u8; 4] {
        let idx = (y * self.width + x) * 4;
        self.pixels[idx..idx + 4].try_into().unwrap()
    }
}

/// Renders output 1 as it would appear on screen.
fn render(f: &mut Fixture) -> Screen {
    render_output(f, 1)
}

/// Renders the output with the given number as it would appear on screen.
fn render_output(f: &mut Fixture, n: u8) -> Screen {
    let output = f.niri_output(n);
    let state = f.niri_state();
    let niri = &mut state.niri;
    niri.update_render_elements(Some(&output));

    let size = output.current_mode().unwrap().size;
    let scale = Scale::from(output.current_scale().fractional_scale());

    let mut count = 0;
    let pixels = state
        .backend
        .with_primary_renderer(|renderer| {
            let ctx = RenderCtx {
                renderer,
                target: RenderTarget::Output,
                xray: None,
            };
            let elements = niri.render_to_vec(ctx, &output, false);
            count = elements.len();
            render_to_vec(
                renderer,
                size,
                scale,
                Transform::Normal,
                Fourcc::Abgr8888,
                elements.iter().rev(),
            )
            .unwrap()
        })
        .unwrap();

    Screen {
        pixels,
        width: size.w as usize,
        elements: count,
    }
}

fn switch_workspace(f: &mut Fixture, idx: usize) {
    f.niri().layout.switch_workspace(idx, false);
    f.niri_complete_animations();
}

/// Checks that the middle of the visible part of each workspace on output 1 has the color that
/// `expected` gives for its position, and returns how many workspaces were checked.
fn check_visible_workspaces(f: &mut Fixture, expected: &[[u8; 4]]) -> usize {
    let screen = render(f);
    let output = f.niri_output(1);
    let size = output.current_mode().unwrap().size.to_f64();
    let output_geo = Rectangle::<f64, Logical>::from_size((size.w, size.h).into());

    let niri = f.niri();
    let mon = niri.layout.monitor_for_output(&output).unwrap();
    let mut checked = 0;
    for ((idx, _ws), geo) in mon.workspaces_with_render_geo_idx() {
        let Some(visible) = geo.intersection(output_geo) else {
            continue;
        };
        if visible.size.w < 10. || visible.size.h < 10. {
            continue;
        }

        let center: Point<f64, Logical> = visible.loc + visible.size.downscale(2.).to_point();
        assert_eq!(
            screen.at(center.x as usize, center.y as usize),
            expected[idx],
            "workspace at position {idx}, rendered at {geo:?}"
        );
        checked += 1;
    }
    checked
}

#[test]
fn workspace_shows_the_image_for_its_position() {
    let dir = TempDir::new("fixture-position");
    let red = dir.path("red.png");
    let blue = dir.path("blue.jpg");
    write_solid(&red, (64, 36), RED);
    RgbaImage::from_pixel(64, 36, Rgba(BLUE))
        .save(dir.path("blue.png"))
        .unwrap();
    image::open(dir.path("blue.png"))
        .unwrap()
        .into_rgb8()
        .save(&blue)
        .unwrap();

    let mut f = set_up(config_with_images(&[red, blue]), (640, 360));

    assert_eq!(render(&mut f).at(320, 180), RED);

    switch_workspace(&mut f, 1);
    let [r, g, b, a] = render(&mut f).at(320, 180);
    assert!(r < 10 && g < 10 && b > 245 && a == 255, "{r} {g} {b} {a}");

    // The third position starts again from the first image.
    switch_workspace(&mut f, 2);
    assert_eq!(render(&mut f).at(320, 180), RED);
}

#[test]
fn no_images_shows_the_background_color() {
    let mut f = set_up(config_with_images(&[]), (640, 360));

    assert_eq!(render(&mut f).at(320, 180), GRAY);
}

/// An image four times as wide as tall, red in its middle half and green in its outer quarters.
fn write_wide_image(path: &Path) {
    RgbaImage::from_fn(400, 100, |x, _| {
        if (100..300).contains(&x) {
            Rgba(RED)
        } else {
            Rgba(GREEN)
        }
    })
    .save(path)
    .unwrap();
}

#[test]
fn image_covers_a_wide_output_and_is_cropped() {
    let dir = TempDir::new("fixture-cover-wide");
    let image = dir.path("wide.png");
    write_wide_image(&image);

    // Half as wide as the image for its height, so that only the red middle half is shown,
    // scaled up 3 times.
    let mut f = set_up(config_with_images(&[image]), (600, 300));

    let screen = render(&mut f);
    for (x, y) in [(3, 3), (596, 3), (3, 296), (596, 296), (300, 150)] {
        assert_eq!(screen.at(x, y), RED, "at {x}, {y}");
    }
}

#[test]
fn image_covers_a_tall_output_and_is_cropped() {
    let dir = TempDir::new("fixture-cover-tall");
    let image = dir.path("wide.png");
    write_wide_image(&image);

    // The image is scaled up 4 times to fill the height, and the middle eighth of it is shown.
    let mut f = set_up(config_with_images(&[image]), (200, 400));

    let screen = render(&mut f);
    for (x, y) in [(3, 3), (196, 3), (3, 396), (196, 396), (100, 200)] {
        assert_eq!(screen.at(x, y), RED, "at {x}, {y}");
    }
}

#[test]
fn image_covers_an_output_larger_than_itself_edge_to_edge() {
    let dir = TempDir::new("fixture-cover-edges");
    let image = dir.path("image.png");
    // Blue with a one-pixel red frame: the frame must land on the edges of the output.
    RgbaImage::from_fn(100, 50, |x, y| {
        if x == 0 || y == 0 || x == 99 || y == 49 {
            Rgba(RED)
        } else {
            Rgba(BLUE)
        }
    })
    .save(&image)
    .unwrap();

    let mut f = set_up(config_with_images(&[image]), (400, 200));

    let screen = render(&mut f);
    for (x, y) in [(0, 100), (399, 100), (200, 0), (200, 199)] {
        assert_eq!(screen.at(x, y), RED, "at {x}, {y}");
    }
    assert_eq!(screen.at(200, 100), BLUE);
}

#[test]
fn missing_image_falls_back_to_the_background_color() {
    let dir = TempDir::new("fixture-missing");
    let missing = dir.path("missing.png");
    let red = dir.path("red.png");
    write_solid(&red, (64, 36), RED);

    let mut f = set_up(config_with_images(&[missing.clone(), red]), (640, 360));

    // The sample is below the notice.
    assert_eq!(render(&mut f).at(320, 300), GRAY);
    // The image after the missing one keeps its position.
    switch_workspace(&mut f, 1);
    assert_eq!(render(&mut f).at(320, 300), RED);

    let text = f.niri().config_error_notification.shown_text().unwrap();
    assert!(text.contains("background image"), "{text}");
    assert!(text.contains(missing.to_str().unwrap()), "{text}");
}

#[test]
fn loadable_images_raise_no_notice() {
    let dir = TempDir::new("fixture-no-notice");
    let red = dir.path("red.png");
    write_solid(&red, (64, 36), RED);

    let mut f = set_up(config_with_images(&[red]), (640, 360));

    assert_eq!(f.niri().config_error_notification.shown_text(), None);
}

#[test]
fn translucent_image_shows_the_background_color_through() {
    let dir = TempDir::new("fixture-translucent");
    let image = dir.path("image.png");
    write_solid(&image, (64, 36), [255, 0, 0, 128]);

    let mut f = set_up(config_with_images(&[image]), (640, 360));

    // Half red over the gray: 255 * 128/255 + 51 * 127/255 for red, 51 * 127/255 for the others.
    let [r, g, b, a] = render(&mut f).at(320, 180);
    assert!(
        r.abs_diff(153) <= 2 && g.abs_diff(25) <= 2 && b.abs_diff(25) <= 2 && a == 255,
        "{r} {g} {b} {a}"
    );
}

#[test]
fn image_covers_a_scaled_output_edge_to_edge() {
    let dir = TempDir::new("fixture-cover-scaled");
    let image = dir.path("image.png");
    // Blue with a red frame, 10 pixels thick.
    RgbaImage::from_fn(600, 300, |x, y| {
        if !(10..590).contains(&x) || !(10..290).contains(&y) {
            Rgba(RED)
        } else {
            Rgba(BLUE)
        }
    })
    .save(&image)
    .unwrap();

    for scale in [1.5, 2.] {
        let mut config = config_with_images(std::slice::from_ref(&image));
        config.outputs.0.push(niri_config::Output {
            name: "headless-1".to_owned(),
            scale: Some(FloatOrInt(scale)),
            ..Default::default()
        });
        let mut f = set_up(config, (600, 300));
        let output = f.niri_output(1);
        assert_eq!(output.current_scale().fractional_scale(), scale);

        // The image has the size of the output in physical pixels, so it is shown 1 to 1.
        let screen = render(&mut f);
        for (x, y) in [(2, 150), (597, 150), (300, 2), (300, 297)] {
            assert_eq!(screen.at(x, y), RED, "at {x}, {y}, scale {scale}");
        }
        for (x, y) in [(14, 150), (585, 150), (300, 14), (300, 285)] {
            assert_eq!(screen.at(x, y), BLUE, "at {x}, {y}, scale {scale}");
        }
    }
}

#[test]
fn image_moves_with_its_workspace_in_the_overview() {
    let dir = TempDir::new("fixture-overview");
    let red = dir.path("red.png");
    let blue = dir.path("blue.png");
    let green = dir.path("green.png");
    write_solid(&red, (64, 36), RED);
    write_solid(&blue, (64, 36), BLUE);
    write_solid(&green, (64, 36), GREEN);

    let mut f = set_up(config_with_images(&[red, blue, green]), (640, 360));
    switch_workspace(&mut f, 1);
    f.niri().layout.open_overview();
    f.niri_complete_animations();

    let checked = check_visible_workspaces(&mut f, &[RED, BLUE, GREEN]);
    assert_eq!(checked, 3, "the overview must show all three workspaces");
}

#[test]
fn image_moves_with_its_workspace_during_a_switch() {
    let dir = TempDir::new("fixture-switch");
    let red = dir.path("red.png");
    let blue = dir.path("blue.png");
    write_solid(&red, (64, 36), RED);
    write_solid(&blue, (64, 36), BLUE);

    let mut config = config_with_images(&[red, blue]);
    config.animations.workspace_switch.0.kind = Kind::Easing(EasingParams {
        duration_ms: 1000,
        curve: Curve::Linear,
    });
    let mut f = set_up(config, (640, 360));

    let niri = f.niri();
    set_time(niri, Duration::ZERO);
    niri.layout.switch_workspace(1, true);
    set_time(niri, Duration::from_millis(500));
    niri.advance_animations();

    let checked = check_visible_workspaces(&mut f, &[RED, BLUE, RED]);
    assert_eq!(checked, 2, "half way, both workspaces must be visible");
}

fn set_time(niri: &mut Niri, time: Duration) {
    // See set_time() in the animations tests.
    let now = niri.clock.now();
    niri.clock.set_unadjusted(now);
    let _ = niri.clock.now();
    niri.clock.set_unadjusted(Duration::ZERO);
    niri.clock.set_rate(1.0);
    let _ = niri.clock.now();

    niri.clock.set_unadjusted(time);
    let _ = niri.clock.now();

    niri.clock.set_rate(0.0);
}

#[test]
fn config_reload_applies_a_changed_list() {
    let dir = TempDir::new("fixture-reload");
    let red = dir.path("red.png");
    let blue = dir.path("blue.png");
    let missing = dir.path("missing.png");
    write_solid(&red, (64, 36), RED);
    write_solid(&blue, (64, 36), BLUE);

    let mut f = set_up(config_with_images(&[red.clone(), blue.clone()]), (640, 360));
    assert_eq!(render(&mut f).at(320, 300), RED);

    f.niri_state()
        .reload_config(Ok(config_with_images(&[blue.clone(), red])));
    f.niri_complete_animations();
    assert_eq!(render(&mut f).at(320, 300), BLUE);
    assert_eq!(f.niri().config_error_notification.shown_text(), None);

    // A reload that brings in an image that cannot be read raises the notice.
    f.niri_state()
        .reload_config(Ok(config_with_images(&[missing.clone(), blue])));
    f.niri_complete_animations();
    assert_eq!(render(&mut f).at(320, 300), GRAY);
    let text = f.niri().config_error_notification.shown_text().unwrap();
    assert!(text.contains(missing.to_str().unwrap()), "{text}");

    // An empty list turns the images off.
    f.niri_state().reload_config(Ok(config_with_images(&[])));
    f.niri_complete_animations();
    assert_eq!(render(&mut f).at(320, 300), GRAY);
    assert_eq!(f.niri().config_error_notification.shown_text(), None);
}

#[test]
fn xray_keeps_the_background_color() {
    let dir = TempDir::new("fixture-xray");
    let red = dir.path("red.png");
    write_solid(&red, (64, 36), RED);

    let mut f = set_up(config_with_images(&[red]), (640, 360));
    let output = f.niri_output(1);
    let niri = f.niri();
    niri.update_render_elements(Some(&output));

    let xray = &niri.output_state[&output].xray;
    assert!(!xray.workspaces.is_empty());
    for (_geo, color) in &xray.workspaces {
        let color = color.components().map(|c| (c * 255.).round() as u8);
        assert_eq!(color, GRAY);
    }
}

/// Makes a config with the given images whose crossfade is linear and takes one second.
///
/// The focused workspace, `a`, starts at the first position.
fn config_with_crossfade(images: &[PathBuf]) -> Config {
    let mut config = config_with_images(images);
    config.animations.workspace_background_crossfade.0.kind = Kind::Easing(EasingParams {
        duration_ms: 1000,
        curve: Curve::Linear,
    });
    config
}

fn advance_to(f: &mut Fixture, time: Duration) {
    let niri = f.niri();
    set_time(niri, time);
    niri.advance_animations();
}

#[track_caller]
fn assert_color(actual: [u8; 4], expected: [u8; 4]) {
    let close = actual.iter().zip(expected).all(|(a, e)| a.abs_diff(e) <= 2);
    assert!(close, "expected about {expected:?}, got {actual:?}");
}

fn animations_ongoing(f: &mut Fixture) -> bool {
    f.niri().layout.are_animations_ongoing(None)
}

#[test]
fn workspace_that_changes_position_crossfades_to_the_new_image() {
    let dir = TempDir::new("fixture-crossfade");
    let red = dir.path("red.png");
    let blue = dir.path("blue.png");
    write_solid(&red, (64, 36), RED);
    write_solid(&blue, (64, 36), BLUE);

    let mut f = set_up(config_with_crossfade(&[red, blue]), (640, 360));
    advance_to(&mut f, Duration::ZERO);
    assert_eq!(render(&mut f).at(320, 180), RED);

    // The focused workspace goes from the first position to the second.
    f.niri().layout.move_workspace_down();
    assert_eq!(render(&mut f).at(320, 180), RED);
    assert!(animations_ongoing(&mut f));

    advance_to(&mut f, Duration::from_millis(250));
    assert_color(render(&mut f).at(320, 180), [191, 0, 64, 255]);

    advance_to(&mut f, Duration::from_millis(500));
    assert_color(render(&mut f).at(320, 180), [128, 0, 128, 255]);
    assert!(animations_ongoing(&mut f));

    advance_to(&mut f, Duration::from_millis(1000));
    assert_eq!(render(&mut f).at(320, 180), BLUE);
    assert!(!animations_ongoing(&mut f));
}

#[test]
fn crossfade_turned_off_changes_the_image_at_once() {
    let dir = TempDir::new("fixture-crossfade-off");
    let red = dir.path("red.png");
    let blue = dir.path("blue.png");
    write_solid(&red, (64, 36), RED);
    write_solid(&blue, (64, 36), BLUE);

    let mut config = config_with_crossfade(&[red, blue]);
    config.animations.workspace_background_crossfade.0.off = true;
    let mut f = set_up(config, (640, 360));
    advance_to(&mut f, Duration::ZERO);
    let before = render(&mut f);
    assert_eq!(before.at(320, 180), RED);

    f.niri().layout.move_workspace_down();

    let after = render(&mut f);
    assert_eq!(after.at(320, 180), BLUE);
    assert_eq!(after.elements, before.elements);
    assert!(!animations_ongoing(&mut f));
}

#[test]
fn crossfade_adds_one_render_element_and_removes_it_when_done() {
    let dir = TempDir::new("fixture-crossfade-elements");
    let red = dir.path("red.png");
    let blue = dir.path("blue.png");
    write_solid(&red, (64, 36), RED);
    write_solid(&blue, (64, 36), BLUE);

    let mut f = set_up(config_with_crossfade(&[red, blue]), (640, 360));
    advance_to(&mut f, Duration::ZERO);
    let before = render(&mut f).elements;

    // Only the focused workspace is on screen. The one that it swaps with crossfades too.
    f.niri().layout.move_workspace_down();
    advance_to(&mut f, Duration::from_millis(500));
    assert_eq!(render(&mut f).elements, before + 1);

    advance_to(&mut f, Duration::from_millis(1000));
    assert_eq!(render(&mut f).elements, before);
}

#[test]
fn second_position_change_during_a_crossfade_ends_at_the_right_image() {
    let dir = TempDir::new("fixture-crossfade-twice");
    let red = dir.path("red.png");
    let blue = dir.path("blue.png");
    let green = dir.path("green.png");
    write_solid(&red, (64, 36), RED);
    write_solid(&blue, (64, 36), BLUE);
    write_solid(&green, (64, 36), GREEN);

    // A third named workspace, so that the output has a third position to move to.
    let mut config = config_with_crossfade(&[red, blue, green]);
    config.workspaces.push(niri_config::Workspace {
        name: WorkspaceName("c".to_owned()),
        open_on_output: vec![],
        layout: None,
        background_image: None,
    });
    let mut f = set_up(config, (640, 360));
    f.niri().layout.switch_workspace(0, false);
    advance_to(&mut f, Duration::ZERO);
    let before = render(&mut f).elements;

    f.niri().layout.move_workspace_down();
    advance_to(&mut f, Duration::from_millis(500));
    assert_color(render(&mut f).at(320, 180), [128, 0, 128, 255]);

    // The workspace goes on to the third position. The picture does not jump.
    f.niri().layout.move_workspace_down();
    assert_color(render(&mut f).at(320, 180), [128, 0, 128, 255]);

    // The first crossfade is over, and the second is half way from there.
    advance_to(&mut f, Duration::from_millis(1000));
    assert_color(render(&mut f).at(320, 180), [0, 128, 128, 255]);
    assert!(animations_ongoing(&mut f));

    advance_to(&mut f, Duration::from_millis(1500));
    let after = render(&mut f);
    assert_eq!(after.at(320, 180), GREEN);
    assert_eq!(after.elements, before);
    assert!(!animations_ongoing(&mut f));
}

#[test]
fn position_change_back_during_a_crossfade_ends_at_the_first_image() {
    let dir = TempDir::new("fixture-crossfade-back");
    let red = dir.path("red.png");
    let blue = dir.path("blue.png");
    write_solid(&red, (64, 36), RED);
    write_solid(&blue, (64, 36), BLUE);

    let mut f = set_up(config_with_crossfade(&[red, blue]), (640, 360));
    advance_to(&mut f, Duration::ZERO);

    f.niri().layout.move_workspace_down();
    advance_to(&mut f, Duration::from_millis(500));
    f.niri().layout.move_workspace_up();

    advance_to(&mut f, Duration::from_millis(1500));
    assert_eq!(render(&mut f).at(320, 180), RED);
    assert!(!animations_ongoing(&mut f));
}

#[test]
fn image_that_goes_away_fades_to_the_background_color() {
    let dir = TempDir::new("fixture-crossfade-none");
    let red = dir.path("red.png");
    write_solid(&red, (64, 36), RED);

    let mut f = set_up(config_with_crossfade(&[red]), (640, 360));
    advance_to(&mut f, Duration::ZERO);
    assert_eq!(render(&mut f).at(320, 180), RED);

    f.niri_state().reload_config(Ok(config_with_crossfade(&[])));
    advance_to(&mut f, Duration::from_millis(500));
    assert_color(render(&mut f).at(320, 180), [153, 26, 26, 255]);

    advance_to(&mut f, Duration::from_millis(1000));
    assert_eq!(render(&mut f).at(320, 180), GRAY);
}

#[test]
fn translucent_image_crossfades_without_a_jump_at_either_end() {
    let dir = TempDir::new("fixture-crossfade-translucent");
    let red = dir.path("red.png");
    let glass = dir.path("glass.png");
    write_solid(&red, (64, 36), RED);
    write_solid(&glass, (64, 36), [0, 0, 255, 128]);

    let mut f = set_up(config_with_crossfade(&[red, glass]), (640, 360));
    advance_to(&mut f, Duration::ZERO);

    f.niri().layout.move_workspace_down();
    advance_to(&mut f, Duration::from_millis(10));
    assert_color(render(&mut f).at(320, 180), [252, 1, 1, 255]);

    // Half blue over the gray at the end.
    advance_to(&mut f, Duration::from_millis(990));
    assert_color(render(&mut f).at(320, 180), [28, 25, 152, 255]);
    advance_to(&mut f, Duration::from_millis(1000));
    assert_color(render(&mut f).at(320, 180), [25, 25, 153, 255]);
}

#[test]
fn new_workspace_shows_its_image_without_a_crossfade() {
    let dir = TempDir::new("fixture-crossfade-new");
    let red = dir.path("red.png");
    write_solid(&red, (64, 36), RED);

    let mut f = set_up(config_with_crossfade(&[red]), (640, 360));

    assert!(!animations_ongoing(&mut f));
    assert_eq!(render(&mut f).at(320, 180), RED);
}

#[test]
fn move_that_ends_at_the_same_position_starts_no_crossfade() {
    let dir = TempDir::new("fixture-crossfade-same");
    let red = dir.path("red.png");
    let blue = dir.path("blue.png");
    let green = dir.path("green.png");
    write_solid(&red, (64, 36), RED);
    write_solid(&blue, (64, 36), BLUE);
    write_solid(&green, (64, 36), GREEN);

    let mut f = set_up(config_with_crossfade(&[red, blue, green]), (640, 360));
    advance_to(&mut f, Duration::ZERO);
    f.niri().layout.move_workspace_down();
    advance_to(&mut f, Duration::from_millis(1000));
    let before = render(&mut f);
    assert_eq!(before.at(320, 180), BLUE);

    // The workspace is the last one with a name. Moving it down swaps it with the empty
    // workspace below it, which is then removed, so that it is at the second position again.
    f.niri().layout.move_workspace_down();

    assert!(!animations_ongoing(&mut f));
    let after = render(&mut f);
    assert_eq!(after.at(320, 180), BLUE);
    assert_eq!(after.elements, before.elements);
}

#[test]
fn several_changes_in_one_instant_crossfade_from_the_first_image_to_the_last() {
    let dir = TempDir::new("fixture-crossfade-instant");
    let red = dir.path("red.png");
    let blue = dir.path("blue.png");
    let green = dir.path("green.png");
    write_solid(&red, (64, 36), RED);
    write_solid(&blue, (64, 36), BLUE);
    write_solid(&green, (64, 36), GREEN);

    let mut config = config_with_crossfade(&[red, blue, green]);
    config.workspaces.push(niri_config::Workspace {
        name: WorkspaceName("c".to_owned()),
        open_on_output: vec![],
        layout: None,
        background_image: None,
    });
    let mut f = set_up(config, (640, 360));
    f.niri().layout.switch_workspace(0, false);
    advance_to(&mut f, Duration::ZERO);
    let before = render(&mut f).elements;

    f.niri().layout.move_workspace_down();
    f.niri().layout.move_workspace_down();

    // The blue image of the position in between takes no part.
    advance_to(&mut f, Duration::from_millis(500));
    let half = render(&mut f);
    assert_color(half.at(320, 180), [128, 128, 0, 255]);
    assert_eq!(half.elements, before + 1);
}

/// Sets the own background image of the named workspace `name` in the config.
fn set_own_image(config: &mut Config, name: &str, image: &Path) {
    let ws = config
        .workspaces
        .iter_mut()
        .find(|ws| ws.name.0 == name)
        .unwrap();
    ws.background_image = Some(BackgroundImagePath(image.to_owned()));
}

#[test]
fn named_workspace_shows_its_own_image_at_every_position() {
    let dir = TempDir::new("fixture-own-image");
    let red = dir.path("red.png");
    let blue = dir.path("blue.png");
    let green = dir.path("green.png");
    write_solid(&red, (64, 36), RED);
    write_solid(&blue, (64, 36), BLUE);
    write_solid(&green, (64, 36), GREEN);

    let mut config = config_with_images(&[red, blue]);
    set_own_image(&mut config, "a", &green);
    let mut f = set_up(config, (640, 360));

    // Positions: a, b, the empty workspace. The ones without an image of their own take the
    // images for their positions.
    assert_eq!(render(&mut f).at(320, 180), GREEN);
    switch_workspace(&mut f, 1);
    assert_eq!(render(&mut f).at(320, 180), BLUE);
    switch_workspace(&mut f, 2);
    assert_eq!(render(&mut f).at(320, 180), RED);

    // Positions: b, a, the empty workspace.
    switch_workspace(&mut f, 0);
    f.niri().layout.move_workspace_to_idx(None, 1);
    f.niri_complete_animations();
    assert_eq!(render(&mut f).at(320, 180), GREEN);
    switch_workspace(&mut f, 0);
    assert_eq!(render(&mut f).at(320, 180), RED);
}

#[test]
fn named_workspace_shows_its_own_image_on_another_output() {
    let dir = TempDir::new("fixture-own-image-output");
    let red = dir.path("red.png");
    let green = dir.path("green.png");
    write_solid(&red, (64, 36), RED);
    write_solid(&green, (64, 36), GREEN);

    let mut config = config_with_images(&[red]);
    set_own_image(&mut config, "a", &green);
    let mut f = set_up(config, (640, 360));
    f.add_output(2, (400, 300));
    assert_eq!(render_output(&mut f, 2).at(200, 150), RED);

    let output = f.niri_output(2);
    f.niri().layout.move_workspace_to_output(&output);
    f.niri_complete_animations();

    assert_eq!(render_output(&mut f, 2).at(200, 150), GREEN);
    assert_eq!(render_output(&mut f, 1).at(320, 180), RED);
}

#[test]
fn named_workspace_shows_its_own_image_in_the_overview() {
    let dir = TempDir::new("fixture-own-image-overview");
    let red = dir.path("red.png");
    let blue = dir.path("blue.png");
    let green = dir.path("green.png");
    write_solid(&red, (64, 36), RED);
    write_solid(&blue, (64, 36), BLUE);
    write_solid(&green, (64, 36), GREEN);

    let mut config = config_with_images(&[red, blue]);
    set_own_image(&mut config, "b", &green);
    let mut f = set_up(config, (640, 360));
    switch_workspace(&mut f, 1);
    f.niri().layout.open_overview();
    f.niri_complete_animations();

    let checked = check_visible_workspaces(&mut f, &[RED, GREEN, RED]);
    assert_eq!(checked, 3, "the overview must show all three workspaces");
}

#[test]
fn missing_own_image_falls_back_to_the_background_color() {
    let dir = TempDir::new("fixture-own-image-missing");
    let red = dir.path("red.png");
    let missing = dir.path("missing.png");
    write_solid(&red, (64, 36), RED);

    let mut config = config_with_images(std::slice::from_ref(&red));
    set_own_image(&mut config, "a", &missing);
    let mut f = set_up(config, (640, 360));

    // The sample is below the notice.
    assert_eq!(render(&mut f).at(320, 300), GRAY);
    switch_workspace(&mut f, 1);
    assert_eq!(render(&mut f).at(320, 300), RED);

    let text = f.niri().config_error_notification.shown_text().unwrap();
    assert!(text.contains("background image"), "{text}");
    assert!(text.contains(missing.to_str().unwrap()), "{text}");
}

#[test]
fn config_reload_applies_a_changed_own_image() {
    let dir = TempDir::new("fixture-own-image-reload");
    let red = dir.path("red.png");
    let blue = dir.path("blue.png");
    let green = dir.path("green.png");
    write_solid(&red, (64, 36), RED);
    write_solid(&blue, (64, 36), BLUE);
    write_solid(&green, (64, 36), GREEN);

    let base = || config_with_images(std::slice::from_ref(&red));
    let mut f = set_up(base(), (640, 360));
    assert_eq!(render(&mut f).at(320, 180), RED);

    let mut config = base();
    set_own_image(&mut config, "a", &green);
    f.niri_state().reload_config(Ok(config));
    assert_eq!(render(&mut f).at(320, 180), GREEN);

    let mut config = base();
    set_own_image(&mut config, "a", &blue);
    f.niri_state().reload_config(Ok(config));
    assert_eq!(render(&mut f).at(320, 180), BLUE);

    // Without its own image, the workspace takes the image for its position again.
    f.niri_state().reload_config(Ok(base()));
    assert_eq!(render(&mut f).at(320, 180), RED);
}

#[test]
fn workspace_named_at_runtime_shows_the_image_of_the_config_block_for_its_name() {
    let dir = TempDir::new("fixture-own-image-runtime-name");
    let red = dir.path("red.png");
    let green = dir.path("green.png");
    write_solid(&red, (64, 36), RED);
    write_solid(&green, (64, 36), GREEN);

    let mut config = config_with_images(&[red]);
    set_own_image(&mut config, "a", &green);
    let mut f = set_up(config, (640, 360));

    // The workspace "a" loses its name and, being empty, is removed. Then "b" is first.
    f.niri().layout.unset_workspace_name(None);
    f.niri_complete_animations();
    assert_eq!(render(&mut f).at(320, 180), RED);

    f.niri().layout.set_workspace_name("a".to_owned(), None);
    assert_eq!(render(&mut f).at(320, 180), GREEN);
}
