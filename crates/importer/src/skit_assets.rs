//! Native skit packages into independently owned readable conversations.
//! The source filename arrays determine playable IDs; physical source paths
//! never enter the cooked library.
use crate::{dol, output, text};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    overworld::PartyCharacter,
    resources::{NativeBindings, Resource},
    skit::{SkitTrigger, document},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};
use symphonia_script::{NativeCall, scenario};

// Definition and filename tables have unequal lengths. Rows past a table's
// own filename array can overlap the next one and are not skit bindings.
const TABLES: [(u32, usize, u32, usize); 5] = [
    (0x8020ac10, 120, 0x8020f850, 120),
    (0x8020b750, 35, 0x8020fa30, 40),
    (0x8020ba98, 20, 0x8035a070, 2),
    (0x8020bc78, 260, 0x8020fad0, 237),
    (0x8020d4d8, 94, 0x8020fe84, 94),
];

pub(crate) fn skit_name(id: u16) -> Option<&'static str> {
    symphonia_constants::SkitId::try_from(id)
        .ok()?
        .resource_name()
}

pub(super) fn package_paths(root: &Path, exe: &[u8]) -> Result<BTreeMap<u16, PathBuf>> {
    let mut files = BTreeMap::new();
    for (definitions, rows, filenames, slots) in TABLES {
        for index in 0..rows.min(slots) {
            let id = dol::u16(dol::slice(exe, definitions + index as u32 * 24, 2)?, 0)?;
            if !(1..=860).contains(&id) {
                continue;
            }
            let pointer = dol::u32(dol::slice(exe, filenames + index as u32 * 4, 4)?, 0)?;
            if pointer == 0 {
                continue;
            }
            let source = text::string(exe, pointer)?;
            let filename = source
                .strip_prefix("cht/")
                .or_else(|| source.strip_prefix("CHT/"))
                .context("skit source is outside CHT")?;
            ensure!(
                filename.ends_with(".skp") && !filename.contains(['/', '\\']),
                "invalid native skit source {source}"
            );
            let path = root.join("disc1/files/CHT").join(filename);
            ensure!(
                files.insert(id, path).is_none(),
                "duplicate skit source ID {id}"
            );
        }
    }
    Ok(files)
}

fn sources(
    root: &Path,
    exe: &[u8],
) -> Result<(NativeBindings<document::Definition>, BTreeMap<u16, PathBuf>)> {
    let mut mappings = BTreeMap::new();
    let mut files = package_paths(root, exe)?;
    files.retain(|_, path| path.is_file());
    for &id in files.keys() {
        let title = skit_name(id).with_context(|| format!("missing human title for skit {id}"))?;
        resonance_content::library::validate_path(title)?;
        mappings.insert(u32::from(id), document::Key::new(format!("skits/{title}"))?);
    }
    // Distinct native programs retain distinct owners when curated names repeat.
    let mut counts = BTreeMap::new();
    for key in mappings.values() {
        *counts.entry(key.clone()).or_insert(0) += 1;
    }
    for (&id, key) in &mut mappings {
        if counts[&*key] > 1 {
            *key = document::Key::new(format!("{key}-{id}"))?;
        }
    }
    Ok((NativeBindings::new(mappings)?, files))
}

/// The maintained predicates describe the native selectors and inclusive field ranges.
#[derive(serde::Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum NativeCondition {
    None,
    Never,
    #[serde(rename = "fields")]
    Maps([u16; 2]),
    All(Vec<Self>),
    Any(Vec<Self>),
    Not(Box<Self>),
    Flag(u16),
    Viewed(u16),
    Member(PartyCharacter),
    Item(u16),
    Terrain(resonance_content::overworld::Terrain),
    Range {
        value: NativeValue,
        min: Option<i64>,
        max: Option<i64>,
    },
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "snake_case")]
enum NativeValue {
    StoryProgress,
    WorldSide,
    #[serde(rename = "global_word")]
    Global(u8),
    Gald,
    AffinityRank(PartyCharacter),
    Level(PartyCharacter),
    BattleParticipation(PartyCharacter),
    Battles,
    HeadgearCategory(PartyCharacter),
    Title(PartyCharacter),
    RingMode,
    ExplorationSeconds,
    PlayedSeconds,
    WorldArea,
}

