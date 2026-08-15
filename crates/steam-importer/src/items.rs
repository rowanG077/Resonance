//! Steam item catalogue, equipment properties and localized descriptions.
use crate::{menu_art::Atlas, pe, source::Source, text::Menu};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    items::{
        self, Action, Category, Characters, Description, EncounterAura, Entry, GrowthStat,
        Statistic,
    },
    menu::Sprite,
    menu_data::{EquipmentProperties, ItemAttention, ItemText, ItemView},
    resources::NativeBindings,
};
use resonance_importer::{authoring, decode_menu_text, output};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};
use symphonia_constants::{EquipmentEffectId, ItemId};

const ITEMS: u32 = 0x8d00c8;
const COUNT: usize = 531;
const STRIDE: usize = 60;

pub(crate) fn source_key(id: u32) -> Result<items::Key> {
    match id {
        528 => items::Key::new("items/free-pass-0528"),
        529 => items::Key::new("items/theater-ticket-0529"),
        530 => items::Key::new("items/forget-me-not-0530"),
        _ => resonance_importer::items::source_key(id),
    }
}

pub(crate) fn cook(source: &Source, library: &Path, atlas: &Atlas) -> Result<()> {
    let menu = source.menu()?;
    let image = menu.image;
    let captions = menu.directory(0x8b7200)?;
    let rows = image.slice(ITEMS, COUNT * STRIDE)?;
    let wing_pack = pe::word(rows, usize::from(ItemId::WingPack.raw()) * STRIDE + 0x34)?;
    let bindings = NativeBindings::new(
        (1..COUNT as u32)
            .map(|id| Ok((id, source_key(id)?)))
            .collect::<Result<Vec<_>>>()?,
    )?;
    let models = crate::equipment::source_bindings(source)?;
    let caption = |row: &[u8], at| -> Result<_> {
        let index = pe::word(row, at)?;
        if at == 0x38 && index == 0 {
            return Ok(String::new());
        }
        ensure!(index < 1064, "item caption index {index} exceeds directory");
        let text = menu.caption(captions, index)?;
        // Steam shows A for the Wing Pack. The shared travel controls
        // use Cancel (B) to board or land and Confirm (A) to accelerate.
        Ok(if at == 0x34 && index == wing_pack {
            text.replace("\u{b}\x06", "\u{b}\x08")
        } else {
            text
        })
    };
    let characters = crate::characters::native_bindings()?;
    // Kratos shares Zelos's equipment bit. The switch at 0x52fe08
    // explicitly strips that bit for Zelos on selected items.
    let first = pe::word(image.slice(0x52fe0a, 4)?, 0)?.wrapping_neg() as usize;
    let restrictions = image.slice(0x52fe30, 128)?;
    let views = views(image)?;
    let attention = attention(image)?;
    let mut entries = BTreeMap::new();
    let mut used_descriptions = BTreeSet::new();
    for (index, row) in rows.as_chunks::<STRIDE>().0.iter().enumerate().skip(1) {
        let key = bindings.target(index as u32)?;
        let category = Category::try_from(row[0x1a])?;
        let raw_mask = u16::from(row[0x15]);
        let mut mask = raw_mask | ((raw_mask & 0x20) << 3);
        if restrictions.get(index.wrapping_sub(first)) == Some(&0) {
            mask &= !0x20;
        }
        let properties = properties(image, index as u32, row, &mut used_descriptions)?;
        let stats = Statistic::ALL
            .into_iter()
            .enumerate()
            .filter_map(|(index, stat)| {
                let value = if index < 3 {
                    i16::from_le_bytes([row[8 + index * 2], row[9 + index * 2]])
                } else {
                    i16::from(row[11 + index] as i8)
                };
                (value != 0).then_some((stat, value))
            })
            .collect();
        let transform = pe::half(row, 0x18)?;
        let price = u32::try_from(pe::word(row, 4)? as i32).context("negative item price")?;
        let entry = Entry {
            category,
            characters: Characters::from_mask(mask, &characters)?,
            stack_limit: None,
            field_usable: row[0x17] & 1 != 0,
            battle_usable: row[0x17] & 2 != 0,
            view: views.get(&index).copied(),
            stats,
            properties,
            price,
            transforms_to: (transform != 0)
                .then(|| bindings.target(u32::from(transform)).cloned())
                .transpose()?,
            field_use: field_use(image, index, row[0x17])?,
            attention: attention.get(&index).copied(),
            meal_recovery_excluded: item_check(image, 0x4f4ad6, 4, index)?,
            battle_use: battle_use(image, index)?,
            icon: Some(atlas.icon(Sprite::ItemImages, index)?),
            model: models.get(&(index as u32)).cloned().flatten(),
            text: serde_json::to_value(ItemText {
                name: caption(row, 0)?,
                description: decode_menu_text(&caption(row, 0x34)?, 9)?,
                details: decode_menu_text(&caption(row, 0x38)?, 9)?,
            })?,
        };
        ensure!(
            entries.insert(key.clone(), entry).is_none(),
            "duplicate item name"
        );
    }
    output::family(library, entries)?;
    output::family(library, descriptions(&menu, &used_descriptions)?)?;
    output::json(&library.join("bindings/items.jsonc"), &bindings)
}

