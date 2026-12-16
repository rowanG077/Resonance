//! Native item rows directly into the named item catalogue.
use crate::{dol, output, text};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    items::{
        self, Action, Category, Characters, Description, EncounterAura, Entry, GrowthStat,
        Statistic,
    },
    menu_data::{EquipmentProperties, ItemAttention, ItemText, ItemView},
};
use std::collections::{BTreeMap, BTreeSet};
use symphonia_constants::{EquipmentEffectId, ItemId};

const ITEMS: u32 = 0x801fad98;
const COUNT: usize = ItemId::ALL.len();
const STRIDE: usize = 60;
const DESCRIPTIONS: u32 = 0x80199bd0;

pub(crate) fn source_key(id: u32) -> Result<items::Key> {
    crate::authoring::source_key(ItemId::try_from(u16::try_from(id)?)?)
}

pub fn cook(destination: &crate::Destination) -> Result<()> {
    cook_with_menu(
        destination,
        &crate::menu_sprites::read(destination.extraction()?)?,
    )
}

fn caption(exe: &[u8], row: &[u8], at: usize) -> Result<String> {
    let pointer = dol::u32(row, at)?;
    if pointer == 0 {
        Ok(String::new())
    } else {
        text::string(exe, pointer)
    }
}

fn attention(id: ItemId) -> Option<ItemAttention> {
    use ItemAttention::*;
    match id {
        ItemId::AppleGel | ItemId::LemonGel | ItemId::EnergyTablets => Some(LowHp),
        ItemId::OrangeGel | ItemId::PineappleGel | ItemId::SpiritBottle => Some(LowTp),
        ItemId::MelangeGel | ItemId::MiracleGel | ItemId::Elixir => Some(LowVitals),
        ItemId::PanaceaBottle => Some(Ailment),
        ItemId::LifeBottle => Some(Knockout),
        ItemId::MiracleBottle => Some(AllAilments),
        ItemId::AntiMagicBottle => Some(MagicalAilment),
        _ => None,
    }
}

fn view(id: ItemId) -> Option<ItemView> {
    use ItemView::*;
    match id {
        ItemId::TetheAllaMap => Some(TetheallaMap),
        ItemId::SylvarantMap => Some(SylvarantMap),
        ItemId::CollectorSBook => Some(CollectorsBook),
        ItemId::MonsterList => Some(MonsterList),
        ItemId::FigurineBook => Some(FigurineBook),
        ItemId::TrainingManual => Some(TrainingManual),
        ItemId::RenameGem => Some(NameEditor),
        _ => None,
    }
}

fn recovery(id: ItemId) -> Option<(u8, u8, bool)> {
    Some(match id {
        ItemId::AppleGel => (30, 0, false),
        ItemId::LemonGel => (60, 0, false),
        ItemId::OrangeGel => (0, 30, false),
        ItemId::PineappleGel => (0, 60, false),
        ItemId::MelangeGel => (30, 30, false),
        ItemId::MiracleGel => (60, 60, false),
        ItemId::Elixir => (100, 100, false),
        ItemId::EnergyTablets => (30, 0, true),
        ItemId::SpiritBottle => (0, 30, true),
        _ => return None,
    })
}

fn field_use(id: ItemId, flags: u8) -> Option<Action> {
    if flags & 1 == 0 {
        return None;
    }
    if let Some((hp, tp, party)) = recovery(id) {
        return Some(Action::Recover { hp, tp, party });
    }
    let herb = |stat, strong| {
        let percent = matches!(stat, GrowthStat::MaxTp | GrowthStat::MaxHp);
        let amount = match (percent, strong) {
            (true, true) => 10.,
            (true, false) => 5.,
            (false, true) => 3.,
            (false, false) => 1.,
        };
        Action::Herb {
            stat,
            amount,
            percent,
        }
    };
    Some(match id {
        ItemId::PanaceaBottle | ItemId::MiracleBottle => Action::Cure,
        ItemId::LifeBottle => Action::Revive,
        ItemId::RuneBottle => Action::Transform,
        ItemId::HolyBottle => Action::EncounterRate {
            aura: EncounterAura::Holy,
        },
        ItemId::DarkBottle => Action::EncounterRate {
            aura: EncounterAura::Dark,
        },
        ItemId::Savory => herb(GrowthStat::MaxTp, false),
        ItemId::Sage => herb(GrowthStat::MaxHp, false),
        ItemId::Lavender => herb(GrowthStat::Strength, false),
        ItemId::Bellebane => herb(GrowthStat::Defense, false),
        ItemId::Rosemary => herb(GrowthStat::Accuracy, false),
        ItemId::Saffron => herb(GrowthStat::Evasion, false),
        ItemId::RedSavory => herb(GrowthStat::MaxTp, true),
        ItemId::RedSage => herb(GrowthStat::MaxHp, true),
        ItemId::RedLavender => herb(GrowthStat::Strength, true),
        ItemId::RedBellebane => herb(GrowthStat::Defense, true),
        ItemId::RedRosemary => herb(GrowthStat::Accuracy, true),
        ItemId::RedSaffron => herb(GrowthStat::Evasion, true),
        _ => return None,
    })
}

