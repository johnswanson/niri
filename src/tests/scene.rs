use std::f32::consts::FRAC_PI_2;
use std::ffi::CString;
use std::iter::zip;
use std::os::unix::ffi::OsStrExt as _;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};
use std::{fs, thread};

use glam::Vec3;
use image::{Rgba, RgbaImage};
use niri_config::animations::{Curve, EasingParams, Kind};
use niri_config::workspace::WorkspaceName;
use niri_config::{BackgroundImagePath, Color, Config, FloatOrInt, Fog, ScenePath};
use smithay::backend::renderer::gles::{ffi, Capability};
use smithay::reexports::wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_shell_v1::Layer;
use smithay::reexports::wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_surface_v1::Anchor;
use smithay::utils::{Scale, Size};

use super::screen::{render_output, Screen, TrackedOutput};
use super::*;
use crate::niri::Niri;
use crate::render_helpers::background_image::testing::TempDir;
use crate::scene::example;
use crate::scene::ktx2::BlockFormat;
use crate::scene::reader::{Mesh, Scene, Texture, TextureData, Vertex, Viewpoint, Wrap};
use crate::scene::render::{testing, Camera, LoadedScene, SceneTarget};
use crate::tests::client::LayerConfigureProps;

pub(super) const BLACK: [u8; 4] = [0, 0, 0, 255];
pub(super) const RED: [u8; 4] = [255, 0, 0, 255];
pub(super) const BLUE: [u8; 4] = [0, 0, 255, 255];
// The workspace background color in these tests.
pub(super) const GRAY: [u8; 4] = [51, 51, 51, 255];

/// Makes a config with a gray workspace background color and two workspace positions.
pub(super) fn base_config() -> Config {
    let mut config = Config::default();
    config.hotkey_overlay.skip_at_startup = true;
    config.layout.background_color = Color::from_rgba8_unpremul(GRAY[0], GRAY[1], GRAY[2], 255);
    // A second workspace to switch to.
    config.workspaces.push(niri_config::Workspace {
        name: WorkspaceName("a".to_owned()),
        open_on_output: vec![],
        layout: None,
        background_image: None,
        viewpoint: None,
    });
    config
}

/// Makes a config with a red Positional background image, a gray workspace background color, and
/// the given Scene file.
///
/// The hall has neither pure red nor this gray in it, so either color on screen is a workspace
/// background.
pub(super) fn config(dir: &TempDir, scene: Option<&Path>) -> Config {
    let red = dir.path("red.png");
    RgbaImage::from_pixel(64, 36, Rgba(RED)).save(&red).unwrap();

    let mut config = base_config();
    config.workspace_backgrounds.images = vec![BackgroundImagePath(red)];
    config.scene.file = scene.map(|path| ScenePath(path.to_owned()));
    config
}

fn write_hall(dir: &TempDir) -> PathBuf {
    let path = dir.path("hall.glb");
    fs::write(&path, example::hall()).unwrap();
    path
}

/// Sets up an output, and returns before the Scene of the config has loaded.
pub(super) fn set_up_without_waiting(config: Config, output_size: (u16, u16)) -> Fixture {
    let mut f = Fixture::with_config(config);
    f.niri_state().backend.headless().add_renderer().unwrap();
    f.add_output(1, output_size);
    f
}

/// Sets up an output that shows the Scene of the config, if the config names one that loads.
pub(super) fn set_up(config: Config, output_size: (u16, u16)) -> Fixture {
    let mut f = set_up_without_waiting(config, output_size);
    finish_loading(&mut f);
    f
}

/// Runs the event loop until `done` holds.
#[track_caller]
pub(super) fn dispatch_until(
    f: &mut Fixture,
    what: &str,
    mut done: impl FnMut(&mut Fixture) -> bool,
) {
    let start = Instant::now();
    while !done(f) {
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "timed out waiting until {what}"
        );
        f.dispatch();
        thread::yield_now();
    }
}

/// Waits for every load of a Scene file that has started, and ends the fade-in.
#[track_caller]
fn finish_loading(f: &mut Fixture) {
    dispatch_until(f, "no Scene file is loading", |f| {
        !f.niri().is_scene_loading()
    });
    f.niri_complete_animations();
}

/// Reloads the config, and returns before a Scene file that it names has loaded.
pub(super) fn reload_without_waiting(f: &mut Fixture, config: Config) {
    f.niri_state().reload_config(Ok(config));
}

#[track_caller]
pub(super) fn reload(f: &mut Fixture, config: Config) {
    reload_without_waiting(f, config);
    finish_loading(f);
}

/// A named pipe in place of a Scene file. A load of it does not finish until the test writes to
/// it, so the test decides when the load finishes.
pub(super) struct Pipe {
    pub(super) path: PathBuf,
}

impl Pipe {
    pub(super) fn new(dir: &TempDir, name: &str) -> Self {
        let path = dir.path(name);
        let c_path = CString::new(path.as_os_str().as_bytes()).unwrap();
        let rv = unsafe { libc::mkfifo(c_path.as_ptr(), 0o600) };
        assert_eq!(rv, 0, "error making a named pipe");
        Self { path }
    }

    /// Lets the load that waits on this pipe read `contents`.
    ///
    /// Blocks until a load has opened the pipe.
    pub(super) fn write(&self, contents: &[u8]) {
        fs::write(&self.path, contents).unwrap();
    }
}

/// Sets up a 400 × 200 output with the given config that shows the given Scene, which was not
/// read from a file.
pub(super) fn set_up_showing(config: Config, scene: Scene) -> Fixture {
    let mut f = set_up(config, (400, 200));
    f.niri().show_scene(scene);
    f
}

fn set_up_with_scene(scene: Scene) -> Fixture {
    set_up_showing(base_config(), scene)
}

pub(super) fn render(f: &mut Fixture) -> Screen {
    render_output(f, 1)
}

pub(super) fn at(screen: &Screen, (x, y): (usize, usize)) -> [u8; 4] {
    screen.at(x, y)
}

/// A Viewpoint at the origin that looks along -Z with a vertical field of view of 90°.
///
/// At z = -1 it sees y from -1 at the bottom to 1 at the top.
fn viewpoint() -> Viewpoint {
    Viewpoint {
        name: "viewpoint".to_owned(),
        position: Vec3::ZERO,
        direction: Vec3::NEG_Z,
        fov_y: FRAC_PI_2,
    }
}

/// A rectangle that faces the origin at the given `z`, of one linear color.
pub(super) fn rectangle(x: [f32; 2], y: [f32; 2], z: f32, color: [f32; 3]) -> Mesh {
    let [r, g, b] = color;
    let vertex = |x, y| Vertex {
        position: [x, y, z],
        color: [r, g, b, 1.],
        tex_coord: [0.; 2],
    };
    Mesh {
        vertices: vec![
            vertex(x[0], y[0]),
            vertex(x[1], y[0]),
            vertex(x[1], y[1]),
            vertex(x[0], y[1]),
        ],
        indices: vec![0, 1, 2, 0, 2, 3],
        texture: None,
    }
}

pub(super) fn scene(meshes: Vec<Mesh>) -> Scene {
    textured_scene(meshes, Vec::new())
}

fn textured_scene(meshes: Vec<Mesh>, textures: Vec<Texture>) -> Scene {
    Scene {
        meshes,
        textures,
        viewpoints: vec![viewpoint()],
        fallbacks: Vec::new(),
    }
}

/// A rectangle like that of [`rectangle`], painted with the texture of the given index.
///
/// The top left corner of the rectangle shows the top left corner of the texture, and the bottom
/// right corner shows the texture at the coordinates `tex_coord_max`.
fn textured_rectangle(
    x: [f32; 2],
    y: [f32; 2],
    color: [f32; 3],
    texture: usize,
    tex_coord_max: [f32; 2],
) -> Mesh {
    let mut mesh = rectangle(x, y, -1., color);
    let [u, v] = tex_coord_max;
    for (vertex, tex_coord) in zip(&mut mesh.vertices, [[0., v], [u, v], [u, 0.], [0., 0.]]) {
        vertex.tex_coord = tex_coord;
    }
    mesh.texture = Some(texture);
    mesh
}

/// A rectangle that fills the 400 × 200 output and shows the whole of texture 0 once.
fn full_view_of_texture() -> Mesh {
    textured_rectangle([-2., 2.], [-1., 1.], [1.; 3], 0, [1., 1.])
}

/// A texture that repeats, whose pixel at (x, y) is `pixel(x, y)` in sRGB.
fn texture(width: u32, height: u32, pixel: impl Fn(u32, u32) -> [u8; 3]) -> Texture {
    let mut pixels = Vec::new();
    for y in 0..height {
        for x in 0..width {
            pixels.extend(pixel(x, y));
            pixels.push(255);
        }
    }
    Texture {
        width,
        height,
        wrap: [Wrap::Repeat; 2],
        data: TextureData::Rgba8(pixels),
    }
}

pub(super) const GREEN: [u8; 4] = [0, 255, 0, 255];
const WHITE: [u8; 4] = [255, 255, 255, 255];

/// The pixels of a grid of sample points over a 640 × 360 screen, below the place of the config
/// error notice.
fn samples(screen: &Screen) -> Vec<[u8; 4]> {
    let mut samples = Vec::new();
    for y in (100..360).step_by(20) {
        for x in (10..640).step_by(30) {
            samples.push(screen.at(x, y));
        }
    }
    samples
}

#[track_caller]
pub(super) fn assert_color(actual: [u8; 4], expected: [u8; 4]) {
    let close = actual.iter().zip(expected).all(|(a, e)| a.abs_diff(e) <= 2);
    assert!(close, "expected about {expected:?}, got {actual:?}");
}

