//! Test a single contact with real actors, preserving the distinction between
//! probing alternative inputs and landing successive hits on the same target.
use super::*;
use crate::{Activity, ProtectionMode, Side, conditions::ConditionLabel, tests::actor};
use std::fmt::Debug;

/// Common inputs for direct damage and full-battle contact tables. Each
/// change applies to the actual recipient and marker before resolution.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum ContactCase {
    Open,
    Guard(GuardKind),
    BreakGuard,
    HitArmor,
    Avoid,
    Absorb,
    Immune,
    Active(u16),
    Lethal,
    Protected(ProtectionMode),
    Nullified,
    Suppressed,
}

impl ContactCase {
    pub fn apply(self, target: &mut Actor, rule: &mut HitRule) {
        use ContactCase::*;
        match self {
            Open => {}
            Guard(kind) => {
                target.guard.active = true;
                target.guard.kind = kind;
            }
            BreakGuard => {
                target.guard.active = true;
                rule.guard.breaks = true;
            }
            HitArmor => target.reaction.armor.threshold = 10,
            Avoid => {
                target.equipment.damage.suppress_small_hits = true;
                target.equipment.max_hp = 10_000;
            }
            Absorb => target.equipment.affinities[0] = Affinity::Absorb,
            Immune => target.equipment.affinities[0] = Affinity::Immune,
            Active(ticks) => target.overlimit = crate::OverLimit::active(ticks).unwrap(),
            Lethal => target.hp = 1,
            Protected(mode) => target.reaction.protection.mode = mode,
            Nullified => target.equipment.damage.nullify_damage = true,
            Suppressed => rule.reaction.suppress = true,
        }
    }
}

#[derive(Clone)]
pub(crate) struct Combat {
    pub owner: Actor,
    pub target: Actor,
    pub rule: HitRule,
    pub activity: Activity,
    /// Physical power. Magic reads the caster's live power.
    pub power: u16,
    pub incoming: [f32; 3],
    pub scale: BattleDamageScale,
    pub mode: ContactMode,
    /// A seeded stream takes precedence over per-draw overrides and fallback.
    pub random: Option<Random>,
    pub fallback: fn(Draw) -> u16,
    pub available: [u8; 2],
    pub rolls: Vec<(Draw, u16)>,
}

pub(crate) struct Impact {
    pub hit: HitResult,
    pub label: Option<ConditionLabel>,
    pub draws: Vec<Draw>,
}

impl HitResult {
    pub(crate) fn blocked(self) -> bool {
        matches!(self.guard, GuardResult::Blocked { .. })
    }
}

impl Combat {
    pub fn stunning(amount: u16) -> Self {
        let mut c = Self::new(DamageKind::Slash, Power::Fixed(amount));
        c.rule.reaction.hitstun = 60;
        c.rule.reaction.stagger = 200;
        c.rule.reaction.stun_chance = 255;
        c.random = Some(Random::new(1));
        c
    }

    #[track_caller]
    pub fn expect_no_stun(&mut self, hit: HitResult) {
        let chance = self.rule.reaction.stun_chance;
        let random = self.random.as_mut().expect("expected seeded hit");
        let draw = |_| Ok(random.next_u16());
        assert!(!crate::stun::roll(&self.owner, &self.target, chance, hit, draw).unwrap());
    }

    pub fn respond(
        &mut self,
        hit: HitResult,
        owner: &Actor,
        direction: [f32; 3],
    ) -> Option<crate::reaction::ContactReaction> {
        crate::reaction::respond(
            owner,
            &mut self.target,
            self.rule.reaction,
            hit,
            direction,
            false,
            self.mode,
        )
    }

    pub fn new(kind: DamageKind, power: Power) -> Self {
        let rule = HitRule {
            kind,
            power,
            overlimit_pause: true,
            ..crate::tests::hit()
        };
        Self::between(actor(Side::Party), actor(Side::Enemy), rule)
    }

    pub fn between(owner: Actor, target: Actor, rule: HitRule) -> Self {
        Self {
            owner,
            target,
            rule,
            activity: Activity::Idle,
            power: 100,
            incoming: [0.; 3],
            scale: Default::default(),
            mode: ContactMode::Ordinary,
            random: None,
            fallback: neutral_roll,
            available: [2; 2],
            rolls: vec![],
        }
    }

    pub fn defending(kind: DamageKind, power: Power) -> Self {
        let mut combat = Self::new(kind, power);
        std::mem::swap(&mut combat.owner, &mut combat.target);
        combat
    }

    pub fn health(&mut self, hp: i32) {
        self.target.hp = hp;
        self.target.equipment.max_hp = hp;
    }

    pub fn guard(&mut self, stance: Option<GuardKind>) {
        self.target.guard.active = stance.is_some();
        self.target.guard.kind = stance.unwrap_or_default();
    }

    /// Probe each row from the same initial conditions, including any RNG seed.
    #[track_caller]
    pub fn check<I: Debug + Copy, E: Debug + PartialEq>(
        &self,
        rows: impl IntoIterator<Item = (I, E)>,
        setup: impl Fn(&mut Self, I),
        observe: impl Fn(&Self, Impact) -> E,
    ) {
        for (index, (input, expected)) in rows.into_iter().enumerate() {
            let mut case = self.clone();
            setup(&mut case, input);
            let impact = case.strike();
            assert_eq!(
                observe(&case, impact),
                expected,
                "row {} {input:?}",
                index + 1
            );
        }
    }

    /// Advance the same pair. Record draw order even for controlled rolls.
    #[track_caller]
    pub fn strike(&mut self) -> Impact {
        let mut draws = vec![];
        let hp = self.target.hp;
        let power = if self.rule.kind == DamageKind::Magic {
            self.owner.casting_state.power_percent.into()
        } else {
            self.power
        };
        let (hit, label) = resolve_contact(
            &self.owner,
            &mut self.target,
            self.activity,
            self.rule,
            power,
            self.incoming,
            &mut |draw| {
                draws.push(draw);
                if let Some(random) = &mut self.random {
                    return random.next_u16();
                }
                self.rolls
                    .iter()
                    .find_map(|&(kind, roll)| (kind == draw).then_some(roll))
                    .unwrap_or_else(|| (self.fallback)(draw))
            },
            self.scale,
            self.available,
            self.mode,
        );
        assert_eq!(hit.hp_change, self.target.hp - hp, "{hit:?}");
        Impact { hit, label, draws }
    }
}