fn descriptions(
    menu: &Menu<'_>,
    used: &BTreeSet<EquipmentEffectId>,
) -> Result<BTreeMap<items::DescriptionKey, Description>> {
    use EquipmentEffectId as Effect;
    let captions = menu.directory(0x8b8848)?;
    let overrides = [
        menu.image.slice(0x529429, 4)?,
        menu.image.slice(0x529431, 4)?,
    ];
    let mut result = BTreeMap::new();
    for &id in used {
        let mut targets = Vec::new();
        for pair in overrides.iter().flat_map(|bytes| bytes.as_chunks::<2>().0) {
            if pair[0] == id.raw() {
                targets.push(Effect::try_from(pair[1])?);
            }
        }
        if id == Effect::PhysicalAilmentImmunity {
            targets.extend([
                Effect::PoisonImmunity,
                Effect::ParalysisImmunity,
                Effect::WeaknessImmunity,
                Effect::PetrificationImmunity,
                Effect::CurseImmunity,
                Effect::ReducedItemEffectImmunity,
                Effect::HeavyImmunity,
            ]);
        }
        let suppresses = targets
            .into_iter()
            .filter(|target| used.contains(target))
            .map(authoring::source_key)
            .collect::<Result<Vec<_>>>()?;
        let description = Description::new(menu.caption(captions, id.into())?, suppresses);
        result.insert(authoring::source_key(id)?, description);
    }
    Ok(result)
}

// Cooking and the battle title counters each compare a list of IDs with
// consecutive six-byte cmp ax/dx, imm8 and conditional branch pairs.
fn item_check(image: &pe::Image, address: u32, count: usize, index: usize) -> Result<bool> {
    let checks = image.slice(address, count * 6)?.as_chunks::<6>().0;
    Ok(checks.iter().any(|case| usize::from(case[3]) == index))
}

// The inventory highlight routine at 0x515be0 checks HP and TP separately.
// Mixed recovery items satisfy both tests.
fn attention(image: &pe::Image) -> Result<BTreeMap<usize, ItemAttention>> {
    use ItemAttention::*;
    let id = |at| -> Result<usize> { Ok(usize::from(image.byte(at)?)) };
    let mut result = BTreeMap::new();
    for (index, &case) in image.slice(0x515e84, 8)?.iter().enumerate() {
        if case == 0 {
            result.insert(index + 1, LowHp);
        }
    }
    for item in (id(0x515c9a)?..=id(0x515c9f)?).chain([id(0x515ca4)?]) {
        result
            .entry(item)
            .and_modify(|kind| *kind = LowVitals)
            .or_insert(LowTp);
    }
    result.insert(id(0x515d18)?, Knockout);
    result.insert(id(0x515d54)?, Ailment);
    let all = id(0x515d91)?;
    result.insert(all, AllAilments);
    result.insert(all + 1, MagicalAilment);
    Ok(result)
}

// Six direct inventory actions and the rename action after choosing a member.
fn views(image: &pe::Image) -> Result<BTreeMap<usize, ItemView>> {
    use ItemView::*;
    let mut result = BTreeMap::new();
    for (at, view) in [
        (0x5182d7, CollectorsBook),
        (0x518307, MonsterList),
        (0x518338, FigurineBook),
        (0x518376, TetheallaMap),
        (0x5183a6, SylvarantMap),
        (0x5183d7, TrainingManual),
    ] {
        result.insert(usize::from(image.byte(at)?), view);
    }
    result.insert(pe::word(image.slice(0x5187fd, 4)?, 0)? as usize, NameEditor);
    Ok(result)
}

