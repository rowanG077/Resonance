//! Native technique rows and learning lists directly into named rules.
use crate::prelude::*;
use crate::{
    battle_martial, battle_projectiles, battle_unison,
    pe::{Image, half, word},
};
use resonance_content::{
    action,
    arte::{
        self, AdmissionFlash, AiTargetScope, ArteFamily, Casting, CastingEffects, Definition,
        LearningPrerequisite, LearningRoute, LearningRules, RegalArteFamily, TechniqueCapabilities,
        TechniqueTarget,
        document::{Entry, Key, Menu as ArteMenu},
    },
    battle_scene::document as scene,
    menu::Caption,
    menu_data::{Element, NamedText, TechniqueUse},
};
use symphonia_constants::{FIRST_SPELL_ACTION, PartyCharacterId, TechniqueId};

const TECHNIQUES: u32 = 0x8d84b0;
const NATIVE_COUNT: usize = 255;
const STRIDE: usize = 96;
const LEARNING: u32 = 0x8d82c0;
pub(crate) const MARTIAL_HANDLERS: u32 = 0x8e98d0;
const SPELL_HANDLERS: u32 = 0x8e9b08;

/// Native action selectors, learned techniques and named skill packages
/// all come from one executable table. Keep the cross-references together
/// independently of translated captions and resident choreography.
pub(crate) struct Artes {
    pub primary: NativeBindings<Entry>,
    pub members: BTreeMap<u16, u16>,
    pub first: BTreeMap<u16, u16>,
    pub spells: BTreeMap<u16, Key>,
    pub elemental: Vec<elemental::Variant>,
    pub skills: NativeBindings<scene::Definition>,
    pub packages: BTreeMap<u16, scene::Key>,
    casts: BTreeMap<u32, u16>,
    pub lessons: Lessons,
    pub keys: NativeBindings<Entry>,
    angel_requirements: BTreeMap<u16, u32>,
}

type Lessons = BTreeMap<PartyCharacterId, resonance_content::characters::Learning>;

impl Artes {
    pub fn read(image: &Image) -> Result<Self> {
        let keys = native_bindings()?;
        let mut first = BTreeMap::new();
        let mut members = BTreeMap::new();
        let mut spells = BTreeMap::new();
        let mut casts = BTreeMap::new();
        let mut packages = BTreeMap::new();
        let mut skills = NativeBindings::default();
        for (native, row) in technique_rows(image)? {
            let id = logical_id(native.into());
            let key = keys.target(id)?;
            let member = half(row, 0)?;
            first.entry(member).or_insert(u16::try_from(id)?);
            members.insert(u16::try_from(id)?, member);
            // A prototype can carry the spell flag without a release callback.
            if member >= FIRST_SPELL_ACTION
                && word(row, 0x38)? & 0x80 != 0
                && spell_handler(image, member)? != 0
            {
                spells.entry(member).or_insert_with(|| key.clone());
                casts.insert(id, member);
            }
            // Shared physical packages use their first arte's stable scene key.
            let slot = word(row, 0x58)?;
            if slot != 0 {
                let physical = u16::try_from(slot.checked_add(1).context("invalid skill slot")?)?;
                let (_, name) = key
                    .as_str()
                    .rsplit_once('/')
                    .context("missing skill arte name")?;
                let owner = packages
                    .entry(physical)
                    .or_insert(scene::Key::new(format!("battle/skills/{name}-{id:04}"))?);
                skills.bind(id, owner.clone())?;
            }
        }
        let primary = NativeBindings::new(read_rows(&first, |(&selector, &id)| {
            Ok((u32::from(selector), keys.target(id.into())?.clone()))
        })?)?;
        let elemental = elemental::read(image, first.keys().copied())?;
        for variant in &elemental {
            members.insert(variant.id, members[&variant.base]);
        }
        let (lessons, angel_requirements) = progression(
            image,
            image.rows::<STRIDE>(TECHNIQUES, NATIVE_COUNT)?,
            &elemental,
        )?;
        Ok(Self {
            keys,
            primary,
            members,
            first,
            spells,
            elemental,
            lessons,
            angel_requirements,
            packages,
            casts,
            skills,
        })
    }

