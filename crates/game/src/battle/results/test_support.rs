//! Shared CPU encounter preparation and lifecycle helpers for battle result tests.
use super::*;
use crate::battle::{
    command,
    encounter::{Assets, PrepareOptions},
    lifecycle,
    voice::Sound,
};
use resonance_battle::{BattleFrame, BattleInput, ButtonInput};
use resonance_content::diagnostics::Diagnostics;
use resonance_events::battle::DefeatPolicy;

pub(crate) fn native_key<T: resonance_content::resources::Resource>(
    session: &SessionData,
    selector: u32,
) -> Result<resonance_content::resources::Key<T>> {
    let namespace = session
        .namespace
        .as_ref()
        .context("fixture resource namespace is missing")?;
    namespace.native_key::<T>(selector)
}

pub(crate) fn native_handle<T: resonance_content::resources::Resource>(
    session: &SessionData,
    selector: u32,
) -> Result<u16> {
    Ok(u16::try_from(
        session
            .catalogue::<T>()?
            .resolve(&native_key(session, selector)?)?,
    )?)
}

pub(crate) fn formation_keys(session: &SessionData, selectors: &[u8]) -> Result<Vec<CharacterKey>> {
    selectors
        .iter()
        .map(|selector| native_key(session, u32::from(*selector)))
        .collect()
}

pub(super) fn edge() -> ButtonInput {
    ButtonInput {
        held: true,
        pressed: true,
        released: false,
    }
}

pub(crate) struct Display;
impl Presentation for Display {
    fn request(&mut self, _: Request, _: Option<&Results>, _: &Battle) -> Result<()> {
        Ok(())
    }
}

pub(crate) fn fixture(formation: &[u8], encounter: u16) -> Result<(Candidate, Battle, Party)> {
    let PreparedFixture {
        mut candidate,
        mut battle,
        field,
        ..
    } = prepared_fixture(formation, encounter, &[])?;
    enter_battle(&mut candidate, &mut battle)?;
    Ok((candidate, battle, field))
}

pub(crate) struct PreparedFixture {
    pub candidate: Candidate,
    pub battle: Battle,
    pub field: Party,
    pub lifecycle: crate::battle::lifecycle::Lifecycle,
}

pub(super) fn command_visit(
    f: &mut PreparedFixture,
    command: command::Input,
) -> Result<(BattleFrame, Vec<command::Event>)> {
    let frame = f.lifecycle.step(
        &mut f.battle,
        lifecycle::Input {
            command,
            ..Default::default()
        },
        &mut f.candidate,
        &mut Display,
    )?;
    Ok((frame, f.lifecycle.take_command_events()))
}

pub(crate) fn native_battle(actors: Vec<resonance_battle::Actor>) -> Result<Battle> {
    resonance_battle::PreparedBattle::new(
        actors
            .into_iter()
            .map(|actor| (actor, Default::default()))
            .collect(),
        Default::default(),
        1,
    )?
    .finish()
}

use crate::menu_fixture as native_source;

