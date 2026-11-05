//! Helpers shared by presentation tests.
use bevy::{
    prelude::App,
    shader::{ShaderCacheError, ShaderCacheSource},
};
use resonance_battle::{Actor, PreparedBattle, Side};

/// Expected world position of an inertial cloth joint under a turning animated pin.
pub(crate) fn inertial_joint(
    position: bevy::math::Vec3,
    pin: impl Fn(f32) -> bevy::math::Vec3,
    t: f32,
) -> bevy::math::Vec3 {
    position + (pin(t) - pin(0.).lerp(pin(1.), t))
}

/// CPU cost and allocator isolation for cooked field and battle predictions.
pub(crate) struct PredictionMeasurements {
    storage: resonance_game::field::PredictionBuffer,
    milliseconds: Vec<f64>,
    peak_bytes: usize,
}

impl PredictionMeasurements {
    pub fn new() -> anyhow::Result<Self> {
        Ok(Self {
            storage: resonance_game::field::PredictionBuffer::new()?,
            milliseconds: Vec::new(),
            peak_bytes: 0,
        })
    }

    pub fn measure<T>(
        &mut self,
        run: impl FnOnce(&mut resonance_game::field::PredictionBuffer) -> anyhow::Result<T>,
    ) -> anyhow::Result<T> {
        let calls = resonance_game::simulation_memory::system_calls();
        let start = std::time::Instant::now();
        let value = run(&mut self.storage)?;
        let ms = start.elapsed().as_secs_f64() * 1000.;
        assert_eq!(resonance_game::simulation_memory::system_calls(), calls);
        self.milliseconds.push(ms);
        self.peak_bytes = self
            .peak_bytes
            .max(self.storage.used_bytes().into_iter().max().unwrap());
        Ok(value)
    }

    pub fn report(mut self, scene: &str) {
        self.milliseconds.sort_by(f64::total_cmp);
        let n = self.milliseconds.len();
        eprintln!(
            "{scene}, {n} predictions: median {:.3} ms, p95 {:.3} ms, max {:.3} ms (CPU only); peak arena {:.2} MiB; zero system allocator calls",
            self.milliseconds[n / 2],
            self.milliseconds[n * 95 / 100],
            self.milliseconds[n - 1],
            self.peak_bytes as f64 / (1024. * 1024.)
        );
    }
}

pub(crate) fn installed_assets() -> anyhow::Result<std::path::PathBuf> {
    use anyhow::Context;
    std::env::var_os("RESONANCE_TEST_ASSETS")
        .map(std::path::PathBuf::from)
        .context("set RESONANCE_TEST_ASSETS to a complete current named library")
}

pub(crate) fn asset_root() -> std::path::PathBuf {
    std::env::var_os("RESONANCE_TEST_ASSETS").map_or_else(
        || std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../local/steam-assets"),
        Into::into,
    )
}

