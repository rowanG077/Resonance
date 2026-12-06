use super::victory_selection::*;
use crate::battle::party::Character::{self, *};
use crate::battle::results::PreparedGroup;
use resonance_battle::{Control, Sound};
use resonance_content::battle_victory::{Availability, Condition, RandomGate, SelectionRule};

fn owner(role: Character) -> resonance_content::characters::Key {
    crate::battle::rewards::tests::key(role as u16)
}
fn formation(id: u16) -> resonance_content::battle_rules::FormationKey {
    crate::battle::rewards::tests::key(id)
}

fn context<'a>(characters: &[Character], groups: &'a [PreparedGroup]) -> Context<'a> {
    Context {
        leader: owner(characters[0]),
        formation: formation(1),
        party: characters
            .iter()
            .map(|&character| Participant {
                character: owner(character),
                native_role: Some(character),
                available: true,
                dead: false,
                hp_percent: 100,
                affinity_rank: 1,
                exchange_rank: 1,
                participation: 0,
                poisoned: false,
                control: Control::Auto,
                kills: 0,
            })
            .collect(),
        colette: ColetteState::Normal,
        story: 0,
        seen: 0,
        presea_recovered: true,
        regal_recovered: true,
        party_was_hit: false,
        enemy_was_scanned: false,
        level_difference: 0,
        enemy_count: 1,
        prepared_groups: groups,
    }
}

fn group(id: u8, participants: &[Character], conditions: Vec<Condition>) -> PreparedGroup {
    PreparedGroup {
        id: VictoryGroupId(id),
        leader: owner(participants[0]),
        participants: participants.iter().copied().map(owner).collect(),
        required_leader: None,
        requirements: resonance_content::battle_victory::Requirements {
            conditions,
            ..Default::default()
        },
        // Synthetic rules preserve these tests' established odds and ordering.
        selection: match id {
            46 | 47 => SelectionRule::Encounter {
                formations: vec![formation(31)],
                priority: u8::from(id == 46),
            },
            _ => SelectionRule::Ordinary {
                priority: if id == 38 { 0 } else { id },
                gate: match id {
                    26 => RandomGate {
                        mask: 4,
                        accepted: 4,
                    },
                    15 | 39 => RandomGate {
                        mask: 7,
                        accepted: 0,
                    },
                    _ => RandomGate {
                        mask: 1,
                        accepted: 1,
                    },
                },
            },
        },
        voice: Sound::Cue(0),
    }
}

#[test]
fn dialogue_identity_does_not_override_declared_formation_or_random_gate() {
    let mut ordinary = group(47, &[Lloyd], vec![]);
    ordinary.selection = SelectionRule::Ordinary {
        priority: 0,
        gate: RandomGate {
            mask: 128,
            accepted: 128,
        },
    };
    let groups = [ordinary];
    let mut state = context(&[Lloyd], &groups);
    state.formation = formation(31);
    let mut draws = [0, 128].into_iter();
    assert_eq!(
        select(&state, || draws.next().unwrap()),
        Selection::Group(VictoryGroupId(47))
    );
    assert_eq!(draws.next(), None);

    let mut forced = group(15, &[Lloyd, Colette], vec![]);
    forced.selection = SelectionRule::Encounter {
        priority: 0,
        formations: vec![formation(900)],
    };
    let groups = [forced];
    let mut state = context(&[Lloyd, Colette], &groups);
    state.formation = formation(900);
    state.colette = ColetteState::Silent;
    state.party[1].dead = true;
    state.party[1].available = false;
    assert_eq!(
        select(&state, || panic!(
            "declared encounter dialogue drew randomness"
        )),
        Selection::Group(VictoryGroupId(15))
    );
}

#[test]
fn solo_celebrations_never_require_absent_companions() {
    let groups = [group(15, &[Lloyd, Colette, Genis], vec![])];
    for character in [
        Lloyd, Colette, Genis, Raine, Sheena, Zelos, Presea, Regal, Kratos,
    ] {
        for sample in [0, 1] {
            let selection = select(&context(&[character], &groups), || sample);
            assert!(matches!(selection, Selection::Solo(0..=4)));
        }
    }
}