pub(crate) fn native_library() -> &'static resonance_content::library::Library {
    static SOURCE: std::sync::OnceLock<resonance_content::library::Library> =
        std::sync::OnceLock::new();
    SOURCE.get_or_init(|| native_source::library_with(|root| {
        crate::battle::party::projection_tests::extend_ex_source(root)?;
        use native_source::{arte, character, item, write};
        use serde_json::json;
        let party_path = root.join(resonance_content::session::PARTY_RULES);
        let mut rules: serde_json::Value = serde_json::from_slice(&std::fs::read(&party_path)?)?;
        rules["experience"] = json!([0,0,10,30]);
        write(root, resonance_content::session::PARTY_RULES, &rules)?;
        for id in 1..=9 {
            let path=character(id).entry_path();
            let mut row: serde_json::Value = serde_json::from_slice(&std::fs::read(root.join(&path))?)?;
            row["native_role"] = serde_json::to_value(Character::try_from(id)?)?;
            row["initial"]["stats"] = json!({"hp":100,"tp":20,"strength":3,"defense":4,"intelligence":5,"evasion":6,"accuracy":7});
            row["initial"]["experience"]=json!(8);
            row["initial"]["luck"]=json!(10);
            row["initial"]["equipment"]=json!({});
            row["initial"]["techniques"]=json!([]);
            row["growth"]=json!({"hp":[1,2],"tp":[1,2],"strength":[0.1,0.2],"defense":[0.1,0.2],"intelligence":[0.1,0.2],"evasion":[0.1,0.2],"accuracy":[0.1,0.2]});
            write(root,&path,&row)?;
            write(root,&format!("{}/learning.jsonc",character(id)),&json!({(arte(2).to_string()):0,(arte(1).to_string()):1}))?;
        }
        use resonance_content::menu_data::ex_effect as ex;
        use crate::battle::party::projection_tests::{effect,skill};
        for (capability, owners, required) in [
            (ex::HP_GROWTH,vec![1],vec![1,2]), (ex::TP_GROWTH,vec![1],vec![1,6]),
            (ex::ITEM_FINDER,vec![2],vec![1,2]), (ex::GALD_FINDER,vec![2],vec![1,6]),
            (ex::SPIRIT_HEALER,vec![5],vec![1,2]), (ex::INCREASE_EXPERIENCE,vec![6,9],vec![1,2]),
            (ex::TOUGH_EXPERIENCE,vec![7],vec![1,2]),
        ] {
            let key=effect(capability);
            write(root,&key.entry_path(),&json!({"text":{"name":key.as_str(),"description":""},"effects":[capability],"combinations":[{"characters":owners.iter().map(|&id|character(id)).collect::<Vec<_>>(),"requires":required.into_iter().map(skill).collect::<Vec<_>>()}]}))?;
            for owner in owners { let path=character(owner).entry_path(); let mut row:serde_json::Value=serde_json::from_slice(&std::fs::read(root.join(&path))?)?; row["ex"]["compounds"].as_array_mut().unwrap().push(json!(key)); write(root,&path,&row)?; }
        }
        write(root,&effect(ex::HAPPINESS).entry_path(),&json!({"text":{"name":"Happiness","description":""},"effects":[ex::HAPPINESS]}))?;
        write(root,"costumes/reward-inactive-alt/costume.jsonc",&json!({"character":character(4)}))?;
        let path=character(4).entry_path();
        let mut row:serde_json::Value=serde_json::from_slice(&std::fs::read(root.join(&path))?)?;
        row["ex"]["levels"]["4"][3]=json!(effect(ex::HAPPINESS));
        write(root,&path,&row)?;
        for owner in 1..=9 {
            let mut bindings = BTreeMap::new();
            for id in 0..=28 {
                let key = if id == 0 { format!("titles/test-{owner}") } else { format!("titles/test-{owner}-{id:02}") };
                write(root, &format!("{key}/title.jsonc"), &json!({"character":character(owner),"text":{"name":format!("Title {id}"),"description":""}}))?;
                bindings.insert(id, key);
            }
            let path = root.join("bindings/titles.jsonc");
            let mut owners: BTreeMap<String, serde_json::Value> = serde_json::from_slice(&std::fs::read(path)?)?;
            owners.insert(character(owner).as_str().into(), serde_json::to_value(bindings)?);
            write(root, "bindings/titles.jsonc", &owners)?;
        }
        for id in (1..=50).chain([238,239,288,330,366,375,444]) {
            let entry = item(id).entry_path();
            let mut value: serde_json::Value = if root.join(&entry).is_file() {
                serde_json::from_slice(&std::fs::read(root.join(&entry))?)?
            } else { json!({"category":"article","characters":"all","stack_limit":20,"text":{"name":format!("Item {id}"),"description":""}}) };
            use resonance_content::items::{BattlePolicy, BattleUse};
            let effect = match id {
                1 => Some(BattleUse::Recover {hp:30,tp:0,party:false}),
                13 => Some(BattleUse::AntiMagic), 14 => Some(BattleUse::Flare),
                18 => Some(BattleUse::PhysicalAilmentGuard), 37 => Some(BattleUse::Scan),
                38 => Some(BattleUse::AllDivide), 39 => Some(BattleUse::Hourglass),
                44 => Some(BattleUse::Quartz {element:resonance_content::menu_data::Element::Water}),
                _ => None,
            };
            value["battle_use"] = serde_json::to_value(effect.map(|effect| BattlePolicy {
                effect,
                records_gel_use: id == 1,
                records_potion_use: matches!(id, 14 | 18),
            }))?;
            write(root,&entry,&value)?;
        }
        for (id,category) in [(1,"charm"),(2,"ring"),(3,"dual_blades"),(4,"armor"),(5,"helmet"),(6,"shield")] {
            write(root,&format!("items/reward-{id}/item.jsonc"),&json!({"category":category,"characters":"all","stack_limit":20,"text":{"name":format!("Reward gear {id}"),"description":"","details":""}}))?;
        }
        write(root,"bindings/items.jsonc",&(1..=50).chain([238,239,288,330,366,375,444]).map(|id|(id.to_string(),item(id))).collect::<BTreeMap<_,_>>())?;
        for id in [1,2,223,224] {
            let rules = resonance_content::arte::Definition {
                required_level: if id <= 2 { 2 } else { 1 },
                learn_on_level_up: id == 1,
                ..Default::default()
            };
            write(root,&arte(id).entry_path(),&json!({"action":"battle/artes/test","rules":rules,"text":{"name":format!("Technique {id}"),"description":""}}))?;
        }
        write(root,"bindings/artes.jsonc",&(1..=12).chain([223,224]).map(|id|(id.to_string(),arte(id))).collect::<BTreeMap<_,_>>())?;
        for id in [0,1,15,19] {
            write(root,&format!("battle/formations/test-{id}/formation.jsonc"),&json!({"actors":[]}))?;
        }
        write(root,"battle/arenas/test/arena.jsonc",&json!({"light_position":[0,1,0],"layers":[{"name":"fixture","model":{"mesh":"fixture/arena.glb"}}]}))?;
        write(root,"bindings/arenas.jsonc",&json!({"13":"battle/arenas/test"}))?;
        write(root,"bindings/formations.jsonc",&[0,1,15,19].into_iter().map(|id|(id.to_string(),format!("battle/formations/test-{id}"))).collect::<BTreeMap<_,_>>())?;
        write(root,"cooking/recipes/test-0/recipe.jsonc",&json!({"order":0,"text":{"name":"Meal","description":""},
            "effects":resonance_content::menu_data::MealEffect::ALL,"required":[item(1)],
            "cooks":(1..=9).map(|id|(character(id),json!({"stars":1,"recovery":[40,40,40]}))).collect::<BTreeMap<_,_>>()
        }))?;
        write(root,"models/previews/test/model.jsonc",&json!({"parts":[{"mesh":"models/previews/test/model.glb"}]}))?;
        write(root,"monsters/test-0/monster.jsonc",&json!({
            "number":1,"name":"Enemy","location":"","category":"","unseen_count_group":0,
            "statistics":[{"hp":1,"tp":0,"initial_hp":0,"initial_tp":0,"attack":0,"thrust":0,"defense":0,"intelligence":0,"accuracy":0,"evasion":0,"luck":0,"level":1,"experience":0,"gald":0}],
            "drops":[null,null],"drop_chances":[0,0],"grade":0,"steal":null,"steal_chance":0,"attack_element":null,"preview":"models/previews/test"
        }))?;
        write(root,"bindings/monsters.jsonc",&json!({"0":"monsters/test-0"}))?;
        Ok(())
    }).unwrap().1)
}

