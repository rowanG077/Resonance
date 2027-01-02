use super::{ActorFeedback, Feedback as Resources, Player as Feedback};
use crate::battle_frame::{actor_id, emitted, roster};
use anyhow::Result;
use glam::{Mat4, Vec3};
use resonance_battle::{
    ActorAvailability::Dead,
    Element::Fire,
    RecoveryKind::{Hp, Tp},
};
use resonance_battle::{
    ActorId, BattleFrame, CastPhase, ContactSource, Control, Cue, EffectRequest, GuardResult,
    ModelRequest, Random, ResourceId, Side, Sound, VoicePriority, VoicePriority::Announcement,
};

use super::{ActionFeedback, BreakfallFeedback, CastingFeedback, OverLimitFeedback};
use resonance_battle::{
    ActionKey, Activity, BattleResult, CameraDefinition, DefenderVoice, EffectAppearance,
    EffectFollow,
    Sound::{Cue as Sfx, Named, Stream},
    VoiceTiming,
};

impl Feedback {
    fn common() -> Self {
        let mut feedback = Self::new(Resources::default(), 1);
        feedback.assets().common = Some(ResourceId(1));
        feedback
    }
    fn set_cast(&mut self, cast: CastingFeedback) {
        self.assets().actions.insert(
            SPELL,
            ActionFeedback {
                cast: Some(Box::new(cast)),
                ..ActionFeedback::new(resonance_battle::TechniqueId(75))
            },
        );
    }
    fn events(&mut self, frame: &mut BattleFrame, cues: impl IntoIterator<Item = Cue>) {
        frame.cues.clear();
        frame.cues.extend(cues);
        self.resolve(frame, None, |_| {});
    }
    fn assets(&mut self) -> &mut Resources {
        std::sync::Arc::make_mut(&mut self.resources)
    }
}

fn tints() -> resonance_content::battle_effect::Tints {
    let mut tints = resonance_content::battle_effect::Tints::default();
    tints.elements.fire.contact_effect = 7;
    tints.elements.fire.contact_color = [64, 96, 128, 255];
    tints.actors.scan = [20, 40, 60, 255];
    tints.actors.recovery = [40, 112, 40, 255];
    tints
}

fn effect(member: u16) -> EffectAppearance {
    ResourceId(1).effect(member)
}

const SPELL: ActionKey = ActionKey(0);
fn cast(actor: ActorId, phase: CastPhase) -> Cue {
    Cue::Casting {
        source: None,
        actor,
        action: SPELL,
        phase,
    }
}

fn spell(
    [chant_effect, charged_effect, stored_effect, release_effect]: [u16; 4],
) -> CastingFeedback {
    CastingFeedback {
        element: None,
        deferred_notice: false,
        chant_voice: None,
        self_chant_voice: None,
        fallback_voice: None,
        release_voice: None,
        start_sound: None,
        release_sound: None,
        chant_effect: effect(chant_effect),
        charged_effect: effect(charged_effect),
        stored_effect: effect(stored_effect),
        release_effect: effect(release_effect),
        opening_effect: None,
        tint: Default::default(),
    }
}

#[test]
fn resolved_battle_voices_reach_the_title_counter_without_audio_playback() -> Result<()> {
    let mut battle = roster([Side::Party, Side::Enemy])?;
    let actor = battle.actor_ids().next().unwrap();
    let mut feedback = Feedback::new(Resources::default(), 1);
    feedback.assets().actors.push(ActorFeedback {
        taunt: Some(Stream(1)),
        technique_command: Some(Stream(2)),
        overlimit_voice: Some(Stream(3)),
        healing_target_lost: Some(Stream(7)),
        ..Default::default()
    });
    feedback.set_cast(CastingFeedback {
        chant_voice: Some(Stream(4)),
        fallback_voice: Some(Stream(6)),
        release_voice: Some(Stream(5)),
        ..spell([1; 4])
    });
    let casting = |phase| cast(actor, phase);
    for cast in 0..10 {
        let mut cues = vec![
            Cue::Taunted { actor },
            Cue::TechniqueQueued { actor },
            Cue::OverLimitEntered {
                actor,
                position: [0.; 3],
            },
        ];
        let full_chant = cast < 5;
        if full_chant {
            cues.push(casting(CastPhase::Incantation));
        }
        cues.push(casting(CastPhase::FallbackIncantation {
            retry: full_chant,
        }));
        cues.push(casting(CastPhase::Released));
        let mut frame = battle.publish(cues);
        frame.actors[actor].activity = Activity::Casting { held: false };
        feedback.resolve(&mut frame, None, |actor| battle.record_voice(actor));
        observe!(format_args!("chant {cast}");
            emitted!(frame, Cue::Voice { sound: Stream(6), timing: VoiceTiming::IfIdle, .. });
        );
    }
    assert_eq!(battle.ledger().achievements[0].voices, 50);
    assert_eq!(battle.ledger().achievements[1].voices, 0);
    for (idle_at, chant_at, requests) in [
        (0, None, 1),
        (1, None, 1),
        (1, Some(1), 2),
        (3, None, 1),    // Occupied for the entire cast.
        (0, Some(0), 1), // A simultaneous chant consumes the idle opportunity.
        (1, Some(0), 1), // While busy the response can still retry later.
    ] {
        let before = battle.ledger().achievements[0].voices;
        let mut frame = battle.publish(vec![casting(CastPhase::Started)]);
        frame.actors[actor].activity = Activity::Casting { held: false };
        feedback.resolve(&mut frame, None, |_| {});
        let mut activity = resonance_battle::VoiceActivity::default();
        activity.occupied.insert(actor);
        for tick in 0..3 {
            if tick == idle_at {
                activity.occupied.remove(actor);
            }
            let due = chant_at == Some(tick);
            frame.cues = vec![casting(CastPhase::HealingTargetLost { chant_due: due })];
            if due {
                frame.cues.push(casting(CastPhase::Incantation));
            }
            feedback.resolve(&mut frame, Some(activity), |actor| {
                battle.record_voice(actor)
            });
            let expected = if due {
                Some((Stream(4), VoiceTiming::default()))
            } else if tick == idle_at {
                Some((Stream(7), VoiceTiming::IfIdle))
            } else {
                None
            };
            assert_eq!(actor_lines(&frame, actor), expected.as_slice());
        }
        assert_eq!(battle.ledger().achievements[0].voices, before + requests);
    }
    Ok(())
}

