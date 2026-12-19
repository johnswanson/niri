use std::pin::pin;
use std::task::Poll;

use async_channel::Receiver;
use futures_util::poll;
use niri_config::Action;
use niri_ipc::{Event, Request, Response};
use smithay::backend::input::InputTime;

use super::*;
use crate::ipc::server::{self, event_stream};

// Sets up a fixture with one output and one focused window.
fn set_up() -> Fixture {
    let mut f = Fixture::new();
    f.add_output(1, (1920, 1080));

    let id = f.add_client();
    let window = f.client(id).create_window();
    let surface = window.surface.clone();
    window.commit();
    f.roundtrip(id);

    let window = f.client(id).window(&surface);
    window.attach_new_buffer();
    window.set_size(100, 100);
    window.ack_last_and_commit();
    f.double_roundtrip(id);

    f
}

fn do_action(f: &mut Fixture, action: Action) {
    f.niri_state().do_action(action, false, InputTime::now());
    f.niri_state().refresh_and_flush_clients();
}

// Sends a request the way an IPC client does, and returns the response.
fn request(f: &mut Fixture, request: Request) -> Response {
    let mut reply = pin!(server::request(f.niri_state(), request));
    let reply = async_io::block_on(async {
        if let Poll::Ready(reply) = poll!(&mut reply) {
            return reply;
        }

        // The request waits for the event loop, as an action does.
        f.state.server.dispatch();
        reply.await
    });
    reply.unwrap()
}

fn windows(f: &mut Fixture) -> Vec<niri_ipc::Window> {
    let Response::Windows(windows) = request(f, Request::Windows) else {
        panic!("unexpected response");
    };
    windows
}

// Returns the events that the stream received since the last call.
fn drain(events: &Receiver<Event>) -> Vec<Event> {
    std::iter::from_fn(|| events.try_recv().ok()).collect()
}

#[test]
fn window_reports_whether_it_is_in_the_drawer() {
    let mut f = set_up();
    let events = event_stream(f.niri_state());

    let windows_before = windows(&mut f);
    assert_eq!(windows_before.len(), 1);
    assert!(!windows_before[0].is_in_drawer);
    assert!(windows_before[0].workspace_id.is_some());
    drain(&events);

    do_action(&mut f, Action::MoveWindowToDrawer);

    let windows_in = windows(&mut f);
    assert_eq!(windows_in.len(), 1);
    assert!(windows_in[0].is_in_drawer);
    assert_eq!(windows_in[0].workspace_id, None);

    let changed: Vec<_> = drain(&events)
        .into_iter()
        .filter_map(|event| match event {
            Event::WindowOpenedOrChanged { window } => Some(window.is_in_drawer),
            _ => None,
        })
        .collect();
    assert_eq!(changed, [true]);

    do_action(&mut f, Action::MoveWindowOutOfDrawer);

    let windows_out = windows(&mut f);
    assert!(!windows_out[0].is_in_drawer);
    assert!(windows_out[0].workspace_id.is_some());

    let changed: Vec<_> = drain(&events)
        .into_iter()
        .filter_map(|event| match event {
            Event::WindowOpenedOrChanged { window } => Some(window.is_in_drawer),
            _ => None,
        })
        .collect();
    assert_eq!(changed, [false]);
}

fn is_drawer_open(f: &mut Fixture) -> bool {
    let Response::DrawerState(drawer) = request(f, Request::DrawerState) else {
        panic!("unexpected response");
    };
    drawer.is_open
}

fn drawer_events(events: &Receiver<Event>) -> Vec<bool> {
    drain(events)
        .into_iter()
        .filter_map(|event| match event {
            Event::DrawerOpenedOrClosed { is_open } => Some(is_open),
            _ => None,
        })
        .collect()
}

#[test]
fn drawer_state_request_returns_whether_the_drawer_is_open() {
    let mut f = set_up();
    assert!(!is_drawer_open(&mut f));

    do_action(&mut f, Action::OpenDrawer);
    assert!(is_drawer_open(&mut f));

    do_action(&mut f, Action::CloseDrawer);
    assert!(!is_drawer_open(&mut f));
}

#[test]
fn event_stream_reports_the_drawer_opening_and_closing() {
    let mut f = set_up();

    // A new stream starts with the current state.
    let events = event_stream(f.niri_state());
    assert_eq!(drawer_events(&events), [false]);

    do_action(&mut f, Action::ToggleDrawer);
    assert_eq!(drawer_events(&events), [true]);

    // Opening an open Drawer changes nothing.
    do_action(&mut f, Action::OpenDrawer);
    assert_eq!(drawer_events(&events), [] as [bool; 0]);

    let late_events = event_stream(f.niri_state());
    assert_eq!(drawer_events(&late_events), [true]);

    do_action(&mut f, Action::ToggleDrawer);
    assert_eq!(drawer_events(&events), [false]);
    assert_eq!(drawer_events(&late_events), [false]);
}

fn ipc_action(f: &mut Fixture, action: niri_ipc::Action) {
    let response = request(f, Request::Action(action));
    assert!(matches!(response, Response::Handled));
    f.niri_state().refresh_and_flush_clients();
}

#[test]
fn drawer_actions_run_through_the_ipc_action_request() {
    let mut f = set_up();
    let id = windows(&mut f)[0].id;

    ipc_action(&mut f, niri_ipc::Action::OpenDrawer {});
    assert!(is_drawer_open(&mut f));

    ipc_action(&mut f, niri_ipc::Action::CloseDrawer {});
    assert!(!is_drawer_open(&mut f));

    ipc_action(&mut f, niri_ipc::Action::ToggleDrawer {});
    assert!(is_drawer_open(&mut f));

    ipc_action(&mut f, niri_ipc::Action::MoveWindowToDrawer { id: None });
    assert!(windows(&mut f)[0].is_in_drawer);

    ipc_action(&mut f, niri_ipc::Action::MoveWindowOutOfDrawer { id: None });
    assert!(!windows(&mut f)[0].is_in_drawer);

    ipc_action(
        &mut f,
        niri_ipc::Action::MoveWindowToDrawer { id: Some(id) },
    );
    assert!(windows(&mut f)[0].is_in_drawer);

    ipc_action(
        &mut f,
        niri_ipc::Action::MoveWindowOutOfDrawer { id: Some(id) },
    );
    assert!(!windows(&mut f)[0].is_in_drawer);
}

#[test]
fn focus_urgent_window_runs_through_the_ipc_action_request() {
    let mut f = set_up();
    let id = windows(&mut f)[0].id;

    ipc_action(&mut f, niri_ipc::Action::MoveWindowToDrawer { id: None });
    ipc_action(&mut f, niri_ipc::Action::SetWindowUrgent { id });
    let window = &windows(&mut f)[0];
    assert!(window.is_urgent);
    assert!(!window.is_focused);
    assert!(!is_drawer_open(&mut f));

    ipc_action(&mut f, niri_ipc::Action::FocusUrgentWindow {});
    let window = &windows(&mut f)[0];
    assert!(window.is_focused);
    assert!(!window.is_urgent);
    assert!(is_drawer_open(&mut f));
}