/// Both notification switches set r31 on success and otherwise branch to a common exit.
/// Read only straight-line conditions with that control flow. Other cases are authored.
fn native_condition(exe: &[u8], id: u16) -> Result<NativeCondition> {
    let (first, slots, table, start, exit) = match id {
        6..=103 => (6, 98, 0x80210724, 0x8009dbbc, 0x8009e9a0),
        600..=836 => (600, 237, 0x802102f8, 0x8009b668, 0x8009d158),
        _ => anyhow::bail!("no notification switch for skit {id}"),
    };
    fn words(bytes: &[u8]) -> impl Iterator<Item = u32> {
        bytes
            .as_chunks::<4>()
            .0
            .iter()
            .copied()
            .map(u32::from_be_bytes)
    }
    let jumps = dol::slice(exe, table, slots * 4)?;
    let entry = dol::u32(jumps, usize::from(id - first) * 4)?;
    ensure!(
        (start..exit).contains(&entry) && entry % 4 == 0,
        "invalid skit {id} predicate address"
    );
    let end = words(jumps)
        .filter(|&address| entry < address && address < exit)
        .min()
        .unwrap_or(exit);
    let code: Vec<_> = words(dol::slice(exe, entry, (end - entry) as usize)?).collect();
    straight_line_condition(&code, entry, exit)
        .with_context(|| format!("unrecognized original condition for skit {id}"))
}

fn straight_line_condition(code: &[u32], entry: u32, exit: u32) -> Option<NativeCondition> {
    use NativeCondition as C;
    use NativeValue as V;
    let mut tail = code;
    let mut state_loaded = false;
    let mut tests = Vec::new();
    let range = |value, min, max| C::Range { value, min, max };
    while !tail.is_empty() {
        let pc = entry + (code.len() - tail.len()) as u32 * 4;
        let exit_branch = |opcode: u32, index: u32| opcode | (exit - (pc + index * 4));
        let call = |address: u32| 0x48000001 | (address.wrapping_sub(pc + 4) & 0x03fffffc);
        let condition = match *tail {
            [0x3be00001, jump, ..] if jump == exit_branch(0x48000000, 1) && !tests.is_empty() => {
                return Some(if tests.len() == 1 {
                    tests.pop().unwrap()
                } else {
                    C::All(tests)
                });
            }
            // r3 holds the game state until a flag or global-word call overwrites it.
            [0x806d8768, ..] => {
                state_loaded = true;
                tail = &tail[1..];
                continue;
            }
            [0x800310d0, low, before, high, after, ..]
                if state_loaded
                    && low >> 16 == 0x2c00
                    && low as i16 >= 0
                    && high >> 16 == 0x2c00
                    && high as i16 >= 0
                    && low <= high
                    && before == exit_branch(0x41800000, 2)
                    && after == exit_branch(0x41810000, 4) =>
            {
                tail = &tail[5..];
                C::Maps([low as u16, high as u16])
            }
            [load, test, branch, ..] if state_loaded && test >> 16 == 0x2800 => {
                let value = i64::from(test as u16);
                tail = &tail[3..];
                match load {
                    0x88030eab if branch == exit_branch(0x40820000, 2) && value <= 255 => {
                        range(V::RingMode, Some(value), Some(value))
                    }
                    0x80031e94 if branch == exit_branch(0x41800000, 2) && value % 60 == 0 => {
                        range(V::ExplorationSeconds, Some(value / 60), None)
                    }
                    _ => break,
                }
            }
            [arg, target, test, branch, ..]
                if arg >> 16 == 0x3860 && arg as i16 >= 0 && test >> 16 == 0x2c03 =>
            {
                state_loaded = false;
                let number = arg as u16;
                tail = &tail[4..];
                if target == call(0x80080fd4) && test as u16 == 0 {
                    if branch == exit_branch(0x41820000, 3) {
                        C::Flag(number)
                    } else if branch == exit_branch(0x40820000, 3) {
                        C::Not(Box::new(C::Flag(number)))
                    } else {
                        break;
                    }
                } else if target == call(0x80080f48) && number <= 255 {
                    let value = i64::from(test as i16);
                    if branch & 0xffff != exit_branch(0, 3) {
                        break;
                    }
                    // Negate the branch-to-exit comparison to get the allowed range.
                    let (min, max) = match branch >> 16 {
                        0x4082 => (Some(value), Some(value)),
                        0x4180 => (Some(value), None),
                        0x4080 => (None, Some(value - 1)),
                        0x4181 => (None, Some(value)),
                        _ => break,
                    };
                    // The compiler calls the same global-word accessor twice for inclusive ranges.
                    if let Some(C::Range {
                        value: V::Global(previous),
                        max: upper @ None,
                        ..
                    }) = tests.last_mut()
                        && u16::from(*previous) == number
                        && min.is_none()
                    {
                        *upper = max;
                        continue;
                    }
                    range(V::Global(number as u8), min, max)
                } else {
                    break;
                }
            }
            _ => break,
        };
        tests.push(condition);
    }
    None
}

