use super::cases::Combat;
use super::*;
use crate::conditions::{ConditionLabel, Conditions};
use Condition::Paralysis;
use Draw::{Ailment, AilmentResistance};

fn ailment() -> Combat {
    let mut c = Combat::new(DamageKind::Slash, Power::Fixed(10));
    c.rule.condition = Some(certain_condition(Paralysis));
    c
}

#[test]
fn ailment_chance_combines_luck_and_one_resistance_source() {
    use ConditionLabel::{Applied, EquipmentEffect, ExSkillEffect};
    for (luck, equipment, skill, incoming, saving, applied, label) in [
        (0, false, false, 99, 0, true, Some(Applied)),
        (0, false, true, 99, 20, true, Some(Applied)),
        (0, false, true, 99, 19, false, Some(ExSkillEffect)),
        (0, true, false, 99, 19, false, Some(EquipmentEffect)),
        (0, true, true, 99, 19, false, Some(ExSkillEffect)),
        (200, false, true, 89, 40, true, Some(Applied)),
        (200, false, true, 89, 39, false, Some(ExSkillEffect)),
        (200, false, true, 90, 0, false, None),
    ] {
        let mut c = ailment();
        c.target.equipment.luck = luck;
        c.target.equipment.damage.ailment_resistance = skill;
        if equipment {
            c.target.conditions = Conditions::from_intrinsic(Condition::AilmentResistance.into());
        }
        c.rolls = vec![(Ailment, incoming), (AilmentResistance, saving)];
        let mut i = c.strike();
        i.draws.retain(|d| matches!(d, Ailment | AilmentResistance));
        let save = (equipment || skill) && incoming % 100 < 100 - luck / 20;
        let expected = if save {
            vec![Ailment, AilmentResistance]
        } else {
            vec![Ailment]
        };
        assert_eq!(i.draws, expected, "luck {luck} roll {incoming}");
        assert_eq!(i.label, label);
        assert_eq!(c.target.conditions.effective().contains(Paralysis), applied);
        assert_eq!(i.hit.hp_change, -10);
    }
}

#[test]
fn impossible_ailments_do_not_apply_or_report_resistance() {
    let mut c = ailment();
    c.target.equipment.damage.ailment_resistance = true;
    c.rolls = vec![(Ailment, 0), (AilmentResistance, 0)];
    c.check(
        [(true, (None, false)), (false, (None, false))],
        |c, immune| {
            if immune {
                c.target.conditions = Conditions::immune_to(Paralysis);
            } else {
                c.rule.condition.as_mut().unwrap().chance = 0;
            }
        },
        |c, i| (i.label, c.target.conditions.effective().contains(Paralysis)),
    );
}
