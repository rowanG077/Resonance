//! Content fixtures for behavior tests in dependent crates.
use crate::field::{CollisionGroup, ModelCollision};
use std::sync::Arc;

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
    symphonia_script_compiler::scenario::compile_program("fixture", &source, &Default::default())
        .unwrap()
        .0
}

pub fn cuboid(low: [f32; 3], high: [f32; 3]) -> CollisionGroup {
    CollisionGroup {
        surface: 0,
        vertices: (0..8)
            .map(|corner| {
                std::array::from_fn(|axis| {
                    if corner & (1 << axis) == 0 {
                        low[axis]
                    } else {
                        high[axis]
                    }
                })
            })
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
    let settings = CustomizeSettings::default();
    let themes = std::array::from_fn(|_| settings.colors.clone());
    let labels = |names: &[&str]| {
        names
            .iter()
            .map(|&name| (name.into(), name.into()))
            .collect()
    };
    Document {
        options: OPTIONS
            .map(|name| {
                (
                    name.into(),
                    CustomizeOption {
                        name: name.into(),
                        description: String::new(),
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
        labels: labels(&[
            "cancel",
            "default",
            "cancel_help",
            "default_help",
            "on",
            "off",
            "stereo",
            "mono",
            "color",
            "volume",
        ]),
        confirmations: labels(&CONFIRMATIONS),
    }
}

/// Shared model and battle preparation inputs for a heavy enemy.
pub fn enemy_profile_body() -> crate::battle_profile::ProfileBody {
    use crate::{
        battle_conditions::{Condition, ConditionSet},
        battle_profile,
    };
    battle_profile::ProfileBody {
        marker_radii: Default::default(),
        sole_points: Default::default(),
        hosted_body: None,
        walk_speed: 5.,
        run_speed: 10.,
        turn_ticks: 8,
        idle_ticks: 0,
        idle_variation: 0,
        initial_motion: 0,
        initial_motion_override: 0,
        body_alpha: 255,
        expressions: vec![],
        weapon_styles: Default::default(),
        initial_conditions: ConditionSet::EMPTY,
        immunities: ConditionSet::of(&[Condition::Stun, Condition::ShortStun]),
        intrinsic_conditions: ConditionSet::EMPTY,
        recoil_weight: battle_profile::RecoilWeight::Heavy,
        species: battle_profile::Species::Human,
        stun_resistance: 35,
        stagger_threshold: 100,
        stagger_ticks: 45,
        guard_reduction: 75,
        guard_pressure_limit: 999,
        traits: battle_profile::ProfileTraits {
            flying: true,
            fixed_height: true,
            clear_pending_on_hit: true,
            recover_in_air: true,
            ..Default::default()
        },
        armor: 3,
        center_offset: [10., 80., -5.],
        target_anchor: battle_profile::TargetAnchor::Reference(
            battle_profile::TargetOrigin::Center,
        ),
        head_anchor: battle_profile::HeadAnchor {
            bone: "root".into(),
            offset: [0.; 3],
        },
        model_scale: 1.5,
        shadow: None,
        effect_scale: 0.9,
        passive_effects: vec![],
        idle_effect: None,
        movement_effect: None,
        size: battle_profile::Size::Huge,
        aerial_guard_motion: None,
        death_motion: 0,
        overlimit_bone: "root".into(),
        overlimit_scale: 1.,
        overlimit_gain: 0,
        initial_overlimit: 0,
        ground_offset: 50.,
        casting: battle_profile::Casting {
            base_ticks: 90,
            release_start: 0.,
            ..Default::default()
        },
    }
}