fn preview_order(exe: &[u8]) -> Result<Vec<u16>> {
    let values = dol::slice(exe, 0x8020fffc, 0x2fc)?;
    let order = values
        .chunks_exact(2)
        .map(|word| u16::from_be_bytes(word.try_into().unwrap()))
        .take_while(|&id| id != u16::MAX)
        .collect::<Vec<_>>();
    ensure!(
        order.len() < values.len() / 2,
        "unterminated skit preview order"
    );
    Ok(order)
}

fn skip_disabled(exe: &[u8]) -> Result<BTreeSet<u16>> {
    let bytes = dol::slice(exe, 0x8009b2ac, 84)?;
    let mut ids = BTreeSet::new();
    for offset in [0, 12, 20, 28, 36, 44, 52, 60, 68] {
        let word = dol::u32(bytes, offset)?;
        ensure!(word & 0xffff0000 == 0x2c030000, "invalid skit skip branch");
        ids.insert(word as u16);
    }
    Ok(ids)
}

struct Projection {
    characters: NativeBindings<resonance_content::characters::Entry>,
    fields: NativeBindings<resonance_content::field::document::Definition>,
    items: NativeBindings<resonance_content::items::Entry>,
    titles: BTreeMap<
        resonance_content::characters::Key,
        NativeBindings<resonance_content::titles::Entry>,
    >,
    skits: NativeBindings<document::Definition>,
}
impl Projection {
    fn read(library: &Path, skits: NativeBindings<document::Definition>) -> Result<Self> {
        Ok(Self {
            characters: crate::authoring::read_json(library, "bindings/characters.jsonc")?,
            fields: crate::authoring::read_json(library, "bindings/fields.jsonc")?,
            items: crate::authoring::read_json(library, "bindings/items.jsonc")?,
            titles: crate::authoring::read_json(library, "bindings/titles.jsonc")?,
            skits,
        })
    }
    fn character(&self, member: PartyCharacter) -> Result<resonance_content::characters::Key> {
        self.characters.target(u32::from(member as u8)).cloned()
    }
    fn condition(&self, condition: NativeCondition) -> Result<document::Condition> {
        use document::{Condition as C, Value as V};
        Ok(match condition {
            NativeCondition::None => C::None,
            NativeCondition::Never => C::Never,
            NativeCondition::Maps([from, through]) => {
                ensure!(from <= through, "inverted skit field range");
                let from = u32::from(from);
                let through = u32::from(through);
                let fields = self
                    .fields
                    .iter()
                    .filter(|(id, _)| (from..=through).contains(id))
                    .map(|(_, key)| key.clone())
                    .collect::<BTreeSet<_>>();
                if fields.is_empty() {
                    C::Never
                } else {
                    C::Fields(fields.into_iter().collect())
                }
            }
            NativeCondition::All(values) => C::All(
                values
                    .into_iter()
                    .map(|v| self.condition(v))
                    .collect::<Result<_>>()?,
            ),
            NativeCondition::Any(values) => C::Any(
                values
                    .into_iter()
                    .map(|v| self.condition(v))
                    .collect::<Result<_>>()?,
            ),
            NativeCondition::Not(value) => C::Not(Box::new(self.condition(*value)?)),
            NativeCondition::Flag(id) => C::Flag(id),
            NativeCondition::Viewed(id) => {
                ensure!((1..=860).contains(&id), "invalid viewed skit");
                C::Viewed(self.skits.target(u32::from(id))?.clone())
            }
            NativeCondition::Member(member) => C::Member(self.character(member)?),
            NativeCondition::Item(id) => C::Item(self.items.target(u32::from(id))?.clone()),
            NativeCondition::Terrain(terrain) => C::Terrain(terrain),
            NativeCondition::Range {
                value: NativeValue::Title(member),
                min,
                max,
            } => {
                // Every maintained native title predicate is an exact positive
                // owner-local selector. Do not turn that selector into a global ID.
                let id = min.context("native title predicate has no lower bound")?;
                ensure!(
                    min == max && id > 0,
                    "native title predicate is not an exact title"
                );
                let character = self.character(member)?;
                let title = self
                    .titles
                    .get(&character)
                    .context("missing native title owner")?
                    .target(u32::try_from(id)?)?
                    .clone();
                C::Title { character, title }
            }
            NativeCondition::Range { value, min, max } => C::Range {
                value: match value {
                    NativeValue::StoryProgress => V::StoryProgress,
                    NativeValue::WorldSide => V::WorldSide,
                    NativeValue::Global(index) => V::Global(index),
                    NativeValue::Gald => V::Gald,
                    NativeValue::AffinityRank(member) => {
                        ensure!(
                            member != PartyCharacter::Lloyd,
                            "Lloyd is excluded from affinity ranking"
                        );
                        V::AffinityRank {
                            character: self.character(member)?,
                            // Native ranks companions, including inactive members;
                            // ties follow original party order and exclude Lloyd.
                            among: (2..=9)
                                .map(|id| self.characters.target(id).cloned())
                                .collect::<Result<_>>()?,
                        }
                    }
                    NativeValue::Level(member) => V::Level(self.character(member)?),
                    NativeValue::BattleParticipation(member) => {
                        V::BattleParticipation(self.character(member)?)
                    }
                    NativeValue::Battles => V::Battles,
                    NativeValue::HeadgearCategory(member) => {
                        V::HeadgearCategory(self.character(member)?)
                    }
                    NativeValue::RingMode => V::RingMode,
                    NativeValue::ExplorationSeconds => V::ExplorationSeconds,
                    NativeValue::PlayedSeconds => V::PlayedSeconds,
                    NativeValue::WorldArea => V::WorldArea,
                    NativeValue::Title(_) => unreachable!(),
                },
                min,
                max,
            },
        })
    }
    fn definitions(&self, exe: &[u8]) -> Result<BTreeMap<u16, document::Definition>> {
        let denied = skip_disabled(exe)?;
        let replay = preview_order(exe)?;
        let mut entries = BTreeMap::new();
        for (id, key) in self.skits.iter() {
            let id = u16::try_from(id)?;
            let mut entry = definition(key);
            entry.allow_skip = !denied.contains(&id);
            entry.order = i32::from(id);
            entry.replay_order = replay.iter().position(|&v| v == id).map(|v| v as i32);
            entries.insert(id, entry);
        }
        for (address, rows, _, _) in TABLES {
            for index in 0..rows {
                let row = dol::slice(exe, address + index as u32 * 24, 24)?;
                let title = dol::u32(row, 20)?;
                if let Some(entry) = entries.get_mut(&dol::u16(row, 0)?)
                    && title != 0
                {
                    entry.title = text::string(exe, title)?;
                }
            }
        }
        let mut conditions: BTreeMap<u16, NativeCondition> =
            serde_json::from_str(include_str!("skit-conditions.json"))?;
        for (address, first, count, trigger) in [
            (TABLES[0].0, 1, 119, SkitTrigger::Entry),
            (TABLES[3].0, 600, 259, SkitTrigger::Exploration),
        ] {
            for index in 0..count {
                let row = dol::slice(exe, address + index as u32 * 24, 24)?;
                let id = dol::u16(row, 0)?;
                ensure!(usize::from(id) == first + index, "invalid skit table order");
                let range = [dol::u32(row, 4)? as i32, dol::u32(row, 8)? as i32];
                let story = match range {
                    [-1, -1] => continue,
                    [-999_999_999, -999_999_999] => None,
                    [first, last] => Some([first, last]),
                };
                let entry = entries.get_mut(&id).with_context(|| {
                    format!("native notifications have no playable skit package: {id}")
                })?;
                entry.title = text::string(exe, dol::u32(row, 20)?)?;
                let location = match dol::u16(row, 14)? as i16 {
                    -9999 => document::Location::Anywhere,
                    -1 => document::Location::Overworld,
                    -2 => document::Location::Sylvarant,
                    -3 => document::Location::TetheAlla,
                    -4 => document::Location::Field,
                    at if at >= 0 => {
                        document::Location::Map(self.fields.target(at as u32)?.clone())
                    }
                    at => anyhow::bail!("unknown skit {id} location {at}"),
                };
                let mask = dol::u16(row, 12)?;
                ensure!(mask & !0x3fe == 0, "invalid skit {id} party mask");
                let party = (1..=9)
                    .filter(|member| mask & (1 << member) != 0)
                    .map(|member| self.characters.target(member).cloned())
                    .collect::<Result<Vec<_>>>()?;
                let condition = if row[16] == 0 {
                    document::Condition::None
                } else {
                    let native = match conditions.remove(&id) {
                        Some(authored) => authored,
                        None => native_condition(exe, id)?,
                    };
                    self.condition(native)?
                };
                entry.notification = Some(document::Availability {
                    trigger,
                    story,
                    party,
                    location,
                    condition,
                });
            }
        }
        Ok(entries)
    }
}