pub(super) fn set_time(niri: &mut Niri, time: Duration) {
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
fn output_with_a_scene_shows_the_hall_and_no_workspace_background() {
    let dir = TempDir::new("scene-hall");
    let hall = write_hall(&dir);
    let mut f = set_up(config(&dir, Some(&hall)), (640, 360));

    let screen = render(&mut f);
    let samples = samples(&screen);
    assert!(!samples.contains(&RED), "a Positional background shows");
    assert!(
        !samples.contains(&GRAY),
        "the workspace background color shows"
    );

    // The entrance Viewpoint looks down the nave: the floor is at the bottom, and the colored
    // windows of the apse are in the middle.
    let floor = screen.at(320, 350);
    let apse = screen.at(320, 150);
    assert_ne!(floor, BLACK, "the bottom of the screen shows no floor");
    assert_ne!(apse, floor);

    // Without the Scene the same output shows its Positional background.
    let mut f = set_up(config(&dir, None), (640, 360));
    let samples = self::samples(&render(&mut f));
    assert!(samples.iter().all(|&sample| sample == RED));
}

#[test]
fn scene_is_seen_upright_with_the_field_of_view_of_its_viewpoint() {
    // A rectangle that fills the lower half of a square view.
    let lower_half = rectangle([-1., 1.], [-1., 0.], -1., [0., 0.5, 0.]);
    let mut f = set_up_with_scene(scene(vec![lower_half]));
    let screen = render(&mut f);

    // Linear 0.5 is 188 in sRGB.
    let green = [0, 188, 0, 255];
    assert_color(screen.at(200, 150), green);
    // It is in the lower half and not in the upper one.
    assert_color(screen.at(200, 105), green);
    assert_color(screen.at(200, 195), green);
    assert_color(screen.at(200, 95), BLACK);
    assert_color(screen.at(200, 5), BLACK);
    // The output is twice as wide as it is high, and the view is not stretched to fit it: the
    // rectangle spans the middle half of the width.
    assert_color(screen.at(105, 150), green);
    assert_color(screen.at(295, 150), green);
    assert_color(screen.at(95, 150), BLACK);
    assert_color(screen.at(305, 150), BLACK);
}

#[test]
fn nearer_geometry_hides_farther_geometry_whatever_the_order_in_the_file() {
    let near = rectangle([-0.5, 0.5], [-0.5, 0.5], -1., [1., 0., 0.]);
    let far = rectangle([-4., 4.], [-2., 2.], -2., [0., 0., 1.]);

    for meshes in [vec![near.clone(), far.clone()], vec![far, near]] {
        let mut f = set_up_with_scene(scene(meshes));
        let screen = render(&mut f);
        assert_color(screen.at(200, 100), RED);
        assert_color(screen.at(200, 20), BLUE);
    }
}

#[test]
fn edges_are_antialiased_where_the_context_can() {
    // A triangle with a slanted edge through the middle of the screen.
    let triangle = Mesh {
        vertices: [[-1., -1.], [1., -1.], [-1., 1.]]
            .map(|[x, y]| Vertex {
                position: [x, y, -1.],
                color: [1.; 4],
                tex_coord: [0.; 2],
            })
            .to_vec(),
        indices: vec![0, 1, 2],
        texture: None,
    };
    let mut f = set_up_with_scene(scene(vec![triangle]));
    let screen = render(&mut f);

    let output = f.niri_output(1);
    let samples = f.niri().output_state[&output].scene_target.samples();

    let mut between = 0;
    for y in 0..200 {
        for x in 0..400 {
            let value = screen.at(x, y)[0];
            if value != 0 && value != 255 {
                between += 1;
            }
        }
    }

    // GLES 3 has multisampled framebuffers, with a limit of samples that the context gives.
    let supported = f
        .niri_state()
        .backend
        .with_primary_renderer(|renderer| {
            let gles3 = renderer.capabilities().contains(&Capability::Blit);
            let max_samples = renderer
                .with_context(|gl| unsafe {
                    let mut max_samples = 0;
                    gl.GetIntegerv(ffi::MAX_SAMPLES, &mut max_samples);
                    max_samples
                })
                .unwrap();
            gles3 && max_samples >= 4
        })
        .unwrap();

    if supported {
        assert_eq!(samples, 4);
        assert!(
            between > 100,
            "{between} pixels are between black and white"
        );
    } else {
        assert_eq!(samples, 1);
        assert_eq!(between, 0);
    }
}

pub(super) fn draw_count(f: &mut Fixture) -> u64 {
    let output = f.niri_output(1);
    f.niri().output_state[&output].scene_target.draw_count()
}

#[test]
fn scene_at_rest_is_not_drawn_again_and_has_no_damage() {
    let far = rectangle([-4., 4.], [-2., 2.], -2., [0., 0., 1.]);
    let mut f = set_up_with_scene(scene(vec![far]));
    let mut tracker = TrackedOutput::new(&mut f, 1);

    assert!(tracker.has_damage(&mut f));
    assert_eq!(draw_count(&mut f), 1);

    assert!(!tracker.has_damage(&mut f));
    assert_eq!(draw_count(&mut f), 1);

    // Another Scene is drawn, and the damage tracker sees it.
    let near = rectangle([-0.5, 0.5], [-0.5, 0.5], -1., [1., 0., 0.]);
    f.niri().show_scene(scene(vec![near]));
    assert!(tracker.has_damage(&mut f));
    assert_eq!(draw_count(&mut f), 2);
    assert_color(render(&mut f).at(200, 100), RED);
    assert_eq!(draw_count(&mut f), 2);
}

#[test]
fn target_is_drawn_again_when_the_camera_or_the_size_changes() {
    let mut f = set_up(base_config(), (400, 200));

    let far = rectangle([-4., 4.], [-2., 2.], -2., [0., 0., 1.]);
    let scene = LoadedScene::new(scene(vec![far]));
    let target = SceneTarget::new();
    let camera = Camera::from(&viewpoint());
    let moved = Camera {
        position: Vec3::new(0., 0., 1.),
        ..camera
    };
    let size = Size::from((400, 200));
    let scale = Scale::from(1.);

    f.niri_state()
        .backend
        .with_primary_renderer(|renderer| {
            let mut draw = |camera: Camera, size| {
                let element = target.render(renderer, &scene, camera.into(), size, scale);
                assert!(element.is_some());
                target.draw_count()
            };

            assert_eq!(draw(camera, size), 1);
            assert_eq!(draw(camera, size), 1);
            assert_eq!(draw(moved, size), 2);
            assert_eq!(draw(moved, size), 2);
            assert_eq!(draw(moved, Size::from((200, 200))), 3);
            assert_eq!(draw(moved, Size::from((200, 200))), 3);
            assert_eq!(draw(camera, size), 4);
        })
        .unwrap();
}

#[test]
fn dimming_multiplies_the_color_of_the_scene_toward_black() {
    // Linear 0.5 is 188 in sRGB.
    let wall = || rectangle([-4., 4.], [-2., 2.], -2., [0.5, 0., 1.]);
    let set_up_dimmed = |dimming| {
        let mut config = base_config();
        config.scene.dimming = FloatOrInt(dimming);
        let mut f = set_up(config, (400, 200));
        f.niri().show_scene(scene(vec![wall()]));
        f
    };

    let mut f = set_up_dimmed(0.);
    assert_color(render(&mut f).at(200, 100), [188, 0, 255, 255]);

    // A quarter of the way to black: 188 × 0.75 = 141, and 255 × 0.75 = 191.
    let mut f = set_up_dimmed(0.25);
    assert_color(render(&mut f).at(200, 100), [141, 0, 191, 255]);

    let mut f = set_up_dimmed(0.5);
    assert_color(render(&mut f).at(200, 100), [94, 0, 128, 255]);

    let mut f = set_up_dimmed(1.);
    assert_color(render(&mut f).at(200, 100), BLACK);
}

#[test]
fn config_reload_that_changes_only_the_dimming_redraws_without_reading_the_file() {
    let dir = TempDir::new("scene-reload-dimming");
    let hall = write_hall(&dir);
    let mut f = set_up(config(&dir, Some(&hall)), (640, 360));
    let loaded = f.niri().scene.scene().unwrap();
    let authored = samples(&render(&mut f));
    assert_eq!(draw_count(&mut f), 1);
    // The hall is bright enough for the dimming to show.
    assert!(authored
        .iter()
        .any(|color| color[..3].iter().any(|c| *c > 100)));

    let dimmed_config = || {
        let mut config = config(&dir, Some(&hall));
        config.scene.dimming = FloatOrInt(0.5);
        config
    };
    reload_without_waiting(&mut f, dimmed_config());
    assert!(!f.niri().is_scene_loading());
    assert!(Rc::ptr_eq(&loaded, &f.niri().scene.scene().unwrap()));

    let dimmed = samples(&render(&mut f));
    assert_eq!(draw_count(&mut f), 2);
    for (dimmed, authored) in zip(&dimmed, &authored) {
        let [r, g, b, _] = authored.map(|c| (f32::from(c) * 0.5).round() as u8);
        assert_color(*dimmed, [r, g, b, 255]);
    }

    // A reload with the same dimming does not draw the Scene again.
    reload_without_waiting(&mut f, dimmed_config());
    render(&mut f);
    assert_eq!(draw_count(&mut f), 2);

    // Without the key the Scene is as authored again.
    reload_without_waiting(&mut f, config(&dir, Some(&hall)));
    assert_eq!(samples(&render(&mut f)), authored);
    assert_eq!(draw_count(&mut f), 3);
}

/// Makes a config with fog of the given sRGB color in which a surface keeps half of its own
/// color at the distance `half_distance`.
pub(super) fn config_with_fog(color: [u8; 3], half_distance: f64) -> Config {
    let mut config = base_config();
    config.scene.fog = fog(color, half_distance);
    config
}

pub(super) fn fog([r, g, b]: [u8; 3], half_distance: f64) -> Fog {
    Fog {
        color: Color::from_rgba8_unpremul(r, g, b, 255),
        density: FloatOrInt(std::f64::consts::LN_2 / half_distance),
    }
}

/// A white wall that faces the origin at z = -10, larger than the view of [`viewpoint`].
fn far_white_wall() -> Mesh {
    rectangle([-40., 40.], [-20., 20.], -10., [1., 1., 1.])
}

#[test]
fn fog_mixes_the_color_of_a_surface_with_the_fog_color_by_its_distance() {
    let middle = |config: Config, wall: Mesh| {
        let mut f = set_up_showing(config, scene(vec![wall]));
        render(&mut f).at(200, 100)
    };

    // Without fog the wall has its own color.
    assert_eq!(middle(base_config(), far_white_wall()), [255; 4]);
    // So it has with a fog color and a density of 0.
    let mut config = base_config();
    config.scene.fog.color = Color::from_rgba8_unpremul(0, 0, 255, 255);
    assert_eq!(middle(config, far_white_wall()), [255; 4]);

    // At the distance of the wall the fog leaves half of the wall's color. The mix is of linear
    // colors, and linear 0.5 is 188 in sRGB.
    let half = middle(config_with_fog([0, 0, 255], 10.), far_white_wall());
    assert_color(half, [188, 188, 255, 255]);

    // A fog twice as dense leaves a quarter, and linear 0.25 is 137 in sRGB.
    let quarter = middle(config_with_fog([0, 0, 255], 5.), far_white_wall());
    assert_color(quarter, [137, 137, 255, 255]);

    // The fog color is written in sRGB: 188 is linear 0.5, of which the fog gives half to a
    // black wall.
    let black_wall = rectangle([-40., 40.], [-20., 20.], -10., [0., 0., 0.]);
    let fogged_black = middle(config_with_fog([188, 0, 0], 10.), black_wall);
    assert_color(fogged_black, [137, 0, 0, 255]);

    // A surface close to the camera shows its own color.
    let near_wall = rectangle([-4., 4.], [-2., 2.], -0.2, [1., 1., 1.]);
    let near = middle(config_with_fog([0, 0, 255], 100.), near_wall);
    assert_color(near, [255; 4]);
}

#[test]
fn fog_on_a_surface_goes_by_its_distance_from_the_camera_whichever_way_the_camera_looks() {
    let mut f = set_up_showing(
        config_with_fog([0, 0, 255], 10.),
        scene(vec![far_white_wall()]),
    );
    let screen = render(&mut f);
    // Straight ahead the wall is 10 away.
    assert_color(screen.at(200, 100), [188, 188, 255, 255]);
    // Half way to the right edge the view is 45° off the axis, and the wall is 10 × √2 away
    // though it is as deep in the view. The fog leaves 0.5 ^ √2 = 0.375, which is 165 in sRGB.
    assert_color(screen.at(300, 100), [165, 165, 255, 255]);

    // A camera turned 45° to the right sees the point that was straight ahead half way to its
    // left edge, with the fog that the point had.
    let turned = Viewpoint {
        direction: Vec3::new(1., 0., -1.).normalize(),
        ..viewpoint()
    };
    let turned = Scene {
        viewpoints: vec![turned],
        ..scene(vec![far_white_wall()])
    };
    let mut f = set_up_showing(config_with_fog([0, 0, 255], 10.), turned);
    assert_color(render(&mut f).at(100, 100), [188, 188, 255, 255]);
}

/// A white wall at z = -10 that fills the left half of the view of [`viewpoint`] and leaves the
/// right half empty.
fn far_white_wall_on_the_left() -> Mesh {
    rectangle([-40., 0.], [-20., 20.], -10., [1., 1., 1.])
}

#[test]
fn view_that_meets_no_triangle_shows_the_fog_color() {
    let beside_the_wall = |config: Config| {
        let mut f = set_up_showing(config, scene(vec![far_white_wall_on_the_left()]));
        render(&mut f).at(300, 100)
    };

    assert_eq!(
        beside_the_wall(config_with_fog([10, 20, 200], 10.)),
        [10, 20, 200, 255]
    );

    // Without fog it is black, whatever the fog color.
    assert_eq!(beside_the_wall(base_config()), BLACK);
    let mut config = base_config();
    config.scene.fog.color = Color::from_rgba8_unpremul(10, 20, 200, 255);
    assert_eq!(beside_the_wall(config), BLACK);
}

#[test]
fn dimming_darkens_the_fogged_picture_and_the_fog_color() {
    let mut config = config_with_fog([0, 0, 255], 10.);
    config.scene.dimming = FloatOrInt(0.5);
    let mut f = set_up_showing(config, scene(vec![far_white_wall_on_the_left()]));
    let screen = render(&mut f);

    // The wall straight ahead is [188, 188, 255] in the fog, and the fog color is [0, 0, 255].
    assert_color(screen.at(199, 100), [94, 94, 128, 255]);
    assert_color(screen.at(300, 100), [0, 0, 128, 255]);
}

#[test]
fn config_reload_that_changes_only_the_fog_redraws_without_reading_the_file() {
    let dir = TempDir::new("scene-reload-fog");
    let hall = write_hall(&dir);
    let mut f = set_up(config(&dir, Some(&hall)), (640, 360));
    let loaded = f.niri().scene.scene().unwrap();
    let authored = samples(&render(&mut f));
    assert_eq!(draw_count(&mut f), 1);

    let config_with = |fog| {
        let mut config = config(&dir, Some(&hall));
        config.scene.fog = fog;
        config
    };
    let red_fog = fog([255, 0, 0], 20.);
    reload_without_waiting(&mut f, config_with(red_fog));
    assert!(!f.niri().is_scene_loading());
    assert!(Rc::ptr_eq(&loaded, &f.niri().scene.scene().unwrap()));

    let in_red_fog = samples(&render(&mut f));
    assert_eq!(draw_count(&mut f), 2);
    // Every part of the hall has gone toward red.
    for (fogged, authored) in zip(&in_red_fog, &authored) {
        let [r, g, b, _] = *authored;
        let toward_red = fogged[0] >= r && fogged[1] < g.max(1) && fogged[2] < b.max(1);
        assert!(toward_red, "{fogged:?} from {authored:?}");
    }

    // A reload with the same fog does not draw the Scene again.
    reload_without_waiting(&mut f, config_with(red_fog));
    render(&mut f);
    assert_eq!(draw_count(&mut f), 2);

    // A change of the density alone draws it again, and so does a change of the color alone.
    reload_without_waiting(&mut f, config_with(fog([255, 0, 0], 10.)));
    let in_denser_fog = samples(&render(&mut f));
    assert_eq!(draw_count(&mut f), 3);
    assert_ne!(in_denser_fog, in_red_fog);
    reload_without_waiting(&mut f, config_with(fog([0, 255, 0], 10.)));
    assert_ne!(samples(&render(&mut f)), in_denser_fog);
    assert_eq!(draw_count(&mut f), 4);

    // Without the block the Scene is as authored again.
    reload_without_waiting(&mut f, config(&dir, Some(&hall)));
    assert_eq!(samples(&render(&mut f)), authored);
    assert_eq!(draw_count(&mut f), 5);
}

#[test]
fn fogged_scene_fades_in_as_a_whole() {
    let dir = TempDir::new("scene-fade-fog");
    let pipe = Pipe::new(&dir, "hall.glb");
    let mut config = config_with_linear_fade(&dir, Some(&pipe.path));
    config.scene.fog = fog([0, 255, 0], 20.);
    let mut f = set_up_without_waiting(config, (640, 360));
    set_time(f.niri(), Duration::ZERO);

    pipe.write(&example::hall());
    dispatch_until(&mut f, "the Scene has loaded", |f| {
        !f.niri().is_scene_loading()
    });
    assert!(samples(&render(&mut f)).iter().all(|&s| s == RED));

    set_time(f.niri(), Duration::from_millis(500));
    f.niri().advance_animations();
    let middle = samples(&render(&mut f));

    set_time(f.niri(), Duration::from_millis(1000));
    f.niri().advance_animations();
    let end = samples(&render(&mut f));
    // The green of the fog is in the picture.
    assert!(end.iter().all(|color| color[1] > 100), "{end:?}");

    for (middle, end) in middle.into_iter().zip(end) {
        assert_color(middle, half_way(RED, end));
    }
}

#[test]
fn fog_of_the_hall_hides_the_far_end_of_the_nave_and_leaves_what_is_near() {
    let dir = TempDir::new("scene-hall-fog");
    let hall = write_hall(&dir);
    let entrance = |fog| {
        let mut config = config(&dir, Some(&hall));
        config.scene.viewpoints = vec!["entrance".to_owned()];
        config.scene.fog = fog;
        let mut f = set_up(config, (960, 540));
        render(&mut f)
    };
    let clear = entrance(Fog::default());
    let fogged = entrance(example::hall_fog());

    let brightness = |color: [u8; 4]| color[..3].iter().map(|c| u32::from(*c)).sum::<u32>();
    let kept = |point: (usize, usize)| {
        brightness(at(&fogged, point)) as f32 / brightness(at(&clear, point)) as f32
    };

    // A window of the apse, at the far end of the nave, loses most of its light.
    let far_window = (458, 280);
    assert_eq!(at(&clear, far_window), [221, 255, 11, 255]);
    assert!(kept(far_window) < 0.3, "{}", kept(far_window));

    // The floor before the entrance and the nearest column keep most of theirs.
    let near_floor = (480, 500);
    let near_column = (300, 200);
    assert!(kept(near_floor) > 0.9, "{}", kept(near_floor));
    assert!(kept(near_column) > 0.8, "{}", kept(near_column));
}

#[test]
fn drawing_the_scene_leaves_the_gl_state_as_it_was() {
    let mut f = set_up(base_config(), (400, 200));
    // Draw a frame first, so that the state is the one that smithay leaves.
    render(&mut f);

    let far = rectangle([-4., 4.], [-2., 2.], -2., [0., 0., 1.]);
    let scene = LoadedScene::new(scene(vec![far]));
    let target = SceneTarget::new();
    let camera = Camera::from(&viewpoint());

    f.niri_state()
        .backend
        .with_primary_renderer(|renderer| {
            let gles3 = renderer.capabilities().contains(&Capability::Blit);
            let state = |gl: &ffi::Gles2| unsafe {
                let enabled = [
                    ffi::DEPTH_TEST,
                    ffi::CULL_FACE,
                    ffi::SCISSOR_TEST,
                    ffi::BLEND,
                ]
                .map(|capability| gl.IsEnabled(capability));

                let integers = [
                    ffi::ARRAY_BUFFER_BINDING,
                    ffi::ELEMENT_ARRAY_BUFFER_BINDING,
                    ffi::FRAMEBUFFER_BINDING,
                    ffi::RENDERBUFFER_BINDING,
                    ffi::TEXTURE_BINDING_2D,
                    ffi::ACTIVE_TEXTURE,
                    ffi::DEPTH_FUNC,
                    ffi::DEPTH_WRITEMASK,
                    ffi::UNPACK_ALIGNMENT,
                ]
                .map(|name| {
                    let mut value = 0;
                    gl.GetIntegerv(name, &mut value);
                    value
                });

                let mut viewport = [0; 4];
                gl.GetIntegerv(ffi::VIEWPORT, viewport.as_mut_ptr());
                let mut clear_color = [0f32; 4];
                gl.GetFloatv(ffi::COLOR_CLEAR_VALUE, clear_color.as_mut_ptr());
                let mut attribs = [[0; 2]; 4];
                for (index, [enabled, divisor]) in attribs.iter_mut().enumerate() {
                    let index = index as u32;
                    gl.GetVertexAttribiv(index, ffi::VERTEX_ATTRIB_ARRAY_ENABLED, enabled);
                    if gles3 {
                        gl.GetVertexAttribiv(index, ffi::VERTEX_ATTRIB_ARRAY_DIVISOR, divisor);
                    }
                }

                (enabled, integers, viewport, clear_color, attribs)
            };

            // Make the state that is restored differ from the defaults, so that a restore to the
            // defaults does not pass for a restore.
            renderer
                .with_context(|gl| unsafe {
                    gl.Viewport(1, 2, 30, 40);
                    gl.ClearColor(0.25, 0.5, 0.75, 1.);
                    gl.Enable(ffi::SCISSOR_TEST);
                    gl.Enable(ffi::BLEND);
                    gl.BindTexture(ffi::TEXTURE_2D, 0);
                })
                .unwrap();

            let before = renderer.with_context(state).unwrap();
            let size = Size::from((400, 200));
            let element = target.render(renderer, &scene, camera.into(), size, Scale::from(1.));
            assert!(element.is_some());
            let after = renderer.with_context(state).unwrap();

            assert_eq!(before, after);
        })
        .unwrap();
}

/// A Scene of three walls in a row along the X axis, each of one color, and a Viewpoint in front
/// of each, in the file in this order: `red` at x = 0, `blue` at x = 100, `green` at x = 50.
pub(super) fn three_walls() -> Scene {
    let wall = |x: f32, color| rectangle([x - 4., x + 4.], [-2., 2.], -2., color);
    let in_front = |name: &str, x: f32| Viewpoint {
        name: name.to_owned(),
        position: Vec3::new(x, 0., 0.),
        ..viewpoint()
    };
    Scene {
        meshes: vec![
            wall(0., [1., 0., 0.]),
            wall(100., [0., 0., 1.]),
            wall(50., [0., 1., 0.]),
        ],
        textures: Vec::new(),
        viewpoints: vec![
            in_front("red", 0.),
            in_front("blue", 100.),
            in_front("green", 50.),
        ],
        fallbacks: Vec::new(),
    }
}

/// Sets up a 400 × 200 output with three workspace positions that shows the three walls, with the
/// given list of Viewpoint names in the config and a workspace switch that takes one second at a
/// constant speed.
fn set_up_with_viewpoints(viewpoints: &[&str]) -> Fixture {
    set_up_showing(config_with_viewpoints(viewpoints), three_walls())
}

pub(super) fn config_with_viewpoints(viewpoints: &[&str]) -> Config {
    let mut config = base_config();
    // A third workspace position.
    config.workspaces.push(niri_config::Workspace {
        name: WorkspaceName("b".to_owned()),
        open_on_output: vec![],
        layout: None,
        background_image: None,
        viewpoint: None,
    });
    config.scene.viewpoints = viewpoints.iter().map(|name| name.to_string()).collect();
    config.animations.workspace_switch.0.kind = Kind::Easing(EasingParams {
        duration_ms: 1000,
        curve: Curve::Linear,
    });
    config
}

/// The color in the middle of a 400 × 200 output.
fn middle(f: &mut Fixture, output: u8) -> [u8; 4] {
    render_output(f, output).at(200, 100)
}

/// Sets the clock to `msec` after time zero and advances the animations to it.
pub(super) fn advance_to(f: &mut Fixture, msec: u64) {
    set_time(f.niri(), Duration::from_millis(msec));
    f.niri().advance_animations();
}

/// Does `act` at time zero and advances to `msec` after it.
pub(super) fn act_and_wait(f: &mut Fixture, msec: u64, act: impl FnOnce(&mut Niri)) {
    set_time(f.niri(), Duration::ZERO);
    act(f.niri());
    advance_to(f, msec);
}

/// Starts a switch to the workspace at `idx` at time zero and advances to `msec` after it.
pub(super) fn switch_workspace_and_wait(f: &mut Fixture, idx: usize, msec: u64) {
    act_and_wait(f, msec, |niri| niri.layout.switch_workspace(idx, true));
}

#[test]
fn each_position_looks_from_the_viewpoint_that_the_list_gives_it() {
    let mut f = set_up_with_viewpoints(&["blue", "red"]);
    assert_color(middle(&mut f, 1), BLUE);

    f.niri().layout.switch_workspace(1, true);
    f.niri_complete_animations();
    assert_color(middle(&mut f, 1), RED);

    // The list is shorter than the three positions, and starts again.
    f.niri().layout.switch_workspace(2, true);
    f.niri_complete_animations();
    assert_color(middle(&mut f, 1), BLUE);
}

#[test]
fn without_a_list_the_positions_take_the_viewpoints_in_the_order_of_the_file() {
    let mut f = set_up_with_viewpoints(&[]);
    assert_color(middle(&mut f, 1), RED);

    f.niri().layout.switch_workspace(1, true);
    f.niri_complete_animations();
    assert_color(middle(&mut f, 1), BLUE);

    f.niri().layout.switch_workspace(2, true);
    f.niri_complete_animations();
    assert_color(middle(&mut f, 1), GREEN);
}

#[test]
fn the_view_travels_between_viewpoints_during_a_workspace_switch() {
    let mut f = set_up_with_viewpoints(&["red", "blue"]);
    assert_color(middle(&mut f, 1), RED);
    let draws_at_rest = draw_count(&mut f);

    // Halfway through the switch the view is halfway between the two Viewpoints, in front of
    // the green wall.
    switch_workspace_and_wait(&mut f, 1, 500);
    assert!(f.niri().layout.are_animations_ongoing(None));
    assert_color(middle(&mut f, 1), GREEN);
    assert_eq!(draw_count(&mut f), draws_at_rest + 1);

    f.niri_complete_animations();
    assert_color(middle(&mut f, 1), BLUE);
}

#[test]
fn the_view_travels_and_asks_for_frames_after_a_workspace_moved() {
    let mut f = set_up_with_viewpoints(&["red", "blue"]);
    let output = f.niri_output(1);
    assert_color(middle(&mut f, 1), RED);

    // The active workspace moves to the second position, with no switch.
    let niri = f.niri();
    set_time(niri, Duration::ZERO);
    niri.layout.move_workspace_down();
    assert_color(middle(&mut f, 1), RED);

    let niri = f.niri();
    set_time(niri, Duration::from_millis(500));
    niri.advance_animations();
    assert_color(middle(&mut f, 1), GREEN);
    assert!(f.niri().is_scene_view_travelling(&output));

    // Without a Scene the travel shows nothing, and needs no frame.
    let scene = f.niri().scene.swap_scene(None);
    assert!(!f.niri().is_scene_view_travelling(&output));
    f.niri().scene.swap_scene(scene);

    f.niri_complete_animations();
    assert_color(middle(&mut f, 1), BLUE);
    assert!(!f.niri().is_scene_view_travelling(&output));
}

#[test]
fn a_switch_across_two_workspaces_passes_the_viewpoint_in_between() {
    let mut f = set_up_with_viewpoints(&["red", "blue", "green"]);
    assert_color(middle(&mut f, 1), RED);

    // Halfway from the first position to the third is the second position.
    switch_workspace_and_wait(&mut f, 2, 500);
    assert!(f.niri().layout.are_animations_ongoing(None));
    assert_color(middle(&mut f, 1), BLUE);

    f.niri_complete_animations();
    assert_color(middle(&mut f, 1), GREEN);
}

#[test]
fn each_output_has_its_own_view() {
    let mut f = set_up_with_viewpoints(&["red", "blue"]);
    f.add_output(2, (400, 200));

    let first = f.niri_output(1);
    let niri = f.niri();
    niri.layout.focus_output(&first);
    niri.layout.switch_workspace(1, true);
    f.niri_complete_animations();

    assert_color(middle(&mut f, 1), BLUE);
    assert_color(middle(&mut f, 2), RED);
}

#[test]
fn viewpoint_name_that_the_scene_does_not_contain_hides_the_scene() {
    // The name is that of the fourth position. No workspace is there, and the camera path at the
    // first position does not reach that far.
    let mut f = set_up_with_viewpoints(&["red", "blue", "red", "crypt", "red", "red"]);
    assert_color(middle(&mut f, 1), GRAY);

    // With the name removed, the Scene is shown.
    let config = config_with_viewpoints(&["red", "blue", "red"]);
    f.niri_state().reload_config(Ok(config));
    f.niri().show_scene(three_walls());
    assert_color(middle(&mut f, 1), RED);
}

/// The config of `config_with_viewpoints` in which the named workspace `b` has `own` as its own
/// Viewpoint.
fn config_with_own_viewpoint(viewpoints: &[&str], own: &str) -> Config {
    let mut config = config_with_viewpoints(viewpoints);
    let b = config.workspaces.last_mut().unwrap();
    assert_eq!(b.name.0, "b");
    b.viewpoint = Some(own.to_owned());
    config
}

fn set_up_with_own_viewpoint(viewpoints: &[&str], own: &str) -> Fixture {
    let mut f = set_up(config_with_own_viewpoint(viewpoints, own), (400, 200));
    f.niri().show_scene(three_walls());
    f
}

/// Switches the active output to the workspace named `name` and returns its position.
fn switch_to_workspace_named(f: &mut Fixture, name: &str) -> usize {
    let layout = &mut f.niri().layout;
    let (_, idx, _) = layout
        .workspaces()
        .find(|(_, _, ws)| ws.name().is_some_and(|n| n == name))
        .unwrap();
    layout.switch_workspace(idx, true);
    f.niri_complete_animations();
    idx
}

#[test]
fn named_workspace_looks_from_its_own_viewpoint_at_any_position() {
    let mut f = set_up_with_own_viewpoint(&["red", "blue"], "green");

    let idx = switch_to_workspace_named(&mut f, "b");
    assert_color(middle(&mut f, 1), GREEN);

    // The workspace moves to another position and keeps its Viewpoint. The workspace that
    // takes its place looks from the Viewpoint of the position.
    let layout = &mut f.niri().layout;
    if idx == 0 {
        layout.move_workspace_down();
    } else {
        layout.move_workspace_up();
    }
    f.niri_complete_animations();
    assert_color(middle(&mut f, 1), GREEN);

    f.niri().layout.switch_workspace(idx, true);
    f.niri_complete_animations();
    let of_position = [RED, BLUE][idx % 2];
    assert_color(middle(&mut f, 1), of_position);
}

#[test]
fn named_workspace_takes_its_own_viewpoint_to_another_output() {
    let mut f = set_up_with_own_viewpoint(&["red", "blue"], "green");
    f.add_output(2, (400, 200));
    let first = f.niri_output(1);
    let second = f.niri_output(2);
    f.niri().layout.focus_output(&first);
    assert_color(middle(&mut f, 2), RED);

    switch_to_workspace_named(&mut f, "b");
    f.niri().layout.move_workspace_to_output(&second);
    f.niri_complete_animations();

    assert_color(middle(&mut f, 2), GREEN);
}

#[test]
fn own_viewpoint_name_that_the_scene_does_not_contain_hides_the_scene() {
    let mut f = set_up_with_own_viewpoint(&["red", "blue"], "crypt");

    // The Scene is hidden also on a workspace that is not next to the one with the name.
    for idx in 0..3 {
        f.niri().layout.switch_workspace(idx, true);
        f.niri_complete_animations();
        assert_color(middle(&mut f, 1), GRAY);
    }

    // With a name that the Scene contains, the Scene is shown.
    let config = config_with_own_viewpoint(&["red", "blue"], "green");
    f.niri_state().reload_config(Ok(config));
    f.niri().show_scene(three_walls());
    switch_to_workspace_named(&mut f, "b");
    assert_color(middle(&mut f, 1), GREEN);
}

#[test]
fn config_reload_applies_a_changed_own_viewpoint() {
    let mut f = set_up_with_own_viewpoint(&["red", "red"], "green");
    switch_to_workspace_named(&mut f, "b");
    assert_color(middle(&mut f, 1), GREEN);

    let config = config_with_own_viewpoint(&["red", "red"], "blue");
    f.niri_state().reload_config(Ok(config));
    f.niri().show_scene(three_walls());
    assert_color(middle(&mut f, 1), BLUE);

    // Without its own Viewpoint the workspace takes that of its position.
    f.niri_state()
        .reload_config(Ok(config_with_viewpoints(&["red", "red"])));
    f.niri().show_scene(three_walls());
    assert_color(middle(&mut f, 1), RED);
}

#[test]
fn config_reload_applies_a_changed_list_without_reading_the_file_again() {
    let dir = TempDir::new("scene-reload-viewpoints");
    let hall = write_hall(&dir);
    let config_with_viewpoint = |name: &str| {
        let mut config = config(&dir, Some(&hall));
        config.scene.viewpoints = vec![name.to_owned()];
        config
    };
    let mut f = set_up(config_with_viewpoint("entrance"), (640, 360));
    let before = samples(&render(&mut f));
    let scene = f.niri().scene.scene().unwrap();

    reload_without_waiting(&mut f, config_with_viewpoint("apse"));

    assert!(!f.niri().is_scene_loading());
    assert!(Rc::ptr_eq(&scene, &f.niri().scene.scene().unwrap()));
    assert!(
        samples(&render(&mut f)) != before,
        "the view did not change"
    );
}

#[test]
fn background_layer_surface_is_drawn_above_the_scene() {
    let dir = TempDir::new("scene-layer");
    let hall = write_hall(&dir);
    let mut f = set_up(config(&dir, Some(&hall)), (640, 360));
    let id = f.add_client();

    // A blue layer surface over the left half of the output.
    let layer = f.client(id).create_layer(None, Layer::Background, "");
    let surface = layer.surface.clone();
    layer.set_configure_props(LayerConfigureProps {
        anchor: Some(Anchor::Left | Anchor::Top | Anchor::Bottom),
        size: Some((320, 0)),
        ..Default::default()
    });
    layer.commit();
    f.roundtrip(id);

    let layer = f.client(id).layer(&surface);
    layer.attach_new_buffer_of_color([0, 0, 255]);
    layer.set_size(320, 360);
    layer.ack_last_and_commit();
    f.double_roundtrip(id);

    let screen = render(&mut f);
    assert_eq!(screen.at(160, 300), BLUE);
    // The Scene shows beside it.
    let beside = screen.at(480, 300);
    assert!(![BLUE, RED, GRAY, BLACK].contains(&beside), "{beside:?}");
}

#[test]
fn scene_file_that_cannot_be_loaded_leaves_the_positional_backgrounds() {
    let dir = TempDir::new("scene-bad-file");

    let missing = dir.path("missing.glb");
    let mut f = set_up(config(&dir, Some(&missing)), (640, 360));
    assert!(samples(&render(&mut f)).iter().all(|&s| s == RED));

    let not_gltf = dir.path("not-gltf.glb");
    fs::write(&not_gltf, "not a Scene").unwrap();
    let mut f = set_up(config(&dir, Some(&not_gltf)), (640, 360));
    assert!(samples(&render(&mut f)).iter().all(|&s| s == RED));
}

/// The text of the notice on screen, if there is one.
fn notice(f: &mut Fixture) -> Option<String> {
    f.niri().config_error_notification.shown_text()
}

/// Lets the notice on screen go away as it does after its time.
fn let_notice_time_out(f: &mut Fixture) {
    f.niri().config_error_notification.hide();
    f.niri_complete_animations();
    assert_eq!(notice(f), None);
}

#[test]
fn scene_file_that_cannot_be_loaded_raises_a_notice_that_names_it() {
    let dir = TempDir::new("scene-bad-file-notice");
    let not_gltf = dir.path("not-gltf.glb");
    fs::write(&not_gltf, "not a Scene").unwrap();

    let mut f = set_up(config(&dir, Some(&not_gltf)), (640, 360));

    let text = notice(&mut f).unwrap();
    assert!(text.contains("Failed to load the Scene"), "{text}");
    assert!(text.contains(not_gltf.to_str().unwrap()), "{text}");
    // The Positional background is on screen. The sample is below the notice.
    assert_eq!(render(&mut f).at(320, 300), RED);
}

#[test]
fn scene_that_cannot_be_uploaded_raises_a_notice_that_names_its_file() {
    let dir = TempDir::new("scene-bad-upload");
    let hall = write_hall(&dir);
    let mut f = set_up(config(&dir, Some(&hall)), (640, 360));
    render(&mut f);
    assert_eq!(notice(&mut f), None);

    // A mesh that names a texture that the Scene lacks, which the upload refuses.
    let mut wall = rectangle([-4., 4.], [-2., 2.], -1., [0., 1., 0.]);
    wall.texture = Some(0);
    f.niri().show_scene(scene(vec![wall]));
    assert_eq!(notice(&mut f), None);

    let screen = render(&mut f);
    let text = notice(&mut f).unwrap();
    assert!(text.contains("Failed to draw the Scene"), "{text}");
    assert!(text.contains(hall.to_str().unwrap()), "{text}");
    // The Positional background is on screen. The sample is below the notice.
    assert_eq!(screen.at(320, 300), RED);

    // The notice returns at a reload, as that of a file that cannot be loaded does.
    let_notice_time_out(&mut f);
    let mut other = config(&dir, Some(&hall));
    other.layout.gaps = 32.;
    reload(&mut f, other);
    let text = notice(&mut f).unwrap();
    assert!(text.contains("Failed to draw the Scene"), "{text}");

    // A Scene that takes its place ends it.
    let_notice_time_out(&mut f);
    f.niri().show_scene(three_walls());
    render(&mut f);
    assert_eq!(notice(&mut f), None);
}

#[test]
fn scene_that_loads_raises_no_notice() {
    let dir = TempDir::new("scene-no-notice");
    let hall = write_hall(&dir);
    let mut config = config(&dir, Some(&hall));
    config.scene.viewpoints = vec!["apse".to_owned()];
    config.workspaces[0].viewpoint = Some("choir".to_owned());

    let mut f = set_up(config, (640, 360));

    assert_eq!(notice(&mut f), None);
}

#[test]
fn notice_for_a_bad_scene_file_returns_at_each_reload_until_the_file_loads() {
    let dir = TempDir::new("scene-bad-file-reload");
    let path = dir.path("scene.glb");
    fs::write(&path, "not a Scene").unwrap();
    let mut f = set_up(config(&dir, Some(&path)), (640, 360));
    let_notice_time_out(&mut f);

    // The file is as it was, so niri does not read it again, and the Scene is still missing.
    let mut other = config(&dir, Some(&path));
    other.layout.gaps = 32.;
    reload(&mut f, other);
    let text = notice(&mut f).unwrap();
    assert!(text.contains("Failed to load the Scene"), "{text}");

    // With the file repaired, the reload hides the notice and nothing raises it again.
    fs::write(&path, example::hall()).unwrap();
    let modified = fs::metadata(&path).unwrap().modified().unwrap();
    let file = fs::File::options().write(true).open(&path).unwrap();
    file.set_modified(modified + Duration::from_secs(10))
        .unwrap();
    drop(file);
    reload(&mut f, config(&dir, Some(&path)));
    assert_eq!(notice(&mut f), None);
    assert!(f.niri().scene.has_scene());
}

#[test]
fn removing_a_bad_scene_file_from_the_config_ends_its_notice() {
    let dir = TempDir::new("scene-bad-file-removed");
    let missing = dir.path("missing.glb");
    let mut f = set_up(config(&dir, Some(&missing)), (640, 360));
    assert!(notice(&mut f).is_some());

    reload(&mut f, config(&dir, None));
    assert_eq!(notice(&mut f), None);
}

#[test]
fn viewpoint_name_that_the_file_does_not_contain_raises_a_notice_that_names_it() {
    let dir = TempDir::new("scene-unknown-viewpoint");
    let hall = write_hall(&dir);
    let with_crypt = || {
        let mut config = config(&dir, Some(&hall));
        config.scene.viewpoints = vec!["nave".to_owned(), "crypt".to_owned()];
        config
    };

    // At startup, when the file has loaded.
    let mut f = set_up(with_crypt(), (640, 360));
    let text = notice(&mut f).unwrap();
    assert!(text.contains("no Viewpoint named \"crypt\""), "{text}");
    assert!(text.contains(hall.to_str().unwrap()), "{text}");
    // The Scene is not shown.
    assert_eq!(render(&mut f).at(320, 300), RED);

    // A reload that leaves the name in the list raises the notice again.
    let_notice_time_out(&mut f);
    reload(&mut f, with_crypt());
    assert!(notice(&mut f).unwrap().contains("\"crypt\""));

    // A reload that corrects the name ends it, and the Scene is shown.
    let mut corrected = config(&dir, Some(&hall));
    corrected.scene.viewpoints = vec!["nave".to_owned(), "choir".to_owned()];
    reload(&mut f, corrected);
    assert_eq!(notice(&mut f), None);
    assert!(render(&mut f).at(320, 300) != RED);

    // A reload that brings a wrong name raises the notice without reading the file.
    let mut wrong = config(&dir, Some(&hall));
    wrong.scene.viewpoints = vec!["vault".to_owned()];
    reload_without_waiting(&mut f, wrong);
    assert!(!f.niri().is_scene_loading());
    assert!(notice(&mut f).unwrap().contains("\"vault\""));
}

#[test]
fn own_viewpoint_of_a_workspace_that_the_file_does_not_contain_raises_the_notice() {
    let dir = TempDir::new("scene-unknown-own-viewpoint");
    let hall = write_hall(&dir);
    let mut config = config(&dir, Some(&hall));
    config.workspaces[0].viewpoint = Some("crypt".to_owned());

    let mut f = set_up(config, (640, 360));

    let text = notice(&mut f).unwrap();
    assert!(text.contains("no Viewpoint named \"crypt\""), "{text}");
}

#[test]
fn wrong_viewpoint_name_raises_no_notice_while_the_file_it_is_for_loads() {
    let dir = TempDir::new("scene-unknown-viewpoint-loading");
    let hall = write_hall(&dir);
    let mut f = set_up(config(&dir, Some(&hall)), (640, 360));

    // The new config names a Viewpoint of the new file, which the old Scene lacks.
    let pipe = Pipe::new(&dir, "tiles.glb");
    let mut new = config(&dir, Some(&pipe.path));
    new.scene.viewpoints = vec!["room".to_owned()];
    reload_without_waiting(&mut f, new);
    assert_eq!(notice(&mut f), None);

    pipe.write(&example::tiles());
    finish_loading(&mut f);
    assert_eq!(notice(&mut f), None);
}

#[test]
fn scene_notice_does_not_take_the_place_of_a_config_error_on_screen() {
    let dir = TempDir::new("scene-notice-config-error");
    let pipe = Pipe::new(&dir, "scene.glb");
    let with_scene = || config(&dir, Some(&pipe.path));
    let mut f = set_up_without_waiting(with_scene(), (640, 360));

    // The config stops parsing while the file loads, and then the load fails.
    f.niri_state().reload_config(Err(()));
    pipe.write(b"not a Scene");
    finish_loading(&mut f);
    let text = notice(&mut f).unwrap();
    assert!(text.contains("Failed to parse the config file"), "{text}");

    // When the config parses again, the notice of the Scene comes. The write changed the time
    // of the pipe's last modification, so niri reads it again.
    reload_without_waiting(&mut f, with_scene());
    pipe.write(b"not a Scene");
    finish_loading(&mut f);
    let text = notice(&mut f).unwrap();
    assert!(text.contains("Failed to load the Scene"), "{text}");
}

#[test]
fn scene_notice_takes_the_place_of_the_notice_of_a_background_image() {
    let dir = TempDir::new("scene-notice-image");
    let not_gltf = dir.path("not-gltf.glb");
    fs::write(&not_gltf, "not a Scene").unwrap();
    let with_missing_image = |scene| {
        let mut config = config(&dir, scene);
        config.workspace_backgrounds.images = vec![BackgroundImagePath(dir.path("missing.png"))];
        config
    };
    let mut f = set_up(with_missing_image(Some(&not_gltf)), (640, 360));
    let_notice_time_out(&mut f);

    // The reload reads the image again and not the Scene file.
    reload(&mut f, with_missing_image(Some(&not_gltf)));
    let text = notice(&mut f).unwrap();
    assert!(text.contains("Failed to load the Scene"), "{text}");

    // With the Scene removed, the image has the notice.
    reload(&mut f, with_missing_image(None));
    let text = notice(&mut f).unwrap();
    assert!(text.contains("background image"), "{text}");
}

#[test]
fn config_reload_turns_the_scene_on_and_off() {
    let dir = TempDir::new("scene-reload");
    let hall = write_hall(&dir);

    let mut f = set_up(config(&dir, None), (640, 360));
    assert!(samples(&render(&mut f)).contains(&RED));

    reload(&mut f, config(&dir, Some(&hall)));
    assert!(!samples(&render(&mut f)).contains(&RED));

    reload(&mut f, config(&dir, None));
    assert!(samples(&render(&mut f)).iter().all(|&s| s == RED));
}

#[test]
fn config_reload_reads_the_scene_file_again_only_if_it_changed() {
    let dir = TempDir::new("scene-reload-same");
    let hall = write_hall(&dir);
    let mut f = set_up(config(&dir, Some(&hall)), (640, 360));
    let first = f.niri().scene.scene().unwrap();

    // A reload that changes other settings and not the file starts no load.
    let mut other = config(&dir, Some(&hall));
    other.workspace_backgrounds.images.clear();
    other.layout.gaps = 32.;
    reload_without_waiting(&mut f, other);
    assert!(!f.niri().is_scene_loading());
    let second = f.niri().scene.scene().unwrap();
    assert!(Rc::ptr_eq(&first, &second));

    // Another file is read.
    let copy = dir.path("copy.glb");
    fs::copy(&hall, &copy).unwrap();
    reload_without_waiting(&mut f, config(&dir, Some(&copy)));
    assert!(f.niri().is_scene_loading());
    finish_loading(&mut f);
    let third = f.niri().scene.scene().unwrap();
    assert!(!Rc::ptr_eq(&first, &third));

    // The same file with new contents is read.
    let modified = fs::metadata(&copy).unwrap().modified().unwrap();
    let file = fs::File::options().write(true).open(&copy).unwrap();
    file.set_modified(modified + Duration::from_secs(10))
        .unwrap();
    drop(file);
    reload_without_waiting(&mut f, config(&dir, Some(&copy)));
    assert!(f.niri().is_scene_loading());
    finish_loading(&mut f);
    let fourth = f.niri().scene.scene().unwrap();
    assert!(!Rc::ptr_eq(&third, &fourth));
}

#[test]
fn startup_does_not_wait_for_the_scene_file() {
    let dir = TempDir::new("scene-startup");
    let pipe = Pipe::new(&dir, "hall.glb");
    let mut f = set_up_without_waiting(config(&dir, Some(&pipe.path)), (640, 360));

    // The load cannot finish yet, and niri runs: it shows the Positional background.
    for _ in 0..3 {
        f.dispatch();
    }
    assert!(f.niri().is_scene_loading());
    assert!(samples(&render(&mut f)).iter().all(|&s| s == RED));

    pipe.write(&example::hall());
    finish_loading(&mut f);
    assert!(!samples(&render(&mut f)).contains(&RED));
}

#[test]
fn old_scene_stays_until_the_new_file_has_loaded() {
    let dir = TempDir::new("scene-replace");
    let hall = write_hall(&dir);
    let mut f = set_up(config_with_linear_fade(&dir, Some(&hall)), (640, 360));
    let old = f.niri().scene.scene().unwrap();

    let pipe = Pipe::new(&dir, "new.glb");
    reload_without_waiting(&mut f, config_with_linear_fade(&dir, Some(&pipe.path)));
    // A fade-in that started now would stay at its start.
    set_time(f.niri(), Duration::ZERO);
    for _ in 0..3 {
        f.dispatch();
    }
    assert!(f.niri().is_scene_loading());
    assert!(Rc::ptr_eq(&old, &f.niri().scene.scene().unwrap()));
    assert!(!samples(&render(&mut f)).contains(&RED));

    pipe.write(&example::hall());
    dispatch_until(&mut f, "the new Scene has loaded", |f| {
        !f.niri().is_scene_loading()
    });
    assert!(!Rc::ptr_eq(&old, &f.niri().scene.scene().unwrap()));
    // The new Scene takes the place of the old one without a fade.
    assert!(!samples(&render(&mut f)).contains(&RED));
}

#[test]
fn old_scene_stays_at_its_old_viewpoints_while_a_new_file_with_new_names_loads() {
    let dir = TempDir::new("scene-replace-names");
    let hall = write_hall(&dir);
    let mut old_config = config(&dir, Some(&hall));
    old_config.scene.viewpoints = vec!["choir".to_owned()];
    old_config.workspaces[0].viewpoint = Some("apse".to_owned());
    let mut f = set_up(old_config, (640, 360));
    let old = render(&mut f);
    assert!(!samples(&old).contains(&RED));

    // The new file has neither of the hall's names, and the hall has not the new one.
    let pipe = Pipe::new(&dir, "tiles.glb");
    let mut new_config = config(&dir, Some(&pipe.path));
    new_config.scene.viewpoints = example::TILES_VIEWPOINTS.map(str::to_owned).to_vec();
    reload_without_waiting(&mut f, new_config);
    for _ in 0..3 {
        f.dispatch();
    }
    assert!(f.niri().is_scene_loading());
    assert!(render(&mut f).pixels == old.pixels);
    assert_eq!(notice(&mut f), None);

    pipe.write(&example::tiles());
    finish_loading(&mut f);
    let new = render(&mut f);
    assert!(!samples(&new).contains(&RED));
    assert!(new.pixels != old.pixels);
    assert_eq!(notice(&mut f), None);
}

#[test]
fn result_of_an_older_load_does_not_replace_a_newer_scene() {
    let dir = TempDir::new("scene-stale");
    let hall = write_hall(&dir);
    let mut f = set_up(config(&dir, None), (640, 360));

    // The load of the first file is still running when a reload names a second file.
    let slow = Pipe::new(&dir, "slow.glb");
    reload_without_waiting(&mut f, config(&dir, Some(&slow.path)));
    reload_without_waiting(&mut f, config(&dir, Some(&hall)));
    dispatch_until(&mut f, "the second file has loaded", |f| {
        f.niri().scene.has_scene()
    });
    let newer = f.niri().scene.scene().unwrap();
    assert!(f.niri().is_scene_loading());

    slow.write(&example::hall());
    finish_loading(&mut f);
    assert!(Rc::ptr_eq(&newer, &f.niri().scene.scene().unwrap()));
}

#[test]
fn removing_the_scene_block_during_a_load_leaves_the_positional_backgrounds() {
    let dir = TempDir::new("scene-removed-mid-load");
    let pipe = Pipe::new(&dir, "hall.glb");
    let mut f = set_up_without_waiting(config(&dir, Some(&pipe.path)), (640, 360));

    reload_without_waiting(&mut f, config(&dir, None));
    pipe.write(&example::hall());
    finish_loading(&mut f);
    assert!(!f.niri().scene.has_scene());
    assert!(samples(&render(&mut f)).iter().all(|&s| s == RED));
}

#[test]
fn niri_can_shut_down_during_a_load() {
    let dir = TempDir::new("scene-shutdown");
    let pipe = Pipe::new(&dir, "hall.glb");
    let f = set_up_without_waiting(config(&dir, Some(&pipe.path)), (640, 360));

    drop(f);
    // The loader thread finds nobody to give its result to, and ends.
    pipe.write(&example::hall());
}

/// Makes a config whose background crossfade takes one second at a constant speed.
pub(super) fn config_with_linear_fade(dir: &TempDir, scene: Option<&Path>) -> Config {
    let mut config = config(dir, scene);
    config.animations.workspace_background_crossfade.0.kind = Kind::Easing(EasingParams {
        duration_ms: 1000,
        curve: Curve::Linear,
    });
    config
}

/// The color half-way between two colors.
pub(super) fn half_way(a: [u8; 4], b: [u8; 4]) -> [u8; 4] {
    [0, 1, 2, 3].map(|i| ((u16::from(a[i]) + u16::from(b[i])) / 2) as u8)
}

#[test]
fn loaded_scene_fades_in_over_the_positional_backgrounds() {
    let dir = TempDir::new("scene-fade");
    let pipe = Pipe::new(&dir, "hall.glb");
    let config = config_with_linear_fade(&dir, Some(&pipe.path));
    let mut f = set_up_without_waiting(config, (640, 360));
    set_time(f.niri(), Duration::ZERO);

    pipe.write(&example::hall());
    dispatch_until(&mut f, "the Scene has loaded", |f| {
        !f.niri().is_scene_loading()
    });

    // At its start the fade shows the Positional background alone.
    assert!(samples(&render(&mut f)).iter().all(|&s| s == RED));

    set_time(f.niri(), Duration::from_millis(500));
    f.niri().advance_animations();
    let middle = samples(&render(&mut f));

    set_time(f.niri(), Duration::from_millis(1000));
    f.niri().advance_animations();
    let end = samples(&render(&mut f));
    assert!(!end.contains(&RED));

    for (middle, end) in middle.into_iter().zip(end) {
        assert_color(middle, half_way(RED, end));
    }
}

#[test]
fn scene_fades_in_over_the_backdrop_in_the_overview() {
    let dir = TempDir::new("scene-fade-overview");
    let pipe = Pipe::new(&dir, "hall.glb");
    let mut config = config_with_linear_fade(&dir, Some(&pipe.path));
    config.overview.backdrop_color = Color::from_rgba8_unpremul(0, 0, 255, 255);
    let mut f = set_up_without_waiting(config, (640, 360));
    f.niri().layout.toggle_overview();
    f.niri_complete_animations();
    set_time(f.niri(), Duration::ZERO);

    // The middle of the screen is on a workspace, and the left edge is beside the workspaces.
    let on_workspace = |screen: &Screen| screen.at(320, 180);
    let beside = |screen: &Screen| screen.at(10, 180);
    let screen = render(&mut f);
    assert_eq!(on_workspace(&screen), RED);
    assert_eq!(beside(&screen), BLUE);

    pipe.write(&example::hall());
    dispatch_until(&mut f, "the Scene has loaded", |f| {
        !f.niri().is_scene_loading()
    });

    set_time(f.niri(), Duration::from_millis(500));
    f.niri().advance_animations();
    let middle = render(&mut f);

    set_time(f.niri(), Duration::from_millis(1000));
    f.niri().advance_animations();
    let end = render(&mut f);

    assert_color(on_workspace(&middle), half_way(RED, on_workspace(&end)));
    assert_color(beside(&middle), half_way(BLUE, beside(&end)));
}

#[test]
fn scene_appears_at_once_when_the_crossfade_animation_is_off() {
    let dir = TempDir::new("scene-fade-off");
    let pipe = Pipe::new(&dir, "hall.glb");
    let mut config = config_with_linear_fade(&dir, Some(&pipe.path));
    config.animations.workspace_background_crossfade.0.off = true;
    let mut f = set_up_without_waiting(config, (640, 360));
    set_time(f.niri(), Duration::ZERO);

    pipe.write(&example::hall());
    dispatch_until(&mut f, "the Scene has loaded", |f| {
        !f.niri().is_scene_loading()
    });
    assert!(!samples(&render(&mut f)).contains(&RED));
}

#[test]
fn every_output_shows_the_one_scene() {
    let dir = TempDir::new("scene-outputs");
    let hall = write_hall(&dir);
    let mut f = set_up(config(&dir, Some(&hall)), (640, 360));
    f.add_output(2, (640, 360));

    let first = samples(&render_output(&mut f, 1));
    let second = samples(&render_output(&mut f, 2));
    assert!(!first.contains(&RED));
    assert!(first == second, "the outputs show different pictures");
}

#[test]
fn textured_mesh_shows_its_texture_upright() {
    // A quarter of each color.
    let quarters = texture(8, 8, |x, y| match (x < 4, y < 4) {
        (true, true) => [255, 0, 0],
        (false, true) => [0, 0, 255],
        (true, false) => [0, 255, 0],
        (false, false) => [255, 255, 255],
    });
    let mut f = set_up_with_scene(textured_scene(vec![full_view_of_texture()], vec![quarters]));
    let screen = render(&mut f);

    assert_color(screen.at(100, 50), RED);
    assert_color(screen.at(300, 50), BLUE);
    assert_color(screen.at(100, 150), GREEN);
    assert_color(screen.at(300, 150), WHITE);
}

#[test]
fn texture_is_multiplied_by_the_vertex_color() {
    // 188 in sRGB is linear 0.5.
    let gray = texture(4, 4, |_, _| [188, 188, 188]);
    let mesh = textured_rectangle([-2., 2.], [-1., 1.], [0.5, 1., 0.], 0, [1., 1.]);
    let mut f = set_up_with_scene(textured_scene(vec![mesh], vec![gray]));
    let screen = render(&mut f);

    // Linear 0.25 is 137 in sRGB.
    assert_color(screen.at(200, 100), [137, 188, 0, 255]);
}

#[test]
fn meshes_with_and_without_textures_draw_together() {
    let red = texture(1, 1, |_, _| [255, 0, 0]);
    let blue = texture(1, 1, |_, _| [0, 0, 255]);
    let meshes = vec![
        textured_rectangle([-2., -1.], [-1., 1.], [1.; 3], 1, [1., 1.]),
        rectangle([-1., 0.], [-1., 1.], -1., [0., 1., 0.]),
        textured_rectangle([0., 1.], [-1., 1.], [1.; 3], 0, [1., 1.]),
        textured_rectangle([1., 2.], [-1., 1.], [1.; 3], 1, [1., 1.]),
    ];
    let mut f = set_up_with_scene(textured_scene(meshes, vec![red, blue]));
    let screen = render(&mut f);

    assert_color(screen.at(50, 100), BLUE);
    assert_color(screen.at(150, 100), GREEN);
    assert_color(screen.at(250, 100), RED);
    assert_color(screen.at(350, 100), BLUE);
}

#[test]
fn texture_continues_past_its_edge_as_its_wrap_says() {
    // The rectangle shows the texture coordinates from 0 to 2 across the screen, so the texture
    // itself is the left half: 100 pixels of red, then 100 pixels of blue.
    let cases = [
        (Wrap::Repeat, [RED, BLUE, RED, BLUE]),
        (Wrap::MirroredRepeat, [RED, BLUE, BLUE, RED]),
        (Wrap::ClampToEdge, [RED, BLUE, BLUE, BLUE]),
    ];
    for (wrap, expected) in cases {
        let mut red_blue = texture(8, 1, |x, _| if x < 4 { [255, 0, 0] } else { [0, 0, 255] });
        red_blue.wrap = [wrap, Wrap::Repeat];
        let mesh = textured_rectangle([-2., 2.], [-1., 1.], [1.; 3], 0, [2., 1.]);
        let mut f = set_up_with_scene(textured_scene(vec![mesh], vec![red_blue]));
        let screen = render(&mut f);

        let actual = [50, 150, 250, 350].map(|x| screen.at(x, 100));
        for (actual, expected) in zip(actual, expected) {
            assert_color(actual, expected);
        }
    }
}

#[test]
fn fine_texture_seen_small_is_its_mean_color() {
    // A checkerboard of black and white pixels, on a square that is 50 pixels of the screen
    // wide. Each pixel of the screen covers about five by five pixels of the texture.
    let checkerboard = texture(256, 256, |x, y| [((x + y) % 2 * 255) as u8; 3]);
    let mesh = textured_rectangle([-0.25, 0.25], [-0.25, 0.25], [1.; 3], 0, [1., 1.]);
    let mut f = set_up_with_scene(textured_scene(vec![mesh], vec![checkerboard]));
    let screen = render(&mut f);

    // The mean of black and white is linear 0.5, which is 188 in sRGB. Without mipmaps each
    // pixel of the screen would show the few pixels of the texture nearest to its middle, and
    // the square would be a pattern of grays that changes as the view moves.
    for y in (80..120).step_by(3) {
        for x in (180..220).step_by(3) {
            let [r, g, b, _] = screen.at(x, y);
            for c in [r, g, b] {
                assert!(c.abs_diff(188) <= 2, "{:?} at ({x}, {y})", screen.at(x, y));
            }
        }
    }
    assert_color(screen.at(170, 100), BLACK);
}

#[test]
fn tiles_show_texture_times_vertex_color_texture_alone_and_vertex_color_alone() {
    let dir = TempDir::new("scene-tiles");
    let path = dir.path("tiles.glb");
    fs::write(&path, example::tiles()).unwrap();
    let mut config = base_config();
    config.scene.file = Some(ScenePath(path));
    let mut f = set_up(config, (400, 200));
    let screen = render(&mut f);

    // The Viewpoint is at (0, 1.5, 4) and looks along -Z with a vertical field of view of 90°,
    // so a point at the distance d in front of it, x to the right and y above it, is at
    // (200 + 100 x / d, 100 - 100 y / d) on the screen.

    // The floor at (0.5, 0, 0.5), the middle of a light tile: 200 in sRGB, which is linear
    // 0.578, times the vertex color there, 0.742, is linear 0.429, which is 175 in sRGB.
    assert_color(screen.at(214, 143), [175, 175, 175, 255]);

    // The wall at (-3, 3, -10) and at (3, 3, -10): the two halves of the painting. JPEG does
    // not keep colors exactly.
    let close =
        |actual: [u8; 4], expected: [u8; 3]| zip(actual, expected).all(|(a, e)| a.abs_diff(e) <= 6);
    let left = screen.at(179, 89);
    let right = screen.at(221, 89);
    assert!(close(left, [230, 120, 30]), "{left:?}");
    assert!(close(right, [30, 140, 160]), "{right:?}");

    // The front of the block at (3.5, 1, -2): linear (0.6, 0.1, 0.1).
    assert_color(screen.at(258, 108), [203, 89, 89, 255]);
}

/// Returns whether the GL context of the tests draws BC7 textures, and says on the standard
/// error that the test `name` is skipped if it does not.
fn draws_bc7(f: &mut Fixture, name: &str) -> bool {
    let draws = f
        .niri_state()
        .backend
        .with_primary_renderer(testing::draws_bc7)
        .unwrap();
    if !draws {
        eprintln!(
            "SKIPPED {name}: the GL context of this machine lacks \
             GL_EXT_texture_compression_bptc, so it cannot draw a BC7 texture"
        );
    }
    draws
}

/// A texture of 16 × 16 pixels in BC7 blocks that repeats. Each of its mip levels has one
/// color, which is as `example::bc7_block` takes it: the first level has the first color.
fn compressed_texture(colors: &[[u8; 3]]) -> Texture {
    let levels = zip(0.., colors)
        .map(|(level, color)| {
            let size = (16 >> level).max(1);
            example::bc7_level(size, size, |_, _| *color)
        })
        .collect();
    Texture {
        width: 16,
        height: 16,
        wrap: [Wrap::Repeat; 2],
        data: TextureData::Compressed {
            format: BlockFormat::Bc7,
            levels,
        },
    }
}

/// A rectangle that fills the 400 × 200 output and shows texture 0 so many times that 16 of
/// its pixels take 4 pixels of the screen.
fn far_view_of_texture() -> Mesh {
    textured_rectangle([-2., 2.], [-1., 1.], [1.; 3], 0, [100., 50.])
}

#[test]
fn compressed_tiles_show_the_colors_of_their_blocks() {
    let dir = TempDir::new("scene-compressed-tiles");
    let path = dir.path("tiles.glb");
    fs::write(&path, example::compressed_tiles()).unwrap();
    let mut config = base_config();
    config.scene.file = Some(ScenePath(path));
    let mut f = set_up(config, (400, 200));
    if !draws_bc7(&mut f, "compressed_tiles_show_the_colors_of_their_blocks") {
        return;
    }
    let screen = render(&mut f);

    // The places are those of the test of the tiles that are not compressed.

    // The floor in the middle of a light tile: 201 in sRGB, which is linear 0.584, times the
    // vertex color there, 0.742, is linear 0.433, which is 176 in sRGB.
    assert_color(screen.at(214, 143), [176, 176, 176, 255]);

    // The two halves of the painting. Blocks of one color keep it exactly.
    assert_color(screen.at(179, 89), [231, 120, 30, 255]);
    assert_color(screen.at(221, 89), [30, 141, 161, 255]);

    // The front of the block, which has no texture.
    assert_color(screen.at(258, 108), [203, 89, 89, 255]);
}

#[test]
fn compressed_texture_is_drawn_from_the_mip_levels_of_its_file() {
    let mut f = set_up(base_config(), (400, 200));
    if !draws_bc7(
        &mut f,
        "compressed_texture_is_drawn_from_the_mip_levels_of_its_file",
    ) {
        return;
    }

    // Red at its full size, and blue at every smaller level: levels that the GPU made from the
    // first would be red.
    let mut colors = vec![[0, 0, 127]; 5];
    colors[0] = [127, 0, 0];
    let texture = compressed_texture(&colors);

    let near = textured_scene(vec![full_view_of_texture()], vec![texture.clone()]);
    f.niri().show_scene(near);
    assert_color(render(&mut f).at(200, 100), RED);

    let far = textured_scene(vec![far_view_of_texture()], vec![texture]);
    f.niri().show_scene(far);
    assert_color(render(&mut f).at(200, 100), BLUE);
}

#[test]
fn compressed_texture_without_smaller_mip_levels_is_drawn_from_the_levels_that_it_has() {
    let mut f = set_up(base_config(), (400, 200));
    if !draws_bc7(
        &mut f,
        "compressed_texture_without_smaller_mip_levels_is_drawn_from_the_levels_that_it_has",
    ) {
        return;
    }

    // One level alone, where a texture that waits for more levels would be black.
    let texture = compressed_texture(&[[127, 0, 0]]);
    let far = textured_scene(vec![far_view_of_texture()], vec![texture]);
    f.niri().show_scene(far);
    assert_color(render(&mut f).at(200, 100), RED);

    // Two levels of five: the last that the file has serves for the ones that it lacks.
    let texture = compressed_texture(&[[127, 0, 0], [0, 0, 127]]);
    let far = textured_scene(vec![far_view_of_texture()], vec![texture]);
    f.niri().show_scene(far);
    assert_color(render(&mut f).at(200, 100), BLUE);
}

#[test]
fn scene_with_a_compressed_texture_is_refused_with_a_notice_where_the_gpu_lacks_the_format() {
    let dir = TempDir::new("scene-compressed-refused");
    let path = dir.path("tiles.glb");
    fs::write(&path, example::compressed_tiles()).unwrap();

    testing::pretend_to_lack_bc7(true);
    let mut f = set_up(config(&dir, Some(&path)), (640, 360));
    let screen = render(&mut f);
    testing::pretend_to_lack_bc7(false);

    let text = notice(&mut f).unwrap();
    assert!(text.contains("Failed to draw the Scene"), "{text}");
    assert!(text.contains(path.to_str().unwrap()), "{text}");
    // No part of the Scene is drawn: the Positional background is on screen everywhere below
    // the notice.
    assert!(samples(&screen).iter().all(|pixel| *pixel == RED));
}
