//! Check a composed installation with the same hosts used at scene entry.
//! Compilers get one immutable set of modules for the selected language.
use crate::{
    authored::{self, ScriptKind, script_kind},
    field::PreparedProgram,
    menu::script::Catalog,
    overworld::scripts::Rules,
    prelude::*,
};
use resonance_content::{
    battle_event::document::Definition as BattleEvent,
    field::document::Definition,
    library::{Capture, ordered},
    menu_screen,
    model_behavior::PreparedBehavior,
    model_preview::ModelPreview,
    overworld::{Landmark, document as world, landmarks::LocationEvent},
    preparation::{self, JSON_LIMIT},
    prepared::ScriptSources,
    scenario,
    skit::document as skits,
};
use resonance_events::authored::{bind_landmark, check_skit};

/// Validate roots and their references without activating any scene or device.
pub fn check_library(library: &Library) -> Result<()> {
    let mut snapshot = library.prepare(Diagnostics::new(true), &|| false);
    menu_screen::capture_images(&mut snapshot)?;
    let sources = preparation::scripts(&mut snapshot)?;
    let catalog = Catalog::from_sources(library, &sources)?;
    let capture = snapshot.concurrent();
    check_events(&catalog, &sources, &capture)?;
    let mut view = capture.view();
    catalog.check_installation(&mut view)?;

    // Link scripts first so a broken entry reports its own path even in a
    // partial installation. Then check the same data needed for a new game.
    library.check_menu()?;
    let session = SessionData::prepare(library, view.diagnostics())?;
    Party::new(&session, Default::default())
        .and_then(|party| party.validate(&session))
        .with_context(|| {
            library.property_context(resonance_content::session::PARTY_RULES, r#"$["initial"]"#)
        })
}

pub(crate) fn check_events(
    catalog: &Catalog,
    sources: &ScriptSources,
    capture: &Capture,
) -> Result<()> {
    let snapshot = &mut capture.view();
    let mut resources = catalog.event_resources()?;
    // A standalone field pack may omit the world. Once either world root is
    // present, its rules must satisfy the actual host, including asset links.
    let world = world::present(snapshot)?;
    if world || sources.iter().any(|(name, _)| name == Rules::MODULE) {
        let rules = Rules::prepare(sources).context("prepare world::rules")?;
        authored::prepare_resources(rules.program(), &mut resources)
            .context("link world::rules")?;
    }
    if world {
        let definition = world::capture_root(snapshot)?;
        scenario::capture_program(snapshot, &definition.script)?;
    }

    let mut programs = BTreeMap::new();
    for (name, source) in sources.iter() {
        if name != Rules::MODULE && script_kind(name, source)? == ScriptKind::Field {
            let program = authored::prepare_program(name, sources, &mut resources)
                .with_context(|| format!("prepare field script {name}"))?;
            catalog
                .check_event_links(&program)
                .with_context(|| format!("check menu links in field script {name}"))?;
            programs.insert(name, program);
        }
    }
    let resolve = |task: &str| {
        let module = resonance_content::script_module(task)?;
        programs
            .get(module)
            .with_context(|| format!("expected field script {module}"))
    };
    for (key, landmark) in snapshot.catalogue::<Landmark>()?.iter() {
        if let Some(LocationEvent::Task { function }) = &landmark.event {
            resolve(function)
                .and_then(|program| bind_landmark(program, function))
                .with_context(|| format!("check task {function} in {}", key.entry_path()))?;
        }
    }
    let library = snapshot.library().clone();
    let fields = library.catalogue::<Definition>()?;
    for (key, field) in fields.iter() {
        authored::bind_field(
            &field.interactions,
            field.entry.as_ref(),
            &mut resources,
            |task, _| resolve(task).cloned(),
        )
        .with_context(|| format!("check tasks in {}", key.entry_path()))?;
    }
    // A library contains hundreds of independent fields. Bound concurrent
    // compilation and report failures in catalogue order. Shared includes
    // are pinned by the same capture as the menus and hosts.
    ordered(
        fields.iter(),
        (8, 4, 1),
        "field checker panicked",
        |(key, field)| {
            scenario::capture_program(&mut capture.view(), &field.script)
                .and_then(|program| PreparedProgram::check_callbacks(&program, field))
                .with_context(|| format!("check {} for {}", field.script, key.entry_path()))
        },
    )?;
    check_previews_and_scenes(snapshot, sources, &mut resources)
}

fn check_previews_and_scenes(
    snapshot: &mut Snapshot,
    sources: &ScriptSources,
    resources: &mut impl authored::Resources,
) -> Result<()> {
    let library = snapshot.library().clone();
    let mut bindings = BTreeSet::new();
    for (key, preview) in library.catalogue::<ModelPreview>()?.iter() {
        if let Some(name) = &preview.behavior
            && bindings.insert(name)
        {
            PreparedBehavior::check(sources, name)
                .with_context(|| format!("check behavior {name} in {}", key.entry_path()))?;
        }
    }
    for (key, event) in library.catalogue::<BattleEvent>()?.iter() {
        scenario::capture_program(snapshot, &event.script)
            .with_context(|| format!("check {} for {}", event.script, key.entry_path()))?;
    }
    let mut checked = BTreeSet::new();
    let catalog = skits::capture(snapshot)?;
    for skit in catalog.definitions.values() {
        let path = skit.script.as_str();
        if !checked.insert(path) {
            continue;
        }
        let bytes = snapshot.read(path, JSON_LIMIT)?;
        let source = std::str::from_utf8(&bytes).with_context(|| format!("read skit {path}"))?;
        if script_kind(path, source)? == ScriptKind::Scenario {
            let prepared = scenario::capture_prepared(snapshot, path)?;
            skits::scenario_media(&library, &catalog, &prepared)
                .with_context(|| format!("check media in skit {path}"))?;
        } else {
            authored::prepare_skit(path, source, sources, resources)
                .and_then(|program| check_skit(&program))
                .with_context(|| format!("check skit {path}"))?;
        }
    }
    Ok(())
}