#[test]
fn result_advancement_uses_one_fanfare_for_all_awarded_members() -> Result<()> {
    let battle = roster([Side::Party, Side::Party, Side::Enemy])?;
    let effect = effect(20);
    let sound = Sfx(symphonia_constants::BattleCue::ResultAdvancement.raw());
    let mut feedback = Feedback::common();
    feedback.assets().result_advancement_sound = Some(sound);
    let mut frame = battle.snapshot();
    let event = Cue::ResultAdvancement {
        level_up: true,
        actors: vec![actor_id(0), actor_id(1)],
    };
    feedback.events(&mut frame, [event]);
    assert_eq!(
        emitted!(frame,Cue::Effect(r) if r.appearance==effect => ()).count(),
        2
    );
    let sounds =
        emitted!(frame, Cue::Sound { actor, sound, priority, .. } => (*actor, *sound, *priority));
    assert_eq!(sounds.collect::<Vec<_>>(), [(actor_id(1), sound, 1)]);
    Ok(())
}

#[test]
fn confirmed_enemy_defeat_defers_its_attached_burst_to_contact_phase() -> Result<()> {
    let battle = roster([Side::Party, Side::Enemy])?;
    let actor = actor_id(1);
    let appearance = effect(14);
    let mut frame = battle.snapshot();
    let actors = frame.actors.clone();
    Feedback::common().events(&mut frame, [Cue::Defeated { actor }]);
    let effects =
        emitted!(frame, cue @ (Cue::Effect(_) | Cue::DeferredEffect(_)) => cue).collect::<Vec<_>>();
    assert!(matches!(effects.as_slice(), [Cue::DeferredEffect(request)]
            if request.owner == actor && request.appearance == appearance
            && request.follow == Some(EffectFollow::Center(actor))));
    assert_eq!(frame.actors, actors);
    Ok(())
}

#[test]
fn item_feedback_selects_the_user_and_eligible_recipients() -> Result<()> {
    use resonance_battle::item::Effect;
    let battle = roster([Side::Party, Side::Enemy, Side::Party])?;
    let ids: Vec<_> = battle.actor_ids().collect();
    let event = Cue::ItemReleased {
        user: ids[0],
        target: ids[1],
        effect: Effect::Scan,
        discovered: true,
    };
    let mut feedback = Feedback::common();
    let assets = feedback.assets();
    assets.actors = vec![
        ActorFeedback {
            aid_received: Some(Stream(4)),
            ..Default::default()
        };
        ids.len()
    ];
    assets.tints = Some(tints().into());
    let mut frame = battle.snapshot();
    let user = &mut feedback.assets().actors[0];
    user.item_use = Some(Stream(1));
    user.item_for_ally = Some(Stream(3));
    user.item_discovery = Some(Stream(2));
    feedback.events(&mut frame, [event.clone()]);
    let voices = |frame: &BattleFrame| {
        emitted!(frame, Cue::Voice { actor, sound, .. } => (*actor, *sound)).collect::<Vec<_>>()
    };
    observe!(
        voices(&frame) => [(ids[0], Stream(2))],
        frame.cues.contains(&Cue::ActorFlash { actor: ids[1], color: [20, 40, 60] }),
        frame.actors[1].hp => 100,
    );
    Feedback::default().events(&mut frame, [event.clone()]);
    assert_eq!(frame.cues, [event]);

    let recovery = |party| Effect::Recover {
        hp: 30,
        tp: 0,
        party,
    };
    for (effect, target, expected) in [
        (recovery(false), ids[0], vec![(ids[0], Stream(1))]),
        (
            recovery(false),
            ids[2],
            vec![(ids[0], Stream(3)), (ids[2], Stream(4))],
        ),
        (recovery(true), ids[0], vec![]),
    ] {
        frame.cues = vec![Cue::ItemReleased {
            user: ids[0],
            target,
            effect,
            discovered: false,
        }];
        feedback.resolve(&mut frame, None, |_| {});
        assert_eq!(voices(&frame), expected);
    }
    Ok(())
}

