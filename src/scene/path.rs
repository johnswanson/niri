//! Which Viewpoint a workspace position has, and the camera path between the Viewpoints.
//!
//! A position is the index of a workspace on its output, counted from zero. A place is a
//! position with a fraction: during a workspace switch the camera is at a place between two
//! positions.

use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::fmt;
use std::iter::zip;
use std::ops::{Add, Mul, Sub};

use glam::Vec3;
use niri_config::Config;

use super::reader::Viewpoint;

/// Where a Scene is seen from.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    pub position: Vec3,
    /// The direction in which the camera looks. It need not be a unit vector.
    pub direction: Vec3,
    /// The vertical field of view in radians.
    pub fov_y: f32,
}

impl From<&Viewpoint> for Camera {
    fn from(viewpoint: &Viewpoint) -> Self {
        Self {
            position: viewpoint.position,
            direction: viewpoint.direction,
            fov_y: viewpoint.fov_y,
        }
    }
}

/// Why a Scene has no camera for a place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CameraError {
    /// A position has a Viewpoint name that the Scene does not contain.
    UnknownViewpoint(String),
    /// The Scene has no Viewpoints.
    NoViewpoints,
}

impl fmt::Display for CameraError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownViewpoint(name) => write!(f, "the Scene has no Viewpoint named {name:?}"),
            Self::NoViewpoints => write!(f, "the Scene has no Viewpoints"),
        }
    }
}

impl std::error::Error for CameraError {}

/// Returns the name that the list of Viewpoint names gives to a position: the names in order,
/// starting again from the first one past the end of the list.
///
/// A position below zero counts backwards from the end of the list, so that the names go on in
/// the same order on both sides of position zero. Returns `None` when the list is empty.
pub fn viewpoint_for_position(names: &[String], position: i64) -> Option<&str> {
    if names.is_empty() {
        return None;
    }
    let idx = position.rem_euclid(names.len() as i64) as usize;
    Some(&names[idx])
}

/// The Viewpoint names that a config gives to the workspaces.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ViewpointNames {
    /// The names for the workspace positions of every output, in the order of the positions.
    pub list: Vec<String>,
    /// The own Viewpoints of named workspaces: the name of a workspace, and the name of the
    /// Viewpoint from which that workspace looks in place of the Viewpoint of its position.
    pub own: Vec<(String, String)>,
}

impl ViewpointNames {
    pub fn from_config(config: &Config) -> Self {
        Self {
            list: config.scene.viewpoints.clone(),
            own: config
                .workspaces
                .iter()
                .filter_map(|ws| Some((ws.name.0.clone(), ws.viewpoint.clone()?)))
                .collect(),
        }
    }

    /// Returns the name of the own Viewpoint of a workspace with the given name, if the
    /// workspace has one.
    pub fn for_workspace(&self, name: &str) -> Option<&str> {
        self.own
            .iter()
            .find(|(ws_name, _)| ws_name.eq_ignore_ascii_case(name))
            .map(|(_, viewpoint)| viewpoint.as_str())
    }

    /// Returns the first name that is not the name of one of `viewpoints`: the names of the list
    /// first, then the own names of the named workspaces.
    ///
    /// An own name counts also while no workspace has the name of its workspace.
    pub fn first_unknown(&self, viewpoints: &[Viewpoint]) -> Option<&str> {
        let own = self.own.iter().map(|(_, name)| name);
        self.list
            .iter()
            .chain(own)
            .map(String::as_str)
            .find(|name| !viewpoints.iter().any(|v| v.name == *name))
    }
}

