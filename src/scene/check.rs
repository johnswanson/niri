//! What `niri validate` checks of the Scene that a config names. Uses no GL.

use std::fmt;
use std::path::PathBuf;

use niri_config::Config;

use super::memory::{self, Memory};

/// Something about the Scene of a config that its user should know before niri loads it.
#[derive(Debug, Clone, PartialEq)]
pub enum Problem {
    /// The Scene file cannot be loaded, so niri would show no Scene.
    CannotBeLoaded { path: PathBuf, error: String },
    /// The config names a Viewpoint that the Scene file does not contain, so niri would show no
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

    let mut problems = Vec::new();

    let known: Vec<&str> = scene.viewpoints.iter().map(|v| v.name.as_str()).collect();
    let mut unknown = |name: &String, workspace: Option<&str>| {
        if known.contains(&name.as_str()) {
            return;
        }
        let problem = Problem::UnknownViewpoint {
            path: path.clone(),
            name: name.clone(),
            workspace: workspace.map(str::to_owned),
            known: known.iter().map(|name| name.to_string()).collect(),
        };
        // The list may hold a name several times.
        if !problems.contains(&problem) {
            problems.push(problem);
        }
    };
    for name in &config.scene.viewpoints {
        unknown(name, None);
    }
    for workspace in &config.workspaces {
        if let Some(name) = &workspace.viewpoint {
            unknown(name, Some(&workspace.name.0));
        }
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

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CannotBeLoaded { path, error } => {
                write!(f, "Scene {path:?} cannot be loaded: {error}")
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
}
