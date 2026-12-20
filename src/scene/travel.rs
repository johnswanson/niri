//! The travel of an output's camera after a change to the workspaces that is not a workspace
//! switch: the camera does not cut to the place where it now belongs, but goes there.
//!
//! In every function, `belongs` is the place where the camera of the output belongs, which
//! follows the workspace switch, and `name_at` gives the name of the Viewpoint of each position
//! of the output, as [`path::camera`] takes it.

use std::rc::Rc;

use super::path::{self, Camera};
use super::reader::Viewpoint;
use crate::animation::Animation;

/// What the camera of an output shows at one moment.
///
/// Take it with [`view`] before a change to the workspaces that is not a workspace switch, and
/// give it to [`keep`] after the change.
#[derive(Debug)]
pub struct CameraView {
    /// The camera's place.
    place: f64,
    /// Where the camera is.
    spot: Rc<CameraSpot>,
    /// The travel of the camera that was under way.
    travel: Option<CameraTravel>,
}

/// How the camera of an output gets to the place where it belongs, after a change to the
/// workspaces that was not a workspace switch.
#[derive(Debug, Clone)]
pub enum CameraTravel {
    /// Along the camera path. The animation is the distance of the camera's place from the place
    /// where the camera belongs, and it goes to zero.
    AlongPath(Animation),
    /// Straight from a spot that the camera path no longer passes. The animation is the part of
    /// the way that is left, and it goes from one to zero.
    FromSpot {
        spot: Rc<CameraSpot>,
        left: Animation,
    },
}

impl CameraTravel {
    /// Whether the camera has arrived.
    pub fn is_done(&self) -> bool {
        match self {
            Self::AlongPath(distance) => distance.is_done(),
            Self::FromSpot { left, .. } => left.is_done(),
        }
    }
}

/// A spot where the camera of an output was, in terms that outlast a change to the workspaces:
/// the names of Viewpoints.
#[derive(Debug)]
pub enum CameraSpot {
    /// On the camera path.
    OnPath(PlaceOnPath),
    /// The part `part` of the straight way from one spot to another.
    Between {
        from: Rc<CameraSpot>,
        to: PlaceOnPath,
        part: f64,
    },
}

impl CameraSpot {
    /// Returns whether a camera at this spot shows the same picture as a camera at `other`.
    fn shows_the_same_as(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::OnPath(a), Self::OnPath(b)) => a.shows_the_same_as(b),
            (
                Self::Between { from, to, part },
                Self::Between {
                    from: other_from,
                    to: other_to,
                    part: other_part,
                },
            ) => {
                Rc::ptr_eq(from, other_from) && part == other_part && to.shows_the_same_as(other_to)
            }
            _ => false,
        }
    }

    /// Returns the camera at this spot in a Scene that has the given Viewpoints.
    fn camera(&self, viewpoints: &[Viewpoint]) -> Option<Camera> {
        match self {
            Self::OnPath(path) => path.camera(viewpoints),
            Self::Between { from, to, part } => Some(path::straight_between(
                from.camera(viewpoints)?,
                to.camera(viewpoints)?,
                *part as f32,
            )),
        }
    }
}

/// A place on the camera path of an output, with what decides what the camera shows there: the
/// Viewpoints of the positions around it.
#[derive(Debug)]
pub struct PlaceOnPath {
    /// The position at or before the place.
    position: i64,
    /// How far the place is past `position`, from 0 to 1.
    fraction: f64,
    /// The Viewpoint names of `position - 1`, `position`, `position + 1`, and `position + 2`.
    viewpoints: [Option<String>; 4],
}

