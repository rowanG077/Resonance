//! Health-triggered speech retains combat while ducking other actors' voices.
use crate::{
    Actor, ActorId, ActorSet, Battle, BattlePhase, Cue, PreparedBattle, Side, Sound, VoicePriority,
};
use anyhow::Result;
use resonance_content::battle_enemy::ConversationTiming;
use resonance_content::requirements;

const LINE_TAIL: u32 = 30;
const DUCK_PERCENT: u8 = 60;

#[derive(Debug, Clone)]
pub struct EnemyConversation {
    pub actor: ActorId,
    pub hp_percent: u8,
    pub timing: ConversationTiming,
    pub lines: Vec<EnemyConversationLine>,
}

#[derive(Debug, Clone, Copy)]
pub struct EnemyConversationLine {
    pub speaker: ActorId,
    pub sound: Option<Sound>,
    pub ticks: u16,
}

#[derive(Clone, Default)]
pub(crate) struct State {
    pending: Vec<EnemyConversation>,
    playing: Option<Playing>,
}

#[derive(Clone)]
struct Playing {
    owner: ActorId,
    spaced: bool,
    lines: std::vec::IntoIter<EnemyConversationLine>,
    previous: Option<ActorId>,
    remaining: u32,
    auto_disabled: bool,
}

impl State {
    pub(crate) fn active(&self, actor: ActorId) -> bool {
        self.playing.as_ref().is_some_and(|p| p.owner == actor)
    }

    pub(crate) fn new(pending: Vec<EnemyConversation>) -> Self {
        Self {
            pending,
            playing: None,
        }
    }

    pub(crate) fn finish(&mut self, actors: &mut [Actor], cues: &mut Vec<Cue>) {
        if let Some(playing) = self.playing.take() {
            actors[playing.owner].guard.auto_disabled = playing.auto_disabled;
            voice_volumes(actors.len(), 100, None, cues);
        }
    }
}

impl PreparedBattle {
    pub fn with_enemy_conversations(mut self, definitions: Vec<EnemyConversation>) -> Result<Self> {
        let mut owners = ActorSet::default();
        for definition in &definitions {
            let owner = self.actors.get(definition.actor.index());
            let known = |line: &EnemyConversationLine| line.speaker.index() < self.actors.len();
            requirements!("invalid enemy conversation owner, health or speaker" =>
                owner.is_some_and(|a| a.side == Side::Enemy), !owners.contains(definition.actor),
                definition.hp_percent <= 100, !definition.lines.is_empty(),
                definition.lines.iter().all(known)
            );
            owners.insert(definition.actor);
        }
        self.resources.enemy_conversations = definitions;
        Ok(self)
    }
}

impl Battle {
    pub(crate) fn advance_enemy_conversations(
        &mut self,
        voice_busy: Option<ActorSet>,
        cues: &mut Vec<Cue>,
    ) {
        if self.phase() != BattlePhase::Combat || self.unison.active() {
            return;
        }
        let actors = &mut self.actors;
        let state = &mut self.enemy_conversations;
        let Some(p) = &mut state.playing else {
            let ready = |d: &EnemyConversation| {
                let actor = &actors[d.actor];
                actor.available() && actor.hp_percent() <= i16::from(d.hp_percent)
            };
            if let Some(i) = state.pending.iter().position(ready) {
                let d = state.pending.remove(i);
                let owner = d.actor;
                let spaced = d.timing == ConversationTiming::Spaced;
                let guard = &mut actors[owner].guard;
                let p = Playing {
                    owner,
                    spaced,
                    lines: d.lines.into_iter(),
                    previous: None,
                    remaining: 0,
                    auto_disabled: std::mem::replace(&mut guard.auto_disabled, true),
                };
                p.duck(actors.len(), (!spaced).then_some(owner), cues);
                state.playing = Some(p);
            }
            return;
        };
        p.remaining = p.remaining.saturating_sub(1);
        if p.remaining > 0 {
            return;
        }
        // Continuous speech releases combat on the update after the final request,
        // while its audio continues independently.
        if p.lines.as_slice().is_empty() {
            state.finish(actors, cues);
            return;
        }
        if !p.spaced
            && p.previous
                .zip(voice_busy)
                .is_some_and(|(id, busy)| busy.contains(id))
        {
            return;
        }
        let line = p.lines.next().unwrap();
        let id = line.speaker;
        let previous = p.previous.replace(id).unwrap_or(p.owner);
        if p.spaced || previous != id {
            p.duck(actors.len(), Some(id), cues);
        }
        p.remaining = match (p.spaced, voice_busy, p.lines.len()) {
            (true, ..) => u32::from(line.ticks) + LINE_TAIL,
            (false, None, 1..) => u32::from(line.ticks),
            _ => 0,
        };
        if actors[id].available()
            && let Some(sound) = line.sound
        {
            let cue = self.actors[id].voice(
                id,
                sound,
                VoicePriority::Conversation,
                None,
                true,
                Default::default(),
            );
            self.record_voice(id);
            cues.push(cue);
        }
    }
}

