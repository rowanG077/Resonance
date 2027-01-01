//! Victory celebrations chosen from the party's condition and prepared resources.
use crate::battle::results::PreparedGroup;
use resonance_battle::{Control, Sound};
use resonance_content::battle_victory::{Availability, Condition, SelectionRule};
use symphonia_constants::ColetteAngelStage;

use crate::battle::party::Character;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColetteState {
    Normal,
    Silent,
    Sealed,
    Alternate,
}

impl From<u32> for ColetteState {
    fn from(value: u32) -> Self {
        use ColetteAngelStage::{BeforeFirstSeal, FourthSealNightComplete, SoulLost};
        if value == BeforeFirstSeal.raw() {
            Self::Normal
        } else if (FourthSealNightComplete.raw()..SoulLost.raw()).contains(&value) {
            Self::Silent
        } else if value == SoulLost.raw() {
            Self::Sealed
        } else {
            Self::Alternate
        }
    }
}

impl ColetteState {
    pub fn can_speak(self) -> bool {
        matches!(self, Self::Normal | Self::Alternate)
    }
}

#[derive(Debug, Clone)]
pub struct Participant {
    pub character: resonance_content::characters::Key,
    pub native_role: Option<Character>,
    pub available: bool,
    pub dead: bool,
    pub hp_percent: u8,
    pub affinity_rank: u8,
    pub exchange_rank: u8,
    pub participation: u32,
    pub poisoned: bool,
    pub control: Control,
    pub kills: u32,
}

#[derive(Debug, Clone)]
pub struct Context<'a> {
    pub leader: resonance_content::characters::Key,
    pub formation: resonance_content::battle_rules::FormationKey,
    pub party: Vec<Participant>,
    pub story: u32,
    pub seen: u64,
    pub colette: ColetteState,
    pub presea_recovered: bool,
    pub regal_recovered: bool,
    pub party_was_hit: bool,
    pub enemy_was_scanned: bool,
    pub level_difference: i16,
    pub enemy_count: usize,
    pub prepared_groups: &'a [PreparedGroup],
}

/// A prepared victory dialogue, independent of formation and pose selectors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct VictoryGroupId(pub u8);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Selection {
    Solo(u8),
    Group(VictoryGroupId),
}

const INJURED_HP_PERCENT: u8 = 25;
const HEALTHY_HP_PERCENT: u8 = 75;

impl Context<'_> {
    fn eligible(&self, group: &PreparedGroup) -> bool {
        use Condition::*;
        let requirements = &group.requirements;
        if requirements
            .before_story
            .is_some_and(|end| self.story >= end)
            || requirements
                .seen
                .iter()
                .any(|&id| self.seen & (1 << id) == 0)
        {
            return false;
        }
        let member = |key: &resonance_content::characters::Key| {
            self.party.iter().find(|member| &member.character == key)
        };
        let active = |member: &Participant| member.available && !member.dead;
        for key in &group.participants {
            let Some(actor) = member(key) else {
                return false;
            };
            let must_be_active = match requirements.availability {
                Availability::Present => false,
                Availability::AllActive => true,
                Availability::SurvivorsActive => !requirements
                    .conditions
                    .iter()
                    .any(|c| matches!(c, Fallen(character) if character == key)),
            };
            if must_be_active && !active(actor) {
                return false;
            }
        }
        let affinity = |actor: &Participant| {
            if requirements.exchange_sort {
                actor.exchange_rank
            } else {
                actor.affinity_rank
            }
        };
        requirements.conditions.iter().all(|check| match check {
            Flawless => !self.party_was_hit,
            EnemyScanned => self.enemy_was_scanned,
            NoKills(key) => member(key).is_some_and(|m| m.kills == 0),
            MinimumLevelDifference(levels) => self.level_difference >= i16::from(*levels),
            MinimumEnemies(count) => self.enemy_count >= usize::from(*count),
            RankBelow { character, rank } => member(character).is_some_and(|m| affinity(m) < *rank),
            RankAtLeast { character, rank } => {
                member(character).is_some_and(|m| affinity(m) >= *rank)
            }
            ParticipationAtLeast { character, battles } => {
                member(character).is_some_and(|m| m.participation >= u32::from(*battles))
            }
            HpAtMost { character, percent } => {
                member(character).is_some_and(|m| m.hp_percent <= *percent)
            }
            Poisoned(key) => member(key).is_some_and(|m| m.poisoned),
            Fallen(key) => member(key).is_some_and(|m| m.dead),
            Active(key) => member(key).is_some_and(active),
            Manual(key) => member(key).is_some_and(|m| m.control == Control::Manual),
            Automatic(key) => member(key).is_some_and(|m| m.control == Control::Auto),
            PreseaRecovered(expected) => self.presea_recovered == *expected,
            RegalRecovered(expected) => self.regal_recovered == *expected,
        })
    }
}