fn definition(key: &document::Key) -> document::Definition {
    document::Definition {
        title: String::new(),
        script: format!("{key}/scenario.sym"),
        messages: None,
        allow_skip: true,
        order: 0,
        replay_order: None,
        notification: None,
        media: document::Media { speed: 1.000875 },
    }
}

fn prepare(
    key: &document::Key,
    mut definition: document::Definition,
    path: &Path,
    scripts: bool,
    owners: &mut BTreeSet<document::Key>,
) -> Result<Vec<(String, Vec<u8>)>> {
    ensure!(owners.insert(key.clone()), "duplicate skit owner {key}");
    let package = Package::read(path)?;
    let messages = format!("{key}/messages.jsonc");
    let mut files = Vec::new();
    let has_messages = if scripts {
        files = crate::scripts::scenario_files(
            key.as_str(),
            package.code(),
            symphonia_script_compiler::scenario::Context::Skit,
        )?;
        files.iter().any(|(path, _)| path == &messages)
    } else {
        !scenario::Analysis::decode(package.code())?
            .messages()?
            .is_empty()
    };
    definition.messages = has_messages.then_some(messages);
    definition.validate().with_context(|| key.entry_path())?;
    files.insert(0, output::json_file(key.entry_path(), &definition)?);
    Ok(files)
}

