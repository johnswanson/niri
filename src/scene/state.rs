//! The Scene that niri shows: the one on screen, the load of the one that the config names, the
//! fade-in, and what keeps a Scene off the screen.

use std::path::PathBuf;
use std::rc::Rc;

use calloop::channel::Channel;
use niri_config::Config;
use smithay::backend::renderer::element::utils::CropRenderElement;
use smithay::backend::renderer::gles::GlesRenderer;
use smithay::utils::{Logical, Physical, Rectangle, Scale, Size};

use super::check::{self, Problem};
use super::loader::{Loaded, Loader, Request};
use super::path::{Camera, ViewpointNames};
use super::reader::{self, Viewpoint};
use super::render::{self, Fog, LoadedScene, SceneTarget, View};
use crate::animation::Animation;
use crate::render_helpers::primary_gpu_texture::PrimaryGpuTextureRenderElement;

/// The Scene that every output shows behind its workspaces, with what niri keeps to load it and
/// to bring it on screen.
pub struct State {
    /// The Scene on screen, if the config names one and it could be loaded.
    scene: Option<Rc<LoadedScene>>,
    /// Loads the Scene file that the config names.
    loader: Loader,
    /// The fade-in of `scene` over the Positional backgrounds, from 0 to 1.
    fade: Option<Animation>,
    /// Whether there has been a Scene since niri started. Until then no frame does anything for
    /// the Scene.
    was_shown: bool,
    /// The file that `scene` was read from. Empty for a Scene that was not read from a file.
    path: PathBuf,
    /// What keeps the Scene that the config names off the screen, if anything does: its file
    /// failed to load, it cannot be uploaded to the GPU, or the config names a Viewpoint that it
    /// does not contain.
    problem: Option<Problem>,
}

/// What an output draws for the Scene in one frame.
pub struct Frame {
    /// The Scene as the output sees it, which goes behind all workspaces. `None` when there is
    /// no Scene, and when it cannot be drawn.
    pub scene: Option<PrimaryGpuTextureRenderElement>,
    /// Whether the workspaces draw their backgrounds: there is no Scene, or the Scene fades in
    /// and is translucent.
    pub draw_backgrounds: bool,
    /// The opacity of the tint that marks the bounds of each workspace over the Scene in the
    /// overview. The tint fades in with the Scene.
    pub tint: f32,
    /// Whether the Scene fades in. The workspace backgrounds would then hide the Scene below
    /// them, so each workspace also gets the part of the Scene behind it, above its background.
    fades_in: bool,
    /// The opacity of that part: the one that makes the tint, the part, and the background
    /// together a mix of the background and the tinted Scene in the proportion of the fade.
    cut_alpha: f32,
}

impl Frame {
    /// A frame without a Scene.
    pub fn without_scene() -> Self {
        Self {
            scene: None,
            draw_backgrounds: true,
            tint: 0.,
            fades_in: false,
            cut_alpha: 0.,
        }
    }

    /// Returns the part of the Scene behind the workspace with the geometry `geo`, to draw above
    /// the background of the workspace. Returns `None` unless the Scene fades in.
    pub fn scene_cut_to(
        &self,
        geo: Rectangle<f64, Logical>,
        scale: Scale<f64>,
    ) -> Option<CropRenderElement<PrimaryGpuTextureRenderElement>> {
        if !self.fades_in {
            return None;
        }
        let geo = geo.to_physical_precise_round(scale);
        let mut scene = self.scene.as_ref()?.clone();
        scene.0 = scene.0.with_alpha(self.cut_alpha);
        CropRenderElement::from_element(scene, scale, geo)
    }
}

impl State {
    /// Returns the state without a Scene, and the channel on which the loads deliver their
    /// results: give each one to [`State::loaded`].
    pub fn new() -> (Self, Channel<Loaded>) {
        let (loader, loads) = Loader::new();
        let state = Self {
            scene: None,
            loader,
            fade: None,
            was_shown: false,
            path: PathBuf::new(),
            problem: None,
        };
        (state, loads)
    }