impl PlaceOnPath {
    /// Returns the place `place` on the path whose positions have the Viewpoints that `name_at`
    /// gives.
    fn new<'a>(place: f64, name_at: &impl Fn(i64) -> Option<&'a str>) -> Self {
        let before = place.floor();
        let position = before as i64;
        Self {
            position,
            fraction: place - before,
            viewpoints: [-1, 0, 1, 2]
                .map(|delta| name_at(position.saturating_add(delta)).map(str::to_owned)),
        }
    }

    /// Returns whether a camera at this place shows the same picture as a camera at `other`.
    fn shows_the_same_as(&self, other: &Self) -> bool {
        // A position without a name takes a Viewpoint by its number, so two such positions
        // are known to have the same Viewpoint only when they are the same position.
        let same_viewpoint = |idx: usize| match (&self.viewpoints[idx], &other.viewpoints[idx]) {
            (Some(a), Some(b)) => a == b,
            (None, None) => self.position == other.position,
            _ => false,
        };

        if self.fraction == 0. && other.fraction == 0. {
            // At a whole place the camera is at that position's Viewpoint exactly.
            return same_viewpoint(1);
        }

        (self.fraction - other.fraction).abs() < 1e-9 && (0..4).all(same_viewpoint)
    }

    /// Returns the camera at this place in a Scene that has the given Viewpoints.
    fn camera(&self, viewpoints: &[Viewpoint]) -> Option<Camera> {
        let name_at = |position: i64| {
            let idx = usize::try_from(position - (self.position - 1)).ok()?;
            self.viewpoints.get(idx)?.as_deref()
        };
        path::camera(viewpoints, name_at, self.position as f64 + self.fraction)
    }
}

/// Returns the camera's place on the camera path.
///
/// A travel along the path moves the place. During a straight travel the camera is beside the
/// path, and the place is the one where the camera belongs.
pub fn place(travel: Option<&CameraTravel>, belongs: f64) -> f64 {
    let distance = match travel {
        Some(CameraTravel::AlongPath(distance)) => distance.value(),
        _ => 0.,
    };
    belongs + distance
}

fn spot<'a>(
    travel: Option<&CameraTravel>,
    belongs: f64,
    name_at: &impl Fn(i64) -> Option<&'a str>,
) -> CameraSpot {
    let on_path = PlaceOnPath::new(place(travel, belongs), name_at);
    match travel {
        Some(CameraTravel::FromSpot { spot, left }) => CameraSpot::Between {
            from: spot.clone(),
            to: on_path,
            part: 1. - left.value(),
        },
        _ => CameraSpot::OnPath(on_path),
    }
}

/// Returns what the camera shows now.
pub fn view<'a>(
    travel: Option<&CameraTravel>,
    belongs: f64,
    name_at: &impl Fn(i64) -> Option<&'a str>,
) -> CameraView {
    CameraView {
        place: place(travel, belongs),
        spot: Rc::new(spot(travel, belongs, name_at)),
        travel: travel.cloned(),
    }
}

/// Returns the travel with which the camera shows what it showed at `before`, and goes from
/// there to the place where it now belongs. `None` is no travel: the camera is where it belongs.
///
/// `animate` makes the animation of a travel, from the given value to zero, or `None` when the
/// camera does not animate: it then cuts.
///
/// The camera also does not travel when it would show the same picture without: the same
/// Viewpoints are around its new place as were around its old one.
pub fn keep<'a>(
    before: CameraView,
    belongs: f64,
    name_at: &impl Fn(i64) -> Option<&'a str>,
    animate: impl Fn(f64) -> Option<Animation>,
) -> Option<CameraTravel> {
    // The camera goes on as it did when that shows what it showed.
    if spot(before.travel.as_ref(), belongs, name_at).shows_the_same_as(&before.spot) {
        return before.travel;
    }

    // The camera starts from its old place where the path there still shows the same.
    // That is so unless a workspace brought its own Viewpoint there.
    let at_old_place = CameraSpot::OnPath(PlaceOnPath::new(before.place, name_at));
    if at_old_place.shows_the_same_as(&before.spot) {
        let distance = before.place - belongs;
        if distance == 0. {
            return None;
        }
        Some(CameraTravel::AlongPath(animate(distance)?))
    } else {
        Some(CameraTravel::FromSpot {
            spot: before.spot,
            left: animate(1.)?,
        })
    }
}

/// Returns the camera in a Scene that has the given Viewpoints.
///
/// There is no camera when a position around the camera has a Viewpoint name that the Scene
/// does not contain, and when the Scene has no Viewpoints.
pub fn camera<'a>(
    travel: Option<&CameraTravel>,
    viewpoints: &[Viewpoint],
    belongs: f64,
    name_at: &impl Fn(i64) -> Option<&'a str>,
) -> Option<Camera> {
    let on_path = path::camera(viewpoints, name_at, place(travel, belongs))?;

    if let Some(CameraTravel::FromSpot { spot, left }) = travel {
        // A spot from before the config changed may have a name that the Scene lacks. The
        // camera is then where it belongs.
        if let Some(from) = spot.camera(viewpoints) {
            let part = 1. - left.value();
            return Some(path::straight_between(from, on_path, part as f32));
        }
    }

    Some(on_path)
}
