use crate::{
    ActorId, Affinity, Cue, DefenderVoice, ElementalVoice, GuardResult, HitResult, Side, Sound,
};
use anyhow::{Result, ensure};

/// When the recording should become audible after the actor reserves its channel.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum VoiceTiming {
    #[default]
    Immediate,
    /// Drop this request if the speaker already has a voice playing or queued.
    IfIdle,
    /// Preserve the selected take unless earlier speech delays this call.
    ShortIfDelayed(Sound),
    Victory,
    EnemyDefeat {
        final_enemy: bool,
    },
}

/// The audio owner arbitrates these requests independently of gameplay.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum VoicePriority {
    /// Wait for this actor’s earlier speech, then play with announcement priority.
    /// Accepting a newer ordinary line cancels the waiting request.
    AfterSpeech,
    Reaction,
    Action,
    Announcement,
    Conversation,
}

#[derive(Clone, Default)]
pub(crate) struct ContactState {
    guard_cooldown: u8,
    defeat_cooldown: u8,
    half_hp_consumed: bool,
}

impl ContactState {
    pub(crate) fn advance(&mut self) {
        self.guard_cooldown = self.guard_cooldown.saturating_sub(1);
        self.defeat_cooldown = self.defeat_cooldown.saturating_sub(1);
    }

    pub(crate) fn enemy_defeated(&mut self) -> bool {
        if self.defeat_cooldown != 0 {
            return false;
        }
        self.defeat_cooldown = 180;
        true
    }
}

impl Cue {
    pub(crate) fn sound(actor: ActorId, sound: Sound, position: [f32; 3], priority: u8) -> Self {
        Self::Sound {
            actor,
            sound,
            position,
            priority,
        }
    }
}

impl crate::Battle {
    /// Centered announcements and stored releases are recorded by scene feedback.
    /// Core commands use voice_cue to count the request immediately.
    pub(crate) fn voice_request(
        &self,
        actor: ActorId,
        sound: Sound,
        priority: VoicePriority,
        action: Option<crate::ActionId>,
        centered: bool,
        timing: VoiceTiming,
    ) -> Cue {
        Cue::Voice {
            actor,
            action,
            sound,
            priority,
            position: self.actors[actor.index()].audio_position(),
            centered,
            timing,
        }
    }

    pub(crate) fn contact_voices(
        &mut self,
        owner: ActorId,
        actor: ActorId,
        hit: HitResult,
        arte: bool,
        was_casting: bool,
        defeated: bool,
    ) -> (Option<ElementalVoice>, Option<DefenderVoice>) {
        use DefenderVoice::*;

        let party_attack = self.actors[owner.index()].side == Side::Party;
        let elemental = match hit.affinity {
            Affinity::Immune | Affinity::Absorb => Some(ElementalVoice::AttackNullified),
            Affinity::Weak if hit.guard == GuardResult::None => {
                Some(ElementalVoice::WeaknessExploited)
            }
            _ => None,
        };
        // A fresh KO takes precedence over the shared elemental announcement.
        let kill_priority =
            defeated && self.runtime[owner.index()].contact_voices.defeat_cooldown == 0;
        let attacker = elemental.filter(|_| {
            if kill_priority || self.elemental_voice_used {
                return false;
            }
            // Steam skips the shared timer countdown while a party is present.
            // Enemies can consume the one opportunity even though only party members speak.
            self.elemental_voice_used = true;
            party_attack
        });
        if defeated {
            return (attacker, None);
        }

        let target = &self.actors[actor.index()];
        let party = target.side == Side::Party;
        let state = &mut self.runtime[actor.index()].contact_voices;
        let defender = match hit.guard {
            GuardResult::Broken if arte => party.then_some(ArteGuardBreak),
            GuardResult::Broken => Some(Critical),
            GuardResult::Blocked { first: true, .. } => {
                let ready = state.guard_cooldown == 0;
                state.guard_cooldown = 240;
                Some(if ready { Guard } else { RepeatGuard })
            }
            GuardResult::Blocked { .. } => None,
            GuardResult::None if hit.suppresses_reaction() => None,
            GuardResult::None if party_attack && hit.affinity == Affinity::Weak => None,
            GuardResult::None if hit.critical => Some(Critical),
            GuardResult::None if target.reaction.combo_hits == 5 => party.then_some(FifthHit),
            GuardResult::None if !state.half_hp_consumed && target.hp_percent() <= 50 => {
                state.half_hp_consumed = true;
                Some(HalfHp)
            }
            GuardResult::None if was_casting => party.then_some(InterruptedCast),
            GuardResult::None => Some(Hurt),
        };
        (attacker, defender)
    }

    pub(crate) fn request_voice(&mut self, actor: ActorId, sound: Sound, priority: VoicePriority) {
        let cue = self.voice_cue(actor, sound, priority, None);
        self.pending_cues.push(cue);
    }

    /// Record the request when its gameplay event creates the cue.
    pub(crate) fn voice_cue(
        &mut self,
        actor: ActorId,
        sound: Sound,
        priority: VoicePriority,
        action: Option<crate::ActionId>,
    ) -> Cue {
        let cue = self.voice_request(
            actor,
            sound,
            priority,
            action,
            false,
            VoiceTiming::Immediate,
        );
        self.record_voice_requests(std::slice::from_ref(&cue));
        cue
    }

    /// Count newly resolved voice requests once, independently of audio playback.
    /// Scene feedback supplies only the cues it added, excluding core requests.
    pub fn record_voice_requests(&mut self, cues: &[Cue]) {
        if self.phase() != crate::BattlePhase::Combat {
            return;
        }
        for cue in cues {
            if let Cue::Voice { actor, .. } = cue {
                let count = &mut self.ledger.achievements[actor.index()].voices;
                *count = count.saturating_add(1);
            }
        }
    }