fn contact_battle() -> Result<(resonance_battle::Battle, BattleFrame)> {
    use resonance_battle::{ActionRequest, BattleInput, PreparedAttack};

    let mut attack = PreparedAttack::new(10);
    attack.events.push((
        0,
        resonance_battle::AttackEvent::projectile(std::sync::Arc::new(
            resonance_battle::ProjectileDefinition {
                lifetime: Some(30),
                ..Default::default()
            },
        )),
    ));
    let mut battle = crate::battle_frame::prepare_attack(
        crate::battle_frame::actor(Side::Party, 100, 20),
        attack,
    )?
    .finish()?;
    let ids: Vec<_> = battle.actor_ids().collect();
    let admitted = battle.step(BattleInput::from(ActionRequest {
        actor: ids[0],
        target: ids[1],
        action: SPELL,
    }))?;
    Ok((battle, admitted))
}

#[test]
fn only_linked_advanced_and_arcane_artes_request_a_deferred_ring() -> Result<()> {
    let (_, mut frame) = contact_battle()?;
    let (action, actor, _) = frame.actions[0];
    let basic = ActionKey(0);
    let advanced = ActionKey(1);
    let arcane = ActionKey(2);

    let mut feedback = Feedback::new(Resources::default(), 1);
    for (key, id) in [(advanced, 21), (arcane, 22)] {
        let mut action = ActionFeedback::new(resonance_battle::TechniqueId(id));
        action.ring = Some(effect(id));
        feedback.assets().actions.insert(key, action);
    }
    let owner = &mut frame.actors[actor];
    let center = owner.effect_center;
    // The link samples the center before the outgoing attack takes its last step.
    owner.position[0] += 1.5;
    for (technique, linked, member) in [
        (advanced, false, None),
        (basic, true, None),
        (advanced, true, Some(21)),
        (arcane, true, Some(22)),
    ] {
        frame.cues = vec![Cue::Started {
            definition: Some(technique),
            action,
            actor,
        }];
        if linked {
            frame.cues.push(Cue::TechniqueLinked {
                actor,
                action: technique,
            });
        }
        let gameplay_cues = frame.cues.len();
        feedback.resolve(&mut frame, None, |_| {});
        let expected = member.map(|member| {
            Cue::DeferredEffect(EffectRequest {
                owner: actor,
                target: actor,
                appearance: effect(member),
                element: None,
                origin: center,
                heading: frame.actors[actor].heading,
                follow: Some(EffectFollow::Center(actor)),
                scale: frame.actors[actor].effect_scale,
                tint: Default::default(),
            })
        });
        assert_eq!(&frame.cues[gameplay_cues..], expected.as_slice());
    }
    Ok(())
}

fn contacts() -> Resources {
    Resources {
        actors: vec![
            ActorFeedback {
                hurt: [Some(Stream(1)), Some(Stream(2))],
                guard: Some(Stream(3)),
                interrupted_cast: Some(Stream(4)),
                defeat: Some(Named(5)),
                alternate_defeat: Some(Stream(7)),
                enemy_defeated: Some(Stream(8)),
                critical: Some(Stream(6)),
                ..Default::default()
            };
            2
        ],
        contact_audio: Some(resonance_game::battle::contact_audio::ContactAudio {
            neutral: vec![Some(Sfx(10)); 2],
            elements: [Some(Sfx(11)); 8],
            weapons: Default::default(),
            guard: Some(Sfx(12)),
            guard_break: Some(Sfx(13)),
            overlimit: Some(Sfx(14)),
        }),
        ..Default::default()
    }
}

const FIRST_BLOCK: GuardResult = GuardResult::Blocked {
    first: true,
    special: false,
};

#[derive(Clone, Copy, Default)]
struct Reaction {
    guard: GuardResult,
    voice: Option<DefenderVoice>,
    critical: bool,
    defeated: bool,
    stunned: bool,
    sound: Option<Sound>,
    suppress: bool,
}

