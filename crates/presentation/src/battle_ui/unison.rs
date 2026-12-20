//! Timed character confirmations execute the independent Unison loadout.
use super::*;
use crate::prelude::*;
use resonance_battle::{
    ActionKey, ActorAvailability, ActorId, UnisonFrame, UnisonPhase, UnisonRecipeId,
};
use resonance_content::battle_unison::Catalogue;
use resonance_game::battle::feedback::Feedback;

const BUTTONS: [[f32; 2]; 4] = [[528., 320.], [488., 340.], [568., 312.], [512., 288.]];
const FACE_OFFSETS: [[f32; 2]; 4] = [[16., 16.], [-16., 16.], [16., -16.], [-16., -16.]];
const TEXT: usize = 2;
const BUTTON_ART: usize = 3;
const FACES: usize = BUTTON_ART + 2;

#[derive(Clone, Copy, PartialEq, Eq)]
enum RowKey {
    Arte(ActorId, ActionKey),
    Combined(UnisonRecipeId, [ActorId; 2]),
}

struct Row {
    key: RowKey,
    name: String,
    age: u16,
}

#[derive(Default)]
pub(super) struct State {
    generation: Option<u64>,
    phase: Option<UnisonPhase>,
    rows: Vec<Row>,
    catalogue: Option<Arc<Catalogue>>,
}

impl State {
    fn combination_name(&self, id: UnisonRecipeId) -> Result<String> {
        self.catalogue
            .as_ref()
            .and_then(|c| c.combinations.get(usize::from(id.0).checked_sub(1)?))
            .map(|c| c.name.clone())
            .context("Unison combination name is not prepared")
    }
}

fn rows_visible(frame: &UnisonFrame) -> bool {
    !matches!(frame.phase, UnisonPhase::Windup | UnisonPhase::Opening)
}

pub(super) fn layers(palette: &mut Palette, notices: &[HudLayer]) -> Vec<HudLayer> {
    let mut definitions = vec![
        palette.solid.at(Depth::Unison, 0.),
        palette.solid.at(Depth::Unison, 1.),
        palette.main_font.at(Depth::Unison, 3.),
    ];
    definitions.extend(std::iter::repeat_n(palette.prompt.at(Depth::Unison, 2.), 2));
    definitions.extend(
        notice::face_layers(notices)
            .iter()
            .map(|layer| layer.material.at(Depth::Unison, 3.)),
    );
    definitions
}

impl Artwork {
    pub fn configure_unison_names(&mut self, catalogue: &Arc<Catalogue>) -> Result<()> {
        for combination in &catalogue.combinations {
            self.font.validate_text(&combination.name)?;
        }
        u8::try_from(catalogue.combinations.len())?;
        self.unison.catalogue = Some(catalogue.clone());
        Ok(())
    }

    /// Resolve captions only when displayed, including newly learned artes and enemy spells.
    pub(crate) fn action_name(&self, feedback: &Feedback, action: ActionKey) -> Result<String> {
        let id = feedback
            .actions
            .get(&action)
            .with_context(|| format!("action {action} has no prepared notice text"))?
            .catalogue;
        let key = self
            .session
            .catalogue::<resonance_content::arte::document::Entry>()?
            .key(id.index())?;
        Ok(self.session.rules.technique_text(key)?.name.clone())
    }