#[test]
fn colettes_normal_poses_keep_the_chakram_grip_even_when_injured() {
    let mut context = context(&[Colette], &[]);
    for hp in [1, 25, 100] {
        context.party[0].hp_percent = hp;
        for sample in [0, 1] {
            assert!(matches!(
                select(&context, || sample),
                Selection::Solo(2 | 3)
            ));
        }
    }
    context.colette = ColetteState::Alternate;
    context.party[0].hp_percent = 1;
    assert_eq!(select(&context, || 0), Selection::Solo(1));
}

#[test]
fn unavailable_and_silent_characters_do_not_join_dialogue() {
    for draw_before_speech in [true, false] {
        let mut groups = [group(15, &[Lloyd, Colette, Genis], vec![])];
        groups[0].requirements.draw_before_speech = draw_before_speech;
        let mut state = context(&[Lloyd, Colette, Genis], &groups);
        assert_eq!(select(&state, || 0), Selection::Group(VictoryGroupId(15)));
        for silent in [ColetteState::Silent, ColetteState::Sealed] {
            state.colette = silent;
            let mut draws = [0, 0, 0].into_iter();
            assert!(matches!(
                select(&state, || draws.next().unwrap()),
                Selection::Solo(_)
            ));
            assert_eq!(draws.len(), usize::from(!draw_before_speech));
        }
        state.colette = ColetteState::Normal;
        state.party[2].available = false;
        assert!(matches!(select(&state, || 0), Selection::Solo(_)));
    }
}

#[test]
fn fallen_companion_dialogue_needs_a_survivor_and_the_fallen_member() {
    for (id, survivor, fallen) in [
        (2, Sheena, vec![Raine]),
        (3, Raine, vec![Sheena]),
        (4, Kratos, vec![Raine, Sheena]),
        (26, Lloyd, vec![Colette]),
        (37, Raine, vec![Kratos]),
        (40, Presea, vec![Genis]),
    ] {
        let characters: Vec<_> = [survivor].into_iter().chain(fallen).collect();
        let mut conditions = characters[1..]
            .iter()
            .map(|&id| Condition::Fallen(owner(id)))
            .collect::<Vec<_>>();
        if id == 26 {
            conditions.push(Condition::RankBelow {
                character: owner(Colette),
                rank: 1,
            });
        }
        if id == 40 {
            conditions.push(Condition::PreseaRecovered(false));
        }
        let groups = [group(id, &characters, conditions)];
        let wins_gate = |state: &Context| {
            let mut draws = [0, if id == 26 { 4 } else { 1 }].into_iter();
            select(state, || draws.next().unwrap()) == Selection::Group(VictoryGroupId(id))
        };
        let mut state = context(&characters, &groups);
        state.presea_recovered = false;
        assert!(!wins_gate(&state));
        for member in &mut state.party[1..] {
            member.available = false;
            member.dead = true;
            member.hp_percent = 0;
            member.affinity_rank = 0;
            member.exchange_rank = 0;
        }
        assert!(wins_gate(&state));
        let mut restricted = groups.clone();
        if id == 4 {
            restricted[0].requirements.seen = vec![50, 51];
            restricted[0].requirements.availability = Availability::Present;
            state.prepared_groups = &restricted;
            state.seen = 1 << 50;
            assert!(!wins_gate(&state));
            state.seen |= 1 << 51;
            state.party[0].available = false;
            assert!(wins_gate(&state));
        } else if matches!(id, 26 | 37 | 40) {
            restricted[0].requirements.availability = Availability::AllActive;
            state.prepared_groups = &restricted;
            assert!(!wins_gate(&state));
        }
        state.prepared_groups = &groups;
        state.party[0].available = false;
        assert!(!wins_gate(&state));
    }
}

#[test]
fn affinity_cutoff_and_tie_order_are_independent_per_exchange() {
    let party = [Lloyd, Colette, Genis];
    for (exchange_sort, cutoff, eligible) in [(true, 4, false), (true, 3, true), (false, 3, false)]
    {
        let mut groups = [group(
            27,
            &party,
            vec![
                Condition::RankBelow {
                    character: owner(Colette),
                    rank: 1,
                },
                Condition::RankAtLeast {
                    character: owner(Genis),
                    rank: cutoff,
                },
            ],
        )];
        groups[0].requirements.exchange_sort = exchange_sort;
        let mut state = context(&party, &groups);
        state.party[1].affinity_rank = 0;
        state.party[1].exchange_rank = 0;
        state.party[2].affinity_rank = 2;
        state.party[2].exchange_rank = 3;
        let mut draws = [0, 1].into_iter();
        assert_eq!(
            select(&state, || draws.next().unwrap()) == Selection::Group(VictoryGroupId(27)),
            eligible
        );
    }
}