/// The first 32 bytes belong to the package rather than the native program.
struct Package(Vec<u8>);

pub(super) fn read_program(path: &Path) -> Result<scenario::Analysis> {
    Ok(scenario::Analysis::decode(Package::read(path)?.code())?)
}

impl Package {
    fn read(path: &Path) -> Result<Self> {
        let source = fs::read(path).with_context(|| format!("read skit {}", path.display()))?;
        ensure!(
            source.len() >= 40
                && dol::u32(&source, 0)? == 2
                && dol::u32(&source, 4)? == 32
                && dol::u32(&source, 8)? as usize == source.len() - 32,
            "invalid native skit package {}",
            path.display()
        );
        let package = Self(source);
        let bytes = package.code();
        let header = scenario::parse_header(bytes)?;
        ensure!(
            header.code_base() >= 8 + usize::from(header.registry_count) * 12
                && header.auxiliary_offset() > header.code_base()
                && header.auxiliary_offset() <= bytes.len(),
            "invalid skit script header"
        );
        Ok(package)
    }

    fn code(&self) -> &[u8] {
        &self.0[32..]
    }
}

#[derive(Default)]
pub(super) struct PortraitRequests {
    pub timelines: BTreeSet<u16>,
    pub first_creation: Option<u16>,
}

/// Correlate literal operands from each native call. A property write is linked
/// only when that actor ID has one resource in the same original conversation.
/// Unknown arguments or actor lifetimes add no invented full-image context;
/// the native tile-copy representation remains complete for those requests.
pub(super) fn portrait_requests(root: &Path) -> Result<BTreeMap<u32, PortraitRequests>> {
    let mut paths = fs::read_dir(root.join("disc1/files/CHT"))?
        .map(|entry| Ok(entry?.path()))
        .collect::<Result<Vec<_>>>()?;
    paths.sort();
    let mut requests = BTreeMap::<u32, PortraitRequests>::new();
    for path in paths
        .into_iter()
        .filter(|path| path.extension().is_some_and(|ext| ext == "skp"))
    {
        let analysis = read_program(&path)?;
        let messages = analysis.messages()?;
        let [creates, properties] = scenario::calls::skit_calls(
            &analysis,
            &messages,
            [NativeCall::CreatePortrait, NativeCall::SetActorProperty],
        )?;
        let unknown_actor = creates.values().any(|args| args[0].is_none());
        let mut actors = BTreeMap::<i32, BTreeSet<Option<u32>>>::new();
        for args in creates.values() {
            let resource = args[1].map(|v| v as u32).filter(|v| v >> 16 == 13);
            if let Some(actor) = args[0] {
                actors.entry(actor).or_default().insert(resource);
            }
            if let Some(resource) = resource {
                if let Some(timeline) = args[12].map(|v| v as u32).filter(|v| v >> 16 == 13) {
                    let request = requests.entry(resource).or_default();
                    request.timelines.insert(timeline as u16);
                    request.first_creation.get_or_insert(timeline as u16);
                }
            }
        }
        for args in properties.values() {
            if unknown_actor || args[1] != Some(63) {
                continue;
            }
            if let (Some(owners), Some(timeline)) = (
                args[0].and_then(|id| actors.get(&id)),
                args[2].map(|v| v as u32).filter(|v| v >> 16 == 13),
            ) && owners.len() == 1
                && owners.first().is_some_and(Option::is_some)
            {
                requests
                    .entry(owners.first().copied().flatten().unwrap())
                    .or_default()
                    .timelines
                    .insert(timeline as u16);
            }
        }
    }
    Ok(requests)
}

