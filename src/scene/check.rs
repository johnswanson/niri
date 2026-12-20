//! What can be wrong with the Scene that a config names: what `niri validate` warns of, and what
//! niri logs and raises its notice for. Uses no GL.

use std::fmt;
use std::path::{Path, PathBuf};

use niri_config::Config;

use super::memory::{self, Memory};
use super::path::ViewpointNames;
use super::reader::{Fallback, Scene, Texture, Viewpoint};

/// Something about the Scene of a config that its user should know.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// The Scene file cannot be loaded, so niri shows no Scene.
    CannotBeLoaded { path: PathBuf, error: String },
    /// The Scene was loaded and cannot be uploaded to the GPU, so niri shows no Scene. This is
    /// known only to a running niri.
    CannotBeDrawn { path: PathBuf },
    /// The config names a Viewpoint that the Scene file does not contain, so niri shows no
    /// Scene.
    UnknownViewpoint {
        path: PathBuf,
        name: String,
        /// The named workspace that names the Viewpoint as its own, or `None` for a name in the
        /// list of the `scene` block.
        workspace: Option<String>,
        /// The names of the Viewpoints that the file does contain, in its order.
        known: Vec<String>,
    },
    /// A texture of the Scene names a KTX2 file that niri cannot use, and a PNG or JPEG picture
    /// beside it, from which niri draws it. niri shows such a Scene, which takes more memory
    /// than its author meant.
    UnusedCompressedPicture {
        path: PathBuf,
        /// The index of the texture in the file.
        texture: usize,
        /// Why niri cannot use the KTX2 file, starting with the name of its image.
        reason: String,
    },
    /// Compressed textures of the Scene lack some of their mip levels, which niri cannot make,
    /// so they flicker where they are drawn small. niri shows such a Scene.
    MissingMipLevels {
        path: PathBuf,
        /// How many textures lack levels.
        textures: usize,
    },
    /// The Scene takes more memory than the limit that the config sets.
    OverMemoryLimit {
        path: PathBuf,
        memory: Memory,
        limit_mib: u32,
    },
}

/// Reads the Scene file that `config` names, as niri does when it loads the config, and returns
/// what is wrong with it. Returns nothing when the config names no Scene file.
pub fn check(config: &Config) -> Vec<Problem> {
    let Some(path) = &config.scene.file else {
        return Vec::new();
    };
    let path = &path.0;

    let scene = match super::read_file(path) {
        Ok(scene) => scene,
        Err(err) => {
            return vec![Problem::CannotBeLoaded {
                path: path.clone(),
                error: format!("{err:#}"),
            }];
        }
    };

    let names = ViewpointNames::from_config(config);
    let mut problems = unknown_viewpoints(path, &scene.viewpoints, &names);

    problems.extend(unused_compressed_pictures(path, &scene));

    let has_all_levels = |texture: &&Texture| {
        let (width, height) = (texture.width, texture.height);
        texture.data.has_all_mip_levels(width, height)
    };
    let textures = scene.textures.iter().filter(|t| !has_all_levels(t)).count();
    if textures > 0 {
        problems.push(Problem::MissingMipLevels {
            path: path.clone(),
            textures,
        });
    }

    let memory = memory::estimate(&scene);
    if memory.total() > config.scene.memory_limit_bytes() {
        problems.push(Problem::OverMemoryLimit {
            path: path.clone(),
            memory,
            limit_mib: config.scene.memory_limit_mib,
        });
    }

    problems
}

/// Returns a [`Problem::UnusedCompressedPicture`] for each texture of `scene`, the Scene of the
/// file at `path`, that niri draws from its PNG or JPEG picture because it cannot use the KTX2
/// file that the texture also names.
pub fn unused_compressed_pictures(path: &Path, scene: &Scene) -> Vec<Problem> {
    let problem = |fallback: &Fallback| Problem::UnusedCompressedPicture {
        path: path.to_owned(),
        texture: fallback.texture,
        reason: fallback.reason.clone(),
    };
    scene.fallbacks.iter().map(problem).collect()
}

