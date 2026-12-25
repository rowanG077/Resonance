//! The installed examples use normal acquisition, preparation, playback and save identities.
#![cfg(feature = "test-support")]
use anyhow::{Context, Result};
use resonance_battle::{Activity, ActorId, Battle, BattlePhase, Cue, TechniqueId};
use resonance_content::{
    Required,
    arte::document as arte,
    diagnostics::Diagnostics,
    items,
    library::Library,
    menu_data::world_map::Shop as ShopDefinition,
    resources::{Key, NativeBindings},
};
use resonance_events::{
    GameplayRandom, ScriptResult,
    battle::{DefeatPolicy, Encounter, Setup},
    input::Button::{Accept, Down},
};
use resonance_game::{
    battle::{
        encounter::{Assets, PrepareOptions, fixtures::native_formation},
        results::Candidate,
        rewards::{self, EnemyReward, RewardInput},
    },
    field::Service,
    menu::Resources,
};
use std::path::PathBuf;

use super::{Party, common};
use common::field_menu::inputs;

// Purchase order is also the order in which the consumables must be tried.
const SHOPS: [(&str, &str); 4] = [
    ("echo-charm", "snow-white"),
    ("all-multiply", "halo"),
    ("unison-force", "marble-s"),
    ("unlock-limit", "belteon"),
];

fn purchase(
    resources: &Resources,
    party: &mut Party,
    name: &str,
    shop: &str,
) -> Result<items::Key> {
    let item = items::Key::new(format!("items/{name}"))?;
    (!party.items.contains_key(&item))
        .require_with(|| format!("loading the mod granted {item}"))?;
    let key = Key::<ShopDefinition>::new(format!("shops/{shop}"))?;
    let shops: &NativeBindings<ShopDefinition> =
        resources.files.document("bindings/shops.jsonc")?;
    let selector = u16::try_from(shops.original(&key)?)?;
    let mut events = common::merchant_request(resources, selector, party.clone())?;
    let request = events
        .world
        .menu_request
        .take()
        .context("missing merchant menu")?;
    assert_eq!(request.target, resonance_events::menu::Target::Shop(key));
    let staged = events.world.party.as_mut().unwrap();
    let mut page = Service::vendor(
        request,
        resources.clone(),
        staged,
        Default::default(),
        false,
    )?;
    let play = |page: &mut Service, party: &mut Party, buttons: &[_], ticks| -> Result<()> {
        for input in inputs(buttons, ticks) {
            page.step(input, party)?;
        }
        Ok(())
    };
    play(&mut page, staged, &[], 16)?;
    play(&mut page, staged, &[Accept], 0)?;
    let rows = &page.activity.shop().unwrap().rows;
    let index = rows
        .iter()
        .position(|row| row.id == item)
        .context("missing shop row")?;
    for _ in 0..index {
        play(&mut page, staged, &[Down], 4)?;
    }
    let shop = page.activity.shop().unwrap();
    let expected = staged.gald - shop.unit_price(resources, &item, staged);
    play(&mut page, staged, &[Accept, Accept], 0)?;
    observe!(item; staged.items.get(&item) => Some(&1); staged.gald => expected;);
    *party = events.world.party.take().unwrap();
    Ok(item)
}