fn battle_use(id: ItemId) -> Option<items::BattlePolicy> {
    use items::BattleUse::*;
    use resonance_content::menu_data::Element;
    let effect = match id {
        ItemId::Elixir => FullRecovery,
        ItemId::PanaceaBottle => Cure,
        ItemId::LifeBottle => Revive,
        ItemId::MiracleBottle => CureAll,
        ItemId::AntiMagicBottle => AntiMagic,
        ItemId::FlareBottle | ItemId::FlanoirPotion => Flare,
        ItemId::GuardBottle => Guard,
        ItemId::AcuityBottle => Acuity,
        ItemId::SyrupBottle | ItemId::PalmaPotion => PhysicalAilmentGuard,
        ItemId::ShellBottle | ItemId::MizuhoPotion => MagicalAilmentGuard,
        ItemId::MagicLens => Scan,
        ItemId::AllDivide => AllDivide,
        ItemId::Hourglass => Hourglass,
        ItemId::AquaQuartz => Quartz {
            element: Element::Water,
        },
        ItemId::GreenQuartz => Quartz {
            element: Element::Wind,
        },
        ItemId::RedQuartz => Quartz {
            element: Element::Fire,
        },
        ItemId::YellowQuartz => Quartz {
            element: Element::Earth,
        },
        ItemId::BlueQuartz => Quartz {
            element: Element::Ice,
        },
        ItemId::PurpleQuartz => Quartz {
            element: Element::Lightning,
        },
        ItemId::BlackQuartz => Quartz {
            element: Element::Darkness,
        },
        ItemId::WhiteQuartz => Quartz {
            element: Element::Light,
        },
        _ => {
            let (hp, tp, party) = recovery(id)?;
            Recover { hp, tp, party }
        }
    };
    Some(items::BattlePolicy {
        records_gel_use: matches!(effect, Recover { party: false, .. }),
        records_potion_use: matches!(
            effect,
            Flare | Guard | Acuity | PhysicalAilmentGuard | MagicalAilmentGuard
        ),
        effect,
    })
}