pub(crate) fn native_session() -> &'static SessionData {
    static SESSION: std::sync::OnceLock<SessionData> = std::sync::OnceLock::new();
    SESSION.get_or_init(|| {
        SessionData::load(&native_source::files(native_library()).unwrap()).unwrap()
    })
}

/// Small native encounter shared by result arithmetic and lifecycle boundary tests.
pub(crate) fn native_fixture(
    formation: &[u8],
    configure: impl FnOnce(&mut Party, &SessionData, &mut MenuData) -> Result<()>,
    prepare: impl FnOnce(Vec<resonance_battle::Actor>, &mut Setup) -> Result<Battle>,
) -> Result<PreparedFixture> {
    use crate::battle::{lifecycle::Lifecycle, party, rewards};
    use resonance_battle::{Control, Side};
    let files = native_source::files(native_library())?;
    let mut session = native_session().clone();
    let catalogue = Catalogue::load(&files)?;
    let mut menus = session
        .rules
        .clone()
        .context("missing fixture menu rules")?;
    let mut field = Party::new(&session, Default::default())?;
    field.formation = formation
        .iter()
        .map(|id| native_key::<CharacterEntry>(&session, u32::from(*id)))
        .collect::<Result<_>>()?;
    field.field_leader = field.formation.first().cloned();
    configure(&mut field, &session, Arc::make_mut(&mut menus))?;
    session.rules = Some(menus.clone());
    field.bind_rules(&session);
    let roster = field
        .formation
        .iter()
        .take(4)
        .enumerate()
        .map(|(slot, character)| Ok((ActorId::from_index(slot)?, character.clone())))
        .collect::<Result<Vec<_>>>()?;
    let mut actors = roster
        .iter()
        .map(|(_, character)| {
            let member = field
                .member(character)
                .context("fixture member is missing")?;
            let role = session
                .catalogue::<CharacterEntry>()?
                .get(character)?
                .native_role;
            party::actor(
                &party::loadout(&menus, member, role)?,
                member,
                Control::Manual,
                [0.; 3],
                0.,
            )
        })
        .collect::<Result<Vec<_>>>()?;
    let enemy_id = ActorId::from_index(actors.len())?;
    let mut enemy = actors[0].clone();
    enemy.side = Side::Enemy;
    enemy.control = Control::Enemy;
    actors.push(enemy);
    let mut setup = Setup {
        devils_arms_unlocked: false,
        species_history: field.battles.species_history,
        enemies: vec![PreparedEnemy {
            actor: enemy_id,
            level: 1,
            grade: 0,
            steal: None,
            steal_chance: 0,
            reward: rewards::EnemyReward {
                monster: native_key::<resonance_content::monster::Monster>(&session, 0)?,
                experience: 0,
                gald: 0,
                drops: [None, None],
                drop_chances: [0; 2],
                bonus_drops: Default::default(),
            },
        }],
        level_difference: 0,
        actors: roster,
        formation: native_key::<resonance_content::battle_rules::Formation>(&session, 1)?,
        formation_count: 1,
        formation_drops: Vec::new(),
        hunting_symbol: None,
        lineups: None,
        fixed_result_view: false,
        style: ResultStyle {
            play_music: false,
            celebrate: false,
            victory_performance: true,
        },
        story: 0,
        colette_state: ColetteState::Normal,
        victory_story_flags: [false; 2],
        groups: vec![],
        performances: vec![],
        postures: vec![],
        victory_voices: Default::default(),
    };
    let battle = prepare(actors, &mut setup)?;
    let candidate = Candidate::new(
        setup,
        battle.actors(),
        field.clone(),
        Default::default(),
        Arc::new(session),
        menus,
        Arc::new(catalogue),
    )?;
    Ok(PreparedFixture {
        candidate,
        battle,
        field,
        lifecycle: Lifecycle::new(None),
    })
}