    /// The character and casting tables can name a shared action instead of
    /// one of its owners. All original and elemental aliases resolve here.
    pub fn aliases(&self, action: u16) -> impl Iterator<Item = &Key> {
        self.members
            .iter()
            .filter(move |&(_, &member)| member == action)
            .filter_map(|(&id, _)| self.keys.find(id.into()))
    }
}

pub(crate) mod elemental;

// Keep the common elemental-variant IDs; Steam's extra native rows get ordinary
// logical IDs after them. All source references are resolved at this boundary.
pub(crate) fn source_key(native: u32) -> Result<Key> {
    (native < NATIVE_COUNT as u32).require_with(|| format!("unknown Steam technique {native}"))?;
    logical_key(logical_id(native))
}

pub(crate) fn logical_key(id: u32) -> Result<Key> {
    // Steam repurposes several native rows. Keep the two Holy Binds owners
    // and the hidden Indignation Judgment action distinct from their aliases.
    let name = match id {
        30 => "sword-rain-tempest",
        96 => "indignation-judgment",
        124 => "judgment-zelos",
        144 => "divine-judgment",
        152 => "guardian-field",
        153 => "holy-binds-zelos",
        196 => "force",
        200 => "fanged-finality",
        225 => "inspect-magic",
        248 => "indignation-judgment-hidden",
        249 => "holy-binds-kratos",
        260 => "infernal-ruin",
        261 => "crimson-devastation",
        _ => return authoring::source_key(TechniqueId::try_from(id)?),
    };
    Key::new(format!("battle/artes/{name}"))
}

pub(crate) fn native_bindings() -> Result<NativeBindings<Entry>> {
    let ids = (1..NATIVE_COUNT as u32)
        .map(logical_id)
        .chain(elemental::NAMES.iter().map(|(_, id)| u32::from(id.raw())));
    NativeBindings::new(read_rows(ids, |id| Ok((id, logical_key(id)?)))?)
}

pub(crate) fn logical_id(native: u32) -> u32 {
    match native {
        253 => 260,
        254 => 261,
        id => id,
    }
}

fn captions(
    menu: &Menu<'_>,
    indices: &[u8],
    rows: &[[u8; STRIDE]],
    id: usize,
) -> Result<NamedText> {
    let caption = |index: u32| {
        menu.bank.menu(
            word(indices, index as usize * 4)?,
            encoding_rs::WINDOWS_1252,
        )
    };
    let row = &rows[id];
    let mut name = caption(word(row, 16)?)?;
    if name.is_empty() {
        match id {
            51 => {
                // Grand Fall launches a projectile with no caption of its own.
                native!(descriptor = menu.word(MARTIAL_HANDLERS + 51 * 4)? =>
                    half(row, 0)? == 51 && menu.word(descriptor)? == 0x4092a0
                        && menu.image.matches(0x4092b0, &[0xe8, 0x2b, 0xeb, 1, 0])?
                        && menu.word(0x4092bb)? == 0x4092d0,
                    "Grand Fall ordinary caption producer changed");
            }
            144 => {
                // Divine Judgment's scene supplies a localized notice title.
                (menu.slot < 6
                    && half(row, 0)? == 281
                    && menu.word(SPELL_HANDLERS + 281 * 4)? == 0x8eb8e8
                    && menu.word(0x8eb8e8)? == 0x40f7c0)
                    .require("Divine Judgment notice producer changed")?;
                native!(reader menu; table: directory @ 0x8eb8d0 =>
                    table == 0x86ac0c + menu.slot * 4,
                        "Divine Judgment title language table changed");
                name = menu.caption(table, 0)?;
                (!name.is_empty()).require("Divine Judgment source title is empty")?;
            }
            248 => {
                // The hidden Indignation Judgment shares the acquired variant's scene.
                native!(alias = &rows[96] =>
                    half(row, 0)? == 280 && half(alias, 0)? == 297
                        && menu.word(SPELL_HANDLERS + 280 * 4)? == 0x8eaa48
                        && menu.word(SPELL_HANDLERS + 297 * 4)? == 0x8eaa48,
                    "Indignation Judgment scene/caption identity changed");
                name = caption(word(alias, 16)?)?;
                (!name.is_empty()).require("Indignation Judgment source caption is empty")?;
            }
            _ => {}
        }
    }
    Ok(NamedText {
        name,
        description: caption(word(row, 12)?)?,
    })
}