impl Reaction {
    fn melee(self, action: resonance_battle::ActionId, owner: ActorId, actor: ActorId) -> Cue {
        self.hit(
            ContactSource::Melee {
                actor: owner,
                action,
            },
            owner,
            actor,
            Some(Fire),
        )
    }
    fn hit(
        self,
        source: ContactSource,
        owner: ActorId,
        actor: ActorId,
        element: Option<resonance_battle::Element>,
    ) -> Cue {
        Cue::Hit {
            source,
            owner,
            actor,
            position: [1., 2., 3.],
            element,
            contact_sound: self.sound,
            suppress_guard_sound: self.suppress,
            defender_voice: self.voice,
            attacker_voice: None,
            overlimit: false,
            stunned: self.stunned,
            defeated: self.defeated,
            repeated: false,
            result: resonance_battle::HitResult {
                amount: 10,
                hp_change: -10,
                critical: self.critical,
                guard: self.guard,
                ..Default::default()
            },
        }
    }
}

fn actor_lines(frame: &BattleFrame, speaker: ActorId) -> Vec<(Sound, VoiceTiming)> {
    emitted!(frame, Cue::Voice { actor, sound, timing, .. } if *actor == speaker => (*sound, *timing)).collect()
}

#[test]
fn neutral_weapon_sound_follows_live_equipment_and_skips_projectiles() -> Result<()> {
    let (_, mut frame) = contact_battle()?;
    let (action, owner, _) = frame.actions[0];
    let target = actor_id(1);
    let melee = ContactSource::Melee {
        actor: owner,
        action,
    };
    let projectile = ContactSource::Projectile(frame.projectiles[0].id);
    let fan = resonance_content::items::Key::new("items/paper-fan")?;
    let mut assets = contacts();
    assets
        .contact_audio
        .as_mut()
        .unwrap()
        .weapons
        .insert(fan.clone(), Sfx(15));
    let mut feedback = Feedback::new(assets, 1);
    for (equipped, source, element, explicit, expected) in [
        (true, melee, None, None, 15),
        (true, projectile, None, None, 10),
        (true, melee, Some(Fire), None, 11),
        (true, melee, None, Some(Sfx(16)), 16),
        (false, melee, None, None, 10),
    ] {
        frame.actors[owner].state.equipment.weapon = equipped.then(|| fan.clone());
        let hit = Reaction {
            sound: explicit,
            ..Default::default()
        }
        .hit(source, owner, target, element);
        feedback.events(&mut frame, [hit]);
        assert!(
            matches!(&frame.cues[..], [Cue::Hit { .. }, Cue::Sound { sound, .. }] if *sound == Sfx(expected))
        );
    }
    Ok(())
}

#[test]
fn defeat_voices_preserve_same_update_speech_order() -> Result<()> {
    let (mut battle, admitted) = contact_battle()?;
    let action = admitted.actions[0].0;
    let [speaker, enemy] = [0, 1].map(actor_id);
    let mut feedback = Feedback::new(contacts(), 1);
    let hit = |guard, voice, stunned| {
        Reaction {
            guard,
            voice: Some(voice),
            stunned,
            ..Default::default()
        }
        .melee(action, enemy, speaker)
    };
    let block = hit(FIRST_BLOCK, DefenderVoice::Guard, false);
    let kill = Cue::EnemyDefeatedReaction { actor: speaker };
    let stop = Cue::StopVoice {
        actor: speaker,
        max_priority: VoicePriority::Announcement,
    };
    let summon = admitted.actors[speaker].voice(
        speaker,
        Stream(9),
        Announcement,
        None,
        true,
        VoiceTiming::default(),
    );
    // Contact reactions and the summon's explicit stop and announcement share one channel.
    feedback.entry_voice = Some((speaker, Stream(90)));
    for (events, expected, resolved) in [
        // Entry precedes the first command and is consumed exactly once.
        (
            vec![block.clone(), kill.clone()],
            vec![Some(90), Some(3), Some(8)],
            3,
        ),
        (vec![block.clone(), kill.clone()], vec![Some(3), Some(8)], 2),
        (vec![kill.clone(), block], vec![Some(8), Some(3)], 2),
        (
            vec![kill.clone(), stop.clone(), summon.clone()],
            vec![Some(8), None, Some(9)],
            1,
        ),
        (vec![stop, summon, kill], vec![None, Some(9), Some(8)], 1),
    ] {
        let mut ordered = battle.publish(events);
        let before = battle.ledger().achievements[speaker.index()].voices;
        feedback.resolve(&mut ordered, None, |actor| battle.record_voice(actor));
        let speech = ordered.cues.iter().filter_map(|cue| match *cue {
            Cue::Voice {
                actor,
                sound: Stream(line),
                ..
            } if actor == speaker => Some(Some(line)),
            Cue::StopVoice { actor, .. } if actor == speaker => Some(None),
            _ => None,
        });
        observe!(format_args!("speech {expected:?}");
            speech.collect::<Vec<_>>() => expected;
            battle.ledger().achievements[speaker.index()].voices => before + resolved;
        );
    }

    // Sacrifice can defeat the caster after an unrelated hit on the same update.
    let caster = speaker;
    for (seed, defeat) in [(0, Stream(7)), (1, Named(5))] {
        feedback.random = Random::new(seed);
        let mut frame = battle.publish(vec![
            hit(GuardResult::None, DefenderVoice::Hurt, false),
            Cue::IncidentalDamage {
                actor: caster,
                amount: 90,
            },
            Cue::Defeated { actor: caster },
        ]);
        frame.actors[caster].hp = 0;
        frame.actors[caster].availability = Dead;
        let before = battle.ledger().achievements[caster.index()].voices;
        feedback.resolve(&mut frame, None, |actor| battle.record_voice(actor));
        let immediate = |line| (line, VoiceTiming::Immediate);
        observe!(format_args!("sacrifice seed {seed}");
            actor_lines(&frame, caster) => [immediate(Stream(1)), immediate(defeat)];
            battle.ledger().achievements[caster.index()].voices => before + 2;
        );
    }

    let profile = &mut feedback.assets().actors[0];
    profile.alternate_enemy_defeated = Some([Stream(10), Stream(11)]);
    profile.alternate_interrupted_cast = Some(Stream(12));
    profile.stunned = Some(Stream(13));
    // Cover all pairs of consecutive coin flips. Only the alternate KO needs both.
    for (seed, ko, interruption) in [(0, 8, 4), (1, 8, 4), (3, 11, 12), (5, 10, 12)] {
        let interruption_hit = hit(GuardResult::None, DefenderVoice::InterruptedCast, true);
        for (event, expected) in [
            (Cue::EnemyDefeatedReaction { actor: speaker }, ko),
            (interruption_hit, interruption),
        ] {
            feedback.random = Random::new(seed);
            let mut frame = battle.publish(vec![event]);
            feedback.resolve(&mut frame, None, |_| {});
            assert_eq!(
                actor_lines(&frame, speaker),
                [(Stream(expected), VoiceTiming::Immediate)]
            );
        }
    }
    Ok(())
}