    /// Keep row animation on completed updates, independent of the controller's phase clock.
    pub fn advance_unison(
        &mut self,
        frame: &BattleFrame,
        feedback: &Feedback,
        paused: bool,
    ) -> Result<()> {
        let battle = frame;
        let Some(frame) = frame.unison.as_ref() else {
            self.unison.generation = None;
            self.unison.phase = None;
            self.unison.rows.clear();
            return Ok(());
        };
        if self.unison.generation != Some(frame.generation) || !rows_visible(frame) {
            self.unison.rows.clear();
            self.unison.generation = Some(frame.generation);
            self.unison.phase = None;
        }
        if self.unison.phase != Some(frame.phase) {
            self.unison.phase = Some(frame.phase);
            if let Some(combination) = &frame.combination {
                let notice = match frame.phase {
                    UnisonPhase::CombinationPose => {
                        Some((self.art.captions.compound_attack.clone(), 60))
                    }
                    UnisonPhase::Combined => {
                        Some((self.unison.combination_name(combination.id)?, 180))
                    }
                    _ => None,
                };
                if let Some((name, duration)) = notice {
                    self.notice(
                        combination.actors[0],
                        Notice::Unison(name),
                        duration,
                        battle,
                    )?;
                }
            }
        }
        let mut expected = frame
            .selected_actions
            .iter()
            .map(|&(actor, action)| RowKey::Arte(actor, action))
            .chain(
                frame
                    .combination
                    .as_ref()
                    .map(|row| RowKey::Combined(row.id, row.actors)),
            );
        self.unison
            .rows
            .iter()
            .all(|row| expected.next() == Some(row.key))
            .require("Unison changed an accepted selection")?;
        for row in &mut self.unison.rows {
            row.age = row.age.saturating_add(u16::from(!paused));
        }
        for key in expected {
            let name = match key {
                RowKey::Arte(_, action) => self
                    .action_name(feedback, action)
                    .context("Unison arte name is not prepared")?,
                RowKey::Combined(id, _) => self.unison.combination_name(id)?,
            };
            self.font.validate_text(&name)?;
            self.unison.rows.push(Row { key, name, age: 0 });
        }
        Ok(())
    }

    pub(super) fn render_unison_attack(&mut self, input: HudInput) -> Result<()> {
        let HudInput {
            frame,
            time,
            characters,
            ..
        } = input;
        layers::paint(&mut self.ui.unison, |batches| {
            let Some(unison) = frame.unison.as_ref().filter(|frame| rows_visible(frame)) else {
                return Ok(());
            };
            if unison.phase == UnisonPhase::Selecting {
                batches[0].quad(
                    self.resolution.ui_rect(),
                    [0.5; 4],
                    [0., 0., 0., 128. / 255.],
                );
            }
            if matches!(
                unison.phase,
                UnisonPhase::Selecting | UnisonPhase::Executing
            ) {
                let tick = frame.update as u32;
                let pulse =
                    |tick: u32| 176. + (48. * ((tick % 45 * 8) as f32).to_radians().sin()).trunc();
                let shade = pulse(tick).lerp(pulse(tick.wrapping_add(1)), time.update);
                for (slot, [x, y]) in BUTTONS.into_iter().enumerate() {
                    let blocked = unison.blocked_slots & (1 << slot) != 0;
                    let intensity = if blocked { 48. } else { shade } / 128.;
                    let tint = [intensity, intensity, intensity, 1.];
                    let uv = prompt(
                        &self.windows,
                        &self.settings.keymap,
                        StandardAction::BATTLE[slot],
                        (tick >> 4) & 1 == 0,
                    );
                    batches[BUTTON_ART + slot / 2].quad([x, y, x + 32., y + 32.], uv, tint);
                    if let Some((actor, character)) = frame
                        .actors
                        .iter()
                        .filter(|actor| actor.side == Side::Party)
                        .zip(characters)
                        .find(|(actor, _)| actor.control_slot.index() == slot)
                    {
                        let [dx, dy] = FACE_OFFSETS[slot];
                        if let Some(role) = character_role(&self.session, character)? {
                            face(batches, role, [x + dx, y + dy], tint);
                        } else if actor.availability != ActorAvailability::Absent {
                            party::formation_number(
                                &mut batches[TEXT],
                                &self.font,
                                frame,
                                slot,
                                [x + dx + 6., y + dy + 4.],
                                tint,
                            )?;
                        }
                    }
                }
            }
            let right_edge = self.resolution.ui_rect()[2] - 16.;
            for (index, row) in self.unison.rows.iter().enumerate() {
                // Leave the two-character close-up clear once the individual
                // actions finish. Keep the paired faces with the final row.
                let y = if unison.combination.is_some() {
                    if unison.phase != UnisonPhase::CombinationPose
                        || !matches!(row.key, RowKey::Combined(..))
                    {
                        continue;
                    }
                    320.
                } else {
                    104. + index as f32 * 32.
                };
                let width = row
                    .name
                    .chars()
                    .map(|ch| advance(&self.font, ch))
                    .sum::<f32>();
                let x = right_edge + (60. - (f32::from(row.age) + time.feedback) * 24.).max(-width);
                label(&mut batches[TEXT], &self.font, &row.name, [x, y])?;
                let actors: &[ActorId] = match &row.key {
                    RowKey::Arte(actor, _) => std::slice::from_ref(actor),
                    RowKey::Combined(_, actors) => actors,
                };
                let left = row_faces(
                    batches,
                    actors,
                    |index| {
                        character_role(
                            &self.session,
                            characters
                                .get(index)
                                .context("Unison row actor is outside party")?,
                        )
                    },
                    |batch, actor, position| {
                        party::formation_number(
                            batch,
                            &self.font,
                            frame,
                            frame.actors[actor.index()].control_slot.index(),
                            position,
                            [1.; 4],
                        )
                    },
                    [x, y],
                )?;
                let right = x + width + (actors.len() + 1) as f32 * 32.;
                batches[1].backdrop(
                    [left, y + 16., right, y + 28.],
                    self.art.combo.bar_colors[1],
                    3.,
                    4.,
                );
            }
            Ok(())
        })
    }
}