pub(crate) fn technique_rows(image: &Image) -> Result<impl Iterator<Item = (u16, &[u8])>> {
    Ok(image
        .rows::<STRIDE>(TECHNIQUES, NATIVE_COUNT)?
        .iter()
        .enumerate()
        .skip(1)
        .map(|(index, row)| (index as u16, row.as_slice())))
}

pub(crate) fn learning_lists(
    image: &Image,
) -> Result<impl Iterator<Item = Result<(PartyCharacterId, &[u8])>>> {
    const LENGTH: usize = 41;
    let rows = image.rows::<LENGTH>(LEARNING, PartyCharacterId::ALL.len())?;
    Ok(PartyCharacterId::ALL
        .into_iter()
        .zip(rows.iter())
        .map(|(owner, row)| {
            let entries = lookup!(row[1..1 + usize::from(row[0])] => "technique learning count exceeds source row")?;
            Ok((owner, entries))
        }))
}

pub(crate) fn spell_handler(image: &Image, selector: u16) -> Result<u32> {
    image.word(SPELL_HANDLERS + u32::from(selector) * 4)
}

/// A focused resident-effects cook only replaces spells using the resident
/// bank. A full table cook also links casts to their named stored scenes.
pub(crate) fn casts(
    job: Import<'_>,
    scenes: Option<&NativeBindings<scene::Definition>>,
) -> Result<BTreeSet<u32>> {
    let artes = job.source.artes()?;
    let spells = battle_projectiles::spells(job.source)?;
    let mut casts = BTreeSet::new();
    for (&id, &selector) in &artes.casts {
        let release = if let Some(release) = spells.get(&selector) {
            release.clone()
        } else if let Some(scenes) = scenes {
            action::Release::Scene {
                scene: scenes.target(selector.into())?.clone(),
            }
        } else {
            continue;
        };
        let key = action::Key::new(artes.keys.target(id)?.as_str())?;
        let execution = action::Execution::Cast {
            release: Box::new(release),
        };
        job.output.action(&key, execution)?;
        casts.insert(id);
    }
    Ok(casts)
}

/// A native row can carry several classification bits. The first matching
/// mask in each independent rule takes priority.
fn first_flag<T, const N: usize>(flags: u32, rules: [(u32, T); N]) -> Option<T> {
    rules
        .into_iter()
        .find_map(|(mask, value)| (flags & mask != 0).then_some(value))
}

fn capabilities(flags: u32, ai_target_scope: AiTargetScope) -> TechniqueCapabilities {
    use ArteFamily::*;
    use RegalArteFamily::*;
    TechniqueCapabilities {
        ai_target_scope,
        summon: flags & 0x20000000 != 0,
        family: first_flag(
            flags,
            [(0x20, Finisher), (0x10, Arcane), (8, Advanced), (4, Basic)],
        ),
        regal_family: first_flag(
            flags,
            [
                (0x08000000, Aerial),
                (0x04000000, AntiAir),
                (0x02000000, Ground),
            ],
        ),
        spell: flags & 0x80 != 0,
        aerial: flags & 0x40 != 0,
        uses_weapon_reach: flags & 2 == 0,
        chains_without_contact: flags & 0x1000 != 0,
        target: match flags & 0x001c0000 {
            0x00040000 => TechniqueTarget::Enemy,
            0x00080000 => TechniqueTarget::Ally,
            0x00100000 => TechniqueTarget::SelfTarget,
            _ => TechniqueTarget::Unavailable,
        },
        offensive: flags & 0x100 != 0,
        revives: flags & 0x2000 != 0,
        healing: flags & 0x200 != 0,
        ..Default::default()
    }
}