#[test]
fn contact_feedback_uses_resolved_hits_and_keeps_gameplay_unchanged() -> Result<()> {
    let (battle, admitted) = contact_battle()?;
    let action = admitted.actions[0].0;
    let [hero, enemy] = [0, 1].map(actor_id);
    let hit = |reaction: Reaction| reaction.melee(action, hero, enemy);
    let base = battle.snapshot();
    let gameplay_random = battle.random_state();

    let mut feedback = Feedback::new(
        Resources {
            common: Some(ResourceId(1)),
            tints: Some(std::sync::Arc::new(tints())),
            ..contacts()
        },
        99,
    );
    feedback.entry_voice = Some((hero, Stream(90)));
    feedback.assets().target_changed = Some(Sfx(108));
    let mut entry = base.clone();
    feedback.resolve(&mut entry, None, |_| {});
    assert!(
        emitted!(entry, Cue::Voice { actor, sound: Stream(90), centered: true, .. }
            if *actor == hero)
    );
    feedback.events(
        &mut entry,
        [Cue::TargetChanged {
            actor: hero,
            target: enemy,
        }],
    );
    observe!("target switch after entry";
        !emitted!(entry,Cue::Voice {..});
        emitted!(entry,Cue::GlobalSound {sound:Sfx(108), priority:1});
    );
    use DefenderVoice::*;
    use GuardResult::{Broken, None as Open};
    for (guard, role, hp, critical, impacts, sound, voice) in [
        (Open, InterruptedCast, 100, false, &[7, 12][..], 11, Some(4)),
        (FIRST_BLOCK, Guard, 100, false, &[1][..], 12, Some(3)),
        (Broken, Critical, 100, false, &[1, 0][..], 13, Some(6)),
        (Open, Hurt, 0, false, &[7, 12][..], 11, None),
        (Open, Hurt, 100, false, &[7, 12][..], 11, None),
        (Open, Critical, 100, true, &[7, 12, 16][..], 11, Some(6)),
    ] {
        let mut frame = base.clone();
        frame.actors[1].state.hp = hp;
        let reaction = Reaction {
            guard,
            critical,
            voice: Some(role),
            ..Default::default()
        };
        frame.cues = vec![hit(reaction)];
        let actors = frame.actors.clone();
        feedback.resolve(&mut frame, None, |_| {});
        let effects: Vec<_> = emitted!(frame, Cue::DeferredEffect(request) => request).collect();
        let appearances: Vec<_> = effects.iter().map(|r| r.appearance).collect();
        let expected = impacts.iter().copied().map(effect).collect::<Vec<_>>();
        assert_eq!(appearances, expected, "{role:?}");
        for request in effects {
            if request.appearance == effect(0) {
                observe!("guard break";
                    request.origin => frame.actors[1].effect_origin();
                    request.follow => Some(EffectFollow::Center(enemy));
                    request.scale => frame.actors[1].effect_scale;
                );
            } else {
                assert_eq!(request.origin, [1., 2., 3.]);
            }
            let owner = if request.appearance == effect(16) {
                hero
            } else {
                enemy
            };
            observe!(format_args!("{role:?}"); request.target => enemy; request.owner => owner;);
        }
        let voices: Vec<_> = emitted!(frame, Cue::Voice { sound, .. } => *sound).collect();
        observe!(format_args!("{role:?}");
            emitted!(frame, Cue::Sound { sound: emitted, .. } if *emitted == Sfx(sound));
            voices.len() => 1;
            !emitted!(frame, Cue::Voice { action: Some(_), .. });
        );
        if let Some(voice) = voice {
            assert_eq!(voices[0], Stream(voice));
        } else {
            assert!([Stream(1), Stream(2)].contains(&voices[0]));
        }
        assert_eq!(frame.actors, actors);
        if hp == 0 {
            frame.actors[1].availability = Dead;
            frame.cues = vec![
                hit(Reaction {
                    voice: None,
                    defeated: true,
                    ..reaction
                }),
                Cue::Defeated { actor: enemy },
            ];
            feedback.resolve(&mut frame, None, |_| {});
            assert_eq!(
                actor_lines(&frame, enemy),
                [(Named(5), VoiceTiming::EnemyDefeat { final_enemy: true })]
            );
        }
        if matches!(guard, GuardResult::Blocked { .. }) {
            for (authored, suppressed, expected) in [
                (None, false, vec![Sfx(12)]),
                (None, true, vec![]),
                (Some(Sfx(107)), false, vec![Sfx(107), Sfx(12)]),
                (Some(Sfx(107)), true, vec![Sfx(107)]),
            ] {
                let mut guarded = frame.clone();
                feedback.events(
                    &mut guarded,
                    [hit(Reaction {
                        sound: authored,
                        suppress: suppressed,
                        ..reaction
                    })],
                );
                let sounds: Vec<_> =
                    emitted!(guarded, Cue::Sound { sound, .. } => *sound).collect();
                observe!(sounds => expected, guarded.actors => actors);
            }
        }
    }

    let recovery = |kind, nominal, applied| Cue::Recovered {
        floating: true,
        actor: hero,
        kind,
        nominal,
        applied,
    };
    let flash = Cue::ActorFlash {
        actor: hero,
        color: [40, 112, 40],
    };
    for kind in [Hp, Tp] {
        for nominal in [0, 10] {
            let mut capped = base.clone();
            feedback.events(&mut capped, [recovery(kind, nominal, 0)]);
            assert_eq!(
                capped.cues.contains(&flash),
                nominal > 0,
                "{kind:?}, amount={nominal}"
            );
        }
    }
    feedback.assets().self_cure_notice = Some("Self Cure".into());
    feedback.assets().rescue_names[0] = "Angel's Tear".into();
    feedback.assets().actors[0].rescue_motion = Some(resonance_battle::MotionBinding {
        model: ResourceId(1),
        clip: 3,
    });
    feedback.assets().actors[0].breakfall = Some(BreakfallFeedback {
        voice: Some(Stream(19)),
        sound: Some(Sfx(15)),
    });
    let mut frame = admitted;
    frame.cues.extend([
        recovery(Hp, 10, 10),
        Cue::SelfCured { actor: hero },
        Cue::Breakfall { actor: hero },
        Cue::Rescued {
            actor: hero,
            kind: resonance_battle::RescueKind::AngelTear,
        },
        Cue::Landed {
            actor: hero,
            position: [5., 0., 0.],
        },
    ]);
    let notices: Vec<_> = frame
        .cues
        .iter()
        .filter_map(|cue| feedback.resources.notice(cue))
        .collect();
    assert_eq!(
        notices,
        [(hero, "Self Cure".into()), (hero, "Angel's Tear".into())]
    );
    feedback.resolve(&mut frame, None, |_| {});
    observe!("rescued actor";
        frame.cues.contains(&flash);
        emitted!(frame,Cue::EffectDuringPause(request) if request.appearance==effect(19));
        emitted!(frame,Cue::Effect(r) if r.appearance==effect(17) && r.origin==[5.,0.,0.]);
        emitted!(frame,Cue::Effect(r) if r.appearance==effect(15));
        emitted!(frame,Cue::Voice{actor,sound:Stream(19),..} if *actor==hero);
        frame.model_requests.iter().any(|request|matches!(request,
            ModelRequest::Play{actor,motion,..} if *actor==hero&&motion.clip==3));
    );
    let actor = &mut feedback.assets().actors[0];
    actor.overlimit = Some(OverLimitFeedback {
        bone: 1,
        scale: 1.25,
    });
    actor.overlimit_voice = Some(Stream(25));
    actor.technique_command = Some(Stream(24));
    actor.taunt = Some(Stream(21));
    actor.backstep = Some(Sfx(22));
    actor.charge_failed = Some(Stream(23));
    feedback.assets().acquisition_sound = Some(Sfx(77));
    feedback.assets().hammer = Some(effect(14));
    feedback.set_cast(CastingFeedback {
        element: Some(Fire),
        chant_voice: Some(Stream(26)),
        self_chant_voice: Some(Stream(28)),
        release_voice: Some(Stream(27)),
        start_sound: Some(Sfx(109)),
        release_sound: Some(Sfx(123)),
        ..spell([3, 6, 50, 7])
    });
    let casting = Activity::Casting { held: false };
    use Activity::Recovering;
    use CastPhase::*;
    // phase, activity, first voice, start chime, first effect
    for (phase, activity, voice, chime, art) in [
        (Started, casting, None, true, None),
        (Started, Recovering, None, false, None),
        (Chanting, casting, None, false, Some(3)),
        (Chanting, Recovering, None, false, Some(3)),
        (Chanting, Activity::Hurt, None, false, None),
        (Charged, casting, None, false, Some(6)),
        (Stored, Recovering, None, false, Some(50)),
        (Incantation, casting, Some(26), false, None),
        (Incantation, Recovering, None, false, None),
        (SelfIncantation, casting, Some(28), false, None),
        (SelfIncantation, Recovering, None, false, None),
    ] {
        let mut frame = base.clone();
        frame.actors[hero].activity = activity;
        feedback.events(&mut frame, [cast(hero, phase)]);
        observe!(format_args!("{phase:?}, {activity:?}");
            emitted!(frame, Cue::Voice { sound, .. } => *sound).next() => voice.map(Stream);
            emitted!(frame, Cue::Sound { sound: Sfx(109), .. }) => chime;
            emitted!(frame, Cue::Effect(r) => r.appearance).next() => art.map(effect);
        );
    }
    let mut frame = base.clone();
    let hammer = frame.projectiles[0].id;
    frame.projectiles[0].position = [5., 80., 0.];
    frame.cues.extend([
        Cue::Taunted { actor: hero },
        Cue::Backstepped { actor: hero },
        Cue::OverLimitEntered {
            actor: hero,
            position: [0.; 3],
        },
        Cue::HammerRevenge { projectile: hammer },
        Cue::Casting {
            source: Some(base.actions[0].0),
            actor: hero,
            action: SPELL,
            phase: CastPhase::Released,
        },
        Cue::TechniqueQueued { actor: hero },
        Cue::Jumped {
            actor: hero,
            position: [2., 0., 3.],
        },
        Cue::Charged {
            actor: hero,
            level: resonance_battle::ChargeLevel::None,
        },
        Cue::GuardReady { actor: hero },
        Cue::UnisonReady,
    ]);
    feedback.resolve(&mut frame, None, |_| {});
    assert!(frame.models.is_empty());
    assert!(!emitted!(frame, Cue::EffectDuringPause(request) if request.appearance == effect(45)));
    let world = Mat4::from_translation(Vec3::new(10., 20., 30.)).to_cols_array_2d();
    frame.models.push(resonance_battle::ModelFrame {
        tint: [128; 4],
        blend_weight: 0.,
        world,
        particle_world: world,
        bones: crate::battle_frame::bones([
            Mat4::IDENTITY,
            Mat4::from_translation(Vec3::new(3., 4., 5.)),
        ]),
        ..crate::battle_frame::model(hero)
    });
    feedback.resolve_model_effects(&mut frame)?;
    assert!(emitted!(frame, Cue::EffectDuringPause(request)
                if request.appearance == effect(45)
                    && request.origin == [13., 24., 35.]
                    && request.scale == 1.25
                    && request.follow.is_none()));
    assert!(emitted!(frame, Cue::Effect(request)
                if request.origin == [2., 0., 3.]
                    && request.follow.is_none()));
    assert!(emitted!(frame, Cue::CustomLabel { right, .. } if right == "FAILED"));
    assert!(emitted!(frame, Cue::ExSkillLabel { .. }));
    assert!(emitted!(frame, Cue::GlobalSound { sound: Sfx(77), .. }));
    assert!(emitted!(frame, Cue::Sound { sound: Sfx(22), .. }));
    assert!(emitted!(frame, Cue::Effect(request)
                if request.appearance == effect(14)
                    && request.origin == [5., 80., 0.]
                    && request.follow == Some(EffectFollow::Projectile(hammer))));
    assert!(emitted!(frame, Cue::Sound { sound: Sfx(77), .. }));
    for expected in [Stream(21), Stream(23), Stream(24), Stream(25), Stream(27)] {
        assert!(emitted!(frame, Cue::Voice { sound, .. } if *sound == expected));
    }
    assert!(
        emitted!(frame, Cue::Voice { sound: Stream(27), action: Some(action), .. }
                if *action == base.actions[0].0)
    );
    assert!(emitted!(frame, Cue::Effect(request)
        if request.appearance == effect(7) && request.element == Some(Fire)));
    assert!(emitted!(frame, Cue::Notice { actor, action: SPELL, .. } if *actor == hero));
    for (phase, deferred) in [
        (CastPhase::SceneOpening, false),
        (CastPhase::Released, false),
        (CastPhase::SceneOpening, true),
    ] {
        let config = feedback
            .assets()
            .actions
            .get_mut(&SPELL)
            .unwrap()
            .cast
            .as_mut()
            .unwrap();
        config.opening_effect = Some(effect(37));
        config.deferred_notice = deferred;
        let mut frame = base.clone();
        feedback.events(&mut frame, [cast(hero, phase)]);
        let opening = phase == CastPhase::SceneOpening;
        let n = usize::from(opening);
        observe!(format_args!("{phase:?} deferred={deferred}");
            emitted!(frame, Cue::InitializedEffect(r) if r.appearance == effect(37)) => opening;
            emitted!(frame, Cue::Effect(r) if r.appearance == effect(7)) => !opening;
            emitted!(frame, Cue::Voice { .. } => ()).count() => n;
            emitted!(frame, Cue::Sound { .. } => ()).count() => n;
            emitted!(frame, Cue::Notice { .. } => ()).count() => usize::from(opening && !deferred);
        );
    }
    observe!(battle.snapshot() => base, battle.random_state() => gameplay_random);
    Ok(())
}