fn voice_volumes(actors: usize, percent: u8, speaker: Option<ActorId>, cues: &mut Vec<Cue>) {
    for index in 0..actors {
        let actor = ActorId(index as u8);
        cues.push(Cue::VoiceVolume {
            actor,
            percent: if Some(actor) == speaker { 100 } else { percent },
        });
    }
}

impl Playing {
    fn duck(&self, n: usize, speaker: Option<ActorId>, cues: &mut Vec<Cue>) {
        let percent = if self.spaced { DUCK_PERCENT } else { 50 };
        voice_volumes(n, percent, speaker, cues);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        ActorAvailability::Dead,
        BattleInput,
        Side::{Enemy, Party},
        tests::{assert_cue, cue_values, prepare_actors},
    };
    use ConversationTiming::{Continuous, Spaced};

    const PLAYER: ActorId = ActorId(0);
    const BOSS: ActorId = ActorId(1);
    const OTHER: ActorId = ActorId(2);

    fn restored_volume() -> [Cue; 2] {
        [PLAYER, BOSS].map(|actor| Cue::VoiceVolume {
            actor,
            percent: 100,
        })
    }

    fn exchange() -> Result<Battle> {
        battle(&[Party, Enemy], vec![conversation(BOSS, &[BOSS, PLAYER])])
    }

    fn conversation(actor: ActorId, speakers: &[ActorId]) -> EnemyConversation {
        EnemyConversation {
            actor,
            hp_percent: 100,
            timing: Continuous,
            lines: speakers
                .iter()
                .enumerate()
                .map(|(index, &speaker)| EnemyConversationLine {
                    speaker,
                    sound: Some(Sound::Stream(7 + index as u16)),
                    ticks: 2,
                })
                .collect(),
        }
    }

    fn battle(sides: &[Side], conversations: Vec<EnemyConversation>) -> Result<Battle> {
        prepare_actors(sides.iter().copied(), 1)
            .with_enemy_conversations(conversations)?
            .finish()
    }

    use crate::{
        BattleResult::{Defeat, Escaped, Victory},
        tests::scenario::Step::{Pause, Wait},
    };
    use resonance_content::scenarios;
    use std::iter::repeat_n;

    fn voices(b: &mut Battle, speaker: Option<ActorId>) -> Result<Vec<Cue>> {
        let mut busy = crate::ActorSet::default();
        if let Some(id) = speaker {
            busy.insert(id);
        }
        let input = BattleInput {
            voice_busy: Some(busy),
            ..Default::default()
        };
        Ok(b.step(input)?.cues)
    }