fn field_use(image: &Image, id: u16) -> Result<Option<TechniqueUse>> {
    // The field menu's eligibility and application switches both index IDs 98..=221.
    if !(98..=221).contains(&id) {
        return Ok(None);
    }
    let index = u32::from(id - 98);
    let target = image.byte(0x5206bc + index)?;
    if target == 5 {
        return Ok(None);
    }
    let case = image.byte(0x5209e0 + index)?;
    let handler = image.case(0x5209a4, 14, usize::from(case))?;
    // Read the HP recovery percentage. Revivals clear the knockout
    // and ailment flags before applying the percentage.
    let push = match target {
        0 => image.slice(handler, 2)?,
        1 => image
            .slice(handler, 0x25)?
            .windows(5)
            .find(|op| op[2..] == [0x66, 0x48, 0xe8])
            .context("missing party healing loop")?,
        2 | 3 => return Ok(Some(TechniqueUse::Cure { party: target == 3 })),
        4 => image.slice(handler + 0x1e, 2)?,
        _ => bail!("unknown field technique target"),
    };
    (push[0] == 0x6a).require("missing field healing percentage")?;
    let hp = push[1];
    Ok(Some(if target == 4 {
        TechniqueUse::Revive { hp }
    } else {
        TechniqueUse::Recover {
            hp,
            party: target == 1,
        }
    }))
}

fn prerequisite_uses(image: &Image, id: u16, reference: u16) -> Result<u16> {
    // Raine has two additional requirements. Each pairs a new technique
    // ID with a minimum use count for its prerequisite.
    for address in [0x432ebd, 0x432ede] {
        let check = image.slice(address, 22)?;
        if id == u16::from(check[3]) && u32::from(reference) == word(check, 7)? {
            return Ok(u16::from(check[21]));
        }
    }
    Ok(0)
}

fn named_id(row: &[u8], at: usize) -> Result<Option<Key>> {
    let value = half(row, at)? as i16;
    let id = u16::try_from(value).context("negative technique reference")?;
    (id != 0).then(|| source_key(id.into())).transpose()
}

fn references(row: &[u8], at: usize) -> Result<Vec<Key>> {
    Ok([named_id(row, at)?, named_id(row, at + 2)?]
        .into_iter()
        .flatten()
        .collect())
}