/// Returns a [`Problem::UnknownViewpoint`] for each of `names` that is not the name of one of
/// `viewpoints`, the Viewpoints of the Scene file at `path`: the names of the list first, then
/// the own names of the named workspaces. A name that the list holds several times is returned
/// once.
///
/// An own name counts also while no workspace has the name of its workspace.
pub fn unknown_viewpoints(
    path: &Path,
    viewpoints: &[Viewpoint],
    names: &ViewpointNames,
) -> Vec<Problem> {
    let mut problems = Vec::new();

    let known: Vec<&str> = viewpoints.iter().map(|v| v.name.as_str()).collect();
    let mut unknown = |name: &String, workspace: Option<&String>| {
        if known.contains(&name.as_str()) {
            return;
        }
        let problem = Problem::UnknownViewpoint {
            path: path.to_owned(),
            name: name.clone(),
            workspace: workspace.cloned(),
            known: known.iter().map(|name| name.to_string()).collect(),
        };
        if !problems.contains(&problem) {
            problems.push(problem);
        }
    };
    for name in &names.list {
        unknown(name, None);
    }
    for (workspace, name) in &names.own {
        unknown(name, Some(workspace));
    }

    problems
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CannotBeLoaded { path, error } => {
                write!(f, "Scene {path:?} cannot be loaded: {error}")
            }
            Self::CannotBeDrawn { path } => {
                write!(f, "Scene {path:?} cannot be uploaded to the GPU")
            }
            Self::UnknownViewpoint {
                path,
                name,
                workspace,
                known,
            } => {
                write!(
                    f,
                    "Scene {path:?} has no Viewpoint named {name:?}, which the "
                )?;
                match workspace {
                    Some(workspace) => write!(f, "workspace {workspace:?} names")?,
                    None => write!(f, "scene section lists")?,
                }
                let known = known.join(", ");
                write!(
                    f,
                    ", so niri shows no Scene; the Viewpoints of the file are: {known}"
                )
            }
            Self::UnusedCompressedPicture {
                path,
                texture,
                reason,
            } => {
                write!(
                    f,
                    "Scene {path:?} draws texture {texture} from its PNG or JPEG picture, which \
                     is not compressed and takes more memory, because niri cannot use the KTX2 \
                     file that the texture also names: {reason}"
                )
            }
            Self::MissingMipLevels { path, textures } => {
                write!(
                    f,
                    "Scene {path:?} has {textures} compressed texture(s) without all mip \
                     levels, which flicker where they are drawn small: niri cannot make the \
                     levels of a compressed texture, so write them into the file"
                )
            }
            Self::OverMemoryLimit {
                path,
                memory,
                limit_mib,
            } => {
                let mib = |bytes: u64| bytes as f64 / f64::from(1 << 20);
                write!(
                    f,
                    "Scene {path:?} takes about {:.1} MiB of memory, which is more than the \
                     memory-limit-mib of {limit_mib}: {:.1} MiB on the GPU with the mipmaps of \
                     its textures, and {:.1} MiB in main memory",
                    mib(memory.total()),
                    mib(memory.gpu),
                    mib(memory.main),
                )
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use niri_config::workspace::WorkspaceName;
    use niri_config::ScenePath;

    use super::*;
    use crate::render_helpers::background_image::testing::TempDir;
    use crate::scene::example;

    fn config(path: &std::path::Path) -> Config {
        let mut config = Config::default();
        config.scene.file = Some(ScenePath(path.to_owned()));
        config
    }

    fn workspace(name: &str, viewpoint: &str) -> niri_config::Workspace {
        niri_config::Workspace {
            name: WorkspaceName(name.to_owned()),
            open_on_output: vec![],
            layout: None,
            background_image: None,
            viewpoint: Some(viewpoint.to_owned()),
        }
    }

    fn texts(config: &Config) -> Vec<String> {
        check(config).iter().map(Problem::to_string).collect()
    }

    #[test]
    fn config_without_a_scene_file_has_no_problem() {
        let mut config = Config::default();
        config.scene.viewpoints = vec!["crypt".to_owned()];
        config.scene.memory_limit_mib = 0;

        assert_eq!(check(&config), vec![]);
    }

    #[test]
    fn scene_whose_names_are_all_in_the_file_has_no_problem() {
        let dir = TempDir::new("scene-check-good");
        let hall = dir.path("hall.glb");
        fs::write(&hall, example::hall()).unwrap();
        let mut config = config(&hall);
        config.scene.viewpoints = vec!["apse".to_owned(), "nave".to_owned()];
        config.workspaces.push(workspace("mail", "choir"));

        assert_eq!(check(&config), vec![]);
    }

    #[test]
    fn file_that_cannot_be_loaded_is_reported_with_the_reason() {
        let dir = TempDir::new("scene-check-bad-file");
        let missing = dir.path("missing.glb");
        let not_gltf = dir.path("not-gltf.glb");
        fs::write(&not_gltf, "not a Scene").unwrap();

        let text = texts(&config(&missing)).join("\n");
        let expected = format!("Scene {missing:?} cannot be loaded: error reading the file: ");
        assert!(text.starts_with(&expected), "{text}");

        // The names and the memory of a file that does not load are not reported.
        let mut config = config(&not_gltf);
        config.scene.viewpoints = vec!["crypt".to_owned()];
        config.scene.memory_limit_mib = 0;
        assert_eq!(
            texts(&config),
            [format!(
                "Scene {not_gltf:?} cannot be loaded: the file is not a binary glTF (.glb) file"
            )],
        );
    }

    #[test]
    fn every_name_that_the_file_lacks_is_reported_once_with_where_it_is() {
        let dir = TempDir::new("scene-check-names");
        let hall = dir.path("hall.glb");
        fs::write(&hall, example::hall()).unwrap();
        let mut config = config(&hall);
        config.scene.viewpoints = ["nave", "crypt", "apse", "crypt", "Nave"]
            .map(str::to_owned)
            .to_vec();
        config.workspaces.push(workspace("mail", "choir"));
        config.workspaces.push(workspace("chat", "vault"));

        let names = "entrance, nave, choir, apse, right-aisle, left-aisle";
        assert_eq!(
            texts(&config),
            [
                format!(
                    "Scene {hall:?} has no Viewpoint named \"crypt\", which the scene section \
                     lists, so niri shows no Scene; the Viewpoints of the file are: {names}"
                ),
                format!(
                    "Scene {hall:?} has no Viewpoint named \"Nave\", which the scene section \
                     lists, so niri shows no Scene; the Viewpoints of the file are: {names}"
                ),
                format!(
                    "Scene {hall:?} has no Viewpoint named \"vault\", which the workspace \
                     \"chat\" names, so niri shows no Scene; the Viewpoints of the file are: \
                     {names}"
                ),
            ],
        );
    }

    #[test]
    fn scene_over_the_memory_limit_is_reported_with_its_memory() {
        let dir = TempDir::new("scene-check-memory");
        let tiles = dir.path("tiles.glb");
        fs::write(&tiles, example::tiles()).unwrap();

        // The tiles take 17024 bytes, which is far below one MiB.
        let mut config = config(&tiles);
        config.scene.memory_limit_mib = 1;
        assert_eq!(check(&config), vec![]);

        config.scene.memory_limit_mib = 0;
        assert_eq!(
            check(&config),
            vec![Problem::OverMemoryLimit {
                path: tiles.clone(),
                memory: Memory {
                    gpu: 9536,
                    main: 7488,
                },
                limit_mib: 0,
            }],
        );
    }

    #[test]
    fn memory_is_reported_in_mib_with_both_copies() {
        let problem = Problem::OverMemoryLimit {
            path: PathBuf::from("/scenes/big.glb"),
            memory: Memory {
                gpu: 1200 << 20,
                main: (900 << 20) + (1 << 19),
            },
            limit_mib: 1024,
        };

        assert_eq!(
            problem.to_string(),
            "Scene \"/scenes/big.glb\" takes about 2100.5 MiB of memory, which is more than the \
             memory-limit-mib of 1024: 1200.0 MiB on the GPU with the mipmaps of its textures, \
             and 900.5 MiB in main memory",
        );
    }

    #[test]
    fn a_texture_drawn_from_its_png_for_an_unusable_ktx2_file_is_reported_with_the_reason() {
        let dir = TempDir::new("scene-check-fallback");
        let tiles = dir.path("tiles.glb");
        fs::write(&tiles, example::tiles_with_an_unusable_ktx2()).unwrap();

        assert_eq!(
            texts(&config(&tiles)),
            [format!(
                "Scene {tiles:?} draws texture 0 from its PNG or JPEG picture, which is not \
                 compressed and takes more memory, because niri cannot use the KTX2 file that \
                 the texture also names: image 2 (\"tiles-basis\") holds Basis Universal data \
                 (UASTC), which niri does not transcode: transcode it to BC7, for example with \
                 `ktx transcode --target bc7`"
            )],
        );
    }

    #[test]
    fn compressed_textures_are_reported_at_their_size_and_for_their_missing_mip_levels() {
        let dir = TempDir::new("scene-check-compressed");
        let tiles = dir.path("tiles.glb");
        fs::write(&tiles, example::compressed_tiles()).unwrap();

        // The painting has one mip level of six.
        let missing = Problem::MissingMipLevels {
            path: tiles.clone(),
            textures: 1,
        };
        let mut config = config(&tiles);
        assert_eq!(check(&config), vec![missing.clone()]);
        assert_eq!(
            missing.to_string(),
            format!(
                "Scene {tiles:?} has 1 compressed texture(s) without all mip levels, which \
                 flicker where they are drawn small: niri cannot make the levels of a \
                 compressed texture, so write them into the file"
            ),
        );

        config.scene.memory_limit_mib = 0;
        assert_eq!(
            check(&config),
            vec![
                missing,
                Problem::OverMemoryLimit {
                    path: tiles.clone(),
                    memory: Memory {
                        gpu: 3248,
                        main: 3248,
                    },
                    limit_mib: 0,
                },
            ],
        );
    }
}