pub(crate) fn prepared_fixture(
    formation: &[u8],
    encounter: u16,
    techniques: &[(u8, u16)],
) -> Result<PreparedFixture> {
    prepared_fixture_with_party(formation, encounter, techniques, |_, _, _| Ok(()))
}

pub(crate) fn prepared_fixture_with_party(
    formation: &[u8],
    encounter: u16,
    techniques: &[(u8, u16)],
    configure: impl FnOnce(&mut Party, &SessionData, &MenuData) -> Result<()>,
) -> Result<PreparedFixture> {
    prepared_fixture_with_story(formation, encounter, techniques, 2500, configure)
}

pub(crate) fn prepared_fixture_with_story(
    formation: &[u8],
    encounter: u16,
    techniques: &[(u8, u16)],
    story: i32,
    configure: impl FnOnce(&mut Party, &SessionData, &MenuData) -> Result<()>,
) -> Result<PreparedFixture> {
    load_fixture(
        formation,
        encounter,
        techniques,
        Diagnostics::default(),
        |party, session, menus, _, _| configure(party, session, menus),
    )?
    .prepare(story, |sound| Ok(Some(sound)))
}

pub(crate) struct LoadedFixture {
    pub inputs: Assets,
    pub(super) modification: tempfile::TempDir,
    pub(super) party: Party,
    pub(in crate::battle) session: Arc<SessionData>,
    pub(super) menus: Arc<MenuData>,
    pub(super) catalogue: Arc<Catalogue>,
}