fn rules(
    image: &Image,
    rows: &[[u8; STRIDE]],
    id: u16,
    minimum_angel_progress: u32,
) -> Result<(Definition, ArteMenu)> {
    let row = &rows[usize::from(id)];
    let flags = word(row, 0x38)?;
    let parent_uses = half(row, 0x40)?;
    let route = match row[0x17] {
        1 => Some(LearningRoute::Technical),
        2 => Some(LearningRoute::Strike),
        _ => None,
    };
    let successor_alternatives = half(row, 0x2a)? == u16::MAX;
    let first = if successor_alternatives { 0x2c } else { 0x2a };
    let mut prerequisites = Vec::new();
    for at in (first..0x32).step_by(2) {
        let reference = half(row, at)? as i16;
        if reference == 0 {
            continue;
        }
        let reference = u16::try_from(reference).context("negative learning prerequisite")?;
        let (any_of, minimum_uses) = if successor_alternatives {
            let parent = lookup!(rows[usize::from(reference)] => "learning prerequisite outside native technique table")?;
            (references(parent, 0x1a)?, parent_uses)
        } else {
            let key = source_key(u32::from(reference))?;
            (vec![key], prerequisite_uses(image, id, reference)?)
        };
        prerequisites.push(LearningPrerequisite {
            any_of,
            minimum_uses,
        });
    }
    let learning = LearningRules {
        route,
        parent: named_id(row, 0x18)?,
        technical_successor: named_id(row, 0x1a)?,
        strike_successor: named_id(row, 0x1c)?,
        parent_uses,
        prerequisites,
        excludes: references(row, 0x32)?,
        minimum_angel_progress,
    };
    let element = match row[0x15] {
        0 => None,
        value => Some(
            *Element::ALL
                .get(usize::from(value - 1))
                .context("invalid technique element")?,
        ),
    };
    // The AI allows extra reach for long-range attacks.
    let range = word(row, 0x3c)? as i32 as f32;
    let action_range = if flags & 2 != 0 && range >= image.double_as_float(0x882eb0)? {
        image.float(0x883ff8)?
    } else {
        range
    };
    let rules = Definition {
        tp_cost: row[8],
        element,
        learning,
        capabilities: capabilities(
            flags,
            match row[0x16] {
                0 | 1 => AiTargetScope::Single,
                2 => AiTargetScope::Either,
                3 => AiTargetScope::Group,
                _ => bail!("unsupported technique AI target scope"),
            },
        ),
        admission_flash: first_flag(
            flags,
            [
                (0x80, None),
                (0x08000010, Some(AdmissionFlash::Arcane)),
                (0x04000008, Some(AdmissionFlash::Advanced)),
                (0x02000004, Some(AdmissionFlash::Basic)),
            ],
        )
        .flatten(),
        learn_on_level_up: flags & 0x80000000 != 0,
        casting: Casting {
            fixed_timing: flags & 0x60000020 != 0,
            // Finishers cannot use the shorter incantation.
            fallback_when_idle: flags & 0xa0 == 0x80,
            effects: first_flag(
                flags,
                [
                    (0x01000000, CastingEffects::Angel),
                    (0x00400000, CastingEffects::Offensive),
                    (0x00800000, CastingEffects::Healing),
                ],
            )
            .unwrap_or(CastingEffects::Standard),
        },
        action_range,
        cast_time_adjustment: half(row, 0x3c)? as i16,
        recovery_ticks: half(row, 0x3e)? as i16,
        required_level: half(row, 0x42)?,
    };
    let mut forget_with = Vec::new();
    for at in (0x1e..0x2a).step_by(2) {
        let alternative = half(row, at)?;
        if alternative != 0 {
            (at == 0x1e || !forget_with.is_empty())
                .require_with(|| format!("inactive forgetting alternatives for technique {id}"))?;
            forget_with.push(source_key(alternative.into())?);
        }
    }
    let menu = ArteMenu {
        rank: row[0x14],
        event_only: row[0x17] == 3,
        forget_with,
        field_use: field_use(image, id)?,
        ..Default::default()
    };
    Ok((rules, menu))
}

fn progression(
    image: &Image,
    rows: &[[u8; STRIDE]],
    variants: &[elemental::Variant],
) -> Result<(Lessons, BTreeMap<u16, u32>)> {
    let mut learning = BTreeMap::new();
    // Angel progress gates Ring Whirlwind and Grand Cross. Colette's
    // T/S successors share Ring Whirlwind's nonzero requirement.
    let mut angel_requirements = BTreeMap::from([
        (image.small(0x432e9d)?, 1),
        (image.small(0x432ead)?, image.word(0x432eb3)?),
    ]);
    for list in learning_lists(image)? {
        let (owner, list) = list?;
        if owner == PartyCharacterId::Colette {
            for &id in list {
                let row =
                    lookup!(rows[usize::from(id)] => "Colette technique outside source table")?;
                for at in [0x1a, 0x1c] {
                    let successor = half(row, at)? as i16;
                    if successor > 0 {
                        angel_requirements.insert(successor as u16, 1);
                    }
                }
            }
        }
        let mut ids = map_rows(list, |&id| logical_id(id.into()));
        for variant in variants.iter().filter(|v| v.allows(owner)) {
            let id = u32::from(variant.id);
            if ids.contains(&u32::from(variant.base)) && !ids.contains(&id) {
                ids.push(id);
            }
        }
        learning.insert(owner, output::ordered(read_rows(ids, logical_key)?)?);
    }
    Ok((learning, angel_requirements))
}