// 0x515520 dispatches on item ID minus one. The inventory opens the
// transformation picker separately, before dispatching ordinary field uses.
fn field_use(image: &pe::Image, index: usize, flags: u8) -> Result<Option<Action>> {
    if flags & 1 == 0 || index > 36 {
        return Ok(None);
    }
    if index == usize::from(image.byte(0x518168)?) {
        return Ok(Some(Action::Transform));
    }
    let handler = pe::word(image.slice(0x515808, 36 * 4)?, (index - 1) * 4)?;
    let recover = |hp, tp, party| Action::Recover { hp, tp, party };
    Ok(Some(match handler {
        0x515632 => Action::Cure,
        0x5155fd => Action::Revive,
        0x5157c1 | 0x5157d6 => Action::EncounterRate {
            aura: match image.byte(handler + 11)? {
                1 => EncounterAura::Holy,
                2 => EncounterAura::Dark,
                rate => anyhow::bail!("unknown Steam encounter rate {rate}"),
            },
        },
        // The party loops push the recovery percentage inside the loop.
        0x51575a => recover(image.byte(0x51577a)?, 0, true),
        0x515791 => recover(0, image.byte(0x5157aa)?, true),
        0x5157ee => return Ok(None),
        _ => {
            // The helper called by the handler identifies the stat. Percent
            // arguments are pushed as bytes, flat stat points go in ECX.
            let code = image.slice(handler, 18)?;
            let (amount, call) = match code[0] {
                0x6a => (code[1], 4),
                0xb9 => (u8::try_from(pe::word(code, 1)?)?, 7),
                _ => anyhow::bail!("unknown Steam field item handler {handler:#x}"),
            };
            let helper = |call: usize| -> Result<u32> {
                ensure!(
                    code[call] == 0xe8,
                    "missing Steam field item call at {handler:#x}"
                );
                Ok((handler + call as u32 + 5).wrapping_add(pe::word(code, call + 1)?))
            };
            let herb = |stat| Action::Herb {
                stat,
                amount: f64::from(amount),
                percent: matches!(stat, GrowthStat::MaxTp | GrowthStat::MaxHp),
            };
            match helper(call)? {
                0x5300c0 if code[9] == 0x6a => {
                    ensure!(helper(13)? == 0x5301e0, "unknown Steam mixed recovery call");
                    recover(amount, code[10], false)
                }
                0x5300c0 => recover(amount, 0, false),
                0x5301e0 => recover(0, amount, false),
                0x530240 => herb(GrowthStat::MaxTp),
                0x530190 => herb(GrowthStat::MaxHp),
                0x530290 => herb(GrowthStat::Strength),
                0x5302c0 => herb(GrowthStat::Defense),
                0x5302f0 => herb(GrowthStat::Accuracy),
                0x530320 => herb(GrowthStat::Evasion),
                target => anyhow::bail!("unknown Steam field item helper {target:#x}"),
            }
        }
    }))
}

