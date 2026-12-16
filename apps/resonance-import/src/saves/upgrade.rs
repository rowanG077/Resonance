//! Change only fields whose representation changed. The current Checkpoint
//! decoder checks the complete result, including data carried through verbatim.
use anyhow::{Context, Result, ensure};
use resonance_content::{
    appearance, arte, battle_rules, characters, cooking, costumes, ex_skills, field, figurine,
    items,
    library::Library,
    menu_data::world_map,
    monster,
    overworld::landmarks,
    resources::{NativeBindings, Resource},
    skit, titles,
};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};
use symphonia_constants::{FieldId, PartyCharacterId, RecipeId};

type Record = Map<String, Value>;

fn object(value: &mut Value) -> Result<&mut Record> {
    value.as_object_mut().context("expected save object")
}

fn required<'a>(row: &'a mut Record, name: &str) -> Result<&'a mut Value> {
    row.get_mut(name).with_context(|| format!("missing {name}"))
}

fn number(value: &Value) -> Result<u32> {
    Ok(value
        .as_u64()
        .context("expected unsigned selector")?
        .try_into()?)
}

fn binding<T: Resource>(library: &Library) -> impl Fn(u32) -> Result<String> {
    |id| Ok(library.native_asset(T::FAMILY, id)?.key)
}

fn owned<'a, T: Resource>(
    library: &'a Library,
    path: &str,
    owner: &characters::Key,
) -> Result<impl Fn(u32) -> Result<String> + 'a + use<'a, T>> {
    let bindings = library
        .document::<BTreeMap<characters::Key, NativeBindings<T>>>(path)?
        .get(owner)
        .with_context(|| format!("{path} lacks {owner}"))?;
    Ok(|id| bindings.target(id).map(ToString::to_string))
}

fn key(value: &mut Value, lookup: impl Fn(u32) -> Result<String>) -> Result<()> {
    *value = Value::String(lookup(number(value)?)?);
    Ok(())
}

fn keys(value: &mut Value, lookup: impl Fn(u32) -> Result<String>) -> Result<()> {
    for entry in value.as_array_mut().context("expected selector list")? {
        key(entry, &lookup)?;
    }
    Ok(())
}

// Zero signifies an empty slot only for these fixed-size equipment/ability arrays.
fn slots(value: &mut Value, lookup: impl Fn(u32) -> Result<String>) -> Result<()> {
    for entry in value.as_array_mut().context("expected slot list")? {
        if number(entry)? == 0 {
            *entry = Value::Null;
        } else {
            key(entry, &lookup)?;
        }
    }
    Ok(())
}

// Some old tables were dense arrays indexed by character or recipe. Others
// were sparse maps keyed by an explicit native selector.
fn reindex(value: &mut Value, lookup: impl Fn(u32) -> Result<String>) -> Result<()> {
    let mut result = Record::new();
    let mut insert = |id, entry| {
        let name = lookup(id)?;
        ensure!(
            result.insert(name, entry).is_none(),
            "duplicate target for selector {id}"
        );
        Ok::<_, anyhow::Error>(())
    };
    match value.take() {
        Value::Array(values) => {
            for (index, entry) in values.into_iter().enumerate() {
                insert(index.try_into()?, entry)?;
            }
        }
        Value::Object(values) => {
            for (id, entry) in values {
                insert(id.parse()?, entry)?;
            }
        }
        _ => anyhow::bail!("expected indexed table"),
    }
    *value = Value::Object(result);
    Ok(())
}

fn character_id(index: u32) -> Result<u32> {
    Ok(PartyCharacterId::from_index(index.try_into()?)?.into())
}