#[test]
fn impacts_route_hold_expire_and_end_without_changing_gameplay() {
    let actors: Vec<_> = [
        (Side::Party, Control::Manual, 3),
        (Side::Party, Control::SemiAuto, 1),
        (Side::Party, Control::Auto, 2),
        (Side::Enemy, Control::Enemy, 0),
    ]
    .into_iter()
    .enumerate()
    .map(|(index, (side, control, slot))| {
        let mut actor = crate::battle_frame::actor(side, 100, 20);
        actor.control = control;
        actor.control_slot = resonance_battle::ControllerPort::from_index(slot).unwrap();
        actor.position[0] = index as f32 * 100.;
        actor
    })
    .collect();
    let prepared = crate::battle_frame::prepare_battle(actors).unwrap();
    let leader = prepared.actor_ids().next().unwrap();
    let battle = prepared
        .with_camera(CameraDefinition {
            leader,
            stage_pitch: 0.,
            auto_zoom: false,
            yaw_limits: None,
        })
        .unwrap()
        .finish()
        .unwrap();
    let base = battle.snapshot();
    let mut feedback = Feedback::default();
    let shake = |duration, amplitude| Cue::Shake {
        duration,
        amplitude,
    };
    let damage = |actor| Cue::IncidentalDamage { actor, amount: 2 };
    let sample = |feedback: &mut Feedback, paused, cues: Vec<_>| {
        let mut frame = base.clone();
        frame.cues = cues;
        feedback.advance(&mut frame, paused, &[]);
        frame
    };
    let offset = |frame: &BattleFrame| frame.camera.unwrap().eye[1] - base.camera.unwrap().eye[1];
    let routed = [false, true, false, true];
    let initial = sample(&mut feedback, false, vec![shake(12, 8)]);
    assert_eq!(initial.camera, base.camera);
    let mut frame = initial;
    for expected in [0., 4.] {
        frame = sample(&mut feedback, false, vec![]);
        assert_eq!(offset(&frame), expected);
    }
    observe!("party impact";
        feedback.motors(false) => routed;
        frame.actors => base.actors;
        battle.snapshot() => base;
        sample(&mut feedback,true,vec![]).camera => frame.camera;
        feedback.motors(true) => [false; 4];
        feedback.motors(false) => routed;
    );
    frame = sample(&mut feedback, false, vec![shake(0, 0)]);
    observe!(offset(&frame) => 4., sample(&mut feedback, true, vec![]).camera => frame.camera);
    for _ in 0..40 {
        frame = sample(&mut feedback, false, vec![]);
    }
    observe!("impact expired"; frame => base; feedback.motors(false) => [false; 4];);

    let automatic = battle.actor_ids().nth(2).unwrap();
    frame = sample(
        &mut feedback,
        false,
        vec![damage(leader), damage(automatic)],
    );
    observe!("only the player gets rumble";
        feedback.motors(false) => [false, false, false, true];
        frame.camera => base.camera;
    );
    frame = sample(&mut feedback, false, vec![shake(120, 100)]);
    assert_eq!(frame.camera, base.camera);
    for expected in [0., 50., 50., 0.].into_iter().cycle().take(120) {
        frame = sample(&mut feedback, false, vec![]);
        assert_eq!(offset(&frame), expected);
    }
    observe!("long shake expired"; frame => base; feedback.motors(false) => [false; 4];);

    sample(&mut feedback, false, vec![shake(12, 8)]);
    frame = base.clone();
    frame.recognized_result = Some(BattleResult::Victory);
    feedback.advance(&mut frame, true, &[]);
    observe!("victory"; frame.camera => base.camera; feedback.motors(false) => [false; 4];);
}
