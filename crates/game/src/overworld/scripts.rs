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
use symphonia_script_tools::PreparationCache;
use symphonia_script_vm::{Host, Memory, NativeBindings, NativeResult, NativeValue, RunEvent, Vm};

const LOCATION: Type = Type::Asset("game::world::Location");
const MODEL: Type = Type::Asset("game::world::Model");
const ITEM: Type = Type::Asset("game::items::Item");

const fn native(
    opcode: u8,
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
    const AUTHORED_NATIVES: NativeBindings<Self> = NativeBindings::<Self>::new()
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
                let progress = h.progress()?;
                value(
                    landmark
                        .required_character
                        .as_ref()
                        .is_none_or(|character| progress.formation.contains(character)),
                )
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
        );
}

pub fn native_declarations() -> Vec<NativeDeclaration> {
    RuleHost::AUTHORED_NATIVES.declarations().collect()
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
    pub fn prepare(
        cache: &mut PreparationCache,
        sources: &impl SourceResolver,
    ) -> Result<Arc<Self>> {
        let generation = cache.prepare(["world::rules"], sources, &native_declarations())?;
        let module = generation
            .module("world::rules")
            .context("world rules missing")?;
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
            program: module.program.clone(),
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
    pub(super) fn music(&self, mount: Mount, bank: i32, library: &Library) -> Result<u16> {
        let [value] = self.run(
            Rule::Music,
            &[(mount as i32).into(), bank.into()],
            &mut RuleHost::Pure(library),
        )?;
        value
            .as_scalar()
            .map_err(anyhow::Error::msg)?
            .try_into()
            .context("world music rule returned an invalid track")
    }
    pub(super) fn refresh(
        &self,
        locations: &Locations,
        progress: &Progress<'_>,
    ) -> Result<BTreeMap<LocationKey, Appearance>> {
        let mut appearances = Locations::default_appearances(&locations.definitions);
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
            Rules::prepare(&mut PreparationCache::default(), &sources).unwrap()
        })
        .clone()
}
