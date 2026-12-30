//! Prepared overworld rules. Only data access and validated writes live here;
//! story thresholds, landmark IDs and event decisions live in world/rules.sym.
use super::{
    TileCoordinate, World,
    landmarks::{Appearance, Locations, Progress},
    travel::Mount,
};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    library::Library,
    overworld::{
        Interaction, Landmark, Marker, document::Model as WorldModel, landmarks::Key as LocationKey,
    },
    resources::{Key, NativeBindings as ResourceBindings, Resource},
};
use resonance_events::PersistentState;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};
use symphonia_script::{
    Program,
    authored::{
        NativeDeclaration, ScriptState, Type,
        Type::{Bool, I32},
    },
};
use symphonia_script_compiler::SourceResolver;
use symphonia_script_vm::{
    AuthoredBindings, Host, Memory, NativeResult, NativeValue, RunEvent, Vm,
};

const LOCATION: Type = Type::Asset("game::world::Location");
const MODEL: Type = Type::Asset("game::world::Model");
const ITEM: Type = Type::Asset("game::items::Item");
const MUSIC: Type = Type::Asset("game::audio::Music");

const fn native(
    opcode: u16,
    name: &'static str,
    parameters: &'static [Type],
    result: Option<Type>,
) -> NativeDeclaration {
    NativeDeclaration {
        name,
        opcode,
        parameters,
        result,
        suspends: false,
    }
}

enum RuleHost<'a> {
    Pure(&'a Library),
    Entry {
        progress: &'a Progress<'a>,
        state: &'a mut ScriptState,
    },
    Refresh {
        progress: &'a Progress<'a>,
        locations: &'a Locations,
        appearances: &'a mut BTreeMap<LocationKey, Appearance>,
    },
    Terrain {
        progress: &'a Progress<'a>,
        locations: &'a Locations,
        alternates: &'a mut BTreeSet<TileCoordinate>,
    },
}