pub(crate) fn cook_with_menu(
    destination: &crate::Destination,
    menu: &crate::menu_sprites::MenuSource,
) -> Result<()> {
    let exe = &menu.exe;
    let models = crate::battle_equipment::source_bindings(destination.extraction()?)?;
    ensure!(
        ItemId::ALL
            .iter()
            .filter(|id| id.resource_name().is_some())
            .count()
            == COUNT - 1,
        "item names do not cover native table"
    );
    let characters = crate::characters::native_bindings()?;
    let mut entries = BTreeMap::new();
    let mut used_descriptions = BTreeSet::new();
    for (id, row) in dol::slice(exe, ITEMS, COUNT * STRIDE)?
        .as_chunks::<STRIDE>()
        .0
        .iter()
        .enumerate()
        .skip(1)
    {
        let id = ItemId::try_from(u16::try_from(id)?)?;
        let category = Category::try_from(row[0x1a])?;
        let raw_mask = u16::from(row[0x15]);
        let mut mask = raw_mask | ((raw_mask & 0x20) << 3);
        if matches!(
            id,
            ItemId::Flamberge | ItemId::Brunnhilde | ItemId::Sigurd | ItemId::Arredoval
        ) {
            mask &= !0x20;
        }
        let properties = properties(id, row)?;
        used_descriptions.extend(properties.descriptions.iter().map(|key| {
            key.as_str()
                .strip_prefix("equipment-descriptions/")
                .unwrap()
                .to_owned()
        }));
        let stats = Statistic::ALL
            .into_iter()
            .enumerate()
            .filter_map(|(index, stat)| {
                let value = if index < 3 {
                    i16::from_be_bytes([row[8 + index * 2], row[9 + index * 2]])
                } else {
                    i16::from(row[11 + index] as i8)
                };
                (value != 0).then_some((stat, value))
            })
            .collect();
        let transform = dol::u16(row, 0x18)?;
        let price = u32::try_from(dol::u32(row, 4)? as i32).context("negative item price")?;
        let entry = Entry {
            category,
            characters: Characters::from_mask(mask, &characters)?,
            stack_limit: None,
            field_usable: row[0x17] & 1 != 0,
            battle_usable: row[0x17] & 2 != 0,
            view: view(id),
            stats,
            properties,
            price,
            transforms_to: (transform != 0)
                .then(|| source_key(u32::from(transform)))
                .transpose()?,
            field_use: field_use(id, row[0x17]),
            attention: attention(id),
            meal_recovery_excluded: matches!(
                id,
                ItemId::PurpleSatay | ItemId::WhiteSatay | ItemId::RedSatay | ItemId::BlackSatay
            ),
            battle_use: battle_use(id),
            icon: Some(menu.icon(
                resonance_content::menu::Sprite::ItemImages,
                usize::from(id.raw()),
            )?),
            model: models.get(&u32::from(id)).cloned().flatten(),
            text: serde_json::to_value(ItemText {
                name: caption(exe, row, 0)?,
                description: caption(exe, row, 0x34)?,
                details: caption(exe, row, 0x38)?,
            })?,
        };
        ensure!(
            entries
                .insert(crate::authoring::source_key(id)?, entry)
                .is_none(),
            "duplicate item name"
        );
    }
    let equipment_descriptions = descriptions(exe, &used_descriptions)?;
    let bindings = crate::authoring::native_bindings::<Entry, ItemId>()?;
    output::Publication::default()
        .family(entries)?
        .family(equipment_descriptions)?
        .write(
            destination,
            [output::json_file("bindings/items.jsonc", &bindings)?],
        )
}

fn descriptions(
    exe: &[u8],
    used: &BTreeSet<String>,
) -> Result<BTreeMap<items::DescriptionKey, Description>> {
    let overrides = dol::slice(exe, 0x8035c93c, 8)?;
    let mut result = BTreeMap::new();
    for name in used {
        let id = EquipmentEffectId::ALL
            .into_iter()
            .find(|id| id.resource_name() == Some(name.as_str()))
            .with_context(|| format!("missing source equipment description {name}"))?;
        let mut suppresses = Vec::new();
        for target in overrides
            .as_chunks::<2>()
            .0
            .iter()
            .filter_map(|pair| (pair[0] == id.raw()).then_some(pair[1]))
            .chain(
                (id == EquipmentEffectId::PhysicalAilmentImmunity)
                    .then_some(
                        [
                            EquipmentEffectId::PoisonImmunity,
                            EquipmentEffectId::ParalysisImmunity,
                            EquipmentEffectId::WeaknessImmunity,
                            EquipmentEffectId::PetrificationImmunity,
                            EquipmentEffectId::Unassigned6,
                            EquipmentEffectId::CurseImmunity,
                            EquipmentEffectId::ReducedItemEffectImmunity,
                            EquipmentEffectId::HeavyImmunity,
                        ]
                        .map(EquipmentEffectId::raw),
                    )
                    .into_iter()
                    .flatten(),
            )
        {
            if let Some(target) = EquipmentEffectId::try_from(target)?.resource_name()
                && used.contains(target)
            {
                suppresses.push(items::DescriptionKey::new(format!(
                    "equipment-descriptions/{target}"
                ))?);
            }
        }
        let pointer = dol::u32(dol::slice(exe, DESCRIPTIONS + u32::from(id) * 4, 4)?, 0)?;
        result.insert(
            items::DescriptionKey::new(format!("equipment-descriptions/{name}"))?,
            Description::new(text::string(exe, pointer)?, suppresses),
        );
    }
    Ok(result)
}