fn member(
    member: &mut Record,
    owner: PartyCharacterId,
    library: &Library,
    story_flags: Option<&BTreeSet<u16>>,
) -> Result<()> {
    let character = library.native_key::<characters::Entry>(owner.into())?;
    let title = owned::<titles::Entry>(library, "bindings/titles.jsonc", &character)?;
    let costume = owned::<costumes::Entry>(library, "bindings/costumes.jsonc", &character)?;
    let compound =
        owned::<ex_skills::Skill>(library, "bindings/compound-ex-skills.jsonc", &character)?;
    let arte = |id| {
        // The released importer shipped this additional arte with a fixed ID.
        if id == 260 {
            Ok("battle/artes/ghost-wolf".to_owned())
        } else {
            binding::<arte::document::Entry>(library)(id)
        }
    };
    member.insert("character".into(), json!(character));
    key(member.entry("title").or_insert(json!(1)), &title)?;
    keys(member.entry("titles").or_insert(json!([1])), &title)?;
    let selected = member.entry("costume").or_insert(json!(0));
    // Early v10 saves initialized every character in costume zero. Follow
    // v10's one-time Presea correction without replacing a chosen outfit.
    if let Some(flags) = story_flags
        && owner == PartyCharacterId::Presea
        && number(selected)? == 0
    {
        *selected = json!(appearance::story_costume(owner.into(), 0, flags));
    }
    key(selected, costume)?;
    slots(
        required(member, "equipment")?,
        binding::<items::Entry>(library),
    )?;
    slots(required(member, "shortcuts")?, arte)?;
    slots(
        member.entry("ex_skills").or_insert(json!([0, 0, 0, 0])),
        binding::<ex_skills::Skill>(library),
    )?;
    keys(required(member, "techniques")?, arte)?;
    if let Some(disabled) = member.get_mut("disabled_techniques") {
        keys(disabled, arte)?;
    }
    for name in ["compound_ex_skills", "recent_compound_ex_skills"] {
        if let Some(skills) = member.get_mut(name) {
            keys(skills, &compound)?;
        }
    }
    if let Some(uses) = member.get_mut("technique_uses") {
        reindex(uses, arte)?;
    }
    if let Some(unison) = member.get_mut("unison_arte").filter(|v| !v.is_null()) {
        key(unison, arte)?;
    }
    if let Some(bindings) = member.get_mut("arte_bindings") {
        for entry in bindings.as_array_mut().context("expected arte bindings")? {
            key(required(object(entry)?, "technique")?, arte)?;
        }
    }
    let assists = member
        .entry("assist_shortcuts")
        .or_insert(json!([null, null]));
    for shortcut in assists
        .as_array_mut()
        .context("expected assist shortcuts")?
        .iter_mut()
        .filter(|v| !v.is_null())
    {
        let shortcut = object(shortcut)?;
        key(required(shortcut, "character")?, |index| {
            binding::<characters::Entry>(library)(character_id(index)?)
        })?;
        key(required(shortcut, "technique")?, arte)?;
    }
    reindex(
        member
            .entry("cooking")
            .or_insert_with(|| json!(vec![0u8; RecipeId::ALL.len()])),
        binding::<cooking::Recipe>(library),
    )?;
    member.entry("technique_balance").or_insert(json!(0));
    member.entry("strategy").or_insert(json!([0, 0, 0]));
    member.entry("ex_gems").or_insert(json!([0, 0, 0, 0]));
    Ok(())
}

fn numeric_party(party: &mut Record, flags: &BTreeSet<u16>, library: &Library) -> Result<()> {
    let initialized = party
        .remove("story_costumes_initialized")
        .unwrap_or(Value::Bool(false));
    let story_flags = (!initialized.as_bool().context("invalid costume state")?).then_some(flags);
    let members = required(party, "members")?
        .as_array_mut()
        .context("expected members")?;
    ensure!(
        members.len() == PartyCharacterId::ALL.len(),
        "invalid member count"
    );
    for (owner, row) in PartyCharacterId::ALL.into_iter().zip(members) {
        member(object(row)?, owner, library, story_flags).with_context(|| format!("{owner:?}"))?;
    }
    let character = binding::<characters::Entry>(library);
    let member_index = |index| character(character_id(index)?);
    let item = binding::<items::Entry>(library);
    key(party.entry("field_leader").or_insert(json!(1)), &character)?;
    keys(required(party, "formation")?, &character)?;
    if let Some(presets) = party
        .get_mut("strategy_presets")
        .and_then(Value::as_array_mut)
    {
        for preset in presets {
            reindex(required(object(preset)?, "members")?, member_index)?;
        }
    }
    reindex(required(party, "items")?, &item)?;
    for name in ["found_items", "recent_items"] {
        keys(required(party, name)?, &item)?;
    }
    keys(
        party.entry("viewed_skits").or_insert(json!([])),
        binding::<skit::document::Definition>(library),
    )?;
    reindex(
        party.entry("monsters").or_insert(json!({})),
        binding::<monster::Monster>(library),
    )?;
    let figures = party.entry("figurines").or_insert(json!([]));
    let mut reserved = Vec::new();
    let mut unlocked = Vec::new();
    for value in figures.as_array().context("expected figurines")? {
        let id = number(value)?;
        if (288..328).contains(&id) {
            reserved.push(id);
        } else {
            unlocked.push(binding::<figurine::Figurine>(library)(id)?);
        }
    }
    *figures = json!(unlocked);
    party.insert("figurine_reserved_flags".into(), json!(reserved));

    let travel = object(required(party, "travel")?)?;
    let location = binding::<landmarks::Landmark>(library);
    if let Some(current) = travel.get_mut("current_location").filter(|v| !v.is_null()) {
        key(current, &location)?;
    }
    keys(required(travel, "visited_locations")?, location)?;
    keys(
        required(travel, "visited_shops")?,
        binding::<world_map::Shop>(library),
    )?;
    keys(
        travel.entry("saved_formation").or_insert(json!([])),
        &character,
    )?;

    let cooking = object(
        party
            .entry("cooking")
            .or_insert(json!({"known":1,"recipe":0,"chef":0,"full":false})),
    )?;
    let recipe = binding::<cooking::Recipe>(library);
    let known = number(required(cooking, "known")?)?;
    let recipes = (0..u32::BITS)
        .filter(|i| known & (1 << i) != 0)
        .map(&recipe)
        .collect::<Result<Vec<_>>>()?;
    // ForgetRecipe in v10 could leave a forgotten recipe selected.
    let selected = recipe(number(required(cooking, "recipe")?)?)?;
    cooking.insert(
        "recipe".into(),
        json!(recipes.contains(&selected).then_some(selected)),
    );
    cooking.insert("known".into(), json!(recipes));
    key(required(cooking, "chef")?, member_index)?;

    let battles = object(required(party, "battles")?)?;
    for name in ["participation", "kills", "deaths", "items"] {
        reindex(required(battles, name)?, member_index)?;
    }
    if let Some(previous) = battles
        .get_mut("previous_formation")
        .filter(|v| !v.is_null())
    {
        key(previous, binding::<battle_rules::Formation>(library))?;
    }
    if let Some(symbol) = battles.get_mut("hunting_symbol").filter(|v| !v.is_null()) {
        key(symbol, binding::<field::document::Model>(library))?;
    }
    Ok(())
}

