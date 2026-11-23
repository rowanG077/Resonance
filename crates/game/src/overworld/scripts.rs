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
use resonance_events::{PersistentState, ResourceLibrary};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};
use symphonia_script::vm::{
    AuthoredBindings, Host, Memory, NativeResult, NativeValue, RunEvent, Vm,
};
use symphonia_script::{
    Program,
    authored::{
        NativeDeclaration, Type,
        Type::{Bool, I32},
    },
};
use symphonia_script_compiler::SourceResolver;

const LOCATION: Type = Type::Asset("game::world::Location");
const MODEL: Type = Type::Asset("game::world::Model");
const ITEM: Type = Type::Asset("game::items::Item");
const MUSIC: Type = Type::Asset("game::audio::Music");

// The VM and the compiler share these declarations. Every world argument
// occupies one slot, so a handler can destructure the validated slice by name.
macro_rules! world_natives {
    (@read $host:ident, I32, $arg:ident) => { $arg.as_scalar()? };
    (@read $host:ident, LOCATION, $arg:ident) => { $host.key::<Landmark>($arg)? };
    (@read $host:ident, ITEM, $arg:ident) => { $host.key::<resonance_content::items::Entry>($arg)? };
    (@read $host:ident, MODEL, $arg:ident) => { $host.key::<WorldModel>($arg)? };
    (@result) => { None };
    (@result $result:ident) => { Some($result) };
    ($(
        $opcode:literal $name:literal($($arg:ident: $kind:ident),*) $(-> $result:ident)?
            => |$host:ident| $body:expr;
    )+) => {
        AuthoredBindings::<Self>::new()
        $(.register_typed_values(
            NativeDeclaration {
                opcode: $opcode,
                name: $name,
                parameters: &[$($kind),*],
                result: world_natives!(@result $($result)?),
                suspends: false,
            },
            |$host, args, _| {
                let [$($arg),*] = args else {
                    return Err(concat!($name, " argument count mismatch").into());
                };
                $(let $arg = world_natives!(@read $host, $kind, $arg);)*
                $body
            },
        ))+
    };
}