fn properties(id: ItemId, row: &[u8]) -> Result<EquipmentProperties> {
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
        physical_damage_boost: id == ItemId::AttackRing,
        physical_damage_reduction: id == ItemId::DefenseRing,
        magic_damage_boost: id == ItemId::MagicRing,
        kills_damage: matches!(
            id,
            ItemId::Nebilim
                | ItemId::EvilEye
                | ItemId::Disaster
                | ItemId::HeartOfChaos
                | ItemId::GatesOfHell
                | ItemId::Fafnir
                | ItemId::SoulEater
                | ItemId::Diablos
                | ItemId::Apocalypse
        ),
        rescue: match id {
            ItemId::ReviveRing => Some(EquipmentRescue::Chance),
            ItemId::ReverseDoll => Some(EquipmentRescue::Consumable),
            _ => None,
        },
        descriptions: std::iter::once(primary)
            .chain(effects)
            .filter_map(EquipmentEffectId::resource_name)
            .map(|name| items::DescriptionKey::new(format!("equipment-descriptions/{name}")))
            .collect::<Result<Vec<_>>>()?,
        ..Default::default()
    };
    if let Some((stat, percent)) = match id {
        ItemId::BlackOnyx => Some((ExStat::MaxHp, 30)),
        ItemId::Moonstone => Some((ExStat::MaxTp, 30)),
        ItemId::GuardianSymbol => Some((ExStat::Defense, 10)),
        ItemId::BlueTalisman => Some((ExStat::Defense, 15)),
        ItemId::Talisman => Some((ExStat::Defense, 5)),
        ItemId::WarriorSymbol => Some((ExStat::Strength, 10)),
        _ => None,
    } {
        value.stat_bonuses.push(ExStatBonus { stat, percent });
    }
    // Primary and active effect slots have different meanings for some IDs.
    for (effect, active) in
        std::iter::once((primary, false)).chain(effects.into_iter().map(|effect| (effect, true)))
    {
        match effect {
            E::None => {}
            E::GaldBonus50Percent => value.gald_one_and_a_half = true,
            E::GaldBonus100Percent => value.gald_double = true,
            E::FasterEscape => value.quick_escape = true,
            E::PoisonImmunity
            | E::StunImmunity
            | E::ParalysisImmunity
            | E::WeaknessImmunity
            | E::PetrificationImmunity
            | E::CurseImmunity
            | E::HeavyImmunity
            | E::PhysicalAilmentImmunity
            | E::PhysicalAilmentResistance
            | E::ShorterStun
            | E::HeavyBoots
            | E::FasterCasting
            | E::ThirdTpCost
            | E::HalfTpCost
            | E::SmallHpRegeneration
            | E::SmallTpRegeneration
            | E::LargeHpRegeneration
            | E::LargeTpRegeneration
            | E::HpOnDefeat
            | E::TpOnDefeat
            | E::DarkSeal
            | E::DemonsSeal
                if !active => {}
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
            E::FasterMovement if active => value.movement_bonus += 1,
            E::SlowerMovement if active => value.movement_bonus -= 1,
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
            E::Venom
            | E::GhostShell
            | E::IncreasedPhysicalDamage
            | E::ReducedPhysicalDamage
            | E::IncreasedMagicDamage
            | E::FasterMovement
            | E::SlowerMovement
            | E::RabbitsFootFirst
            | E::RabbitsFootSecond
            | E::PlantDamage
            | E::UndeadDamage
            | E::BeastDamage
            | E::MagicalDamage
            | E::MachineDamage
            | E::HumanDamage
            | E::BirdDamage
            | E::InsectDamage
            | E::AquaticDamage
            | E::ImmaterialDamage
            | E::DragonDamage
            | E::AngelDamage => {}
            E::Unassigned6
            | E::ReducedItemEffectImmunity
            | E::ExperienceBonus50Percent
            | E::ExperienceBonus100Percent => value.unsupported_modifier = true,
        }
    }
    Ok(value)
}
