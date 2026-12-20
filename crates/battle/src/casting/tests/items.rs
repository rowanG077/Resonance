use super::*;

// Isolate the already admitted item. Reservation checks and consumption are covered by item tests.
const RESERVED: crate::item::Release = crate::item::Release {
    user: CASTER,
    target: CASTER,
    item: 1,
};

fn reserve_primary(b: &mut Battle) -> Result<()> {
    b.release_test_spell(TARGET, SpellSlot::Primary)?
        .expect("fixture slot is vacant");
    Ok(())
}

commands! {
    pending_item_cancels_chanting_without_payment(
        b[CASTER] = spell_charge::charged(control, 30);
        (control, occupied) in [(Manual, false), (SemiAuto, false), (Auto, true)]
    ) {
        {
            if occupied {
                reserve_primary(b)?;
                b.idle()?;
            }
            b.play(BEGIN)?;
            b.items.pending = Some(RESERVED);
            let tp = b.actors[CASTER].tp;
        } Tick -> frame[actor] => [
            actor.activity => Recovering, actor.tp => tp, b.pending_item() => Some(RESERVED),
            b.technique_uses(CASTER, BASE_TECHNIQUE) => Some(49),
            !frame.has_cue(|cue| matches!(cue, Cue::Released { .. } | Cue::ItemNotice { .. })),
            !b.sequences().any(|row| matches!(row.definition, ActionDefinition::Casting(_))),
        ];
    }

    pending_item_does_not_cancel_zero_count_release_or_occupied_release_wait(
        b[CASTER] = battle(Auto, 1, CASTER_TP); occupied in [false, true]
    ) {
        BEGIN, Tick => [b.casting_remaining(CASTER) => Some(0)];
        {
            // Reserve the slot without advancing the ready cast.
            if occupied { reserve_primary(b)?; }
            b.items.pending = Some(RESERVED);
            let tp = b.actors[CASTER].tp;
        } Tick -> frame[actor] => [
            frame.release_count() => usize::from(!occupied), actor.tp => if occupied { tp } else { tp - 7 },
            b.pending_item() => Some(RESERVED),
            !frame.has_cue(|cue| matches!(cue, Cue::ItemNotice { .. })),
        ];
    }
}
