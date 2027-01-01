//! Headless world and field captures share the target, settling and file handoff.
use super::*;

/// Preserve the first failure across teardown, including scene setup and
/// asynchronous screenshot delivery.
pub(crate) fn run(app: &mut App, failure: &'static str) -> Result<()> {
    use crate::diagnostics::FatalErrors;
    app.init_resource::<FatalErrors>();
    let errors = app.world().resource::<FatalErrors>().clone();
    let result = match app.run() {
        AppExit::Success => Ok(()),
        _ => Err(anyhow::anyhow!(failure)),
    };
    errors.finish(result)
}

#[derive(SystemParam)]
pub(crate) struct Target<'w, 's> {
    pub commands: Commands<'w, 's>,
    pub display: Res<'w, crate::display::Display>,
    pub images: ResMut<'w, Assets<Image>>,
    pub meshes: ResMut<'w, Assets<Mesh>>,
    outputs: ResMut<'w, Assets<TitleOutput>>,
}
impl Target<'_, '_> {
    pub fn camera(&mut self, size: crate::Resolution, scene: impl Bundle) -> Entity {
        let (source, quad) = crate::display::Targets::capture(
            &mut self.commands,
            &mut self.images,
            &mut self.meshes,
            &mut self.outputs,
            size,
        );
        self.commands.spawn((
            scene,
            Msaa::Off,
            RenderTarget::Image(source.into()),
            crate::FieldCamera,
            Camera {
                order: -1,
                ..default()
            },
        ));
        quad
    }
}

pub(crate) struct Snapshot {
    path: PathBuf,
    since: Instant,
    pub settled: u32,
    requested: bool,
}
impl Snapshot {
    pub fn new(output: &Path) -> Self {
        Self {
            path: output.into(),
            since: Instant::now(),
            settled: 0,
            requested: false,
        }
    }
    pub fn pending(&self, exit: &mut crate::diagnostics::Fatal, scope: &str, timeout: u64) -> bool {
        if self.requested {
            return false;
        }
        if self.since.elapsed().as_secs() > timeout {
            exit.fail(scope, anyhow::anyhow!("timed out"));
            return false;
        }
        true
    }
    pub fn save(
        &mut self,
        commands: &mut Commands,
        target: &crate::Framebuffer,
        state: serde_json::Value,
        failure: &'static str,
    ) {
        self.requested = true;
        let path = self.path.clone();
        commands.spawn(Screenshot(target.0.clone())).observe(
            move |event: On<ScreenshotCaptured>, mut exit: crate::diagnostics::Fatal| {
                match crate::screenshot::write(&event.image, &path, Some(&state)) {
                    Ok(()) => exit.success(),
                    Err(error) => exit.fail(failure, error),
                }
            },
        );
    }
}

/// Read the same prepared scene and joint hierarchy for snapshots and sequences.
#[derive(SystemParam)]
pub(super) struct Frame<'w, 's> {
    pub field: Res<'w, Session>,
    pub art: Res<'w, Art>,
    pub ui: Res<'w, crate::field_ui::Artwork>,
    pub target: Res<'w, crate::Framebuffer>,
    pub roots: Query<'w, 's, (Entity, &'static ActorPart)>,
    bones: Query<
        'w,
        's,
        (
            &'static crate::sparse_animation::affine::Locals,
            &'static Batch,
        ),
    >,
    ready: Res<'w, crate::RenderReady>,
    refraction: Res<'w, crate::field_refraction::Ready>,
}
impl Frame<'_, '_> {
    pub fn settled(&self) -> bool {
        self.art.ready && self.art.gpu.is_some() && !self.roots.is_empty() && self.prepared()
    }
    pub fn prepared(&self) -> bool {
        self.ready.0.load(std::sync::atomic::Ordering::Acquire)
            && self.refraction.get()
            && self.roots.iter().all(|(_, p)| p.prepared)
    }
    pub fn nodes(&self, root: Entity) -> impl Iterator<Item = serde_json::Value> + '_ {
        self.bones.get(root).into_iter().flat_map(|(rig, batch)| {
            rig.data.order.iter().filter_map(move |&i| {
                let node = &rig.data.nodes[i];
                if node.geometry_leaf {
                    return None;
                }
                let name = node.name.as_ref()?;
                let local = rig.rows[i].trs(node.transform);
                let global = batch.transforms.get(i)?;
                Some(serde_json::json!({
                    "name":name.as_str(),
                    "translation":local.translation.to_array(),
                    "rotation":local.rotation.to_array(),
                    "world":global.to_matrix().to_cols_array(),
                }))
            })
        })
    }
    pub fn pose(&self, id: i32) -> Vec<serde_json::Value> {
        self.roots
            .iter()
            .filter(|(_, part)| part.part == 0 && part.actor == id)
            .flat_map(|(root, _)| self.nodes(root))
            .collect()
    }
}