#[test]
fn group_selection_keeps_ordered_odds_and_only_draws_for_eligible_choices() {
    let groups = [group(15, &[Lloyd, Colette, Genis], vec![])];
    let isolated = context(&[Lloyd, Colette, Genis], &groups);
    let mut selected = 0;
    for gate in 0..2 {
        for branch in 0..8 {
            let mut draws = [gate, branch, 1].into_iter();
            selected += usize::from(
                select(&isolated, || draws.next().unwrap()) == Selection::Group(VictoryGroupId(15)),
            );
        }
    }
    assert_eq!(selected, 1, "group 15 needs both the half and eighth gates");

    // Input order does not replace exchange precedence.
    let mut groups = [
        group(39, &[Kratos, Colette, Genis], vec![]),
        group(38, &[Kratos, Colette, Genis], vec![Condition::Flawless]),
    ];
    groups[1].requirements.before_story = Some(2_304_000);
    let mut context = context(&[Kratos, Colette, Genis], &groups);
    context.story = 2_303_999;
    for (draws, expected) in [(vec![0, 1], 38), (vec![0, 0, 0], 39)] {
        let mut draws = draws.into_iter();
        assert_eq!(
            select(&context, || draws.next().unwrap()),
            Selection::Group(VictoryGroupId(expected))
        );
        assert_eq!(draws.next(), None);
    }
    for (story, hit) in [(2_304_000, false), (0, true)] {
        context.story = story;
        context.party_was_hit = hit;
        let mut draws = [0, 0].into_iter();
        assert_eq!(
            select(&context, || draws.next().unwrap()),
            Selection::Group(VictoryGroupId(39))
        );
        assert_eq!(draws.next(), None, "ineligible group 38 consumes no draw");
    }
}

#[test]
fn encounter_exchange_uses_prepared_roster_priority_without_random_draws() {
    let groups = [
        group(46, &[Lloyd], vec![]),
        group(47, &[Lloyd, Kratos], vec![]),
    ];
    let mut context = context(&[Lloyd, Kratos], &groups);
    context.formation = formation(31);
    context.party[1].dead = true;
    context.party[1].available = false;
    assert_eq!(
        select(&context, || panic!("forced group drew randomness")),
        Selection::Group(VictoryGroupId(47))
    );
    context.prepared_groups = &groups[..1];
    assert_eq!(
        select(&context, || panic!("forced group drew randomness")),
        Selection::Group(VictoryGroupId(46))
    );
    context.prepared_groups = &groups;
    context.party.pop();
    assert_eq!(
        select(&context, || panic!("forced group drew randomness")),
        Selection::Group(VictoryGroupId(46))
    );
}

#[test]
fn solo_speech_uses_the_condition_selected_celebration() {
    let voices: Vec<_> = (0..5)
        .map(|pose| [Some(Sound::Cue(pose * 2)), Some(Sound::Cue(pose * 2 + 1))])
        .collect();
    let mut state = context(&[Lloyd], &[]);
    state.party_was_hit = true;
    for (hp, expected_pose) in [(100, 0), (75, 0), (74, 2), (25, 2), (24, 1)] {
        state.party[0].hp_percent = hp;
        let selection = select(&state, || 1);
        assert_eq!(selection, Selection::Solo(expected_pose));
        for variation in 0..2 {
            assert_eq!(
                ordinary_voice(Lloyd, expected_pose, variation, &voices),
                Some(Sound::Cue(u16::from(expected_pose) * 2 + variation)),
            );
        }
    }
    for sample in 0..2 {
        assert_eq!(
            ordinary_voice(Colette, 2, sample, &voices),
            Some(Sound::Cue(6))
        );
        assert_eq!(
            ordinary_voice(Colette, 3, sample, &voices),
            Some(Sound::Cue(7))
        );
    }
    assert_eq!(ordinary_voice(Lloyd, 0, 0, &[]), None);
    for wearer in [Colette, Presea] {
        let mut state = context(&[wearer], &[]);
        state.party[0].native_role = None;
        state.presea_recovered = false;
        state.party[0].hp_percent = 20;
        assert_eq!(select(&state, || 1), Selection::Solo(1));
    }
    assert_eq!(ordinary_voice(None, 2, 1, &voices), Some(Sound::Cue(5)));
}