fn value(value: impl Into<i32>) -> Result<NativeResult, String> {
    Ok(NativeResult::Continue(Some(value.into())))
}
fn id(value: i32) -> Result<u16, String> {
    value
        .try_into()
        .map_err(|_| "invalid native world selector".into())
}
impl RuleHost<'_> {
    fn progress(&self) -> Result<&Progress<'_>, String> {
        match self {
            Self::Entry { progress, .. }
            | Self::Refresh { progress, .. }
            | Self::Terrain { progress, .. } => Ok(progress),
            _ => Err("world progress unavailable".into()),
        }
    }
    fn library(&self) -> Result<&Library, String> {
        match self {
            Self::Pure(library) => Ok(library),
            _ => Ok(self.progress()?.library),
        }
    }
    fn key<T: Resource>(&self, value: &NativeValue) -> Result<Key<T>, String> {
        let reference = value
            .asset_ref()
            .ok_or("world resource requires a full key")?;
        if reference.family != T::FAMILY {
            return Err(format!("expected {}", T::FAMILY));
        }
        let key = Key::new(reference.key.clone()).map_err(|e| e.to_string())?;
        self.library()?
            .catalogue::<T>()
            .and_then(|c| c.get(&key))
            .map_err(|e| e.to_string())?;
        Ok(key)
    }
    fn native_asset<T: Resource>(&self, selector: &NativeValue) -> Result<NativeResult, String> {
        let library = self.library()?;
        let id = id(selector.as_scalar()?)?;
        Ok(NativeResult::Resource(NativeValue::Asset(
            library
                .native_asset(T::FAMILY, id.into())
                .map_err(|e| e.to_string())?,
        )))
    }
    fn locations(&self) -> Result<&Locations, String> {
        match self {
            Self::Refresh { locations, .. } | Self::Terrain { locations, .. } => Ok(locations),
            _ => Err("landmarks unavailable".into()),
        }
    }
    fn set(
        &mut self,
        key: &LocationKey,
        update: impl FnOnce(&mut Appearance),
    ) -> Result<NativeResult, String> {
        let Self::Refresh { appearances, .. } = self else {
            return Err("landmark writes require a refresh".into());
        };
        update(
            appearances
                .get_mut(key)
                .ok_or("landmark is not in this world catalogue")?,
        );
        Ok(NativeResult::Continue(None))
    }
}
impl Host for RuleHost<'_> {
    fn load_state(&self, name: &str) -> Result<Option<NativeValue>, String> {
        let state = match self {
            Self::Entry { state, .. } => &**state,
            _ => self.progress()?.script_state,
        };
        Ok(state.get(name).cloned())
    }
    fn store_state(&mut self, name: &str, value: NativeValue) -> Result<(), String> {
        let Self::Entry { state, .. } = self else {
            return Err("world state writes require an entry hook".into());
        };
        state.insert(name.into(), value);
        Ok(())
    }
    fn resolve_asset(
        &self,
        declaration: &symphonia_script::authored::AssetDeclaration,
    ) -> Result<symphonia_script::authored::AssetReference, String> {
        self.library()?
            .asset_reference(&declaration.kind, &declaration.path)
            .map_err(|e| e.to_string())
    }
    fn validate_asset(
        &self,
        reference: &symphonia_script::authored::AssetReference,
        kind: &str,
    ) -> Result<(), String> {
        self.library()?
            .validate_asset_type(kind, reference)
            .map_err(|e| e.to_string())
    }
    const AUTHORED_NATIVES: AuthoredBindings<Self> = AuthoredBindings::<Self>::new()
        .register_typed_values(
            native(64, "game::native::world::global", &[I32], Some(I32)),
            |h, a, _| {
                value(
                    resonance_events::script_global(h.progress()?.memory, a[0].as_scalar()?)
                        .map_err(|e| e.to_string())?,
                )
            },
        )
        .register_typed_values(
            native(65, "game::native::world::flag", &[I32], Some(Bool)),
            |h, a, _| value(h.progress()?.event_flags.contains(&id(a[0].as_scalar()?)?)),
        )
        .register_typed_values(
            native(66, "game::world::item_count", &[ITEM], Some(I32)),
            |h, a, _| {
                value(
                    h.progress()?
                        .items
                        .get(&h.key::<resonance_content::items::Entry>(&a[0])?)
                        .copied()
                        .unwrap_or(0),
                )
            },
        )
        .register_typed_values(
            native(67, "game::world::visited", &[LOCATION], Some(Bool)),
            |h, a, _| value(h.progress()?.visited.contains(&h.key::<Landmark>(&a[0])?)),
        )
        .register_typed_values(
            native(68, "game::world::party_available", &[LOCATION], Some(Bool)),
            |h, a, _| {
                let key = h.key::<Landmark>(&a[0])?;
                let landmark = h
                    .locations()?
                    .definition(&key)
                    .ok_or("unknown world location")?;
                value(h.progress()?.party_available(landmark))
            },
        )
        .register_typed_values(
            native(69, "game::world::guidepost_count", &[], Some(I32)),
            |h, _, _| {
                value(
                    i32::try_from(h.locations()?.guideposts.len())
                        .map_err(|_| "guidepost count exceeds range")?,
                )
            },
        )
        .register_typed_values(
            native(
                70,
                "game::world::guidepost_location",
                &[I32],
                Some(LOCATION),
            ),
            |h, a, _| {
                let key = h
                    .locations()?
                    .guideposts
                    .get(a[0].as_scalar()? as usize)
                    .ok_or("invalid guidepost index")?;
                Ok(NativeResult::Resource(
                    resonance_events::ResourceLibrary::asset(key),
                ))
            },
        )
        .register_typed_values(
            native(71, "game::world::guidepost_known", &[I32], Some(Bool)),
            |h, a, _| {
                let locations = h.locations()?;
                let key = locations
                    .guideposts
                    .get(a[0].as_scalar()? as usize)
                    .ok_or("invalid guidepost index")?;
                let post = locations.guidepost(key).ok_or("missing guidepost")?;
                value(
                    h.progress()?
                        .event_flags
                        .contains(&post.discovery_flag.get()),
                )
            },
        )
        .register_typed_values(
            native(72, "game::world::set_interaction", &[LOCATION, I32], None),
            |h, a, _| {
                let key = h.key::<Landmark>(&a[0])?;
                let raw =
                    u8::try_from(a[1].as_scalar()?).map_err(|_| "invalid landmark interaction")?;
                let interaction = Interaction::try_from(raw).map_err(|e| e.to_string())?;
                h.set(&key, |a| a.interaction = interaction)
            },
        )
        .register_typed_values(
            native(73, "game::world::hide_marker", &[LOCATION], None),
            |h, a, _| {
                let key = h.key::<Landmark>(&a[0])?;
                h.set(&key, |a| a.marker = Marker::None)
            },
        )
        .register_typed_values(
            native(74, "game::world::set_model", &[LOCATION, MODEL], None),
            |h, a, _| {
                let key = h.key::<Landmark>(&a[0])?;
                let model = h.key::<WorldModel>(&a[1])?;
                h.set(&key, |appearance| appearance.marker = Marker::Model(model))
            },
        )
        .register_typed_values(
            native(75, "game::world::unmodeled_marker", &[LOCATION], None),
            |h, a, _| {
                let key = h.key::<Landmark>(&a[0])?;
                h.set(&key, |a| a.marker = Marker::Unmodeled)
            },
        )
        .register_typed_values(
            native(76, "game::world::blocked", &[LOCATION], Some(Bool)),
            |h, a, _| {
                let key = h.key::<Landmark>(&a[0])?;
                let appearance = match h {
                    RuleHost::Refresh { appearances, .. } => appearances.get(&key).cloned(),
                    _ => h.locations()?.appearance(&key),
                };
                value(appearance.is_some_and(|a| a.interaction == Interaction::Blocked))
            },
        )
        .register_typed_values(
            native(77, "game::world::alternate_tile", &[I32, I32], None),
            |h, a, _| {
                let RuleHost::Terrain { alternates, .. } = h else {
                    return Err("terrain writes require terrain selection".into());
                };
                let column =
                    u8::try_from(a[0].as_scalar()?).map_err(|_| "invalid terrain column")?;
                let row = u8::try_from(a[1].as_scalar()?).map_err(|_| "invalid terrain row")?;
                alternates.insert(TileCoordinate::new(column, row).map_err(|e| e.to_string())?);
                Ok(NativeResult::Continue(None))
            },
        )
        .register_typed_values(
            native(78, "game::native::world::location", &[I32], Some(LOCATION)),
            |h, a, _| h.native_asset::<Landmark>(&a[0]),
        )
        .register_typed_values(
            native(79, "game::native::world::item", &[I32], Some(ITEM)),
            |h, a, _| h.native_asset::<resonance_content::items::Entry>(&a[0]),
        )
        .register_typed_values(
            native(
                80,
                "game::native::world::marker_model",
                &[I32, I32],
                Some(MODEL),
            ),
            |h, a, _| {
                let world = a[0].as_scalar()?;
                let model = a[1].as_scalar()?;
                if !(0..2).contains(&world) || !(0..256).contains(&model) {
                    return Err("invalid native marker selector".into());
                }
                let library = h.library()?;
                let key = library
                    .document::<ResourceBindings<WorldModel>>("bindings/world-markers.jsonc")
                    .and_then(|b| b.target((world * 256 + model) as u32))
                    .map_err(|e| e.to_string())?;
                library
                    .catalogue::<WorldModel>()
                    .and_then(|c| c.get(key))
                    .map_err(|e| e.to_string())?;
                Ok(NativeResult::Resource(
                    resonance_events::ResourceLibrary::asset(key),
                ))
            },
        )
        .register_typed_values(
            native(
                81,
                "game::native::world::location_in_range",
                &[LOCATION, I32, I32],
                Some(Bool),
            ),
            |h, a, _| {
                let key = h.key::<Landmark>(&a[0])?;
                let first = u32::from(id(a[1].as_scalar()?)?);
                let last = u32::from(id(a[2].as_scalar()?)?);
                let bindings = h
                    .library()?
                    .document::<ResourceBindings<Landmark>>(
                        resonance_content::overworld::document::LOCATIONS,
                    )
                    .map_err(|e| e.to_string())?;
                value(
                    bindings
                        .iter()
                        .any(|(id, target)| (first..=last).contains(&id) && target == &key),
                )
            },
        )
        .register_typed_values(
            native(82, "game::native::world::music", &[I32], Some(MUSIC)),
            |h, a, _| h.native_asset::<resonance_content::music::Definition>(&a[0]),
        );
}