fn row_faces(
    batches: &mut [HudLayer],
    actors: &[ActorId],
    character: impl Fn(usize) -> Result<Option<Character>>,
    number: impl Fn(&mut Batch, ActorId, [f32; 2]) -> Result<()>,
    [x, y]: [f32; 2],
) -> Result<f32> {
    let mut left = x;
    for actor in actors {
        let Some(character) = character(actor.index())? else {
            left -= 32.;
            number(&mut batches[TEXT], *actor, [left + 2., y])?;
            continue;
        };
        left -= notice::face_art(character).0;
        face(
            batches,
            character,
            [left - 2., y - 2.],
            [0., 0., 0., 128. / 255.],
        );
        face(batches, character, [left - 4., y - 4.], [1.; 4]);
    }
    Ok(left)
}

fn face(batches: &mut [HudLayer], character: Character, [x, y]: [f32; 2], tint: [f32; 4]) {
    let (width, uv) = notice::face_art(character);
    batches[FACES + character.index()].quad([x, y, x + width, y + 32.], uv, tint);
}

fn advance(font: &BitmapFont, character: char) -> f32 {
    if character == ' ' {
        8.
    } else {
        (font.glyphs[&character].advance as f32 * 22. / 24.).trunc()
    }
}

fn label(batch: &mut Batch, font: &BitmapFont, name: &str, [x, y]: [f32; 2]) -> Result<()> {
    for (offset, color) in [(2., [0., 0., 0., 128. / 255.]), (0., [1.; 4])] {
        let mut pen = x;
        for character in name.chars() {
            if character != ' ' {
                let glyph = font
                    .glyphs
                    .get(&character)
                    .context("Unison label glyph is missing")?;
                let rect = bounds([pen + offset, y + offset, 22., 28.]);
                batch.quad(rect, glyph_uv(glyph.rect), color);
            }
            pen += advance(font, character);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::battle::fixtures::actor_id;

    #[test]
    fn unison_faces_use_their_complete_atlas_cells_and_reserve_their_width() -> Result<()> {
        let actors = [actor_id(1), actor_id(0)];
        for pair in [
            [
                (Character::Presea, 256., 296., -44., -4.),
                (Character::Regal, 296., 328., -76., -44.),
            ],
            [
                (Character::Kratos, 328., 360., -36., -4.),
                (Character::Presea, 256., 296., -76., -36.),
            ],
        ] {
            let party = [pair[1].0, pair[0].0];
            let mut batches = vec![HudLayer::default(); FACES + Character::ALL.len()];
            let left = row_faces(
                &mut batches,
                &actors,
                |i| Ok(Some(party[i])),
                |_, _, _| unreachable!(),
                [320., 240.],
            )?;
            assert_eq!(left, 248.);
            for (character, u0, u1, x0, x1) in pair {
                let batch = &batches[FACES + character.index()];
                // The foreground quad follows the shadow.
                assert_eq!(batch[1].uv[0], [u0, 104.]);
                assert_eq!(batch[1].uv[2], [u1, 136.]);
                assert_eq!(batch[1].positions[0], [x0, 4., 0.]);
                assert_eq!(batch[1].positions[2], [x1, -28., 0.]);
            }
        }
        Ok(())
    }
}