pub(crate) fn await_preparation<T: Send + 'static>(
    pending: &crate::loading::Task<T>,
) -> anyhow::Result<T> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(180);
    loop {
        if let Some(result) = pending.poll()? {
            return result;
        }
        anyhow::ensure!(
            std::time::Instant::now() < deadline,
            "scene preparation timed out"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

pub(crate) fn run_options(assets: impl Into<std::path::PathBuf>) -> crate::RunOptions {
    crate::RunOptions {
        speculative: false,
        assets: assets.into(),
        mods: Vec::new(),
        saves: Default::default(),
        presentation_start: None,
        replay: None,
        capture_at: None,
        capture: None,
        reveal: false,
        silent: true,
        paranoid: true,
        skip_intro: true,
        skip_battles: false,
        allow_incomplete_scripts: false,
        record_playthrough: None,
        record_title_ticks: 0,
    }
}

/// A save beside Iselia's save point, after the classroom sequence.
/// Host tests restore it directly; the game integration test owns story playback.
pub(crate) fn field_checkpoint(
    files: &resonance_content::prepared::Files,
) -> anyhow::Result<resonance_game::field::FieldCheckpoint> {
    use resonance_events::{
        SavedProgress,
        camera::{CameraRig, EntryCamera},
        party::Party,
    };
    let data = resonance_content::session::SessionData::load(files)?;
    let library = files
        .library()
        .ok_or_else(|| anyhow::anyhow!("field fixture requires a library"))?;
    let mut party = Party::new(&data, Default::default())?;
    party.formation = (1..=3)
        .map(|id| library.native_key::<resonance_content::characters::Entry>(id))
        .collect::<anyhow::Result<_>>()?;
    party.restore_field_leader();
    let mut progress = SavedProgress::new(party);
    // Set the story counter for the field checkpoint.
    progress.script_globals[16] = 2500;
    progress.event_flags.extend([31, 520]);
    let mut camera = CameraRig::default();
    // Only relative camera settings persist; field setup supplies its actual actor.
    *camera.current_mut() = EntryCamera::following(0).camera;
    Ok(resonance_game::field::FieldCheckpoint {
        field: library.native_key::<resonance_content::field::document::Definition>(332)?,
        new_game_plus: false,
        position: [1968., 1005., 0.],
        heading: 276.,
        camera: Some(camera.settings(0).map_err(anyhow::Error::msg)?),
        allow_incomplete_scripts: false,
        progress,
        played_ticks: 0,
    })
}

pub(crate) fn encode_field_save(
    label: &str,
    location: &str,
    checkpoint: resonance_game::field::FieldCheckpoint,
) -> anyhow::Result<Vec<u8>> {
    let header = resonance_formats::save::Header {
        version: resonance_formats::save::VERSION,
        label: label.into(),
        location: location.into(),
        played_ticks: checkpoint.played_ticks,
        saved_unix_seconds: 0,
    };
    resonance_formats::save::encode(&header, &resonance_game::Checkpoint::Field(checkpoint))
}

pub(crate) fn actor(side: Side, hp: i32, tp: u16) -> Actor {
    Actor::new(
        side,
        Default::default(),
        resonance_battle::EquipmentAttributes {
            normal_combo_limit: 3,
            ..resonance_battle::EquipmentAttributes::new(hp, tp, Default::default())
        },
    )
}

pub(crate) fn prepare_battle(
    actors: impl IntoIterator<Item = Actor>,
) -> anyhow::Result<PreparedBattle> {
    PreparedBattle::new(
        actors
            .into_iter()
            .map(|actor| (actor, Default::default()))
            .collect(),
        Default::default(),
        1,
    )
}

/// A single requestable party arte against a stationary enemy.
pub(crate) fn prepare_attack(
    owner: Actor,
    attack: resonance_battle::PreparedAttack,
) -> anyhow::Result<PreparedBattle> {
    use resonance_battle::{
        ActionDefinition, ActionKey, ActorSetup, PreparedTechnique, TechniqueId,
    };
    let setup = ActorSetup {
        techniques: vec![PreparedTechnique {
            action: ActionKey(0),
            catalogue: TechniqueId(1),
            player_range: [0., 120.],
            ai_range: [0., 120.],
            capabilities: Default::default(),
            element: None,
        }],
        ..Default::default()
    };
    PreparedBattle::new(
        vec![
            (owner, setup),
            (actor(Side::Enemy, 100, 20), Default::default()),
        ],
        vec![ActionDefinition::attack(attack, 0)].into(),
        1,
    )
}

/// Representative authored startup used by timing and replay tests.
pub(crate) fn boot_logos() -> resonance_game::boot::Logos {
    let sequence = serde_json::from_value(serde_json::json!([
        {"image":"nintendo.ktx2","size":[7,5],"fade_out_at":180},
        {"image":"namco.ktx2","size":[7,5],"fade_out_at":240,"skip_after":120},
        {"image":"tales-studio.ktx2","size":[7,5],"fade_out_at":180},
        {"image":"adx.ktx2","size":[7,5],"fade_out_at":120}
    ]))
    .unwrap();
    resonance_game::boot::Logos::new(sequence).unwrap()
}

/// Compile every composed variant through Naga as the GPU pipeline does.
pub(crate) fn validate_shader(
    _: &(),
    source: ShaderCacheSource,
    _: &bevy::shader::ValidateShader,
) -> Result<(), ShaderCacheError> {
    let ShaderCacheSource::Wgsl(source) = source else {
        panic!("expected composed WGSL");
    };
    let module = wgpu::naga::front::wgsl::parse_str(&source)
        .map_err(|error| ShaderCacheError::ProcessShaderError(error.emit_to_string(&source)))?;
    wgpu::naga::valid::Validator::new(
        wgpu::naga::valid::ValidationFlags::all(),
        wgpu::naga::valid::Capabilities::all(),
    )
    .validate(&module)
    .map_err(|error| ShaderCacheError::ProcessShaderError(error.emit_to_string(&source)))?;
    Ok(())
}

/// CPU menu fixtures use the same texture loader as the renderer.
pub(crate) fn image_app(root: &std::path::Path) -> App {
    use bevy::prelude::*;
    let mut app = App::new();
    crate::texture::decoded_files(&mut app, root);
    image_plugins(&mut app);
    app
}

pub(crate) fn image_plugins(app: &mut App) {
    use bevy::prelude::*;
    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        .register_asset_loader(crate::texture::Loader(
            bevy::image::CompressedImageFormats::NONE,
        ))
        .init_asset::<Image>();
}

pub(crate) mod gpu;

/// Finish asynchronous plugin setup before a GPU test starts rendering.
pub(crate) fn finish_app(app: &mut App) -> anyhow::Result<()> {
    let began = std::time::Instant::now();
    while app.plugins_state() == bevy::app::PluginsState::Adding {
        anyhow::ensure!(began.elapsed().as_secs() < 180, "GPU setup timed out");
        bevy::tasks::tick_global_task_pools_on_main_thread();
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    app.finish();
    app.cleanup();
    Ok(())
}
