use niri_config::{Action, Color, Config};
use smithay::backend::allocator::Fourcc;
use smithay::backend::input::InputTime;
use smithay::utils::{Scale, Transform};

use super::*;
use crate::render_helpers::{render_to_vec, RenderCtx, RenderTarget};

const GREEN: [u8; 4] = [0, 255, 0, 255];

// A point on the right edge of the 1280×720 output, where the urgent line is.
const ON_LINE: (usize, usize) = (1278, 360);
// A point of the closed Drawer's area that is off the line.
const BESIDE_LINE: (usize, usize) = (1270, 360);

struct Screen {
    pixels: Vec<u8>,
    width: usize,
    /// How many render elements the output had.
    elements: usize,
}

impl Screen {
    /// The color of the pixel at the given position, as RGBA.
    fn at(&self, (x, y): (usize, usize)) -> [u8; 4] {
        let idx = (y * self.width + x) * 4;
        self.pixels[idx..idx + 4].try_into().unwrap()
    }
}

/// Renders output 1 as it would appear on screen.
fn render(f: &mut Fixture) -> Screen {
    let output = f.niri_output(1);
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

fn do_action(f: &mut Fixture, action: Action) {
    f.niri_state().do_action(action, false, InputTime::now());
    f.niri_complete_animations();
}

fn open_window(f: &mut Fixture, id: client::ClientId, title: &str) {
    let window = f.client(id).create_window();
    let surface = window.surface.clone();
    window.set_title(title);
    window.commit();
    f.roundtrip(id);

    let window = f.client(id).window(&surface);
    window.attach_new_buffer();
    window.set_size(100, 100);
    window.ack_last_and_commit();
    f.double_roundtrip(id);
}

/// Sets up a 1280×720 output with the window `mail` in the closed Drawer and the focused window
/// `editor` on the workspace. Returns the fixture and the id of `mail`.
///
/// The urgent color of the focus ring is green, and nothing else on screen is.
fn set_up() -> (Fixture, u64) {
    let mut config = Config::default();
    config.hotkey_overlay.skip_at_startup = true;
    config.layout.focus_ring.urgent_color = Color::from_rgba8_unpremul(0, 255, 0, 255);

    let mut f = Fixture::with_config(config);
    f.niri_state().backend.headless().add_renderer().unwrap();
    f.add_output(1, (1280, 720));

    let id = f.add_client();
    open_window(&mut f, id, "mail");
    do_action(&mut f, Action::MoveWindowToDrawer);
    open_window(&mut f, id, "editor");
    f.niri_complete_animations();

    let mut drawer_windows = f.niri().layout.drawer().windows();
    let mail = drawer_windows.next().unwrap().id().get();
    assert!(drawer_windows.next().is_none());
    drop(drawer_windows);

    (f, mail)
}

#[test]
fn closed_drawer_draws_no_line_without_an_urgent_window() {
    let (mut f, _mail) = set_up();

    let screen = render(&mut f);
    assert_ne!(screen.at(ON_LINE), GREEN);
}

#[test]
fn urgent_window_in_closed_drawer_draws_line_in_the_urgent_color() {
    let (mut f, mail) = set_up();
    let before = render(&mut f);

    do_action(&mut f, Action::SetWindowUrgent(mail));

    let screen = render(&mut f);
    assert_eq!(screen.at(ON_LINE), GREEN);
    assert_ne!(screen.at(BESIDE_LINE), GREEN);
    // The line runs over the full height of the output.
    assert_eq!(screen.at((ON_LINE.0, 0)), GREEN);
    assert_eq!(screen.at((ON_LINE.0, 719)), GREEN);
    // The line is the one element added.
    assert_eq!(screen.elements, before.elements + 1);
    // Nothing changes beside the line.
    for y in 0..720 {
        for x in 0..1277 {
            assert_eq!(
                before.at((x, y)),
                screen.at((x, y)),
                "pixel {x}, {y} changed"
            );
        }
    }
}

#[test]
fn line_goes_away_when_the_window_is_no_longer_urgent() {
    let (mut f, mail) = set_up();
    let before = render(&mut f);

    do_action(&mut f, Action::SetWindowUrgent(mail));
    assert_eq!(render(&mut f).at(ON_LINE), GREEN);

    do_action(&mut f, Action::UnsetWindowUrgent(mail));

    let screen = render(&mut f);
    assert_ne!(screen.at(ON_LINE), GREEN);
    assert_eq!(screen.elements, before.elements);
    assert!(screen.pixels == before.pixels);
}

#[test]
fn line_goes_away_while_the_drawer_is_open_and_returns_when_it_closes() {
    let (mut f, mail) = set_up();
    do_action(&mut f, Action::SetWindowUrgent(mail));
    assert_eq!(render(&mut f).at(ON_LINE), GREEN);

    do_action(&mut f, Action::OpenDrawer);
    assert_ne!(render(&mut f).at(ON_LINE), GREEN);

    do_action(&mut f, Action::CloseDrawer);
    assert_eq!(render(&mut f).at(ON_LINE), GREEN);
}