pub fn native_declarations() -> Vec<NativeDeclaration> {
    RuleHost::AUTHORED_NATIVES.declarations().collect()
}

/// One world entry owns its original dispatcher, rules and authored contact handlers.
pub struct Programs {
    pub(super) scenario: Program,
    pub(super) rules: Arc<Rules>,
    pub(super) landmark_modules: BTreeMap<String, Arc<Program>>,
}

impl Programs {
    pub fn prepare(
        scenario: Program,
        landmarks: &resonance_content::overworld::Landmarks,
        sources: &impl SourceResolver,
    ) -> Result<Self> {
        use resonance_content::overworld::landmarks::LocationEvent;
        let mut landmark_modules = BTreeMap::new();
        let mut checked = BTreeSet::new();
        for location in landmarks.worlds.iter().flatten() {
            if let Some(LocationEvent::Task { function }) = &location.event
                && checked.insert(function)
            {
                let (module, _) = function
                    .rsplit_once("::")
                    .context("missing landmark task module")?;
                if !landmark_modules.contains_key(module) {
                    landmark_modules.insert(
                        module.to_owned(),
                        crate::authored::compile_field(module, sources)?,
                    );
                }
                crate::authored::check_landmark_task(&landmark_modules[module], function)?;
            }
        }
        Ok(Self {
            scenario,
            rules: Rules::prepare(sources)?,
            landmark_modules,
        })
    }