    /// Asks for the Scene that `config` names. Returns whether the Scene on screen changed.
    ///
    /// A Scene file that was not loaded yet loads in the background, and the Scene on screen
    /// stays until [`State::loaded`] replaces it. Only the path of the file and the time of its
    /// last modification decide whether it is loaded: no other setting of the `scene` block
    /// makes niri read the file again.
    pub fn request(&mut self, config: &Config) -> bool {
        let path = config.scene.file.as_ref().map(|path| path.0.as_path());
        match self.loader.request(path) {
            Request::Unchanged => false,
            Request::Started => {
                // The problem of a Scene on screen stays with it until the new file is ready.
                if self.scene.is_none() {
                    self.problem = None;
                }
                false
            }
            Request::NoFile => {
                self.problem = None;
                self.fade = None;
                self.scene.take().is_some()
            }
        }
    }

    /// Shows a Scene that the loader has read, or returns to the Positional backgrounds when the
    /// file could not be read. `fade_in` makes the animation of a fade-in, from 0 to 1.
    ///
    /// Returns whether the result was the one of the file that the config names. If so, ask for
    /// [`State::viewpoint_names`] again.
    pub fn loaded(&mut self, loaded: Loaded, fade_in: impl FnOnce() -> Animation) -> bool {
        let Some((path, result)) = self.loader.finish(loaded) else {
            return false;
        };
        self.problem = None;

        match result {
            Ok(scene) => {
                // The Scene is shown, so this is no problem of the kind that `problem` holds.
                for problem in check::unused_compressed_pictures(&path, &scene) {
                    warn!("{problem}");
                }

                // A Scene that replaces another one appears at once. A fade-in that is running
                // goes on with the new Scene.
                if self.scene.is_none() {
                    let anim = fade_in();
                    self.fade = (!anim.is_done()).then_some(anim);
                }
                self.scene = Some(Rc::new(LoadedScene::new(scene)));
                self.was_shown = true;
                self.path = path;
            }
            Err(err) => {
                self.fade = None;
                self.scene = None;
                self.set_problem(Problem::CannotBeLoaded {
                    path,
                    error: format!("{err:#}"),
                });
            }
        }
        true
    }

    /// Shows a Scene that was not read from a file. It counts as read from the file of the Scene
    /// whose place it takes.
    ///
    /// Returns what [`State::viewpoint_names`] returns for the Scene.
    pub fn show(&mut self, scene: reader::Scene, config: &Config) -> Option<ViewpointNames> {
        self.scene = Some(Rc::new(LoadedScene::new(scene)));
        self.was_shown = true;
        self.problem = None;
        self.viewpoint_names(config)
    }

    /// Returns the Viewpoint names of `config` for the Scene on screen, which the layout needs
    /// to place the cameras. Decides whether one of them, which the Scene does not contain,
    /// keeps the Scene off the screen.
    ///
    /// Returns `None` when no Scene is drawn, so that the layout keeps no cameras.
    pub fn viewpoint_names(&mut self, config: &Config) -> Option<ViewpointNames> {
        let scene = self.scene.as_ref()?;
        if matches!(self.problem, Some(Problem::CannotBeDrawn { .. })) {
            return None;
        }

        let names = ViewpointNames::from_config(config);
        let unknown = check::unknown_viewpoints(&self.path, scene.viewpoints(), &names);
        match unknown.into_iter().next() {
            Some(problem) => {
                self.set_problem(problem);
                None
            }
            None => {
                self.problem = None;
                Some(names)
            }
        }
    }

    /// Records what keeps the Scene off the screen, and logs it once.
    fn set_problem(&mut self, problem: Problem) {
        if self.problem.as_ref() != Some(&problem) {
            warn!("{problem}");
        }
        self.problem = Some(problem);
    }

    /// Finds out whether a frame tried to draw the Scene and could not upload it to the GPU.
    /// Call this after every frame.
    ///
    /// Returns whether that is so and is new. The Scene is then off the screen: the layout needs
    /// no Viewpoint names, and [`State::problem_to_show`] has the notice.
    pub fn find_draw_problem(&mut self) -> bool {
        if self.problem.is_some() {
            return false;
        }
        if !self.scene.as_ref().is_some_and(|s| s.failed_to_upload()) {
            return false;
        }

        let path = self.path.clone();
        self.set_problem(Problem::CannotBeDrawn { path });
        true
    }

