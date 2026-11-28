//! Prepare party techniques with resolved action and feedback resources.
use super::{ActionDefinition, party::Character, voice::Sound};
use resonance_battle::{
    AttackEvent, AttackPose, HitShape, PreparedAttack, ProjectileContact, ProjectileDefinition,
};
use symphonia_constants::BattleStream;
use symphonia_constants::TechniqueEffect;
use symphonia_constants::TechniqueId;

/// Party and enemy martial artes announce the selected technique at startup.
pub(super) const ARTE_NOTICE: (u16, resonance_battle::AttackEvent) =
    (0, resonance_battle::AttackEvent::Notice { duration: 90 });

mod advanced_seals;
mod attack;
pub(crate) mod authored;
mod colette;
mod elemental;
mod fierce;
mod hammer;
mod physical;
pub(super) use physical::prepare_eagle_landing;
mod seals;
mod steal;
mod sword;
mod tempest;
mod thrust;
mod tiger_blade;

/// Special Guard shares one sequence, with character-specific catalogue and feedback.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SpecialGuard {
    pub catalogue: TechniqueId,
    pub effect: TechniqueEffect,
    pub voice: Sound,
}

pub(crate) fn special_guard(character: Character) -> SpecialGuard {
    let (catalogue, voice) = match character {
        Character::Lloyd => (TechniqueId::Guardian, BattleStream::LloydGuardian),
        Character::Colette => (TechniqueId::DamageGuard, BattleStream::ColetteDamageGuard),
        Character::Genis => (TechniqueId::ForceField, BattleStream::GenisForceField),
        Character::Raine => (TechniqueId::ForceField, BattleStream::RaineForceField),
        Character::Sheena => (TechniqueId::GuardianSeal, BattleStream::SheenaGuardianSeal),
        Character::Zelos => (TechniqueId::Guardian, BattleStream::ZelosGuardian),
        Character::Presea => (
            TechniqueId::EarthlyProtection,
            BattleStream::PreseaEarthlyProtection,
        ),
        Character::Regal => (TechniqueId::Bastion, BattleStream::RegalBastion),
        Character::Kratos => (TechniqueId::Guardian, BattleStream::KratosGuardian),
    };
    SpecialGuard {
        catalogue,
        effect: if character == Character::Genis {
            TechniqueEffect::GenisForceField
        } else {
            TechniqueEffect::SpecialGuard
        },
        voice: voice.into(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Sequence {
    SpecialGuard,
    Elemental,
    Authored,
    TigerBlade,
    Tempest,
    LightningBlade,
    RisingFalcon,
    FalconsCrest,
    Spell,
    FierceDemonFang,
    RayThrust,
    HurricaneThrust,
    PowHammer,
    HammerVolley,
    ColetteProjectiles,
    ItemThief,
    Destruction,
    EagleDive,
    Seal,
    ForceSeal,
    CycloneSeal,
}

/// One supported party action and the resources needed by its sequence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Technique {
    character: Character,
    catalogue: TechniqueId,
    sequence: Sequence,
}

pub fn technique(character: Character, catalogue: u16) -> Option<Technique> {
    use Character::*;
    use TechniqueId::*;
    let catalogue = TechniqueId::try_from(catalogue).ok()?;
    if let Some(variant) = resonance_content::arte::elemental::find(catalogue.raw()) {
        let mut technique = technique(character, variant.base)?;
        technique.catalogue = catalogue;
        technique.sequence = Sequence::Elemental;
        return Some(technique);
    }
    let sequence = match (character, catalogue) {
        _ if special_guard(character).catalogue == catalogue => Sequence::SpecialGuard,
        (
            Lloyd,
            DemonFangLloyd
            | DoubleDemonFangLloyd
            | DemonicChaos
            | DemonicCircle
            | HeavyTigerBlade
            | TwinTigerBlade
            | SonicThrustLloyd
            | SuperSonicThrustLloyd
            | SwordRain
            | SwordRainAlpha
            | SwordRainBeta
            | SonicSwordRain
            | BeastLloyd
            | RagingBeast
            | HuntingBeast
            | DemonicThrust
            | TempestThrust
            | TempestBeast
            | BeastSwordRain,
        ) => Sequence::Authored,
        (Lloyd, FierceDemonFangLloyd) | (Zelos | Kratos, FierceDemonFangZelosAndKratos) => {
            Sequence::FierceDemonFang
        }
        (Lloyd, TigerBlade | TigerRage | DemonicTigerBlade | RainingTigerBlade) => {
            Sequence::TigerBlade
        }
        (Lloyd, HurricaneThrustLloyd) | (Zelos | Kratos, HurricaneThrustZelosAndKratos) => {
            Sequence::HurricaneThrust
        }
        (Lloyd, Tempest | OmegaTempest | PsiTempest) => Sequence::Tempest,
        (Lloyd, RisingFalcon) => Sequence::RisingFalcon,
        (Lloyd, FalconsCrest) => Sequence::FalconsCrest,
        (Colette, RaySatellite | RingWhirlwind | RingCyclone | WhirlwindRush) => Sequence::Authored,
        (Colette, RayThrust | DualRayThrust) => Sequence::RayThrust,
        (Colette, PowHammer) => Sequence::PowHammer,
        (Colette, PowPowHammer | HammerRain) => Sequence::HammerVolley,
        (
            Colette,
            TripleRayThrust | TripleRaySatellite | ParaBall | TorrentialParaBall | GrandChariot
            | StardustCross,
        ) => Sequence::ColetteProjectiles,
        (Colette, ItemThief | ItemRover) => Sequence::ItemThief,
        (Colette, AngelFeathers | HolySong | Sacrifice | HolyJudgment) => Sequence::Spell,
        (Colette | Zelos, JudgmentColetteAndZelos) | (Kratos, JudgmentKratos) => Sequence::Spell,
        (Genis, IndignationJudg) => Sequence::Spell,
        (Genis, id)
            if (AquaEdge..=DreadedWave).contains(&id)
                || (SpiralFlare..=MeteorStorm).contains(&id) =>
        {
            Sequence::Spell
        }
        (Raine, SacredLight | DarkSphere | BloodyLance) => Sequence::Spell,
        (Raine, id) if (FirstAidRaine..=Charge).contains(&id) || (Cure..=Revive).contains(&id) => {
            Sequence::Spell
        }
        (
            Zelos | Kratos,
            DemonFangZelosAndKratos
            | DoubleDemonFangZelosAndKratos
            | LightSpear
            | VictoryLightSpear
            | LightSpearCannon
            | HellPyre
            | DemonSpear
            | SonicThrustZelosAndKratos
            | SuperSonicThrustZelosAndKratos,
        ) => Sequence::Authored,
        (Zelos | Kratos, LightningBlade | SLightningBlade) => Sequence::LightningBlade,
        (Zelos | Kratos, HealingStream | HealingWind) => Sequence::Spell,
        (Zelos | Kratos, id) if (FireBallZelosAndKratos..=FirstAidZelosAndKratos).contains(&id) => {
            Sequence::Spell
        }
        (Sheena, id) if (PyreSeal..=SpiritSeal).contains(&id) => Sequence::Seal,
        (Sheena, ForceSeal) => Sequence::ForceSeal,
        (Sheena, DemonSeal) => Sequence::Authored,
        (Sheena, PurgatorySeal | SummonCorrine | SummonHeart) => Sequence::Spell,
        (Sheena, CycloneSeal) => Sequence::CycloneSeal,
        (Sheena, id)
            if super::enchant_seals::supports(id) || super::summons::scene(id.raw()).is_some() =>
        {
            Sequence::Spell
        }
        (
            Presea,
            Destruction | DeadlyDestruction | InfiniteDestruction | FieryDestruction
            | FieryInfliction | EternalDamnation,
        ) => Sequence::Destruction,
        (Presea, BeastPresea | EndlessInfliction | EternalDevastation) => Sequence::Authored,
        (Presea, id)
            if (Punishment..=ResoluteInfliction).contains(&id)
                || (Devastation..=MassDevastation).contains(&id) =>
        {
            Sequence::Authored
        }
        (Regal, TripleRageKick | CrescentDarkMoon | Mirage) => Sequence::Authored,
        (Regal, id)
            if (CrescentMoon..=DragonDance).contains(&id)
                || (RisingDragon..=HeavensCharge).contains(&id) =>
        {
            Sequence::Authored
        }
        (Regal, EagleDive | EagleRage | EagleFall) => Sequence::EagleDive,
        (Regal, Healer | ChiHealer | GrandHealer) => Sequence::Spell,
        _ => return None,
    };
    Some(Technique {
        character,
        catalogue,
        sequence,
    })
}

impl Technique {
    pub(crate) fn is_special_guard(self) -> bool {
        self.sequence == Sequence::SpecialGuard
    }

    pub(crate) fn is_spell(self) -> bool {
        self.sequence == Sequence::Spell
    }
}

fn attack_definition(attack: PreparedAttack, tp_cost: u16) -> ActionDefinition {
    ActionDefinition {
        normal: None,
        tp_cost,
        execution: super::ActionExecution::Attack(attack),
    }
}

fn recovery_pose(attack: &PreparedAttack) -> Option<AttackPose> {
    attack.events.iter().find_map(|(at, event)| match event {
        AttackEvent::Pose(pose) if *at == attack.end_at => Some(*pose),
        _ => None,
    })
}

/// A stationary hit volume; each callback supplies its placement and visuals.
fn stationary_contact(
    hit: &resonance_content::battle_action::ActionHit,
    recoil: &crate::battle::recoil::Parameters,
    lifetime: u32,
    shape: HitShape,
    [radius, height]: [f32; 2],
) -> anyhow::Result<ProjectileDefinition> {
    Ok(ProjectileDefinition {
        lifetime: Some(lifetime),
        contact: Some(ProjectileContact {
            hit: crate::battle::hit::authored(hit, recoil)?,
            cooldown: hit.cooldown,
            repeat_limit: 0,
            radius,
            height,
            shape,
            offset: [0.; 3],
            radius_growth: 0.,
            height_growth: 0.,
            survives_contact: true,
            clashes: false,
        }),
        ..Default::default()
    })
}