fn defaults(party: &mut Record) -> Result<()> {
    let settings = object(required(party, "settings")?)?;
    settings
        .entry("learn_both_arte_paths")
        .or_insert(json!(false));
    let battles = object(required(party, "battles")?)?;
    battles.entry("formation_count").or_insert(json!(0));
    battles.entry("hunting_streak").or_insert(json!(0));
    if battles.get("death_this_run").is_none_or(Value::is_null) {
        let died = object(required(battles, "deaths")?)?
            .values()
            .any(|count| count.as_u64().is_some_and(|n| n > 0));
        battles.insert("death_this_run".into(), json!(died));
    }
    for monster in object(required(party, "monsters")?)?.values_mut() {
        let monster = object(monster)?;
        monster.entry("weakness_known").or_insert(json!(false));
        monster.entry("resistance_known").or_insert(json!(false));
    }
    Ok(())
}

pub(super) fn checkpoint(state: &mut Value, version: u32, library: &Library) -> Result<()> {
    let state = object(state)?;
    ensure!(state.len() == 1, "expected one scene");
    let (kind, scene) = state.iter_mut().next().context("missing scene")?;
    let scene = object(scene)?;
    let progress = object(required(scene, "progress")?)?;
    match version {
        10 => {
            let flags = serde_json::from_value(required(progress, "event_flags")?.clone())?;
            progress.insert("script_assets".into(), json!([]));
            numeric_party(object(required(progress, "party")?)?, &flags, library)?;
        }
        30 => {
            let cells = progress
                .remove("legacy_assets")
                .context("missing saved script asset cells")?;
            progress.insert("script_assets".into(), cells);
        }
        _ => anyhow::bail!("unsupported save version {version}"),
    }
    let party = object(required(progress, "party")?)?;
    defaults(party)?;
    if version == 10 {
        match kind.as_str() {
            "field" => {
                let cleared = required(party, "new_game_plus")?["cleared"] == true;
                let id = number(&scene.remove("map_id").context("missing map_id")?)?;
                let field = library.native_key::<field::document::Definition>(id)?;
                scene.insert("field".into(), json!(field));
                scene
                    .entry("allow_incomplete_scripts")
                    .or_insert(json!(false));
                // This was exactly the v10 clear-checkpoint predicate.
                if id == u32::from(FieldId::NewGameSettings) && cleared {
                    scene.insert("new_game_plus".into(), json!(true));
                }
            }
            "world" => {
                // In v10 the live world checkpoint took precedence over the
                // party's last world-entry snapshot.
                let world = scene.remove("state").context("missing world state")?;
                let travel = required(scene, "progress")?
                    .pointer_mut("/party/travel")
                    .context("missing travel")?;
                object(travel)?.insert("overworld".into(), world);
            }
            _ => anyhow::bail!("unknown scene {kind}"),
        }
    }
    Ok(())
}