/// Focused conversion of one original selector into its independent owner.
pub fn cook_skit_script(root: &Path, library: &Path, id: u16) -> Result<()> {
    let exe = fs::read(root.join("disc1/sys/main.dol"))?;
    let (bindings, files) = sources(root, &exe)?;
    let key = bindings.target(u32::from(id))?;
    let package = Package::read(files.get(&id).context("skit has no native package")?)?;
    crate::scripts::scenario(
        root,
        library,
        key.as_str(),
        package.code(),
        symphonia_script_compiler::scenario::Context::Skit,
    )
}

fn publish(destination: &crate::Destination, scripts: bool) -> Result<()> {
    let root = destination.extraction()?;
    let exe = fs::read(root.join("disc1/sys/main.dol"))?;
    let (bindings, sources) = sources(root, &exe)?;
    let projection = Projection::read(destination.path(), bindings)?;
    let mut files = Vec::new();
    let mut owners = BTreeSet::new();
    for (id, entry) in projection.definitions(&exe)? {
        let key = projection.skits.target(u32::from(id))?;
        let path = sources.get(&id).context("skit has no native package")?;
        files.extend(prepare(key, entry, path, scripts, &mut owners)?);
    }
    files.extend(unassigned_files(root, &sources, scripts, &mut owners)?);
    let scope = if scripts {
        output::Scope::Tree("skits")
    } else {
        output::Scope::entries::<document::Definition>()
    };
    output::Publication {
        scopes: vec![scope],
        files,
    }
    .write(
        destination,
        [output::json_file(document::BINDINGS, &projection.skits)?],
    )
}

