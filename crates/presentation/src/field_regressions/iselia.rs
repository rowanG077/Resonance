//! Scene completion and visible speakers, independent of dialogue wording.
use super::enter;
use super::fixtures::*;
use super::{native, native_field};
use anyhow::Result;

#[test]
#[ignore = "requires locally cooked Dirk scenes; no devices"]
fn balcony_conversation_finishes_and_returns_to_the_house() -> Result<()> {
    let mut field = enter(MARTEL_START, 373, Some(502_000))?;
    field.replay(|f| Ok(f.events.world.field_transition.is_some()))?;
    assert_eq!(field.story_progress()?, 504_000);
    assert_eq!(
        field.events.world.field_transition.as_ref().unwrap().map,
        native_field(375)?
    );
    assert!(field.events.world.movie.is_none());
    Ok(())
}

#[test]
#[ignore = "requires locally cooked Iselia scenes; no devices"]
fn genis_attacks_the_guards_and_the_party_escapes() -> Result<()> {
    let mut field = enter(MARTEL_START, 193, Some(304_000))?;
    field.advance_until(|f| f.player_has_control())?;
    assert!(field.events.trigger(3004, true)?);
    field.replay(|f| Ok(f.events.world.field_transition.is_some()))?;
    assert_eq!(field.story_progress()?, 306_000);
    assert_eq!(
        field.events.world.field_transition.as_ref().unwrap().map,
        native_field(192)?
    );
    Ok(())
}

#[test]
#[ignore = "requires locally cooked Iselia scenes; no devices"]
fn iselia_scenes_keep_one_lloyd_and_visible_speakers() -> Result<()> {
    for (map, story, end) in [
        (195, 20_303_000, 20_305_000),
        (197, 20_305_000, 20_307_000),
        (193, 20_307_000, 20_308_000),
    ] {
        let mut field = enter(ISELIA_RANCH, map, Some(story))?;
        let lloyd = native::<resonance_content::characters::Entry>(1)?;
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
            assert!(heard_kratos && full_party);
            assert_eq!(battles, 1);
        }
    }
    Ok(())
}