pub(crate) fn load_fixture(
    formation: &[u8],
    encounter: u16,
    techniques: &[(u8, u16)],
    diagnostics: Diagnostics,
    configure: impl FnOnce(
        &mut Party,
        &SessionData,
        &MenuData,
        &mut resonance_content::library::Snapshot,
        &std::path::Path,
    ) -> Result<()>,
) -> Result<LoadedFixture> {
    let root = std::env::var_os("RESONANCE_TEST_ASSETS")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../local/cooked")
        });

    let load = |library: &resonance_content::library::Library| -> Result<_> {
        let files =
            resonance_content::preparation::capture(library, &[], || false, diagnostics.clone())?;
        let session = Arc::new(SessionData::load(&files)?);
        let menus = session
            .rules
            .clone()
            .context("missing fixture menu rules")?;
        Ok((session, menus))
    };
    let mut library = resonance_content::library::Library::open(&root, &[])?;
    let (mut session, mut menus) = load(&library)?;
    let mut party = Party::new(&session, Default::default())?;
    party.formation = formation_keys(&session, formation)?;
    party.field_leader = party.formation.first().cloned();
    party.settings.battle_controls = [0; 4];
    for character in party.formation.clone() {
        let index = party.member_index(&character).map_err(anyhow::Error::msg)?;
        party
            .raise_level(&session, index, 30, None, || 7)
            .map_err(anyhow::Error::msg)?;
    }
    for member in &mut party.members {
        member.techniques.clear();
        member.disabled_techniques.clear();
        member.shortcuts = [None, None, None, None];
        member.assist_shortcuts = [None, None];
        member.ex_skills = [None, None, None, None];
        member.compound_ex_skills.clear();
        member.recent_compound_ex_skills.clear();
    }
    party
        .change_item(&session, &native_key(&session, 1)?, 2)
        .map_err(anyhow::Error::msg)?;
    party
        .change_item(&session, &native_key(&session, 37)?, 4)
        .map_err(anyhow::Error::msg)?;
    for &(character, technique) in techniques {
        let owner = native_key::<CharacterEntry>(&session, u32::from(character))?;
        let index = party.member_index(&owner).map_err(anyhow::Error::msg)?;
        party.members[index]
            .techniques
            .insert(native_key(&session, u32::from(technique))?);
    }
    let modification = tempfile::tempdir()?;
    configure(
        &mut party,
        &session,
        &menus,
        &mut library.snapshot(),
        modification.path(),
    )?;
    if modification
        .path()
        .read_dir()?
        .next()
        .transpose()?
        .is_some()
    {
        library = resonance_content::library::Library::open(
            &root,
            &[resonance_content::library::Mod {
                name: "battle fixture edits".into(),
                root: modification.path().into(),
            }],
        )?;
        (session, menus) = load(&library)?;
    }
    party.bind_rules(&session);
    party.validate(&session)?;
    let inputs = Assets::capture(
        &mut library.snapshot(),
        &menus,
        &session,
        &party,
        crate::battle::encounter::fixtures::native_formation(
            &library,
            u32::from(encounter),
            13,
            DefeatPolicy::ResumeEvent,
        )?,
        diagnostics,
        &|| false,
    )?;
    let catalogue = inputs.catalogue.clone();
    Ok(LoadedFixture {
        inputs,
        modification,
        party,
        session,
        menus,
        catalogue,
    })
}

impl LoadedFixture {
    pub fn prepare(
        self,
        story: i32,
        sound: impl FnMut(Sound) -> Result<Option<resonance_battle::Sound>>,
    ) -> Result<PreparedFixture> {
        let Self {
            inputs,
            modification: _modification,
            party,
            session,
            menus,
            catalogue,
        } = self;
        let prepared = inputs.prepare(
            &menus,
            PrepareOptions {
                hunting_symbol: None,
                event_flags: Default::default(),
                random_seed: 0x2345,
                field: Some(native_key(&session, 332)?),
                world_music: 0,
                story,
                colette_state: 0,
                devils_arms_unlocked: false,
                victory_story_flags: [true; 2],
                overlimit_boost: false,
            },
            sound,
        )?;
        let lifecycle = prepared.lifecycle;
        let candidate = Candidate::new(
            prepared.results,
            prepared.core.actors(),
            party.clone(),
            Default::default(),
            session,
            menus,
            catalogue,
        )?;
        Ok(PreparedFixture {
            candidate,
            battle: prepared.core,
            field: party,
            lifecycle,
        })
    }
}

pub(crate) fn step(
    candidate: &mut Candidate,
    battle: &mut Battle,
) -> Result<resonance_battle::BattleFrame> {
    let cues = candidate.world_update(battle, BattleInput::default())?;
    Ok(battle.publish(cues))
}

pub(crate) fn enter_battle(candidate: &mut Candidate, battle: &mut Battle) -> Result<()> {
    for _ in 0..600 {
        let frame = step(candidate, battle)?;
        if battle.phase() == resonance_battle::BattlePhase::Combat && !frame.clock.paused() {
            return Ok(());
        }
        ensure!(!battle.is_diagnostic(), "battle entry entered diagnostics");
    }
    anyhow::bail!("battle entry did not enable actor control")
}

pub(crate) fn escape(candidate: &mut Candidate, battle: &mut Battle) -> Result<BattleOutcome> {
    // Isolate the persistent finish boundary from the authored escape timeline.
    // Actual event/once-only commit is covered by the existing Completed tests.
    battle.recognize_escape(true)?;
    ensure!(
        battle.recognize_result() == Some(BattleResult::Escaped),
        "escape not recognized"
    );
    candidate.recorded_escape = true;
    candidate.party.battles.record_escape();
    battle
        .finish_result()?
        .outcome
        .context("missing escape outcome")
}