/// Re-publish all skit metadata without rewriting readable scenarios or media.
pub fn cook_skit_catalogue(destination: &crate::Destination) -> Result<()> {
    publish(destination, false)
}

pub fn cook(destination: &crate::Destination) -> Result<()> {
    publish(destination, true)
}

fn unassigned_files(
    root: &Path,
    selected: &BTreeMap<u16, PathBuf>,
    scripts: bool,
    owners: &mut BTreeSet<document::Key>,
) -> Result<Vec<(String, Vec<u8>)>> {
    let mut files = Vec::new();
    for entry in fs::read_dir(root.join("disc1/files/CHT"))? {
        let path = entry?.path();
        if path.extension().and_then(|x| x.to_str()) != Some("skp")
            || selected.values().any(|p| p == &path)
        {
            continue;
        }
        let stem = path
            .file_stem()
            .and_then(|x| x.to_str())
            .context("invalid skit filename")?;
        let name = if stem.eq_ignore_ascii_case("testskit") {
            "test-skit".to_owned()
        } else {
            stem.to_ascii_lowercase().replace('_', "-")
        };
        let key = document::Key::new(format!("skits/unassigned/{name}"))?;
        files.extend(
            prepare(&key, definition(&key), &path, scripts, owners)
                .with_context(|| format!("unassigned skit source {}", path.display()))?,
        );
    }
    Ok(files)
}