/// Returns the camera at `place` on the camera path of an output.
///
/// `viewpoints` are the Viewpoints of the Scene. `name_at` gives the name of the Viewpoint of
/// each position of the output, and must also answer for positions that have no workspace,
/// below zero and past the last one: the path runs on through their Viewpoints, so that a
/// `place` outside the workspaces, as a gesture or a spring produces, moves the view on along
/// the path. Where `name_at` gives no name, the position takes the Viewpoint that
/// [`viewpoint_for_position`] would give it from the names of `viewpoints`, in the order of the
/// Scene file.
///
/// The path is a smooth curve through the Viewpoints of the positions in order. At a whole
/// `place` the camera is that position's Viewpoint exactly. In between, the camera position
/// follows a Catmull-Rom curve, and so do the heading and the elevation of its direction. The
/// field of view changes linearly.
pub fn camera<'a>(
    viewpoints: &[Viewpoint],
    name_at: impl Fn(i64) -> Option<&'a str>,
    place: f64,
) -> Result<Camera, CameraError> {
    if viewpoints.is_empty() {
        return Err(CameraError::NoViewpoints);
    }

    let stop = |position: i64| match name_at(position) {
        Some(name) => viewpoints
            .iter()
            .find(|v| v.name == name)
            .map(Camera::from)
            .ok_or_else(|| CameraError::UnknownViewpoint(name.to_owned())),
        None => {
            let idx = position.rem_euclid(viewpoints.len() as i64) as usize;
            Ok(Camera::from(&viewpoints[idx]))
        }
    };

    let place = if place.is_finite() { place } else { 0. };
    let before = place.floor();
    let t = (place - before) as f32;
    // The conversion saturates, and the neighbors must stay in range.
    let before = (before as i64).clamp(i64::MIN + 1, i64::MAX - 2);

    // The two positions around the place, and one more on each side, which shape the curve.
    let stops = [
        stop(before - 1)?,
        stop(before)?,
        stop(before + 1)?,
        stop(before + 2)?,
    ];
    Ok(between(stops, t))
}

/// Returns the camera at the fraction `t` of the way from one camera to another, where no
/// camera path joins the two.
///
/// At 0 the camera is `from` exactly.
pub fn straight_between(from: Camera, to: Camera, t: f32) -> Camera {
    between([from, from, to, to], t)
}

/// Returns the camera at the fraction `t` of the way from the second to the third of four
/// cameras in a row on a path.
fn between(stops: [Camera; 4], t: f32) -> Camera {
    let [_, from, to, _] = stops;
    // Also where all four are the same, as with one Viewpoint: the arithmetic below would give
    // that camera with other last digits, and so a new picture to draw at each place.
    if t == 0. || stops.iter().all(|stop| *stop == from) {
        return from;
    }

    let position = catmull_rom(stops.map(|camera| camera.position), t);

    // The direction as a heading around the vertical axis and an elevation above the level.
    // The camera has no roll, so these two angles are the whole of its turn, and a curve
    // through each of them turns the view around without tipping it over the top.
    let directions = stops.map(|camera| camera.direction.normalize_or(Vec3::NEG_Z));
    let elevation = catmull_rom(directions.map(elevation), t).clamp(-FRAC_PI_2, FRAC_PI_2);
    let heading = catmull_rom(headings(directions), t);
    let direction = Vec3::new(
        -heading.sin() * elevation.cos(),
        elevation.sin(),
        -heading.cos() * elevation.cos(),
    );

    // Between Viewpoints that are very far apart the curve passes what a float holds. The
    // camera is then at the nearer of the two.
    if !position.is_finite() {
        return if t < 0.5 { from } else { to };
    }

    Camera {
        position,
        direction,
        fov_y: from.fov_y + (to.fov_y - from.fov_y) * t,
    }
}

/// Returns the point at the fraction `t` of the way from the second to the third of four points
/// in a row on a uniform Catmull-Rom curve.
fn catmull_rom<T>(points: [T; 4], t: f32) -> T
where
    T: Copy + Add<Output = T> + Sub<Output = T> + Mul<f32, Output = T>,
{
    let [a, b, c, d] = points;
    let linear = c - a;
    let square = a * 2. - b * 5. + c * 4. - d;
    let cubic = (b - c) * 3. + d - a;
    b + (linear + (square + cubic * t) * t) * (t * 0.5)
}

/// The angle of a unit vector above the level, in radians.
fn elevation(direction: Vec3) -> f32 {
    direction.y.atan2(direction.x.hypot(direction.z))
}

/// Returns the headings of four unit vectors in a row: for each, its angle around the vertical
/// axis in radians, counted from -Z towards -X.
///
/// Each heading is within half a turn of the one before it, so that a curve through the headings
/// turns the short way around. A vector that points straight up or down has no heading of its
/// own and takes that of a neighbor.
fn headings(directions: [Vec3; 4]) -> [f32; 4] {
    let own = directions.map(|d| (d.x.hypot(d.z) > 1e-6).then(|| (-d.x).atan2(-d.z)));
    let first = own.into_iter().flatten().next().unwrap_or(0.);

    let mut headings = [first; 4];
    let mut last = first;
    let mut unwrapped = first;
    for (heading, own) in zip(&mut headings, own) {
        let own = own.unwrap_or(last);
        unwrapped += (own - last + PI).rem_euclid(TAU) - PI;
        last = own;
        *heading = unwrapped;
    }
    headings
}

