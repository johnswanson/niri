use niri_config::{Action, Color, Config};

use super::helpers::open_window;
use super::screen::{render_output, Screen};
use super::*;

const GREEN: [u8; 4] = [0, 255, 0, 255];

// A point on the right edge of the 1280×720 output, where the urgent line is.
const ON_LINE: (usize, usize) = (1278, 360);
// A point of the closed Drawer's area that is off the line.
const BESIDE_LINE: (usize, usize) = (1270, 360);

fn render(f: &mut Fixture) -> Screen {
    render_output(f, 1)
}

fn do_action(f: &mut Fixture, action: Action) {
    helpers::do_action(f, action);
    f.niri_complete_animations();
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
    open_window(&mut f, id, "mail", (100, 100), |_| ());
    do_action(&mut f, Action::MoveWindowToDrawer);
    open_window(&mut f, id, "editor", (100, 100), |_| ());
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
    assert_ne!(screen.at(ON_LINE.0, ON_LINE.1), GREEN);
}

#[test]
fn urgent_window_in_closed_drawer_draws_line_in_the_urgent_color() {
    let (mut f, mail) = set_up();
    let before = render(&mut f);

    do_action(&mut f, Action::SetWindowUrgent(mail));

    let screen = render(&mut f);
    assert_eq!(screen.at(ON_LINE.0, ON_LINE.1), GREEN);
    assert_ne!(screen.at(BESIDE_LINE.0, BESIDE_LINE.1), GREEN);
    // The line runs over the full height of the output.
    assert_eq!(screen.at(ON_LINE.0, 0), GREEN);
    assert_eq!(screen.at(ON_LINE.0, 719), GREEN);
    // The line is the one element added.
    assert_eq!(screen.elements, before.elements + 1);
    // Nothing changes beside the line.
    for y in 0..720 {
        for x in 0..1277 {
            assert_eq!(before.at(x, y), screen.at(x, y), "pixel {x}, {y} changed");
        }
    }
}

#[test]
fn line_goes_away_when_the_window_is_no_longer_urgent() {
    let (mut f, mail) = set_up();
    let before = render(&mut f);

    do_action(&mut f, Action::SetWindowUrgent(mail));
    assert_eq!(render(&mut f).at(ON_LINE.0, ON_LINE.1), GREEN);

    do_action(&mut f, Action::UnsetWindowUrgent(mail));

    let screen = render(&mut f);
    assert_ne!(screen.at(ON_LINE.0, ON_LINE.1), GREEN);
    assert_eq!(screen.elements, before.elements);
    assert!(screen.pixels == before.pixels);
}

#[test]
fn line_goes_away_while_the_drawer_is_open_and_returns_when_it_closes() {
    let (mut f, mail) = set_up();
    do_action(&mut f, Action::SetWindowUrgent(mail));
    assert_eq!(render(&mut f).at(ON_LINE.0, ON_LINE.1), GREEN);

    do_action(&mut f, Action::OpenDrawer);
    assert_ne!(render(&mut f).at(ON_LINE.0, ON_LINE.1), GREEN);

    do_action(&mut f, Action::CloseDrawer);
    assert_eq!(render(&mut f).at(ON_LINE.0, ON_LINE.1), GREEN);
}
