//! The installed examples use normal acquisition, preparation, playback and save identities.
#![cfg(feature = "test-support")]
use anyhow::{Context, Result, ensure};
use resonance_battle::{
    ActionRequest, Activity, ActorId, Battle, BattleInput, BattlePhase, Cue, TechniqueId,
};
use resonance_content::{
    characters, diagnostics::Diagnostics, items, library::Library, resources::Key,
};
use resonance_events::{
    GameplayRandom,
    battle::{DefeatPolicy, Encounter, Setup},
    input::Button,
    party::Party,
};
use resonance_game::{
    battle::{
        encounter::{Assets, PrepareOptions, fixtures::native_formation},
        results::Candidate,
        rewards::{self, EnemyReward, RewardInput},
    },
    field::{FieldInput, shop::Shop},
};
use std::{path::PathBuf, sync::Arc};

mod common;

const MODS: [&str; 7] = [
    "ghost-wolf",
    "haste",
    "martel-chamber",
    "echo-charm",
    "all-multiply",
    "unison-force",
    "unlock-limit",
];
const SHOPS: [(&str, &str); 4] = [
    ("echo-charm", "snow-white"),
    ("all-multiply", "halo"),
    ("unison-force", "marble-s"),
    ("unlock-limit", "belteon"),
];
fn press() -> FieldInput {
    FieldInput {
        pressed_buttons: [Button::Accept].into(),
        ..Default::default()
    }
}
fn purchase(
    resources: Arc<resonance_game::menu::Resources>,
    party: &mut Party,
    item: &items::Key,
    shop: &str,
) -> Result<()> {
    // Enter the original merchant service, whose sole adapter resolves its shop key.
    let key = Key::<resonance_content::menu_data::world_map::Shop>::new(format!("shops/{shop}"))?;
    let selector = u16::try_from(
        resources
            .files
            .document::<resonance_content::resources::NativeBindings<
                resonance_content::menu_data::world_map::Shop,
            >>("bindings/shops.jsonc")?
            .original(&key)?,
    )?;
    let mut events = common::merchant_request(&resources, selector, party.clone())?;
    let request = events
        .world
        .menu_request
        .take()
        .context("merchant did not request its menu")?;
    ensure!(
        request.target == resonance_events::menu::Target::Shop(key.clone()),
        "merchant selected wrong shop"
    );
    let mut page = Shop::open(
        key,
        resources.clone(),
        events.world.party.as_mut().unwrap(),
        request.operation,
        Default::default(),
        false,
    )?;
    let staged = events.world.party.as_mut().unwrap();
    for _ in 0..16 {
        page.step(FieldInput::default(), staged)?;
    }
    page.step(press(), staged)?;
    let index = page
        .rows
        .iter()
        .position(|row| &row.id == item)
        .context("example absent from real shop rows")?;
    for _ in 0..index {
        page.step(
            FieldInput {
                pressed_buttons: [Button::Down].into(),
                ..Default::default()
            },
            staged,
        )?;
        // Let any one-row scroll finish before the next button tap.
        for _ in 0..4 {
            page.step(FieldInput::default(), staged)?;
        }
    }
    let price = page.unit_price(item, staged);
    let before = staged.gald;
    page.step(press(), staged)?;
    page.step(press(), staged)?;
    ensure!(
        staged.items.get(item) == Some(&1) && staged.gald == before - price,
        "shop did not commit its displayed price"
    );
    *party = events.world.party.take().unwrap();
    Ok(())
}
fn updates(candidate: &mut Candidate, battle: &mut Battle, count: usize) -> Result<Vec<Cue>> {
    let mut cues = Vec::new();
    for _ in 0..count {
        cues.extend(candidate.world_update(battle, BattleInput::default())?);
    }
    Ok(cues)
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
        updates(candidate, battle, 1)?;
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
    let arte = library
        .catalogue::<resonance_content::arte::document::Entry>()?
        .key(id.index())?;
    let action = battle
        .prepared_technique(actor, id)
        .context("example technique has no prepared action")?
        .action;
    let quote = battle
        .technique_tp_cost(actor, action)
        .context("missing TP quote")?;
    ensure!(
        battle.technique_tp_cost(actor, action) == Some(quote),
        "display query changed the quote"
    );
    let tp = battle.actors()[actor.index()].tp;
    ensure!(
        battle.queue_technique_target(actor, action, target)?,
        "example command {arte} ({id}, action {action:?}, actor {actor:?}, target {target:?}) was rejected: current={:?}, enabled={}, admitted={}, target_eligible={}; {}",
        battle.technique_is_current(actor, id),
        battle.technique_enabled(actor, action),
        battle.technique_queue_admitted(actor, action),
        battle.technique_target_eligible(actor, action, target),
        actor_state(battle, actor)
    );
    // Manual control retains a menu queue until an actual player/action callback.
    let mut cues = candidate.world_update(
        battle,
        BattleInput::from(ActionRequest {
            actor,
            action,
            target,
        }),
    )?;
    for _ in 0..1200 {
        cues.extend(updates(candidate, battle, 1)?);
        if battle.activity(actor) == Activity::Idle
            && battle.pending_technique(actor).is_none()
            // Released spells keep their own clock after the caster recovers.
            && !battle.snapshot().actions.iter().any(|(_, owner, _)| *owner == actor)
        {
            ensure!(
                battle.actors()[actor.index()].tp == tp - u16::try_from(quote)?,
                "displayed and settled TP differ"
            );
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
    let base = PathBuf::from(
        std::env::var_os("RESONANCE_TEST_ASSETS").context("set RESONANCE_TEST_ASSETS")?,
    );
    let source = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../mods");
    let lloyd = ActorId::from_index(0)?;
    let raine = ActorId::from_index(1)?;
    let enemy = ActorId::from_index(2)?;
    let unmodded = common::menu_resources(common::gameplay(&Library::open(&base, &[])?, true)?)?;
    let selections = MODS.chunks(1).chain(std::iter::once(MODS.as_slice()));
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
        let resources = common::menu_resources(resonance_content::preparation::capture(
            &library,
            &[],
            || false,
            Diagnostics::new(true),
        )?)?;
        let files = &resources.files;
        let session = &resources.session;
        let menus = &resources.data;
        let mut party = Party::new(session, Default::default())?;
        let lloyd_key = library.native_key::<characters::Entry>(1)?;
        let raine_key = library.native_key::<characters::Entry>(4)?;
        party.formation = vec![lloyd_key.clone(), raine_key.clone()];
        party.field_leader = Some(lloyd_key.clone());
        party.gald = 100_000;
        party.settings.battle_controls.fill(0);
        if selected.contains(&"martel-chamber") {
            let ring = items::Key::new("items/momentum-ring")?;
            ensure!(
                !party.items.contains_key(&ring),
                "loading the mod granted the ring"
            );
            let boss = Assets::capture(
                &mut library.snapshot_with(files)?,
                menus,
                session,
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
                Diagnostics::new(true),
                &|| false,
            )?;
            let [spawn] = boss.enemies.spawns.as_slice() else {
                anyhow::bail!("the Glass Golem should fight alone");
            };
            let enemy = &boss.enemies.resources[spawn.resource];
            assert_eq!(enemy.monster.name, "Glass Golem");
            let reward =
                EnemyReward::from_monster(&enemy.monster_key, &enemy.monster, spawn.variant)?;
            assert_eq!(
                (&reward.drops[0], reward.drop_chances[0]),
                (&Some(ring.clone()), 100)
            );
            party = rewards::award(
                party,
                session,
                &boss.catalogue,
                &menus.titles,
                RewardInput {
                    enemies: &[reward],
                    formation_drops: &boss.enemies.formation_drops,
                    formation_count: 1,
                    maximum_combo: 0,
                    technical_smash_bonus: 0,
                    level_difference: 0,
                    modifiers: Default::default(),
                },
                GameplayRandom::new(1),
            )?
            .party;
            assert_eq!(party.items.get(&ring), Some(&1));
        }
        for (name, shop) in SHOPS {
            if !selected.contains(&name) {
                continue;
            }
            let item = items::Key::new(format!("items/{name}"))?;
            ensure!(
                !party.items.contains_key(&item),
                "loading the mod granted an item"
            );
            purchase(resources.clone(), &mut party, &item, shop)?;
        }
        for (source, name) in [
            ("martel-chamber", "momentum-ring"),
            ("echo-charm", "echo-charm"),
        ] {
            if selected.contains(&source) {
                let item = items::Key::new(format!("items/{name}"))?;
                let member = party.member_index(&lloyd_key).map_err(anyhow::Error::msg)?;
                party
                    .equip(session, member, &item)
                    .map_err(anyhow::Error::msg)?;
                ensure!(
                    party
                        .member(&lloyd_key)
                        .unwrap()
                        .equipment
                        .iter()
                        .flatten()
                        .any(|key| key == &item),
                    "acquired gear was not equipped"
                );
            }
        }
        for (name, owner, level) in [("ghost-wolf", &lloyd_key, 6), ("haste", &raine_key, 12)] {
            if !selected.contains(&name) {
                continue;
            }
            let arte = resonance_content::arte::document::Key::new(format!("battle/artes/{name}"))?;
            ensure!(
                !party.member(owner).unwrap().techniques.contains(&arte),
                "loading the mod granted an arte"
            );
            let index = party.member_index(owner).map_err(anyhow::Error::msg)?;
            party
                .raise_level(session, index, level, None, || 0)
                .map_err(anyhow::Error::msg)?;
            ensure!(
                party.member(owner).unwrap().techniques.contains(&arte),
                "normal level acquisition missed the arte"
            );
        }
        let basic_key = library.native_key::<resonance_content::arte::document::Entry>(1)?;
        if selected.contains(&"martel-chamber") || selected.contains(&"echo-charm") {
            let index = party.member_index(&lloyd_key).map_err(anyhow::Error::msg)?;
            let level = u8::try_from(
                library
                    .catalogue::<resonance_content::arte::document::Entry>()?
                    .get(&basic_key)?
                    .rules
                    .required_level,
            )?;
            party
                .raise_level(
                    session,
                    index,
                    level.max(party.members[index].level),
                    None,
                    || 0,
                )
                .map_err(anyhow::Error::msg)?;
            ensure!(
                party.members[index].techniques.contains(&basic_key),
                "normal level acquisition missed the native arte {basic_key} used to exercise equipment"
            );
        }
        let mut snapshot = library.snapshot_with(files)?;
        let audio =
            resonance_content::battle_audio::document::Catalogue::capture(&mut snapshot, &|| {
                false
            })?;
        let assets = Assets::capture(
            &mut snapshot,
            menus,
            session,
            &party,
            native_formation(&library, 2, 13, DefeatPolicy::ResumeEvent)?,
            Diagnostics::new(true),
            &|| false,
        )?;
        let mut sounds = resonance_content::battle_audio::Selection::default();
        let prepared = assets.prepare_fixture(
            menus,
            PrepareOptions {
                random_seed: 0x4153,
                story,
                ..Default::default()
            },
            |sound| audio.collect(&mut sounds, files.diagnostics(), sound),
            |rows| {
                for (index, (actor, setup)) in rows.iter_mut().enumerate() {
                    actor.position = [
                        if index < 2 {
                            0.
                        } else {
                            80. + (index - 2) as f32 * 500.
                        },
                        0.,
                        0.,
                    ];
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
        let catalogue = assets.catalogue.clone();
        let mut core = prepared.core;
        let mut candidate = Candidate::new(
            prepared.results,
            core.actors(),
            party,
            Default::default(),
            session.clone(),
            menus.clone(),
            catalogue,
        )?;
        ready(&mut candidate, &mut core, lloyd)?;
        let technique = |name: &str| -> Result<TechniqueId> {
            Ok(TechniqueId(u16::try_from(
                library
                    .catalogue::<resonance_content::arte::document::Entry>()?
                    .resolve(&Key::new(format!("battle/artes/{name}"))?)?,
            )?))
        };
        let basic_arte = TechniqueId(u16::try_from(
            library
                .catalogue::<resonance_content::arte::document::Entry>()?
                .resolve(&basic_key)?,
        )?);
        if selected.contains(&"ghost-wolf") {
            let cues = action(
                &mut candidate,
                &mut core,
                &library,
                lloyd,
                enemy,
                technique("ghost-wolf")?,
            )?;
            ensure!(
                cues.iter()
                    .filter(|cue| matches!(cue, Cue::Hit {owner, ..} if *owner == lloyd))
                    .count()
                    >= 2,
                "Ghost Wolf did not resolve both real contacts"
            );
        }
        if selected.contains(&"haste") {
            let cues = action(
                &mut candidate,
                &mut core,
                &library,
                raine,
                lloyd,
                technique("haste")?,
            )?;
            ensure!(
                core.actors()[lloyd.index()].haste.remaining() > 0,
                "Haste did not affect its selected ally"
            );
            let clock_sounds: Vec<_> = cues
                .iter()
                .filter_map(|cue| match cue {
                    Cue::Sound { actor, sound, .. } => Some((actor, sound)),
                    _ => None,
                })
                .collect();
            eprintln!("Haste clock sound events: {clock_sounds:?}");
            ensure!(
                clock_sounds.len() >= 23,
                "clock sound events were lost: {} events {clock_sounds:?}; {}",
                clock_sounds.len(),
                actor_state(&core, raine)
            );
            ensure!(
                !sounds.streams.is_empty() || !sounds.voices.is_empty(),
                "named voices were not selected"
            );
        }
        if selected.contains(&"martel-chamber") {
            ensure!(
                core.actors()[lloyd.index()]
                    .equipment
                    .combo_damage
                    .iter()
                    .any(|curve| curve.bonus_basis_points(1) == 30
                        && curve.bonus_basis_points(51) == 1500),
                "equipment combo policy did not reach the real actor"
            );
            ensure!(
                action(
                    &mut candidate,
                    &mut core,
                    &library,
                    lloyd,
                    enemy,
                    basic_arte
                )?
                .iter()
                .any(|cue| matches!(cue, Cue::Hit { owner, .. } if *owner == lloyd)),
                "equipped Momentum did not execute a real contact"
            );
        }
        if selected.contains(&"echo-charm") {
            let mut free = false;
            for _ in 0..32 {
                if core.free_arte_pending(lloyd) {
                    free = true;
                }
                action(
                    &mut candidate,
                    &mut core,
                    &library,
                    lloyd,
                    enemy,
                    basic_arte,
                )?;
                if free {
                    break;
                }
            }
            ensure!(free, "Echo never prepared and settled a free successor");
        }
        for (name, _) in SHOPS
            .into_iter()
            .filter(|(name, _)| selected.contains(name) && *name != "echo-charm")
        {
            ready(&mut candidate, &mut core, lloyd)?;
            let key = items::Key::new(format!("items/{name}"))?;
            let item = menus.item_ui_handle(&key)?;
            core.queue_item(resonance_battle::item::Release {
                user: lloyd,
                target: raine,
                item,
            })?;
            let mut released = false;
            for _ in 0..300 {
                let cues = updates(&mut candidate, &mut core, 1)?;
                if cues
                    .iter()
                    .any(|cue| matches!(cue, Cue::ItemReleased {user, ..} if *user == lloyd))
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
            ensure!(
                released && !candidate.persistent_party().items.contains_key(&key),
                "item release did not consume its actual keyed stack"
            );
            match name {
                "all-multiply" => {
                    ensure!(core.all_multiply_active(), "All-Multiply did not activate")
                }
                "unison-force" => ensure!(
                    core.unison_gauge() == resonance_battle::MAX_UNISON_GAUGE,
                    "Unison Force {key} (item {item}) did not fill the gauge: raw={}, saved={}, available={}, story={story}; {}",
                    core.unison_gauge(),
                    core.saved_unison_gauge(),
                    core.snapshot().unison_available,
                    actor_state(&core, lloyd)
                ),
                "unlock-limit" => ensure!(
                    core.actors()[raine.index()].overlimit.is_active(),
                    "Unlock Limit did not activate"
                ),
                _ => unreachable!(),
            }
            updates(&mut candidate, &mut core, 125)?;
        }
        let bytes = serde_json::to_vec(candidate.persistent_party())?;
        // Play without any of the examples, save, then enable the same layers again.
        let mut disabled: Party = serde_json::from_slice(&bytes)?;
        disabled.recover(&unmodded.session)?;
        let mut restored: Party = serde_json::from_slice(&serde_json::to_vec(&disabled)?)?;
        restored.recover(session)?;
        ensure!(
            serde_json::to_vec(&restored)? == bytes,
            "mod toggle changed party progress for {selected:?}"
        );
        ensure!(
            restored.formation == [lloyd_key.clone(), raine_key.clone()],
            "save changed owner identity"
        );
        for &name in selected {
            ensure!(
                String::from_utf8_lossy(&bytes).contains(name),
                "save lost a learned, equipped or discovered mod resource key"
            );
        }
        eprintln!("validated example context {context}");
    }
    Ok(())
}