#[cfg(test)]
mod tests {
    use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, FRAC_PI_6};

    use approx::assert_abs_diff_eq;

    use super::*;
    use crate::scene::example::{hall, HALL_VIEWPOINTS};
    use crate::scene::reader::read;

    fn viewpoint(name: &str, position: [f32; 3], direction: Vec3, fov_y: f32) -> Viewpoint {
        Viewpoint {
            name: name.to_owned(),
            position: position.into(),
            direction,
            fov_y,
        }
    }

    /// A level direction, turned by `angle` from -Z towards -X.
    fn level(angle: f32) -> Vec3 {
        Vec3::new(-angle.sin(), 0., -angle.cos())
    }

    /// Four Viewpoints one unit apart on the X axis. Each looks 30 degrees further to the left
    /// than the one before it and has a wider field of view.
    fn row() -> Vec<Viewpoint> {
        vec![
            viewpoint("a", [0., 0., 0.], level(0.), 0.6),
            viewpoint("b", [1., 0., 0.], level(FRAC_PI_6), 0.8),
            viewpoint("c", [2., 0., 0.], level(2. * FRAC_PI_6), 1.0),
            viewpoint("d", [3., 0., 0.], level(FRAC_PI_2), 1.2),
        ]
    }

    fn hall_viewpoints() -> Vec<Viewpoint> {
        read(&hall()).unwrap().viewpoints
    }

    fn names(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    /// The camera at `place` when the positions take their Viewpoints from the list `names`.
    fn camera_of_list(viewpoints: &[Viewpoint], names: &[String], place: f64) -> Camera {
        camera(viewpoints, |pos| viewpoint_for_position(names, pos), place).unwrap()
    }

    /// The camera at `place` when the positions take the Viewpoints in the order of the file.
    fn camera_in_file_order(viewpoints: &[Viewpoint], place: f64) -> Camera {
        camera(viewpoints, |_| None, place).unwrap()
    }

    fn assert_close(a: Camera, b: Camera, epsilon: f32) {
        assert_abs_diff_eq!(a.position.distance(b.position), 0., epsilon = epsilon);
        assert_abs_diff_eq!(a.direction.distance(b.direction), 0., epsilon = epsilon);
        assert_abs_diff_eq!(a.fov_y, b.fov_y, epsilon = epsilon);
    }

    #[test]
    fn positions_past_the_end_of_the_list_start_again() {
        let list = names(&["nave", "choir", "apse"]);
        let assigned: Vec<_> = (0..7)
            .map(|pos| viewpoint_for_position(&list, pos).unwrap())
            .collect();
        assert_eq!(
            assigned,
            ["nave", "choir", "apse", "nave", "choir", "apse", "nave"],
        );
    }

    #[test]
    fn positions_below_zero_count_back_from_the_end_of_the_list() {
        let list = names(&["nave", "choir", "apse"]);
        assert_eq!(viewpoint_for_position(&list, -1), Some("apse"));
        assert_eq!(viewpoint_for_position(&list, -3), Some("nave"));
    }

    #[test]
    fn an_empty_list_gives_no_name() {
        assert_eq!(viewpoint_for_position(&[], 0), None);
    }

    #[test]
    fn at_a_whole_position_the_camera_is_exactly_at_that_viewpoint() {
        let viewpoints = hall_viewpoints();
        // Not the order of the file.
        let list = names(&["choir", "entrance", "left-aisle", "nave"]);

        for (pos, name) in list.iter().enumerate() {
            let expected = viewpoints.iter().find(|v| v.name == *name).unwrap();
            assert_eq!(
                camera_of_list(&viewpoints, &list, pos as f64),
                Camera::from(expected),
                "position {pos}",
            );
        }
    }

    #[test]
    fn a_list_shorter_than_the_number_of_positions_repeats() {
        let viewpoints = hall_viewpoints();
        let list = names(&["nave", "apse"]);

        let nave = Camera::from(&viewpoints[1]);
        let apse = Camera::from(&viewpoints[3]);
        assert_eq!(camera_of_list(&viewpoints, &list, 2.), nave);
        assert_eq!(camera_of_list(&viewpoints, &list, 3.), apse);
        assert_eq!(camera_of_list(&viewpoints, &list, 4.), nave);
    }

    #[test]
    fn without_a_name_a_position_takes_the_viewpoints_in_the_order_of_the_file() {
        let viewpoints = hall_viewpoints();

        for pos in 0..8 {
            assert_eq!(
                camera_in_file_order(&viewpoints, pos as f64),
                Camera::from(&viewpoints[pos % 6]),
                "position {pos}",
            );
        }
    }

    #[test]
    fn halfway_between_two_positions_the_camera_is_halfway_between_their_viewpoints() {
        let camera = camera_in_file_order(&row(), 1.5);

        assert_abs_diff_eq!(camera.position.x, 1.5, epsilon = 1e-5);
        assert_abs_diff_eq!(camera.position.y, 0., epsilon = 1e-5);
        assert_abs_diff_eq!(camera.position.z, 0., epsilon = 1e-5);
        // Between 30 and 60 degrees.
        assert_abs_diff_eq!(
            camera.direction.distance(level(FRAC_PI_4)),
            0.,
            epsilon = 1e-5
        );
        assert_abs_diff_eq!(camera.fov_y, 0.9, epsilon = 1e-5);
    }

    #[test]
    fn between_two_positions_the_camera_moves_from_one_viewpoint_towards_the_other() {
        let viewpoints = row();

        let mut last_x = 1.;
        let mut last_angle = FRAC_PI_6;
        for step in 1..10 {
            let camera = camera_in_file_order(&viewpoints, 1. + f64::from(step) / 10.);

            let x = camera.position.x;
            assert!(last_x < x && x < 2., "step {step}: x = {x}");
            last_x = x;

            let angle = level(0.).angle_between(camera.direction);
            assert!(
                last_angle < angle && angle < 2. * FRAC_PI_6,
                "step {step}: angle = {angle}",
            );
            last_angle = angle;
        }
    }

    #[test]
    fn the_direction_of_the_camera_is_a_unit_vector() {
        let viewpoints = hall_viewpoints();
        for step in -20..100 {
            let camera = camera_in_file_order(&viewpoints, f64::from(step) / 10.);
            assert_abs_diff_eq!(camera.direction.length(), 1., epsilon = 1e-5);
        }
    }

    /// How far apart two cameras may be when their places are `delta` apart: no part of the
    /// hall's path moves the camera faster than 60 units, or turns it faster than 6 radians,
    /// per position.
    fn assert_no_jump(a: Camera, b: Camera, delta: f32, place: f64) {
        let moved = a.position.distance(b.position);
        assert!(moved < 60. * delta, "at {place}: moved {moved}");
        let turned = a.direction.angle_between(b.direction);
        assert!(turned < 6. * delta, "at {place}: turned {turned}");
    }

    #[test]
    fn the_camera_does_not_jump_anywhere_on_the_path() {
        let viewpoints = hall_viewpoints();

        // From two positions before the first workspace to two past the sixth, in steps that
        // land on every whole position.
        let delta = 1. / 64.;
        let mut last = camera_in_file_order(&viewpoints, -2.);
        for step in 1..=(9 * 64) {
            let place = -2. + f64::from(step) * delta;
            let camera = camera_in_file_order(&viewpoints, place);
            assert_no_jump(last, camera, delta as f32, place);
            last = camera;
        }
    }

    #[test]
    fn the_path_is_smooth_across_a_viewpoint() {
        let viewpoints = hall_viewpoints();

        // The speed just before a Viewpoint and the speed just after it are the same, for the
        // position and for the direction.
        let h = 1e-3;
        for pos in 0..6 {
            let place = f64::from(pos);
            let before = camera_in_file_order(&viewpoints, place - h);
            let at = camera_in_file_order(&viewpoints, place);
            let after = camera_in_file_order(&viewpoints, place + h);

            let h = h as f32;
            let arriving = (at.position - before.position) / h;
            let leaving = (after.position - at.position) / h;
            assert!(
                arriving.distance(leaving) < 0.03 * arriving.length().max(1.),
                "position {pos}: the camera arrives at {arriving} and leaves at {leaving}",
            );

            let arriving = (at.direction - before.direction) / h;
            let leaving = (after.direction - at.direction) / h;
            assert!(
                arriving.distance(leaving) < 0.05,
                "position {pos}: the direction arrives at {arriving} and leaves at {leaving}",
            );
        }
    }

    #[test]
    fn a_place_outside_the_workspaces_moves_the_view_on_along_the_path() {
        let viewpoints = row();
        let list = names(&["b", "c"]);
        let (b, c) = (Camera::from(&viewpoints[1]), Camera::from(&viewpoints[2]));

        // Two workspaces, at positions 0 and 1. Before position 0 the view is on its way from
        // the Viewpoint that the list gives to position -1.
        let before_first = camera_of_list(&viewpoints, &list, -0.25);
        assert!(b.position.x < before_first.position.x && before_first.position.x < c.position.x);
        assert_eq!(camera_of_list(&viewpoints, &list, -1.), c);

        // Past position 1 it is on its way to the Viewpoint of position 2.
        let past_last = camera_of_list(&viewpoints, &list, 1.25);
        assert!(b.position.x < past_last.position.x && past_last.position.x < c.position.x);
        assert_eq!(camera_of_list(&viewpoints, &list, 2.), b);
    }

    #[test]
    fn with_one_viewpoint_the_camera_does_not_move() {
        let viewpoints = row();
        let list = names(&["c"]);
        let c = Camera::from(&viewpoints[2]);

        for place in [-0.3, 0., 0.5, 1.7, 12.01] {
            assert_close(camera_of_list(&viewpoints, &list, place), c, 1e-6);
        }
    }

    #[test]
    fn with_one_viewpoint_the_camera_is_the_same_at_every_place() {
        // Values that arithmetic does not give back exactly.
        let direction = Vec3::new(0.3, -0.2, 0.7).normalize();
        let viewpoints = [viewpoint("a", [0.1, 0.7, -1.3], direction, 0.9)];
        let a = Camera::from(&viewpoints[0]);

        for place in [-0.3, 0.1, 0.5, 0.9, 1.7, 12.01] {
            assert_eq!(camera_in_file_order(&viewpoints, place), a, "at {place}");
        }
    }

    #[test]
    fn viewpoints_that_are_very_far_apart_give_a_camera_of_finite_numbers() {
        let far = 3e38;
        let viewpoints = [
            viewpoint("a", [-far, 0., 0.], Vec3::NEG_Z, 1.),
            viewpoint("b", [far, far, 0.], Vec3::NEG_Z, 1.),
        ];

        for place in [0.1, 0.5, 0.9, 1.5] {
            let camera = camera_in_file_order(&viewpoints, place);
            assert!(camera.position.is_finite(), "at {place}: {camera:?}");
            assert!(camera.direction.is_finite(), "at {place}: {camera:?}");
        }
    }

    #[test]
    fn the_view_turns_around_without_tipping_up_or_down() {
        // Two Viewpoints that look slightly up, in nearly opposite directions. The shortest turn
        // from one to the other goes over the top.
        let up = 0.1_f32;
        let looking = |yaw: f32| Vec3::new(-yaw.sin() * up.cos(), up.sin(), -yaw.cos() * up.cos());
        let viewpoints = vec![
            viewpoint("there", [0., 0., 0.], looking(0.), 1.),
            viewpoint("back", [0., 0., 0.], looking(3.), 1.),
        ];

        for step in 1..10 {
            let camera = camera_in_file_order(&viewpoints, f64::from(step) / 10.);
            assert_abs_diff_eq!(camera.direction.length(), 1., epsilon = 1e-5);
            assert_abs_diff_eq!(camera.direction.y, up.sin(), epsilon = 1e-5);
        }
    }

    #[test]
    fn the_view_turns_the_short_way_around() {
        // The headings are 0.28 radians apart, on either side of the direction +Z.
        let viewpoints = vec![
            viewpoint("left", [0., 0., 0.], level(3.), 1.),
            viewpoint("right", [0., 0., 0.], level(-3.), 1.),
        ];

        let halfway = camera_in_file_order(&viewpoints, 0.5).direction;
        assert_abs_diff_eq!(halfway.distance(Vec3::Z), 0., epsilon = 1e-5);
        let halfway_back = camera_in_file_order(&viewpoints, 1.5).direction;
        assert_abs_diff_eq!(halfway_back.distance(Vec3::Z), 0., epsilon = 1e-5);
    }

    #[test]
    fn the_view_turns_level_between_opposite_directions() {
        let viewpoints = vec![
            viewpoint("north", [0., 0., 0.], Vec3::NEG_Z, 1.),
            viewpoint("south", [0., 0., 0.], Vec3::Z, 1.),
        ];

        for step in 1..10 {
            let camera = camera_in_file_order(&viewpoints, f64::from(step) / 10.);
            assert_abs_diff_eq!(camera.direction.length(), 1., epsilon = 1e-5);
            assert_abs_diff_eq!(camera.direction.y, 0., epsilon = 1e-5);
        }
    }

    #[test]
    fn a_viewpoint_that_looks_straight_up_is_reached_without_a_spin() {
        let viewpoints = vec![
            viewpoint("ahead", [0., 0., 0.], level(1.), 1.),
            viewpoint("up", [0., 0., 0.], Vec3::Y, 1.),
        ];

        // The view tilts up and keeps its heading.
        let mut last_y = 0.;
        for step in 1..10 {
            let direction = camera_in_file_order(&viewpoints, f64::from(step) / 10.).direction;
            assert!(
                last_y < direction.y && direction.y < 1.,
                "step {step}: {direction}"
            );
            last_y = direction.y;

            let heading = Vec3::new(direction.x, 0., direction.z).normalize();
            assert_abs_diff_eq!(heading.distance(level(1.)), 0., epsilon = 1e-4);
        }
    }

    #[test]
    fn a_name_that_the_scene_does_not_contain_gives_no_camera() {
        let viewpoints = hall_viewpoints();
        let list = names(&["nave", "crypt"]);

        assert_eq!(
            camera(&viewpoints, |pos| viewpoint_for_position(&list, pos), 0.),
            Err(CameraError::UnknownViewpoint("crypt".to_owned())),
        );
    }

    #[test]
    fn first_unknown_is_the_first_name_that_the_scene_does_not_contain() {
        let viewpoints = hall_viewpoints();
        let list = |list: &[&str]| ViewpointNames {
            list: names(list),
            own: Vec::new(),
        };

        assert_eq!(list(&HALL_VIEWPOINTS).first_unknown(&viewpoints), None);
        assert_eq!(list(&[]).first_unknown(&viewpoints), None);
        assert_eq!(
            list(&["nave", "crypt", "tower"]).first_unknown(&viewpoints),
            Some("crypt"),
        );
        // Names are compared exactly.
        assert_eq!(list(&["Nave"]).first_unknown(&viewpoints), Some("Nave"));

        // The own names come after the list.
        let mut with_own = list(&["nave"]);
        with_own.own = vec![("mail".to_owned(), "tower".to_owned())];
        assert_eq!(with_own.first_unknown(&viewpoints), Some("tower"));
    }

    #[test]
    fn a_place_that_is_not_a_number_gives_the_first_position() {
        let viewpoints = hall_viewpoints();
        let first = Camera::from(&viewpoints[0]);

        assert_eq!(camera_in_file_order(&viewpoints, f64::NAN), first);
        assert_eq!(camera_in_file_order(&viewpoints, f64::INFINITY), first);
    }

    #[test]
    fn the_straight_way_between_two_cameras_starts_at_one_and_ends_at_the_other() {
        let viewpoints = row();
        let from = Camera::from(&viewpoints[0]);
        let to = Camera::from(&viewpoints[3]);

        assert_eq!(straight_between(from, to, 0.), from);

        // Half way it is in the middle, and looks 45 degrees to the left.
        let middle = straight_between(from, to, 0.5);
        assert_abs_diff_eq!(middle.position.x, 1.5, epsilon = 1e-5);
        assert_abs_diff_eq!(middle.direction.x, level(FRAC_PI_4).x, epsilon = 1e-5);
        assert_abs_diff_eq!(middle.direction.z, level(FRAC_PI_4).z, epsilon = 1e-5);
        assert_abs_diff_eq!(middle.fov_y, 0.9, epsilon = 1e-5);

        let end = straight_between(from, to, 1.);
        assert_abs_diff_eq!(end.position.x, to.position.x, epsilon = 1e-5);
        assert_abs_diff_eq!(end.direction.x, to.direction.x, epsilon = 1e-5);
        assert_abs_diff_eq!(end.fov_y, to.fov_y, epsilon = 1e-5);
    }
}