/// Original test programs are ordinary resources without a gameplay selector.
pub fn cook_unassigned_skits(root: &Path, library: &Path) -> Result<()> {
    let exe = fs::read(root.join("disc1/sys/main.dol"))?;
    let (_, selected) = sources(root, &exe)?;
    let files = unassigned_files(root, &selected, true, &mut BTreeSet::new())?;
    output::clear_scopes(library, &[root], &[output::Scope::Tree("skits/unassigned")])?;
    output::write_files(library, files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn field_condition_reads_edited_bounds_and_rejects_a_changed_branch() {
        let mut words = [
            0x806d8768, 0x800310d0, 0x2c00014a, 0x41800014, 0x2c00015a, 0x4181000c, 0x3be00001,
            0x48000004,
        ];
        for field in [330_u16, 331] {
            words[2] = 0x2c000000 | u32::from(field);
            assert!(matches!(straight_line_condition(&words, 0, 32),
                Some(NativeCondition::Maps([first, 346])) if first == field));
        }
        words[3] ^= 4;
        assert!(straight_line_condition(&words, 0, 32).is_none());
    }

    #[test]
    fn republication_retires_stale_owners_and_preserves_other_banks_and_media() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let root = directory.path().join("source");
        let library = directory.path().join("library");
        let first = TABLES.iter().map(|row| row.0).min().unwrap();
        let last = TABLES
            .iter()
            .map(|row| row.0 + row.1.min(row.3) as u32 * 24)
            .max()
            .unwrap();
        // No native selectors: both valid packages belong to the unassigned scope.
        let mut executable = vec![0; 0x100 + (last - first) as usize];
        for (at, value) in [(0, 0x100), (0x48, first), (0x90, last - first)] {
            executable[at..at + 4].copy_from_slice(&value.to_be_bytes());
        }
        let scenario = "script scenario;
            events { entry entry; auxiliary messages; }
            task entry() { end; }
            messages: data { word(0); word(0); }";
        let bytes =
            symphonia_script_compiler::scenario::compile("fixture", scenario, &Default::default())?;
        let mut package = vec![0; 32];
        for (at, value) in [(0, 2u32), (4, 32), (8, bytes.len() as u32)] {
            package[at..at + 4].copy_from_slice(&value.to_be_bytes());
        }
        package.extend(bytes);
        let executable_path = root.join("disc1/sys/main.dol");
        let survivor = root.join("disc1/files/CHT/testskit.skp");
        let retired = root.join("disc1/files/CHT/removed.skp");
        output::write(&executable_path, &executable)?;
        for path in [&survivor, &retired] {
            output::write(path, &package)?;
        }
        crate::descriptor::cook(&library)?;
        let bank = library.join("battle/effects/common/effects.jsonc");
        let media = library.join("portraits/unrelated/artist.ktx2");
        output::write(&bank, b"{}")?;
        output::write(&media, b"unrelated image")?;
        output::json(
            &library.join("skits/ordinary/skit.jsonc"),
            &serde_json::json!({"script":"skits/ordinary/scenario.sym"}),
        )?;
        output::write(
            &library.join("skits/ordinary/scenario.sym"),
            scenario.as_bytes(),
        )?;

        cook_unassigned_skits(&root, &library)?;
        let kept = library.join("skits/unassigned/test-skit");
        let definition = fs::read(kept.join("skit.jsonc"))?;
        let script = fs::read(kept.join("scenario.sym"))?;
        assert!(
            library
                .join("skits/unassigned/removed/skit.jsonc")
                .is_file()
        );
        for path in [&survivor, &retired] {
            assert_eq!(fs::read(path)?, package);
        }

        fs::remove_file(&retired)?;
        output::write(&kept.join("scenario.sym"), b"stale output")?;
        output::write(&kept.join("messages.jsonc"), b"stale messages")?;
        cook_unassigned_skits(&root, &library)?;
        assert!(!library.join("skits/unassigned/removed").exists());
        assert!(!kept.join("messages.jsonc").exists());
        assert_eq!(fs::read(kept.join("skit.jsonc"))?, definition);
        assert_eq!(fs::read(kept.join("scenario.sym"))?, script);
        assert_eq!(fs::read(&bank)?, b"{}");
        assert_eq!(fs::read(&media)?, b"unrelated image");
        assert_eq!(
            fs::read(library.join("skits/ordinary/scenario.sym"))?,
            scenario.as_bytes()
        );
        assert_eq!(fs::read(&executable_path)?, executable);
        assert_eq!(fs::read(&survivor)?, package);
        let admitted = resonance_content::library::Library::open(&library, &[])?;
        let skits = admitted.catalogue::<document::Definition>()?;
        assert_eq!(skits.len(), 2);
        assert!(
            skits
                .get(&document::Key::new("skits/unassigned/removed")?)
                .is_err()
        );

        // A focused native program needs only its selected source and retires
        // the optional messages facet when that source no longer has messages.
        let event = symphonia_constants::BattleEventId::VidarrOpening;
        let event_owner = format!("battle/events/{}", event.resource_name().unwrap());
        let event_source = root.join(format!("disc1/files/btl_ev{:03}.so", event.raw()));
        output::write(&event_source, &package[32..])?;
        let event_directory = library.join(&event_owner);
        let event_art = event_directory.join("independent.glb");
        output::write(&event_art, b"independent art")?;
        output::write(&event_directory.join("messages.jsonc"), b"stale messages")?;
        crate::battle_event_scripts::cook(&root, &library, Some(event.raw()))?;
        assert!(!event_directory.join("messages.jsonc").exists());
        assert_eq!(
            fs::read(event_directory.join("scenario.sym"))?,
            fs::read(kept.join("scenario.sym"))?
        );
        assert_eq!(fs::read(event_source)?, package[32..]);
        assert_eq!(fs::read(event_art)?, b"independent art");
        assert_eq!(fs::read(&bank)?, b"{}");
        assert_eq!(fs::read(&media)?, b"unrelated image");

        let protected = root.join("skits/unassigned/notes.txt");
        output::write(&protected, b"protected source")?;
        assert!(cook_unassigned_skits(&root, &root).is_err());
        assert_eq!(fs::read(protected)?, b"protected source");
        assert_eq!(fs::read(executable_path)?, executable);
        assert_eq!(fs::read(survivor)?, package);
        Ok(())
    }
}