fn actor_state(battle: &Battle, actor: ActorId) -> String {
    let frame = battle.snapshot();
    let owner = &battle.actors()[actor.index()];
    let actions: Vec<_> = frame
        .actions
        .iter()
        .filter(|(_, current, _)| *current == actor)
        .map(|(id, _, age)| (id, age, battle.action_recovery_remaining(*id)))
        .collect();
    format!(
        "phase={:?}, clock={:?}, update={}, paused={}, activity={:?}, pending={:?}, target={:?}, actions={actions:?}, casting={:?}, position={:?}, hp={}, tp={}, hit_stop={}, time_stop={}, motion={:?}",
        battle.phase(),
        frame.clock,
        frame.update,
        battle.is_paused(),
        battle.activity(actor),
        battle.pending_technique(actor),
        battle.pending_technique_target(actor),
        battle.casting_remaining(actor),
        owner.position,
        owner.hp,
        owner.tp,
        owner.hit_stop,
        owner.time_stop,
        battle
            .models()
            .and_then(|models| models.main_motion_observation(actor)),
    )
}
fn ready(candidate: &mut Candidate, battle: &mut Battle, actor: ActorId) -> Result<()> {
    for _ in 0..1200 {
        if battle.phase() == BattlePhase::Combat
            && battle.activity(actor) == Activity::Idle
            && !battle.is_paused()
        {
            return Ok(());
        }
        candidate.world_update(battle, Default::default())?;
    }
    anyhow::bail!(
        "example actor {actor:?} did not finish entry/action/recovery: {}",
        actor_state(battle, actor)
    )
}
fn action(
    candidate: &mut Candidate,
    battle: &mut Battle,
    library: &Library,
    actor: ActorId,
    target: ActorId,
    id: TechniqueId,
) -> Result<Vec<Cue>> {
    ready(candidate, battle, actor)?;
    let arte = library.catalogue::<arte::Entry>()?.key(id.index())?;
    let action = battle
        .prepared_technique(actor, id)
        .context("example technique has no prepared action")?
        .action;
    let quote = battle
        .technique_tp_cost(actor, action)
        .context("missing TP quote")?;
    (battle.technique_tp_cost(actor, action) == Some(quote))
        .require("display query changed the quote")?;
    let tp = battle.actors()[actor.index()].tp;
    battle.queue_technique_target(actor, action, target)?.require_with(|| format!("example command {arte} ({id}, action {action:?}, actor {actor:?}, target {target:?}) was rejected: current={:?}, enabled={}, admitted={}, target_eligible={}; {}", battle.technique_is_current(actor, id), battle.technique_enabled(actor, action), battle.technique_queue_admitted(actor, action), battle.technique_target_eligible(actor, action, target), actor_state(battle, actor)))?;
    // Manual control retains a menu queue until an actual player/action callback.
    let mut cues =
        candidate.world_update(battle, common::battle::request(actor, action, target))?;
    for _ in 0..1200 {
        cues.extend(candidate.world_update(battle, Default::default())?);
        if battle.activity(actor) == Activity::Idle
            && battle.pending_technique(actor).is_none()
            // Released spells keep their own clock after the caster recovers.
            && !battle.snapshot().actions.iter().any(|(_, owner, _)| *owner == actor)
        {
            (battle.actors()[actor.index()].tp == tp - u16::try_from(quote)?)
                .require("displayed and settled TP differ")?;
            return Ok(cues);
        }
    }
    anyhow::bail!(
        "example technique {arte} ({id}, action {action:?}, actor {actor:?}, target {target:?}) did not finish: {}",
        actor_state(battle, actor)
    )
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS from the current native importer; CPU only"]
fn seven_examples_acquire_execute_and_save_alone_and_together() -> Result<()> {
    let base = common::required_root()?;
    let source = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../mods");
    let lloyd = ActorId::from_index(0)?;
    let raine = ActorId::from_index(1)?;
    let enemy = ActorId::from_index(2)?;
    let unmodded = Resources::prepare(common::gameplay(&Library::open(&base, &[])?, true)?)?;
    let mods = ["ghost-wolf", "haste", "martel-chamber"]
        .into_iter()
        .chain(SHOPS.map(|(name, _)| name))
        .collect::<Vec<_>>();
    assert_eq!(mods.len(), 7);
    let selections = mods.chunks(1).chain(std::iter::once(mods.as_slice()));
    for (context, selected) in selections.enumerate() {
        eprintln!("running example context {context}: {selected:?}");
        let story = if selected.contains(&"unison-force") {
            symphonia_constants::StoryStage::UnisonAttackTutorialComplete.raw() as i32
        } else {
            2500
        };
        let layers: Vec<_> = selected.iter().map(|name| source.join(name)).collect();
        let library =
            Library::open_paths(&base, &layers).with_context(|| format!("admit {selected:?}"))?;
        let resources = Resources::prepare(common::captured(&library, &[])?)?;
        let files = &resources.files;
        let session = &resources.session;
        let menus = &session.rules;
        let formation = [library.native_key(1)?, library.native_key(4)?];
        let mut party = Party::new(session, Default::default())?;
        party.formation = formation.to_vec();
        party.field_leader = Some(formation[0].clone());
        party.gald = 100_000;
        party.settings.battle_controls.fill(0);
        let capture = |party: &Party, setup| {
            Assets::capture(
                &mut library
                    .prepare(Diagnostics::new(true), &|| false)
                    .with_common(files)?,
                session,
                party.clone(),
                setup,
            )
        };
        let mut equipment = Vec::new();
        let mut consumables = Vec::new();
        if selected.contains(&"martel-chamber") {
            let ring = items::Key::new("items/momentum-ring")?;
            (!party.items.contains_key(&ring)).require("loading the mod granted the ring")?;
            let boss = capture(
                &party,
                Setup {
                    encounter: Encounter::Formation(Key::new(
                        "battle/formations/martel-chamber/warden",
                    )?),
                    arena: Key::new("battle/arenas/martel-chamber")?,
                    defeat: DefeatPolicy::GameOver,
                    music: Some(Key::new("audio/music/the-struggle-to-survive")?),
                    route: [0; 5],
                },
            )?;
            let [spawn] = boss.enemies.spawns.as_slice() else {
                anyhow::bail!("the Glass Golem should fight alone");
            };
            let enemy = &boss.enemies.resources[spawn.resource].resource;
            assert_eq!(enemy.monster.name, "Glass Golem");
            let reward =
                EnemyReward::from_monster(&enemy.monster_key, &enemy.monster, spawn.variant)?;
            assert_eq!(
                reward.drops[0],
                Some(resonance_content::monster::ItemDrop {
                    item: ring.clone(),
                    chance: 100
                })
            );
            party = rewards::award(
                party,
                session,
                RewardInput {
                    formation_drops: &boss.enemies.formation_drops,
                    ..RewardInput::new([&reward])
                },
                GameplayRandom::new(1),
            )?
            .party;
            assert_eq!(party.items.get(&ring), Some(&1));
            equipment.push(ring);
        }
        for (name, shop) in SHOPS {
            if selected.contains(&name) {
                let item = purchase(&resources, &mut party, name, shop)?;
                if name == "echo-charm" {
                    equipment.push(item);
                } else {
                    consumables.push((name, item));
                }
            }
        }
        for item in &equipment {
            let index = party.member_index(&formation[0]).runtime()?;
            let kind = menus.items[item]
                .equipment_kind()
                .context("expected equippable gear")?;
            let slot = party.members[index].preferred_equipment_slot(kind);
            party.equip_slot(session, index, slot, Some(item))?;
            assert_eq!(party.members[index].equipped(slot), Some(item));
        }
        let basic_key = library.native_key::<arte::Entry>(1)?;
        let mut learn = |owner: usize, key: &arte::Key, level: Option<u8>| -> Result<()> {
            let index = party.member_index(&formation[owner]).runtime()?;
            let member = &party.members[index];
            let level = match level {
                Some(level) => {
                    (!member.training.techniques.contains(key))
                        .require_with(|| format!("loading granted {key}"))?;
                    level
                }
                None => member
                    .level
                    .max(library.entry(key)?.rules.required_level.try_into()?),
            };
            party
                .raise_level(session, index, level, None, || 0)
                .runtime()?;
            party.members[index]
                .training
                .techniques
                .contains(key)
                .require_with(|| format!("failed to learn {key}"))
        };
        let named = |name| arte::Key::new(format!("battle/artes/{name}"));
        for (name, owner, level) in [("ghost-wolf", 0, 6), ("haste", 1, 12)] {
            if selected.contains(&name) {
                learn(owner, &named(name)?, Some(level))?;
            }
        }
        if !equipment.is_empty() {
            learn(0, &basic_key, None)?;
        }
        let assets = capture(
            &party,
            native_formation(&library, 2, 13, DefeatPolicy::ResumeEvent)?,
        )?;
        let mut sounds = resonance_content::field_audio::Selection::default();
        let prepared = assets.prepare_fixture(
            PrepareOptions {
                random_seed: 0x4153,
                story,
                ..Default::default()
            },
            |sound| assets.audio.collect(&mut sounds, sound),
            |rows| {
                for (index, (actor, setup)) in rows.iter_mut().enumerate() {
                    let x = if index < 2 {
                        0.
                    } else {
                        80. + (index - 2) as f32 * 500.
                    };
                    actor.position = [x, 0., 0.];
                    actor.hp = 100_000;
                    actor.equipment.max_hp = 100_000;
                    actor.tp = 999;
                    actor.equipment.max_tp = 999;
                    actor.equipment.stats.accuracy = 32_000;
                    actor.equipment.stats.evasion = 0;
                    setup.enemy_decision = None;
                }
                Ok(())
            },
        )?;
        let mut core = prepared.core;
        let mut candidate = Candidate::new(
            prepared.results,
            core.actors(),
            party,
            Default::default(),
            session.clone(),
        )?;
        ready(&mut candidate, &mut core, lloyd)?;
        let basic_arte = common::battle::technique(&library, &basic_key)?;
        let technique = |name| common::battle::technique(&library, &named(name)?);
        let mut cast = |core: &mut Battle, actor, target, arte| {
            action(&mut candidate, core, &library, actor, target, arte)
        };
        let contacts = |cues: &[Cue]| {
            resonance_content::count_matches!(
                cues, Cue::Hit {owner, ..} if *owner == lloyd
            )
        };
        if selected.contains(&"ghost-wolf") {
            let cues = cast(&mut core, lloyd, enemy, technique("ghost-wolf")?)?;
            assert!(contacts(&cues) >= 2, "Ghost Wolf lost a contact");
        }
        if selected.contains(&"haste") {
            let cues = cast(&mut core, raine, lloyd, technique("haste")?)?;
            let clock_sounds: Vec<_> = resonance_content::matching_values!(
                cues, Cue::Sound {actor, sound, ..} => (actor, sound)
            )
            .collect();
            eprintln!("Haste clock sound events: {clock_sounds:?}");
            (clock_sounds.len() >= 23).require_with(|| {
                format!(
                    "clock sound events were lost: {} events {clock_sounds:?}; {}",
                    clock_sounds.len(),
                    actor_state(&core, raine)
                )
            })?;
            observe!("Haste";
                core.actors()[lloyd.index()].haste.remaining() > 0;
                !sounds.streams.is_empty() || !sounds.voices.is_empty(), "named voices missing";
            );
        }
        if selected.contains(&"martel-chamber") {
            let curves = &core.actors()[lloyd.index()].equipment.combo_damage;
            resonance_content::assert_member!(
                curves, curve if (curve.bonus_basis_points(1), curve.bonus_basis_points(51)) == (30, 1500)
            );
            let cues = cast(&mut core, lloyd, enemy, basic_arte)?;
            assert!(contacts(&cues) > 0, "Momentum did not execute a contact");
        }
        if selected.contains(&"echo-charm") {
            let mut free = false;
            for _ in 0..32 {
                free = core.free_arte_pending(lloyd);
                cast(&mut core, lloyd, enemy, basic_arte)?;
                if free {
                    break;
                }
            }
            free.require("Echo never prepared and settled a free successor")?;
        }
        for (name, key) in consumables {
            ready(&mut candidate, &mut core, lloyd)?;
            let item = menus.item_ui_handle(&key)?;
            core.queue_item(resonance_battle::item::Release {
                user: lloyd,
                target: raine,
                item,
            })?;
            let mut released = false;
            for _ in 0..300 {
                let cues = candidate.world_update(&mut core, Default::default())?;
                if resonance_content::matching_values!(cues, Cue::ItemReleased {user,..} => *user)
                    .any(|user| user == lloyd)
                {
                    eprintln!(
                        "released {key} (item {item}, user {lloyd:?}, target {raine:?}): gauge={}, saved={}, available={}, story={story}, cues={cues:?}; {}",
                        core.unison_gauge(),
                        core.saved_unison_gauge(),
                        core.snapshot().unison_available,
                        actor_state(&core, lloyd)
                    );
                    released = true;
                    break;
                }
            }
            observe!(key; released; !candidate.persistent_party().items.contains_key(&key););
            match name {
                "all-multiply" => assert!(core.all_multiply_active()),
                "unison-force" => assert_eq!(
                    core.unison_gauge(),
                    resonance_battle::MAX_UNISON_GAUGE,
                    "{key} saved={}, available={}, story={story}; {}",
                    core.saved_unison_gauge(),
                    core.snapshot().unison_available,
                    actor_state(&core, lloyd)
                ),
                "unlock-limit" => assert!(core.actors()[raine.index()].overlimit.is_active()),
                _ => unreachable!(),
            }
            for _ in 0..125 {
                candidate.world_update(&mut core, Default::default())?;
            }
        }
        let bytes = serde_json::to_vec(candidate.persistent_party())?;
        // Play without any of the examples, save, then enable the same layers again.
        let mut disabled: Party = serde_json::from_slice(&bytes)?;
        disabled.recover(&unmodded.session)?;
        let mut restored: Party = serde_json::from_slice(&serde_json::to_vec(&disabled)?)?;
        restored.recover(session)?;
        observe!(format_args!("mod toggle {selected:?}");
            serde_json::to_vec(&restored)? => bytes, "mod toggle changed party progress";
            restored.formation => formation, "save changed owner identity";
        );
        for &name in selected {
            assert!(
                String::from_utf8_lossy(&bytes).contains(name),
                "save lost {name}"
            );
        }
        eprintln!("validated example context {context}");
    }
    Ok(())
}