// Each hook borrows exactly the state it may read or publish.
enum RuleHost<'a> {
    Pure(&'a Library),
    Entry(&'a mut PersistentState, &'a Library),
    Refresh(
        &'a Progress<'a>,
        &'a Locations,
        &'a mut BTreeMap<LocationKey, Appearance>,
    ),
    Terrain(
        &'a Progress<'a>,
        &'a Locations,
        &'a mut BTreeSet<TileCoordinate>,
    ),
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
    fn progress(&self) -> Result<Progress<'_>, String> {
        match self {
            Self::Entry(state, library) => Ok(Progress::saved(
                state,
                state.party.as_ref().ok_or("world party is missing")?,
                library,
            )),
            Self::Refresh(p, ..) | Self::Terrain(p, ..) => Ok(**p),
            Self::Pure(_) => Err("world progress unavailable".into()),
        }
    }
    fn library(&self) -> &Library {
        match self {
            Self::Pure(lib) | Self::Entry(_, lib) => lib,
            Self::Refresh(p, ..) | Self::Terrain(p, ..) => p.library,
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
        self.library()
            .catalogue::<T>()
            .and_then(|c| c.get(&key))
            .map_err(|e| e.to_string())?;
        Ok(key)
    }
    fn native_asset<T: Resource>(&self, selector: i32) -> Result<NativeResult, String> {
        let library = self.library();
        let id = id(selector)?;
        Ok(NativeResult::Resource(NativeValue::Asset(
            library
                .native_asset(T::FAMILY, id.into())
                .map_err(|e| e.to_string())?,
        )))
    }
    fn locations(&self) -> Result<&Locations, String> {
        match self {
            Self::Refresh(_, locations, _) | Self::Terrain(_, locations, _) => Ok(locations),
            _ => Err("landmarks unavailable".into()),
        }
    }
    fn set(
        &mut self,
        key: &LocationKey,
        update: impl FnOnce(&mut Appearance),
    ) -> Result<NativeResult, String> {
        let Self::Refresh(_, _, appearances) = self else {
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
        Ok(self.progress()?.script_state.get(name).cloned())
    }
    fn store_state(&mut self, name: &str, value: NativeValue) -> Result<(), String> {
        let Self::Entry(state, _) = self else {
            return Err("world state writes require an entry hook".into());
        };
        state.script_state.insert(name.into(), value);
        Ok(())
    }
    fn resolve_asset(
        &self,
        declaration: &symphonia_script::authored::AssetDeclaration,
    ) -> Result<symphonia_script::authored::AssetReference, String> {
        self.library()
            .asset_reference(&declaration.kind, &declaration.path)
            .map_err(|e| e.to_string())
    }
    fn validate_asset(
        &self,
        reference: &symphonia_script::authored::AssetReference,
        kind: &str,
    ) -> Result<(), String> {
        self.library()
            .validate_asset_type(kind, reference)
            .map_err(|e| e.to_string())
    }
    const AUTHORED_NATIVES: AuthoredBindings<Self> = world_natives! {
        64 "game::native::world::global"(index: I32) -> I32 => |h|
            value(resonance_events::script_global(h.progress()?.memory, index).map_err(|e| e.to_string())?);
        65 "game::native::world::flag"(flag: I32) -> Bool => |h|
            value(h.progress()?.event_flags.contains(&id(flag)?));
        66 "game::world::item_count"(item: ITEM) -> I32 => |h|
            value(h.progress()?.items.get(&item).copied().unwrap_or(0));
        67 "game::world::visited"(location: LOCATION) -> Bool => |h|
            value(h.progress()?.visited.contains(&location));
        68 "game::world::party_available"(location: LOCATION) -> Bool => |h| {
            let landmark = h.locations()?.definition(&location).ok_or("unknown world location")?;
            value(h.progress()?.party_available(landmark))
        };
        69 "game::world::guidepost_count"() -> I32 => |h| {
            let count = h.locations()?.guideposts.len();
            value(i32::try_from(count).map_err(|_| "guidepost count exceeds range")?)
        };
        70 "game::world::guidepost_location"(index: I32) -> LOCATION => |h| {
            let key = h.locations()?.guidepost_key(index)?;
            Ok(NativeResult::Resource(ResourceLibrary::asset(key)))
        };
        71 "game::world::guidepost_known"(index: I32) -> Bool => |h| {
            let locations = h.locations()?;
            let key = locations.guidepost_key(index)?;
            let post = locations.guidepost(key).ok_or("missing guidepost")?;
            value(h.progress()?.event_flags.contains(&post.discovery_flag.get()))
        };
        72 "game::world::set_interaction"(location: LOCATION, mode: I32) => |h| {
            let raw = u8::try_from(mode).map_err(|_| "invalid landmark interaction")?;
            let interaction = Interaction::try_from(raw).map_err(|e| e.to_string())?;
            h.set(&location, |a| a.interaction = interaction)
        };
        73 "game::world::hide_marker"(location: LOCATION) => |h|
            h.set(&location, |a| a.marker = Marker::None);
        74 "game::world::set_model"(location: LOCATION, model: MODEL) => |h|
            h.set(&location, |a| a.marker = Marker::Model(model));
        75 "game::world::unmodeled_marker"(location: LOCATION) => |h|
            h.set(&location, |a| a.marker = Marker::Unmodeled);
        76 "game::world::blocked"(location: LOCATION) -> Bool => |h| {
            let appearance = match h {
                RuleHost::Refresh(_, _, appearances) => appearances.get(&location).cloned(),
                _ => h.locations()?.appearance(&location),
            };
            value(appearance.is_some_and(|a| a.interaction == Interaction::Blocked))
        };
        77 "game::world::alternate_tile"(column: I32, row: I32) => |h| {
            let RuleHost::Terrain(_, _, alternates) = h else {
                return Err("terrain writes require terrain selection".into());
            };
            let column = u8::try_from(column).map_err(|_| "invalid terrain column")?;
            let row = u8::try_from(row).map_err(|_| "invalid terrain row")?;
            alternates.insert(TileCoordinate::new(column, row).map_err(|e| e.to_string())?);
            Ok(NativeResult::Continue(None))
        };
        78 "game::native::world::location"(selector: I32) -> LOCATION => |h|
            h.native_asset::<Landmark>(selector);
        79 "game::native::world::item"(selector: I32) -> ITEM => |h|
            h.native_asset::<resonance_content::items::Entry>(selector);
        80 "game::native::world::marker_model"(world: I32, model: I32) -> MODEL => |h| {
            if !(0..2).contains(&world) || !(0..256).contains(&model) {
                return Err("invalid native marker selector".into());
            }
            let library = h.library();
            let key = library.document::<ResourceBindings<WorldModel>>(
                resonance_content::overworld::document::MARKERS,
            ).and_then(|b| b.target((world * 256 + model) as u32)).map_err(|e| e.to_string())?;
            library.catalogue::<WorldModel>().and_then(|c| c.get(key)).map_err(|e| e.to_string())?;
            Ok(NativeResult::Resource(ResourceLibrary::asset(key)))
        };
        81 "game::native::world::location_in_range"(location: LOCATION, first: I32, last: I32) -> Bool => |h| {
            let ids = u32::from(id(first)?)..=u32::from(id(last)?);
            let bindings = h.library().document::<ResourceBindings<Landmark>>(
                resonance_content::overworld::document::LOCATIONS,
            ).map_err(|e| e.to_string())?;
            value(bindings.iter().any(|(id, target)| ids.contains(&id) && target == &location))
        };
        82 "game::native::world::music"(selector: I32) -> MUSIC => |h|
            h.native_asset::<resonance_content::music::Definition>(selector);
    };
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
                let program = crate::authored::task_module(
                    &mut landmark_modules,
                    function,
                    "landmark",
                    |module| crate::authored::compile_field(module, sources),
                )?;
                crate::authored::check_landmark_task(program, function)?;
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

// The type fixes the hook's input and return arity at validation and at
// each invocation. Keeping the resolved name beside the PC preserves errors.
#[derive(Debug, Clone, Copy)]
struct Rule<const INPUTS: usize, const OUTPUTS: usize>(&'static str, u32);

#[derive(Debug)]
pub struct Rules {
    program: Arc<Program>,
    refresh: Rule<0, 0>,
    on_enter: Rule<1, 0>,
    records_visit: Rule<1, 1>,
    music: Rule<2, 1>,
    terrain_variants: Rule<1, 0>,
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
        fn bind<const I: usize, const O: usize>(
            program: &Program,
            name: &'static str,
        ) -> Result<Rule<I, O>> {
            let function = program
                .authored()
                .unwrap()
                .functions
                .iter()
                .find(|f| f.name == name)
                .with_context(|| format!("missing {name}"))?;
            ensure!(
                !function.is_task
                    && usize::from(function.parameters) == I
                    && usize::from(function.results) == O,
                "invalid world rule signature: {name}"
            );
            Ok(Rule(name, function.entry))
        }
        let program = Arc::new(module.program);
        Ok(Arc::new(Self {
            refresh: bind(&program, "world::rules::refresh")?,
            on_enter: bind(&program, "world::rules::on_enter")?,
            records_visit: bind(&program, "world::rules::records_visit")?,
            music: bind(&program, "world::rules::music")?,
            terrain_variants: bind(&program, "world::rules::terrain_variants")?,
            program,
        }))
    }
    fn run<const I: usize, const N: usize>(
        &self,
        Rule(name, pc): Rule<I, N>,
        args: [NativeValue; I],
        mut host: RuleHost<'_>,
    ) -> Result<[NativeValue; N]> {
        for declaration in self.program.assets() {
            let reference = host
                .resolve_asset(declaration)
                .map_err(anyhow::Error::msg)?;
            host.validate_asset(&reference, &declaration.kind)
                .map_err(anyhow::Error::msg)?;
        }
        let mut vm = Vm::with_values(self.program.clone(), pc, &args)?;
        let result = vm
            .run(&mut host, &mut Memory::default(), 32_768)
            .with_context(|| format!("world rule {name}"))?;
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
        ensure!(persistent.party.is_some(), "world party is missing");
        // Entry reads and writes script state directly. On failure the entire
        // incoming state is dropped, leaving the departing scene untouched.
        self.run(
            self.on_enter,
            [(world.index() as i32).into()],
            RuleHost::Entry(persistent, library),
        )
        .map(drop)
    }
    pub(super) fn records_visit(&self, location: &LocationKey, library: &Library) -> Result<bool> {
        let [value] = self.run(
            self.records_visit,
            [ResourceLibrary::asset(location)],
            RuleHost::Pure(library),
        )?;
        Ok(value.as_scalar().map_err(anyhow::Error::msg)? != 0)
    }
    pub(super) fn music(
        &self,
        mount: Mount,
        bank: i32,
        resources: &ResourceLibrary,
    ) -> Result<resonance_content::music::Key> {
        let [value] = self.run(
            self.music,
            [(mount as i32).into(), bank.into()],
            RuleHost::Pure(resources.namespace().map_err(anyhow::Error::msg)?),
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
        let host = RuleHost::Refresh(progress, locations, &mut appearances);
        self.run(self.refresh, [], host)?;
        Ok(appearances)
    }
    pub(super) fn terrain_variants(
        &self,
        locations: &Locations,
        progress: &Progress<'_>,
        world: World,
    ) -> Result<BTreeSet<TileCoordinate>> {
        let mut alternates = BTreeSet::new();
        let host = RuleHost::Terrain(progress, locations, &mut alternates);
        self.run(self.terrain_variants, [(world.index() as i32).into()], host)?;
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