// 0x4662e0 has its own item switch and recovery operands. In particular,
// mixed gels use one adjusted percentage for both HP and TP in battle.
fn battle_use(image: &pe::Image, index: usize) -> Result<Option<items::BattlePolicy>> {
    use items::BattleUse::*;
    use resonance_content::menu_data::Element;
    let Some(&case) = image.slice(0x466dd8, 51)?.get(index - 1) else {
        return Ok(None);
    };
    let handler = pe::word(image.slice(0x466d54, 33 * 4)?, usize::from(case) * 4)?;
    let percent = |at| -> Result<u8> {
        let code = image.slice(at, 5)?;
        ensure!(
            code[0] == 0xbf,
            "missing Steam battle item percentage at {at:#x}"
        );
        Ok(u8::try_from(pe::word(code, 1)?)?)
    };
    let recover = |hp, tp, party| Recover { hp, tp, party };
    let effect = match handler {
        0x466334 | 0x4663a2 => recover(percent(handler + 12)?, 0, false),
        0x466410 | 0x4664c0 => recover(0, percent(handler + 12)?, false),
        0x466575 | 0x4664f3 => {
            let both = percent(handler + 12)?;
            recover(both, both, false)
        }
        0x466443 => FullRecovery,
        0x4665f7 => recover(percent(0x466669)?, 0, true),
        0x4666f0 => recover(0, percent(0x466770)?, true),
        0x4667f9 => Cure,
        0x466861 => Revive,
        0x46683e => CureAll,
        0x46681b => AntiMagic,
        0x466a6e | 0x466b47 => Flare,
        0x466a99 => Guard,
        0x466ac4 => Acuity,
        0x466aef | 0x466b72 => PhysicalAilmentGuard,
        0x466b1b | 0x466b78 => MagicalAilmentGuard,
        0x466ba0 => Scan,
        0x466bcf => AllDivide,
        0x466bdd => Hourglass,
        0x466926..=0x466a45 => {
            // Quartz handlers push a one-based attack element for 0x43d350.
            let code = image.slice(handler, 3)?;
            ensure!(code[..2] == [0x57, 0x6a], "missing Steam quartz element");
            let element = code[2]
                .checked_sub(1)
                .and_then(|index| Element::ALL.get(usize::from(index)))
                .context("invalid Steam quartz element")?;
            Quartz { element: *element }
        }
        0x466c05 => return Ok(None),
        _ => anyhow::bail!("unknown Steam battle item handler {handler:#x}"),
    };
    Ok(Some(items::BattlePolicy {
        records_gel_use: item_check(image, 0x488e63, 6, index)?,
        records_potion_use: item_check(image, 0x488e03, 8, index)?,
        effect,
    }))
}

