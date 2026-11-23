//! A menu tick produces an immutable display list. Commands use logical UI units.
use resonance_content::{characters, library::Library, menu_screen};

#[derive(Clone)]
pub struct Paint {
    pub(super) module: std::sync::Arc<str>,
    pub(super) program: std::sync::Arc<symphonia_script::Program>,
    pub(super) library: Library,
    pub(super) session: Option<Library>,
    pub(super) context: Option<super::ui::PaintContext>,
}
impl Paint {
    pub fn run(
        &self,
        ui: &super::UiState,
        canvas: &mut dyn super::paint::Canvas,
    ) -> anyhow::Result<()> {
        use anyhow::Context;
        let assets = super::Assets {
            menus: Some(&self.library),
            session: self.session.as_ref(),
        };
        super::paint::run_with_ui(
            self.program.clone(),
            assets,
            ui,
            self.context.as_ref(),
            canvas,
        )
        .with_context(|| format!("paint {}", self.module))
    }
}

impl std::fmt::Debug for Paint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Paint").field(&self.module).finish()
    }
}

// Frame equivalence compares the linked entry point, including across libraries.
impl PartialEq for Paint {
    fn eq(&self, other: &Self) -> bool {
        self.module == other.module
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Frame {
    /// Distinguish nested visits even when they use the same paint program.
    pub instance: u64,
    /// This script handles the page's admitted actions and publishes layout separately.
    pub managed: bool,
    /// Optional paint pass with a fresh, read-only view of this snapshot.
    pub paint: Option<Paint>,
    /// Save previews requested by this layout, in zero-based directory rows.
    pub slot_page: std::ops::Range<usize>,
    pub(crate) preview: Option<crate::menu::preview::Preview>,
    pub ui: super::UiState,
    pub foreground: u8,
    pub background: u8,
    pub animating: bool,
    pub default_keymap: bool,
    pub commands: Vec<Draw>,
    /// Replace the party region of Main, Character and System independently.
    pub panel: Option<Vec<Draw>>,
    pub panel_offset: [f32; 2],
}

impl Frame {
    /// Inspect a fully qualified local slot in this immutable VM snapshot.
    pub fn instance_value(&self, name: &str) -> Option<i32> {
        self.ui.instance_value(name)
    }

    // A replay sees the same defaults as the linked paint program, even
    // before the controller has written a declared slot for the first time.
    fn defaults(&self) -> impl Iterator<Item = (&str, i32)> {
        self.paint
            .as_ref()
            .and_then(|paint| paint.program.authored())
            .into_iter()
            .flat_map(|program| &program.states)
            .filter(|slot| slot.scope != super::StateScope::Persistent)
            .map(|slot| (slot.name.as_str(), slot.initial))
    }
    pub fn value(&self, key: &str) -> Option<i32> {
        let initial = || {
            self.defaults()
                .find_map(|(name, v)| (name == key).then_some(v))
        };
        self.ui.value(key).or_else(initial)
    }
    pub fn snapshot(&self) -> std::collections::BTreeMap<&str, i32> {
        self.defaults().chain(self.ui.snapshot()).collect()
    }
    pub fn run_paint(&self, canvas: &mut dyn super::paint::Canvas) -> anyhow::Result<()> {
        use anyhow::Context;
        self.paint
            .as_ref()
            .context("missing paint task")?
            .run(&self.ui, canvas)
    }
    /// An independent painting pass may be combined with inline overlays.
    pub fn themed(&self) -> bool {
        self.paint.is_some()
    }

    /// Rendering and paint queries share one viewport, either in the party
    /// panel or in the controller's inline commands.
    pub fn viewport(&self) -> Option<SceneSelection<'_>> {
        let panel = self.panel.as_deref().filter(|_| self.themed());
        for (in_panel, commands) in [
            (true, panel.unwrap_or_default()),
            (false, &self.commands[..]),
        ] {
            for (command, draw) in commands.iter().enumerate() {
                if let Draw::Scene(scene) = draw
                    && !scene.members.is_empty()
                {
                    let offset = if in_panel { self.panel_offset } else { [0.; 2] };
                    return Some(SceneSelection {
                        scene,
                        command,
                        panel: in_panel,
                        offset,
                    });
                }
            }
        }
        None
    }
}

pub struct SceneSelection<'a> {
    pub scene: &'a Scene,
    pub panel: bool,
    pub offset: [f32; 2],
    pub command: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Draw {
    Sprite(super::paint::art::Blit),
    Texture(super::paint::art::Texture, [f32; 4]),
    Frame {
        rect: [f32; 4],
        ornament: bool,
        decorated_left: bool,
        style: super::paint::art::WindowStyle,
    },
    StatusPortrait {
        who: characters::Key,
        rect: [f32; 4],
        fade: [f32; 2],
        alpha: u8,
    },
    Quad {
        bounds: Option<[f32; 4]>,
        brush: super::paint::art::Brush,
        skew: f32,
    },
    Text {
        text: String,
        at: [f32; 2],
        size: [f32; 2],
        color: usize,
    },
    Image {
        screen: menu_screen::Key,
        name: String,
        rect: [f32; 4],
        tint: [u8; 4],
    },
    Cursor([f32; 2], super::paint::art::Cursor),
    Clip([f32; 4]),
    EndClip,
    Scene(Scene),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Scene {
    pub name: String,
    pub rect: [f32; 4],
    pub members: Vec<Actor>,
    /// Keep these models prepared offscreen for later scroll positions.
    pub preload: Vec<characters::Key>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Actor {
    pub who: characters::Key,
    pub position: [f32; 3],
    /// Degrees around the vertical axis, or align the idle pose to the camera.
    pub yaw: Option<f32>,
    pub pose: Pose,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Performance {
    pub key: resonance_content::arte::document::Key,
    pub opponent: Option<resonance_content::battle_enemy::document::Key>,
}

/// The script drives the clock independently of the prepared performance.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub enum Pose {
    Idle,
    WeakIdle,
    Arte { performance: Performance, tick: u32 },
}
pub const MAX_COMMANDS: usize = 4096;
