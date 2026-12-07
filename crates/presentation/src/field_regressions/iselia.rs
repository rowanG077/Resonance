//! Scene completion and visible speakers, independent of dialogue wording.
use super::*;

#[test]
#[ignore = "requires locally cooked Iselia scenes; no devices"]
fn iselia_scenes_keep_one_lloyd_and_visible_speakers() -> Result<()> {
    let install = Install::new()?;
    for (map, story, end) in [
        (195, 20_303_000, 20_305_000),
        (197, 20_305_000, 20_307_000),
        (193, 20_307_000, 20_308_000),
    ] {
        let mut field = ISELIA_RANCH
            .story(story)
            .prepared(&install.field(map)?, |_| Ok(()))?;
        let lloyd = field
            .namespace()?
            .native_key::<resonance_content::characters::Entry>(1)?;
        let mut heard_kratos = false;
        let mut full_party = false;
        let battles = field.replay(|f| {
            let actors = &f.events.world.actors;
            full_party |= [1, 2, 3, 9].iter().all(|id| actors.contains_key(id));
            assert!(
                actors
                    .values()
                    .filter(|a| a.character.as_ref() == Some(&lloyd)
                        && a.visible
                        && !a.appearance.model_hidden)
                    .count()
                    <= 1,
                "duplicate Lloyd in map {map}"
            );
            for dialogue in f.events.world.dialogue.values() {
                if dialogue.speaker_actor == Some(9) {
                    heard_kratos = true;
                    assert!(
                        actors
                            .get(&9)
                            .is_some_and(|a| a.visible && !a.appearance.model_hidden)
                    );
                }
            }
            Ok(f.story_progress()? == end
                && (f.player_has_control() || f.events.world.field_transition.is_some()))
        })?;
        if map == 197 {
            observe!(heard_kratos, full_party, battles => 1);
        }
    }
    Ok(())
}

scenarios! {
    "requires locally cooked Dirk and Iselia scenes; no devices";

    balcony_conversation_finishes_and_returns_to_the_house(
        f = MARTEL_START.story(502_000).enter(373)?
    ) {
        { f.replay_to_exit()?; } => [
            f.story_progress()? => 504_000,
            f.target_field() => Some(&f.namespace()?.native_key(375)?),
            f.world().movie.is_none(),
        ];
    }

    genis_attacks_the_guards_and_the_party_escapes(f = MARTEL_START.story(304_000).playable(193)?) {
        {
            f.trigger(3004, true)?;
            f.replay_to_exit()?;
        } => [f.story_progress()? => 306_000, f.target_field() => Some(&f.namespace()?.native_key(192)?)];
    }
}