fn properties(
    image: &pe::Image,
    id: u32,
    row: &[u8],
    used: &mut BTreeSet<EquipmentEffectId>,
) -> Result<EquipmentProperties> {
    use EquipmentEffectId as E;
    use resonance_content::{
        battle_profile::Species,
        menu_data::{
            Element, EquipmentAilment as Ailment, EquipmentRescue, ExStat, ExStatBonus, TpDiscount,
        },
    };
    ensure!(row[0x13] <= 8, "invalid weapon element");
    let primary = E::try_from(row[0x14])?;
    let effects = [
        E::try_from(row[0x26])?,
        E::try_from(row[0x28])?,
        E::try_from(row[0x2a])?,
        E::try_from(row[0x2c])?,
    ];
    let operand = |at| pe::word(image.slice(at, 4)?, 0);
    let mut value = EquipmentProperties {
        attack_element: row[0x13]
            .checked_sub(1)
            .map(|index| Element::ALL[index as usize]),
        neutral_resistance: row[0x1b] as i8,
        resistance: Element::ALL
            .into_iter()
            .zip(&row[0x1c..0x24])
            .filter_map(|(element, &raw)| {
                let amount = raw as i8;
                (amount != 0).then_some((element, amount))
            })
            .collect(),
        critical_chance_bonus: row[0x12],
        technique_drift: row[0x31] as i8,
        species_bonus: match primary {
            E::PlantDamage => Some(Species::Plant),
            E::UndeadDamage => Some(Species::Undead),
            E::BeastDamage => Some(Species::Beast),
            E::MagicalDamage => Some(Species::Magical),
            E::MachineDamage => Some(Species::Machine),
            E::HumanDamage => Some(Species::Human),
            E::BirdDamage => Some(Species::Bird),
            E::InsectDamage => Some(Species::Insect),
            E::AquaticDamage => Some(Species::Aquatic),
            E::ImmaterialDamage => Some(Species::Immaterial),
            E::DragonDamage => Some(Species::Dragon),
            E::AngelDamage => Some(Species::Angel),
            _ => None,
        },
        // The battle initializer compares item IDs separately from the
        // effect slots. The nine Devil's Arms each use a mov/cmp/branch.
        physical_damage_boost: id == operand(0x47b09a)?,
        physical_damage_reduction: id == operand(0x47b0ab)?,
        magic_damage_boost: id == operand(0x47b0bc)?,
        kills_damage: image
            .slice(0x47af78, 9 * 10)?
            .as_chunks::<10>()
            .0
            .iter()
            .any(|case| case[1..5] == id.to_le_bytes()),
        rescue: if id == operand(0x43ea88)? {
            Some(EquipmentRescue::Chance)
        } else if id == operand(0x43eb3b)? {
            Some(EquipmentRescue::Consumable)
        } else {
            None
        },
        ..Default::default()
    };
    // The accessory switch subtracts its first ID before indexing. The
    // handlers implement their multipliers with shifts, adds and LEAs.
    let index = id.wrapping_add(operand(0x530b82)?) as usize;
    if let Some(&case) = image.slice(0x530e34, 58)?.get(index) {
        let handler = pe::word(image.slice(0x530e18, 7 * 4)?, usize::from(case) * 4)?;
        let bonus = match handler {
            0x530c5f => Some((ExStat::MaxHp, 30)),
            0x530c9e => Some((ExStat::MaxTp, 30)),
            0x530b9d => Some((ExStat::Defense, 10)),
            0x530c4b => Some((ExStat::Defense, 15)),
            0x530c57 => Some((ExStat::Defense, 5)),
            0x530bdb => Some((ExStat::Strength, 10)),
            0x530cdb => None,
            _ => anyhow::bail!("unknown Steam accessory bonus handler {handler:#x}"),
        };
        if let Some((stat, percent)) = bonus {
            value.stat_bonuses.push(ExStatBonus { stat, percent });
        }
    }
    // All slots supply descriptions, Gald and escape modifiers. Other
    // modifiers only apply in the four active slots after the primary effect.
    for (slot, effect) in std::iter::once(primary).chain(effects).enumerate() {
        if effect.resource_name().is_some() {
            used.insert(effect);
            value.descriptions.push(authoring::source_key(effect)?);
        }
        match effect {
            E::GaldBonus50Percent => value.gald_one_and_a_half = true,
            E::GaldBonus100Percent => value.gald_double = true,
            E::FasterEscape => value.quick_escape = true,
            E::Unassigned6
            | E::ReducedItemEffectImmunity
            | E::ExperienceBonus50Percent
            | E::ExperienceBonus100Percent => value.unsupported_modifier = true,
            _ if slot == 0 => continue,
            E::PoisonImmunity => {
                value.immunities.insert(Ailment::Poison);
            }
            E::StunImmunity => {
                value.immunities.insert(Ailment::Stun);
            }
            E::ParalysisImmunity => {
                value.immunities.insert(Ailment::Paralysis);
            }
            E::WeaknessImmunity => {
                value.immunities.insert(Ailment::Weak);
            }
            E::PetrificationImmunity => {
                value.immunities.insert(Ailment::Petrify);
            }
            E::CurseImmunity => {
                value.immunities.insert(Ailment::Curse);
            }
            E::HeavyImmunity => {
                value.immunities.insert(Ailment::Heavy);
            }
            E::PhysicalAilmentImmunity => {
                value.immunities.insert(Ailment::PhysicalAilments);
            }
            E::PhysicalAilmentResistance => value.ailment_resistance = true,
            E::ShorterStun => value.short_stun = true,
            E::HeavyBoots => {
                value.ailments.insert(Ailment::Heavy);
            }
            E::FasterCasting => value.faster_casting = true,
            E::ThirdTpCost => value.tp_discount = value.tp_discount.max(TpDiscount::Third),
            E::HalfTpCost => value.tp_discount = TpDiscount::Half,
            E::SmallHpRegeneration => value.hp_regeneration += 1,
            E::SmallTpRegeneration => value.tp_regeneration += 1,
            E::LargeHpRegeneration => value.hp_regeneration += 3,
            E::LargeTpRegeneration => value.tp_regeneration += 3,
            E::HpOnDefeat => value.kill_hp_recovery = true,
            E::TpOnDefeat => value.kill_tp_recovery = true,
            E::FasterMovement => value.movement_bonus += 1,
            E::SlowerMovement => value.movement_bonus -= 1,
            E::DarkSeal => {
                value.ailments.insert(Ailment::Curse);
                value.defense_halved = true;
                value.experience_percent = value.experience_percent.max(50);
            }
            E::DemonsSeal => {
                value
                    .ailments
                    .extend([Ailment::Poison, Ailment::Curse, Ailment::PhysicalAilments]);
                value.experience_percent = 100;
            }
            _ => {}
        }
    }
    Ok(value)
}