    scenarios! {
        continuous_exchange_waits_between_lines_and_releases_combat_during_the_final_line(
            b = exchange()?
        ) {
            {
                voices(b, None)?;
                assert_cue!(voices(b, None)?, Cue::Voice { actor: BOSS, .. });
                for _ in 0..5 { assert!(voices(b, Some(BOSS))?.is_empty()); }
                let cues = voices(b, None)?;
                assert_cue!(cues, Cue::Voice { actor: PLAYER, .. });
                assert_cue!(cues, Cue::VoiceVolume { actor: PLAYER, percent: 100 });
            } => [b.enemy_conversations.active(BOSS), b.actors[BOSS].guard.auto_disabled];
            {} => [
                voices(b, Some(PLAYER))? => restored_volume(),
                !b.enemy_conversations.active(BOSS), !b.actors[BOSS].guard.auto_disabled,
            ];
            {
                let mut remaining = vec![];
                for _ in 0..5 { remaining.extend(voices(b, Some(PLAYER))?); }
            } => [remaining.is_empty()];
        }
        simultaneous_thresholds_serialize_and_preserve_existing_guard_settings(
            b = battle(&[Party, Enemy, Enemy], vec![
                conversation(BOSS, &[BOSS]), conversation(OTHER, &[OTHER]),
            ])?
        ) {
            {
                b.actors[BOSS].guard.auto_disabled = true;
                let cues = b.record([Wait(12)])?;
                let heard: Vec<_> = cue_values!(cues, Cue::Voice { actor, .. } => *actor).collect();
            } => [
                heard => [BOSS, OTHER], b.actors[BOSS].guard.auto_disabled,
                !b.actors[OTHER].guard.auto_disabled,
            ];
        }
        ending_combat_restores_conversation_state_before_the_next_world_update(
            b = exchange()?; result in [Victory, Defeat, Escaped]
        ) {
            { b.idle()?; b.idle()?; } => [
                b.enemy_conversations.active(BOSS), b.actors[BOSS].guard.auto_disabled,
            ];
            {
                match result {
                    Victory => b.actors[BOSS].availability = Dead,
                    Defeat => b.actors[PLAYER].availability = Dead,
                    Escaped => b.recognize_escape(true)?,
                }
            } => [
                b.recognize_result() => Some(result), !b.enemy_conversations.active(BOSS),
                !b.actors[BOSS].guard.auto_disabled, b.play(Pause)?.cues => restored_volume(),
                b.record([Wait(5)])?.is_empty(),
            ];
        }
    }

    #[test]
    fn health_exchange_keeps_order_waits_through_pause_and_runs_once() -> Result<()> {
        for timing in [Spaced, Continuous] {
            let mut definition = conversation(OTHER, &[OTHER, PLAYER, BOSS]);
            definition.hp_percent = 50;
            definition.timing = timing;
            definition.lines[1].ticks = 1;
            definition.lines[2].ticks = 0;
            let mut b = battle(&[Party, Party, Enemy], vec![definition])?;
            b.actors[OTHER].hp = 100;
            assert!(b.idle()?.cues.is_empty());
            b.actors[OTHER].hp = 50;
            let mut volumes = [100; 3];
            let mut hear = |cues: &[Cue]| {
                for cue in cues {
                    if let Cue::VoiceVolume { actor, percent } = cue {
                        volumes[actor.index()] = *percent;
                    }
                }
                volumes
            };
            hear(&b.idle()?.cues);
            assert!(b.actors[OTHER].guard.auto_disabled);
            assert!(b.record(repeat_n(Pause, 3))?.is_empty());
            b.actors[BOSS].hp = 0;
            b.actors[BOSS].availability = Dead;
            let mut heard = Vec::new();
            for tick in 0..150 {
                let frame = b.idle()?;
                let volumes = hear(&frame.cues);
                for cue in &frame.cues {
                    if let Cue::Voice {
                        actor,
                        sound,
                        priority,
                        centered,
                        ..
                    } = cue
                    {
                        assert_eq!(*priority, VoicePriority::Conversation);
                        assert!(*centered);
                        heard.push((tick, *actor, *sound));
                    }
                }
                if tick == 0 {
                    let level = if timing == Spaced { 60 } else { 50 };
                    assert_eq!(volumes, [level, level, 100]);
                    // Crossing the threshold again cannot restart speech.
                    b.actors[OTHER].hp = 100;
                }
                if tick == 110 {
                    b.actors[OTHER].hp = 50;
                }
                if timing == Continuous && tick == 4 {
                    assert!(!b.enemy_conversations.active(OTHER));
                    assert!(!b.actors[OTHER].guard.auto_disabled);
                    assert_eq!(volumes, [100; 3]);
                }
                assert_eq!(b.recognize_result(), None);
            }
            let reply = if timing == Spaced { 32 } else { 2 };
            let expected = [
                (0, OTHER, Sound::Stream(7)),
                (reply, PLAYER, Sound::Stream(8)),
            ];
            assert_eq!(heard, expected);
            assert!(!b.actors[OTHER].guard.auto_disabled);
            assert_eq!(volumes, [100; 3]);
        }
        Ok(())
    }
}