    pub(crate) fn stop_voice(
        &mut self,
        actor: ActorId,
        max_priority: VoicePriority,
        cues: &mut Vec<Cue>,
    ) {
        let keep = |cue: &Cue| match cue {
            Cue::Voice {
                actor: owner,
                priority,
                ..
            } => *owner != actor || *priority > max_priority,
            Cue::TechniqueQueued { actor: owner } => *owner != actor,
            _ => true,
        };
        cues.retain(keep);
        self.pending_cues.retain(keep);
        cues.push(Cue::StopVoice {
            actor,
            max_priority,
        });
    }

    pub fn stop_result_voices(&mut self) -> Result<Vec<Cue>> {
        ensure!(
            self.phase() == crate::BattlePhase::Results,
            "result voice stop outside results"
        );
        let mut cues = Vec::new();
        for index in 0..self.actors.len() {
            if self.actors[index].side == crate::Side::Party {
                self.stop_voice(ActorId(index as u8), VoicePriority::Conversation, &mut cues);
            }
        }
        Ok(cues)
    }

    pub fn request_result_sound(&mut self, actor: ActorId, sound: Sound) -> Result<()> {
        ensure!(
            self.phase() == crate::BattlePhase::Results,
            "result sound outside results"
        );
        let position = self.actor(actor)?.audio_position();
        self.pending_cues
            .push(Cue::sound(actor, sound, position, 1));
        Ok(())
    }

    pub fn request_result_voice(&mut self, actor: ActorId, line: crate::Sound) -> Result<()> {
        ensure!(
            self.phase() == crate::BattlePhase::Results,
            "result voice outside results"
        );
        self.actor(actor)?;
        self.pending_cues.push(self.voice_request(
            actor,
            line,
            VoicePriority::Announcement,
            None,
            false,
            VoiceTiming::Victory,
        ));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contact_priority_and_cooldowns_are_sampled_at_each_hit() -> Result<()> {
        use DefenderVoice::*;
        use ElementalVoice::*;

        let mut battle = crate::tests::prepare_actors(
            [Side::Party, Side::Party, Side::Enemy]
                .map(crate::tests::actor)
                .into(),
            1,
        )
        .finish()?;
        let (first, second, enemy) = (ActorId(0), ActorId(1), ActorId(2));
        let defend = |battle: &mut crate::Battle, hit, arte, casting| {
            battle
                .contact_voices(enemy, first, hit, arte, casting, false)
                .1
        };
        let mut hit = HitResult {
            amount: 10,
            hp_change: -10,
            critical: false,
            boosted: false,
            affinity: Affinity::Normal,
            guard: GuardResult::Blocked {
                first: true,
                special: false,
            },
            protection: crate::HitProtection::None,
            reaction_suppressed: false,
            reaction_forced: false,
        };
        // Even a silenced block restarts the actor's wait.
        for (elapsed, expected) in [
            (0, Guard),
            (239, RepeatGuard),
            (1, RepeatGuard),
            (240, Guard),
        ] {
            for _ in 0..elapsed {
                battle.advance_actor_common(first.index(), &mut vec![])?;
            }
            assert_eq!(defend(&mut battle, hit, true, false), Some(expected));
        }
        hit.guard = GuardResult::Broken;
        for (arte, expected) in [(false, Critical), (true, ArteGuardBreak)] {
            assert_eq!(defend(&mut battle, hit, arte, false), Some(expected));
        }
        hit.guard = GuardResult::None;
        battle.actors[0].equipment.max_hp = 1000;
        battle.actors[0].hp = 509;
        for (combo, critical, casting, expected) in [
            (4, true, true, Critical),
            (5, false, false, FifthHit),
            (6, false, false, HalfHp),
            (7, false, true, InterruptedCast),
            (8, false, false, Hurt),
        ] {
            battle.actors[0].reaction.combo_hits = combo;
            hit.critical = critical;
            assert_eq!(defend(&mut battle, hit, false, casting), Some(expected));
        }
        for (affinity, expected) in [
            (Affinity::Immune, AttackNullified),
            (Affinity::Absorb, AttackNullified),
            (Affinity::Weak, WeaknessExploited),
        ] {
            battle.elemental_voice_used = false;
            hit.affinity = affinity;
            assert_eq!(
                battle.contact_voices(first, enemy, hit, false, false, false),
                (Some(expected), None)
            );
            battle.update += 480;
            assert_eq!(
                battle.contact_voices(second, enemy, hit, false, false, false),
                (None, None)
            );
        }
        Ok(())
    }

    #[test]
    fn core_requests_count_once_and_result_voices_do_not_count() {
        let mut battle = crate::PreparedBattle::new(
            [crate::Side::Party, crate::Side::Enemy]
                .map(|side| (crate::tests::actor(side), Default::default()))
                .into(),
            Default::default(),
            1,
        )
        .unwrap()
        .finish()
        .unwrap();
        let actor = ActorId(0);
        battle.request_voice(actor, Sound::Stream(1), VoicePriority::Action);
        let frame = battle.publish(Vec::new());
        assert_eq!(battle.ledger().achievements[0].voices, 1);
        assert_eq!(
            frame
                .cues
                .iter()
                .filter(|cue| matches!(cue, Cue::Voice { .. }))
                .count(),
            1
        );
        battle.actors[1].hp = 0;
        battle.actors[1].availability = crate::ActorAvailability::Dead;
        assert_eq!(
            battle.recognize_result(),
            Some(crate::BattleResult::Victory)
        );
        battle.retire_combat().unwrap();
        battle
            .request_result_voice(actor, Sound::Stream(2))
            .unwrap();
        assert_eq!(battle.ledger().achievements[0].voices, 1);
    }
}
