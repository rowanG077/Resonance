use resonance_battle::CombatStats;

use resonance_content::menu_data::{ExEffect, ExSet};

pub(super) fn project(
    base: CombatStats,
    kills_damage: bool,
    kills: u16,
    unlocked: bool,
    ex: ExSet,
    formation: &[u8],
) -> CombatStats {
    let weapon_bonus = if unlocked && kills_damage {
        i64::from(kills)
    } else {
        0
    };
    let mut formation = formation.iter().take(4).take_while(|&&id| id != 0);
    let percent = i64::from(ex.has(ExEffect::BattleCry)) * 10
        + if ex.has(ExEffect::Chivalry) {
            5 * formation
                .clone()
                .filter(|&&id| matches!(id, 2 | 4 | 5 | 7))
                .count() as i64
        } else {
            0
        };
    let guilt = ex.has(ExEffect::Guilt) && formation.any(|&id| id == 7);
    // Conditional percentages share the saved derived base. Flat weapon and
    // formation bonuses are added afterward, without compounding on refresh.
    let boosted = |base: i32, flat: i64| {
        let base = i64::from(base.max(0));
        (base + base * percent / 100 + flat).min(i64::from(i32::MAX)) as i32
    };
    CombatStats {
        slash: boosted(base.slash, weapon_bonus + i64::from(guilt) * 50),
        thrust: boosted(base.thrust, weapon_bonus + i64::from(guilt) * 50),
        defense: boosted(base.defense, i64::from(guilt) * 10),
        intelligence: boosted(base.intelligence, 0),
        accuracy: base.accuracy.max(0),
        evasion: base.evasion.max(0),
        level: base.level,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn base() -> CombatStats {
        CombatStats {
            slash: 101,
            thrust: 89,
            defense: 57,
            intelligence: 99,
            accuracy: 83,
            evasion: 17,
            level: 20,
        }
    }
    fn all_bonuses() -> ExSet {
        [ExEffect::BattleCry, ExEffect::Chivalry, ExEffect::Guilt].into()
    }
    #[test]
    fn saved_base_receives_combined_percentages_and_flat_bonuses() {
        let stats = project(base(), true, 1234, true, all_bonuses(), &[2, 4, 5, 7]);
        observe!("conditional battle bonuses";
            (stats.slash, stats.thrust, stats.defense, stats.intelligence) => (1415, 1399, 84, 128);
            (stats.accuracy, stats.evasion, stats.level) => (83, 17, 20);
        );
    }
    #[test]
    fn formation_is_first_four_until_zero_and_ignores_current_availability() {
        let project = |party: &[u8]| {
            project(
                base(),
                false,
                0,
                false,
                [ExEffect::Chivalry, ExEffect::Guilt].into(),
                party,
            )
        };
        observe!("nonparticipating formation";
            project(&[1, 3, 6, 8, 7]) => base();
            project(&[1, 0, 7]) => base();
        );
        let stats = project(&[7]);
        assert_eq!(
            (stats.slash, stats.thrust, stats.defense, stats.intelligence),
            (156, 143, 69, 103)
        );
    }
    #[test]
    fn devils_arms_requires_an_unlocked_matching_weapon_and_kills_never_wrap() {
        for (weapon, unlocked) in [(false, false), (false, true), (true, false)] {
            assert_eq!(
                project(base(), weapon, 5000, unlocked, ExSet::default(), &[]),
                base()
            );
        }
        for kills in [0, 255, 256, 32767, 32768, u16::MAX] {
            let projected = project(base(), true, kills, true, ExSet::default(), &[]);
            assert_eq!(projected.slash, base().slash + i32::from(kills));
        }
    }
    #[test]
    fn stacked_bonuses_are_nonnegative_and_cap_at_the_native_stat_limit() {
        let mut stats = base();
        stats.slash = i32::MAX - 1;
        stats.thrust = i32::MAX;
        stats.defense = i32::MAX;
        stats.intelligence = i32::MAX;
        let projected = project(stats, true, u16::MAX, true, all_bonuses(), &[2, 4, 5, 7]);
        assert_eq!(
            (
                projected.slash,
                projected.thrust,
                projected.defense,
                projected.intelligence
            ),
            (i32::MAX, i32::MAX, i32::MAX, i32::MAX)
        );
        stats.slash = -1;
        stats.defense = i32::MIN;
        stats.accuracy = -10;
        let projected = project(stats, false, 0, false, ExSet::default(), &[]);
        assert_eq!(
            (projected.slash, projected.defense, projected.accuracy),
            (0, 0, 0)
        );
    }

    #[test]
    #[ignore = "requires cooked menu/session metadata; CPU only"]
    fn active_recipes_project_without_changing_learned_history_or_saved_vitals()
    -> anyhow::Result<()> {
        use crate::battle::{
            fixtures::{Source, asset_root, native_member},
            party::Character,
        };
        use resonance_content::library::Library;
        use resonance_events::party::Party;
        let library = Library::open(&asset_root("cooked"), &[])?;
        let source = Source::from_library(&library)?;
        let menus = source.session.rules.as_ref();
        let session = source.session.as_ref();
        let mut party = Party::new(session, Default::default())?;
        let project_member = |member: &resonance_events::party::Member| -> anyhow::Result<_> {
            Ok(super::super::loadout(member, session)?.battle_stats(&[2, 4, 5, 7], false, 0))
        };
        for (character, skills, percent) in [
            (Character::Colette, [18, 21, 14, 0], 10),
            (Character::Zelos, [41, 1, 0, 0], 20),
            (Character::Kratos, [41, 1, 0, 0], 20),
        ] {
            let index = native_member(&party, session, character.raw().into())?;
            let member = &mut party.members[index];
            member.training.ex_gems = [5; 4];
            for (slot, id) in member.training.ex_skills.iter_mut().zip(skills) {
                *slot = (id != 0).then(|| library.native_key(id)).transpose()?;
            }
            member.training.compound_ex_skills.clear();
            let before = serde_json::to_value(&*member).unwrap();
            let base = member.stats(menus);
            let projected = project_member(member)?;
            observe!(format_args!("compound bonus for {character:?}");
                projected.slash => i32::from(base.slash) * (100 + percent) / 100;
                projected.intelligence => i32::from(base.intelligence) * (100 + percent) / 100;
                serde_json::to_value(&*member).unwrap() => before;
            );
            member.hp = 0;
            assert_eq!(project_member(member)?, projected);
            let compounds = &menus.ex_skills.characters[&member.character].compounds;
            member
                .training
                .compound_ex_skills
                .extend(compounds.keys().cloned());
            assert_eq!(project_member(member)?, projected);
            member.training.ex_skills[0] = None;
            let removed = project_member(member)?;
            let base = member.stats(menus);
            assert_eq!(removed.slash, i32::from(base.slash));
        }
        Ok(())
    }
}