/// Earlier eligible exchanges have priority; each gets its own chance to speak.
pub fn select(context: &Context<'_>, mut next: impl FnMut() -> u16) -> Selection {
    let mut groups: Vec<_> = context.prepared_groups.iter().collect();
    groups.sort_by_key(|group| group.selection.priority());
    // Encounter exchanges take priority, including participants who were defeated.
    for group in &groups {
        if let SelectionRule::Encounter { formations, .. } = &group.selection
            && formations.contains(&context.formation)
            && group.participants.iter().all(|character| {
                context
                    .party
                    .iter()
                    .any(|member| &member.character == character)
            })
        {
            return Selection::Group(VictoryGroupId(group.id));
        }
    }
    // Half of ordinary results proceed directly to a solo celebration.
    if next() & 1 == 0 {
        for group in groups {
            let SelectionRule::Ordinary { gate, .. } = group.selection else {
                continue;
            };
            if group
                .required_leader
                .as_ref()
                .is_some_and(|leader| leader != &context.leader)
                || !context.eligible(group)
            {
                continue;
            }
            let can_speak = context.colette.can_speak()
                || !context.party.iter().any(|member| {
                    member.native_role == Some(Character::Colette)
                        && group.participants.contains(&member.character)
                });
            if !can_speak && !group.requirements.draw_before_speech {
                continue;
            }
            if gate.accepts(next()) && can_speak {
                return Selection::Group(VictoryGroupId(group.id));
            }
        }
    }
    Selection::Solo(ordinary_pose(context, next()))
}

fn ordinary_pose(context: &Context<'_>, sample: u16) -> u8 {
    use Character::*;
    let varied_pose = |draw: u16| if draw.is_multiple_of(10) { 3 } else { 2 };
    let leader = context
        .party
        .iter()
        .find(|member| member.character == context.leader);
    let role = leader.and_then(|member| member.native_role);
    if role == Some(Colette) && context.colette == ColetteState::Normal {
        return varied_pose(sample);
    }
    if role == Some(Presea) && !context.presea_recovered {
        return 2;
    }
    if leader.is_none_or(|member| {
        !member.available || member.dead || member.hp_percent < INJURED_HP_PERCENT
    }) {
        return 1;
    }
    if context
        .party
        .iter()
        .all(|member| member.available && !member.dead && member.hp_percent >= HEALTHY_HP_PERCENT)
    {
        return 0;
    }
    if role == Some(Colette) || !context.party_was_hit {
        return 4;
    }
    varied_pose(sample)
}

/// Solo lines belong to the chosen celebration; only its paired variation is random.
pub fn ordinary_voice(
    character: impl Into<Option<Character>>,
    pose: u8,
    sample: u16,
    choices: &[[Option<Sound>; 2]],
) -> Option<Sound> {
    let (pose, variation) = match (character.into(), pose) {
        (Some(Character::Colette), 2) => (3, 0),
        (Some(Character::Colette), 3) => (3, 1),
        (_, pose) => (usize::from(pose), usize::from(sample & 1)),
    };
    choices.get(pose)?[variation]
}