    pub fn iter(&self) -> impl Iterator<Item = &Program> {
        [&self.scenario, self.rules.program.as_ref()]
            .into_iter()
            .chain(self.landmark_modules.values().map(Arc::as_ref))
    }
}

#[derive(Clone, Copy)]
enum Rule {
    Refresh,
    OnEnter,
    RecordsVisit,
    Music,
    TerrainVariants,
}
impl Rule {
    const ALL: [Self; 5] = [
        Self::Refresh,
        Self::OnEnter,
        Self::RecordsVisit,
        Self::Music,
        Self::TerrainVariants,
    ];
    fn signature(self) -> (&'static str, u16, u16) {
        match self {
            Self::Refresh => ("world::rules::refresh", 0, 0),
            Self::OnEnter => ("world::rules::on_enter", 1, 0),
            Self::RecordsVisit => ("world::rules::records_visit", 1, 1),
            Self::Music => ("world::rules::music", 2, 1),
            Self::TerrainVariants => ("world::rules::terrain_variants", 1, 0),
        }
    }
}

#[derive(Debug)]
pub struct Rules {
    program: Arc<Program>,
    entries: [u32; Rule::ALL.len()],
}
impl Rules {
    pub fn prepare(sources: &impl SourceResolver) -> Result<Arc<Self>> {
        let module =
            symphonia_script_compiler::compile("world::rules", sources, &native_declarations())?;
        let authored = module
            .program
            .authored()
            .context("world rules are not authored")?;
        ensure!(
            authored.texts.is_empty(),
            "world rules cannot display messages"
        );
        Vm::validate_bindings::<RuleHost>(&module.program)?;
        let mut entries = [0; Rule::ALL.len()];
        for rule in Rule::ALL {
            let (name, parameters, results) = rule.signature();
            let function = authored
                .functions
                .iter()
                .find(|f| f.name == name)
                .with_context(|| format!("missing {name}"))?;
            ensure!(
                !function.is_task
                    && function.parameters == parameters
                    && function.results == results,
                "invalid world rule signature: {name}"
            );
            entries[rule as usize] = function.entry;
        }
        Ok(Arc::new(Self {
            program: Arc::new(module.program),
            entries,
        }))
    }
    fn run<const N: usize>(
        &self,
        rule: Rule,
        args: &[NativeValue],
        host: &mut RuleHost<'_>,
    ) -> Result<[NativeValue; N]> {
        for declaration in &self
            .program
            .authored()
            .context("world rules are not authored")?
            .assets
        {
            let reference = host
                .resolve_asset(declaration)
                .map_err(anyhow::Error::msg)?;
            host.validate_asset(&reference, &declaration.kind)
                .map_err(anyhow::Error::msg)?;
        }
        let mut vm = Vm::with_values(self.program.clone(), self.entries[rule as usize], args)?;
        let result = vm
            .run(host, &mut Memory::default(), 32_768)
            .with_context(|| format!("world rule {}", rule.signature().0))?;
        ensure!(
            result.event == RunEvent::Halted,
            "world rule unexpectedly suspended"
        );
        vm.result_values()
            .context("world rule did not return")?
            .try_into()
            .map_err(|_| anyhow::anyhow!("world rule returned the wrong number of values"))
    }
    pub(super) fn on_enter(
        &self,
        world: World,
        persistent: &mut PersistentState,
        library: &Library,
    ) -> Result<()> {
        let progress = Progress::new(
            &persistent.memory,
            persistent
                .party
                .as_ref()
                .context("world party is missing")?,
            &persistent.event_flags,
            &persistent.script_state,
            library,
        );
        let mut state = persistent.script_state.clone();
        self.run::<0>(
            Rule::OnEnter,
            &[(world.index() as i32).into()],
            &mut RuleHost::Entry {
                progress: &progress,
                state: &mut state,
            },
        )?;
        persistent.script_state = state;
        Ok(())
    }
    pub(super) fn records_visit(&self, location: &LocationKey, library: &Library) -> Result<bool> {
        let [value] = self.run(
            Rule::RecordsVisit,
            &[resonance_events::ResourceLibrary::asset(location)],
            &mut RuleHost::Pure(library),
        )?;
        Ok(value.as_scalar().map_err(anyhow::Error::msg)? != 0)
    }
    pub(super) fn music(
        &self,
        mount: Mount,
        bank: i32,
        resources: &resonance_events::ResourceLibrary,
    ) -> Result<resonance_content::music::Key> {
        let [value] = self.run(
            Rule::Music,
            &[(mount as i32).into(), bank.into()],
            &mut RuleHost::Pure(resources.namespace().map_err(anyhow::Error::msg)?),
        )?;
        resources.key(&value).map_err(anyhow::Error::msg)
    }
    pub(super) fn refresh(
        &self,
        locations: &Locations,
        progress: &Progress<'_>,
    ) -> Result<BTreeMap<LocationKey, Appearance>> {
        let mut appearances =
            Locations::default_appearances(&locations.definitions, Some(progress));
        self.run::<0>(
            Rule::Refresh,
            &[],
            &mut RuleHost::Refresh {
                progress,
                locations,
                appearances: &mut appearances,
            },
        )?;
        Ok(appearances)
    }
    pub(super) fn terrain_variants(
        &self,
        locations: &Locations,
        progress: &Progress<'_>,
        world: World,
    ) -> Result<BTreeSet<TileCoordinate>> {
        let mut alternates = BTreeSet::new();
        self.run::<0>(
            Rule::TerrainVariants,
            &[(world.index() as i32).into()],
            &mut RuleHost::Terrain {
                progress,
                locations,
                alternates: &mut alternates,
            },
        )?;
        Ok(alternates)
    }
}