pub(crate) fn cook(job: Import<'_>, audio: &crate::battle_audio::Audio<'_>) -> Result<()> {
    let source = job.source;
    let artes = source.artes()?;
    let martial = source.martial()?;
    let scenes = battle_unison::scene_mappings(source, &artes.primary, &[])?;
    let casts = casts(job, Some(&scenes))?;
    entries(&source.menu()?, job.output, artes, |id, key| {
        if !casts.contains(&id) {
            battle_martial::publish(job, key, martial, id.try_into()?, audio)
                .with_context(|| format!("technique action {key}"))?;
        }
        Ok(())
    })
}

pub(crate) fn localized(job: Import<'_>) -> Result<()> {
    entries(
        &job.source.menu()?,
        job.output,
        job.source.artes()?,
        |_, _| Ok(()),
    )
}

fn entries(
    menu: &Menu<'_>,
    library: &Path,
    artes: &Artes,
    mut publish: impl FnMut(u32, &action::Key) -> Result<()>,
) -> Result<()> {
    let rows = menu.image.rows::<STRIDE>(TECHNIQUES, NATIVE_COUNT)?;
    let indices = menu
        .image
        .slice(menu.directory(0x8b88b4)?, NATIVE_COUNT * 3 * 4)?;
    let bindings = &artes.keys;
    let mut techniques = BTreeMap::new();
    for id in 1..NATIVE_COUNT as u16 {
        let key = bindings.target(logical_id(id.into()))?;
        let minimum_angel_progress = artes
            .angel_requirements
            .get(&id)
            .copied()
            .unwrap_or_default();
        let (rules, options) = rules(menu.image, rows, id, minimum_angel_progress)
            .with_context(|| format!("technique {id}"))?;
        let text = captions(menu, indices, rows, usize::from(id))
            .with_context(|| format!("technique {id}"))?;
        let entry = Entry {
            action: action::Key::new(key.as_str())?,
            skill: None,
            rules,
            menu: options,
            text: Caption::Ready(text),
        };
        declare!(techniques, key.clone() => entry, "duplicate technique key {key}");
    }
    for variant in &artes.elemental {
        let base = bindings.target(variant.base.into())?;
        let key = bindings.target(variant.id.into())?;
        let mut entry = lookup!(techniques[base] => "missing elemental base technique")?.clone();
        entry.rules.element = Some(variant.element);
        entry.rules.required_level = 0;
        entry.rules.learn_on_level_up = false;
        entry.rules.learning = LearningRules::default();
        entry.menu.event_only = true;
        entry.menu.forget_with = vec![key.clone()];
        entry.menu.elemental_uses = variant.uses;
        entry.menu.elemental_base = Some(base.clone());
        entry.action = action::Key::new(key.as_str())?;
        let member = half(&rows[usize::from(variant.base)], 0)?;
        let descriptor = menu.word(MARTIAL_HANDLERS + u32::from(member) * 4)?;
        entry
            .text
            .as_mut()
            .context("elemental base lacks a caption")?
            .name = menu.handler_caption(descriptor, variant.title.into())?;
        declare!(techniques, key.clone() => entry, "duplicate elemental technique key {key}");
    }
    for (id, key) in bindings.iter() {
        let owner = key
            .as_str()
            .strip_prefix("battle/artes/")
            .context("native arte owner")?;
        (!owner.contains('/')).require("native arte must occupy one owner directory")?;
        let entry = lookup!(mut techniques[key] => "missing native arte {key}")?;
        entry.skill = artes.skills.find(id).cloned();
        library.publish(key, entry)?;
        publish(id, &entry.action)?;
    }
    library.save(arte::document::BINDINGS, bindings)
}