    /// Returns what keeps the Scene that the config names off the screen, if anything does, for
    /// the notice.
    ///
    /// Returns nothing while the file is being read: ask again after [`State::loaded`].
    pub fn problem_to_show(&self) -> Option<&Problem> {
        if self.loader.awaits_result() {
            return None;
        }
        self.problem.as_ref()
    }

    /// Whether the file that the config names is still being read, so that the Scene on screen
    /// is not yet the one of that file.
    pub fn awaits_file(&self) -> bool {
        self.loader.awaits_result()
    }

    /// Whether a Scene file is being read in the background.
    #[cfg(test)]
    pub fn is_loading(&self) -> bool {
        self.loader.is_loading()
    }

    /// Whether there is a Scene, drawn or not.
    pub fn has_scene(&self) -> bool {
        self.scene.is_some()
    }

    /// The Scene, drawn or not.
    #[cfg(test)]
    pub fn scene(&self) -> Option<Rc<LoadedScene>> {
        self.scene.clone()
    }

    /// Takes the Scene away and puts `scene` in its place, without any of what follows from a
    /// change of the Scene.
    #[cfg(test)]
    pub fn swap_scene(&mut self, scene: Option<Rc<LoadedScene>>) -> Option<Rc<LoadedScene>> {
        std::mem::replace(&mut self.scene, scene)
    }

    /// Whether the Scene fades in, so that the outputs need frames.
    pub fn is_fading_in(&self) -> bool {
        self.fade.is_some()
    }

    pub fn advance_animations(&mut self) {
        if self.fade.as_ref().is_some_and(|fade| fade.is_done()) {
            self.fade = None;
        }
    }

    /// Returns the opacity of the Scene, which is below 1 while the Scene fades in.
    fn alpha(&self) -> f32 {
        self.fade
            .as_ref()
            .map_or(1., |fade| fade.clamped_value().clamp(0., 1.) as f32)
    }

    /// Returns what an output draws for the Scene in this frame, and draws the Scene as the
    /// output sees it.
    ///
    /// `target` is the output's own. `camera` gives the output's camera among the Viewpoints of
    /// the Scene. `tint` is the opacity that the layout gives the tint of each workspace over a
    /// Scene. `size` is the size of the output in physical pixels, `scale` is the output's
    /// scale. `config` gives the dimming and the fog.
    pub fn frame(
        &self,
        renderer: &mut GlesRenderer,
        target: &SceneTarget,
        camera: impl FnOnce(&[Viewpoint]) -> Option<Camera>,
        tint: f32,
        size: Size<i32, Physical>,
        scale: Scale<f64>,
        config: &niri_config::Scene,
    ) -> Frame {
        let Some(scene) = self.render(renderer, target, camera, size, scale, config) else {
            return Frame::without_scene();
        };

        let alpha = self.alpha();
        let full_tint = tint;
        let tint = full_tint * alpha;
        Frame {
            scene: Some(scene),
            draw_backgrounds: self.fade.is_some(),
            tint,
            fades_in: self.fade.is_some(),
            cut_alpha: (1. - full_tint) * alpha / (1. - tint),
        }
    }

    /// Returns the Scene as the output sees it, if there is a Scene and it can be drawn.
    ///
    /// The Scene is translucent while it fades in.
    fn render(
        &self,
        renderer: &mut GlesRenderer,
        target: &SceneTarget,
        camera: impl FnOnce(&[Viewpoint]) -> Option<Camera>,
        size: Size<i32, Physical>,
        scale: Scale<f64>,
        config: &niri_config::Scene,
    ) -> Option<PrimaryGpuTextureRenderElement> {
        let Some(scene) = &self.scene else {
            // The GL objects of a Scene that the config no longer names.
            if self.was_shown {
                render::free_dropped(renderer);
            }
            return None;
        };

        if self.problem.is_some() {
            return None;
        }

        let view = View {
            camera: camera(scene.viewpoints())?,
            dimming: config.dimming.0 as f32,
            fog: Fog::from_config(&config.fog),
            alpha: self.alpha(),
        };
        target.render(renderer, scene, view, size, scale)
    }
}