#[cfg(test)]
pub(crate) fn fixture() -> Arc<Rules> {
    static RULES: std::sync::OnceLock<Arc<Rules>> = std::sync::OnceLock::new();
    RULES
        .get_or_init(|| {
            let sources = resonance_script_content::modules();
            Rules::prepare(&sources).unwrap()
        })
        .clone()
}

#[test]
fn landmark_preparation_checks_each_contact_in_a_shared_module() -> Result<()> {
    use resonance_content::overworld::landmarks::LocationEvent;
    let mut landmarks = super::landmarks::tests::definitions();
    let contact = |name| {
        Some(LocationEvent::Task {
            function: format!("camp::{name}"),
        })
    };
    landmarks.worlds[0][0].event = contact("enter");
    let mut sources = resonance_script_content::modules();
    sources.insert(
        "camp".into(),
        r#"script field;
        use game::world;
        use game::ui;
        use game::field;
        use game::movies;
        asset Clip: movies::Movie = "movies/camp";
        pub task enter(place: world::Location, direction: i32) { await ui::main_menu(); }
        pub task ask(place: world::Location, direction: i32) {
            if direction == 0 { let answer = await field::choose("Yes\nNo", 1, 2); }
        }
        pub task show(place: world::Location, direction: i32) { await movies::play(Clip); }
        pub task wrong(place: i32, direction: i32) {}
    "#
        .into(),
    );
    let scenario = Program::decode(&[0, 4, 0, 0, 0, 0, 0, 0, 0x20, 0xff])?;
    Programs::prepare(scenario.clone(), &landmarks, &sources)?;
    for (task, reason) in [
        ("ask", "game::field::choose"),
        ("show", "game::movies::play"),
        ("wrong", "world::Location"),
    ] {
        landmarks.worlds[0][1].event = contact(task);
        let error = Programs::prepare(scenario.clone(), &landmarks, &sources)
            .err()
            .unwrap();
        let message = format!("{error:#}");
        assert!(
            message.contains(reason) && message.contains(&format!("camp::{task}")),
            "{message}"
        );
    }
    Ok(())
}
