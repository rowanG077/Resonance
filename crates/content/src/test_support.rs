//! Content fixtures for behavior tests in dependent crates.
use crate::field::{CollisionGroup, ModelCollision};
use crate::library::Library;
use std::path::PathBuf;
use std::sync::Arc;

pub fn asset_root() -> PathBuf {
    std::env::var_os("RESONANCE_TEST_ASSETS")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../local/steam-assets")
        })
}

/// Read-only fixtures for the unmodified installation share this immutable index. Lazy reads,
/// diagnostics and layered edits still belong to the individual capture.
pub fn installed_library() -> anyhow::Result<Library> {
    static LIBRARY: std::sync::OnceLock<anyhow::Result<Library>> = std::sync::OnceLock::new();
    LIBRARY
        .get_or_init(|| Library::open(&asset_root(), &[]))
        .as_ref()
        .cloned()
        .map_err(|error| anyhow::anyhow!("{error:#}"))
}

pub fn required_root() -> anyhow::Result<PathBuf> {
    std::env::var_os("RESONANCE_TEST_ASSETS")
        .map(PathBuf::from)
        .ok_or_else(|| {
            anyhow::anyhow!("set RESONANCE_TEST_ASSETS to a complete current named library")
        })
}

/// Keep hand-written VM instruction fixtures while compiling their dialogue
/// through the same message table syntax as installed scenarios.
pub fn dialogue_program(words: &[u16], lines: &str) -> symphonia_script::Program {
    use std::fmt::Write;
    let [base, entry, 0, rest @ ..] = words else {
        panic!("expected a program without auxiliary data")
    };
    let mut source = format!(
        "script scenario; code_base = {base}; data {{ word({base}); word({entry}); offset(lines);"
    );
    for word in rest {
        write!(source, " word({word});").unwrap();
    }
    write!(source, " }} lines: messages32 {{ {lines} }}").unwrap();
    symphonia_script::compiler::scenario::compile_program("fixture", &source, &Default::default())
        .unwrap()
        .0
}

pub fn cuboid(low: [f32; 3], high: [f32; 3]) -> CollisionGroup {
    CollisionGroup {
        surface: 0,
        vertices: (0..8)
            .map(|corner| std::array::from_fn(|axis| [low, high][(corner >> axis) & 1][axis]))
            .collect(),
        triangles: vec![
            [0, 2, 1],
            [1, 2, 3],
            [4, 5, 6],
            [5, 7, 6],
            [0, 4, 2],
            [2, 4, 6],
            [1, 3, 5],
            [3, 7, 5],
            [0, 1, 4],
            [1, 5, 4],
            [2, 6, 3],
            [3, 6, 7],
        ],
    }
}

pub fn solid_box(low: [f32; 3], high: [f32; 3]) -> Arc<ModelCollision> {
    Arc::new(ModelCollision {
        solids: vec![cuboid(low, high)],
        floors: Vec::new(),
    })
}

pub fn options(difficulties: [&str; 3]) -> crate::options::Document {
    use crate::{
        menu_data::{CustomizeOption, CustomizeSettings},
        options::*,
    };
    use std::collections::BTreeMap;

    let settings = CustomizeSettings::default();
    let themes = std::array::from_fn(|_| settings.colors.clone());
    let labels = |names: &[&str]| -> BTreeMap<String, String> {
        names
            .iter()
            .map(|&name| (name.into(), name.into()))
            .collect()
    };
    let mut captions = engine().labels.clone();
    captions.extend(labels(&NATIVE_LABELS));
    let mut confirmations = labels(&CONFIRMATIONS);
    confirmations.insert("display".into(), engine().confirmations["display"].clone());
    Document {
        options: OPTIONS
            .map(|name| {
                (
                    name.into(),
                    CustomizeOption {
                        name: name.into(),
                        description: if name == "controls" {
                            engine().options["controls"].description.clone()
                        } else {
                            String::new()
                        },
                    },
                )
            })
            .into(),
        difficulties: DIFFICULTIES
            .map(String::from)
            .into_iter()
            .zip(difficulties.map(String::from))
            .collect(),
        actions: labels(&ACTIONS),
        color_groups: labels(&COLOR_GROUPS),
        volume_channels: labels(&VOLUME_CHANNELS),
        defaults: Defaults::from_settings(
            &settings,
            &themes,
            BUTTONS
                .map(String::from)
                .into_iter()
                .zip(ACTIONS.map(String::from))
                .collect(),
        )
        .unwrap(),
        themes: WINDOWS.map(String::from).into_iter().zip(themes).collect(),
        labels: captions,
        confirmations,
    }
}

/// Shared model and battle preparation inputs for a heavy enemy.
pub fn enemy_profile_body() -> crate::battle_profile::ProfileBody {
    use crate::{
        battle_conditions::{Condition, ConditionSet},
        battle_profile::*,
    };
    serde_json::from_value(serde_json::json!({
        "walk_speed": 5., "run_speed": 10., "turn_ticks": 8, "idle_ticks": 0, "idle_variation": 0,
        "immunities": ConditionSet::of(&[Condition::Stun, Condition::ShortStun]),
        "recoil_weight": RecoilWeight::Heavy, "species": Species::Human,
        "stun_resistance": 35, "stagger_ticks": 45, "guard_pressure_limit": 999,
        "traits": {"flying":true, "fixed_height":true, "clear_pending_on_hit":true, "recover_in_air":true},
        "armor": 3, "center_offset":[10.,80.,-5.], "target_anchor":"center",
        "head_anchor": {"bone":"root"}, "model_scale": 1.5, "shadow":null,
        "effect_scale":0.9, "size":Size::Huge, "overlimit_bone":"root", "ground_offset":50.,
        "casting": Casting { base_ticks:90, release: crate::battle_action::ActionPose {start:0., ..Casting::default().release}, ..Default::default() },
    })).expect("heavy enemy profile")
}
