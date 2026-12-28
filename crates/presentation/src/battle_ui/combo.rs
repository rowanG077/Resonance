//! Hit counts stay in the corner; completed damage totals travel there from the victim.
use super::{Art, Batch, BattleFrame, BitmapFont, Side, party, text};
use anyhow::{Context as ContextExt, Result, ensure};
use resonance_battle::ActorId;

const TOP: f32 = 48.;
const DAMAGE_ROW: f32 = 40.;
const TRAVEL: u32 = 20;
const HOLD: u32 = 60;
const FADE: u32 = 30;
const OPACITY: u8 = 240;
const POP: u32 = 8;

struct Summary {
    victim: ActorId,
    hits: i32,
    damage: i32,
    origin: Option<[f32; 2]>,
    pop_age: u32,
    finish_age: Option<u32>,
}

#[derive(Default)]
pub(super) struct Combos {
    displayed: [Option<Summary>; 2],
}

fn victim_position(frame: &BattleFrame, victim: ActorId) -> Option<[f32; 2]> {
    let camera = frame.camera?;
    let position = frame.actors[victim.index()].position;
    let [x, y] = camera.project_point(position, frame.camera_fov_degrees)?;
    Some([
        x,
        y * resonance_content::HEIGHT as f32 / resonance_content::SCENE_HEIGHT as f32,
    ])
}

impl Combos {
    pub fn advance(&mut self, frame: &BattleFrame, elapsed: u32) -> Result<()> {
        if frame.recognized_result.is_some() || frame.enemy_defeat_started {
            self.displayed = Default::default();
            return Ok(());
        }
        if elapsed > 0 {
            for displayed in &mut self.displayed {
                let Some(summary) = displayed else { continue };
                summary.pop_age = summary.pop_age.saturating_add(elapsed);
                if let Some(age) = &mut summary.finish_age {
                    *age = age.saturating_add(elapsed);
                    if *age >= TRAVEL + HOLD + FADE {
                        *displayed = None;
                    }
                } else if frame.actors[summary.victim.index()].reaction.combo_hits == 0 {
                    // A camera cut can reveal the victim just as the combo ends.
                    if summary.origin.is_none() {
                        summary.origin = victim_position(frame, summary.victim);
                    }
                    summary.finish_age = Some(0);
                } else if let Some(origin) = victim_position(frame, summary.victim) {
                    summary.origin = Some(origin);
                }
            }
        }
        for cue in &frame.cues {
            if let resonance_battle::Cue::Combo {
                actor,
                hits,
                damage,
            } = *cue
                && hits > 1
            {
                ensure!(damage >= 0, "invalid combo damage");
                let victim = frame
                    .actors
                    .get(actor.index())
                    .context("unknown combo victim")?;
                // Damage to the party occupies the left corner; damage to enemies the right.
                let side = usize::from(victim.side == Side::Enemy);
                let prior_origin = self.displayed[side]
                    .as_ref()
                    .filter(|s| s.victim == actor && s.finish_age.is_none())
                    .and_then(|s| s.origin);
                self.displayed[side] = Some(Summary {
                    victim: actor,
                    hits,
                    damage,
                    origin: victim_position(frame, actor).or(prior_origin),
                    pop_age: 0,
                    finish_age: None,
                });
            }
        }
        Ok(())
    }

    pub fn draw(&self, hud: &Art, fraction: f32, bars: &mut Batch, text: &mut Batch) -> Result<()> {
        let font = &hud.font;
        let art = &hud.combo;
        for (side, summary) in self.displayed.iter().enumerate() {
            let Some(summary) = summary else { continue };
            let finish_age = summary.finish_age.map(|age| age as f32 + fraction);
            let fade = (finish_age.unwrap_or(0.) - (TRAVEL + HOLD - 1) as f32).max(0.);
            let opacity = OPACITY.saturating_sub((fade * f32::from(OPACITY) / FADE as f32) as u8);
            let outward = if side == 0 { -2. } else { 2. } * fade;
            let x = f32::from(art.anchors[side]) + outward;
            let hits = summary.hits.to_string();
            let count_x = x - (hits.len() - 1) as f32 * 24.;
            strip(
                bars,
                [count_x - 48., TOP + 28., x + 80., TOP + 40.],
                art.bar_colors[side],
                opacity,
            );
            italic(
                text,
                font,
                &hits,
                [count_x, TOP],
                [24., 36.],
                12.,
                art.number_colors,
                opacity,
            )?;
            italic(
                text,
                font,
                &hud.captions.hits,
                [x + 24., TOP + 16.],
                [12. * text::fit_columns(&hud.captions.hits, 4), 24.],
                8.,
                art.number_colors,
                opacity,
            )?;

            // A new contact briefly leaves a larger, translucent count behind the settled one.
            let pop_age = summary.pop_age as f32 + fraction;
            if pop_age < POP as f32 {
                let remaining = POP as f32 - pop_age;
                let growth = remaining * 6.;
                // Fade the last ghost into the settled count before its quad retires.
                let opacity = 24. * pop_age.min((POP - 1) as f32) * remaining.min(1.);
                italic(
                    text,
                    font,
                    &hits,
                    [count_x - growth / 2., TOP - growth / 2.],
                    [24. + growth, 36. + growth],
                    12. + growth / 2.,
                    art.number_colors,
                    opacity.round() as u8,
                )?;
            }
            if let Some(age) = finish_age {
                let travel = (age / TRAVEL as f32).min(1.);
                let [start_x, start_y] = summary.origin.unwrap_or([320., 240.]);
                let point = [
                    start_x + (x - start_x) * travel,
                    start_y + (TOP - start_y) * travel + DAMAGE_ROW,
                ];
                let damage = summary.damage.to_string();
                let left = point[0] - 8. - damage.len() as f32 * 16.;
                strip(
                    bars,
                    [left - 16., point[1] + 12., point[0] + 80., point[1] + 24.],
                    art.bar_colors[side],
                    opacity,
                );
                italic(
                    text,
                    font,
                    &damage,
                    [left, point[1]],
                    [16., 24.],
                    12.,
                    art.number_colors,
                    opacity,
                )?;
                italic(
                    text,
                    font,
                    &hud.captions.damage,
                    point,
                    [12., 24.],
                    8.,
                    art.number_colors,
                    opacity,
                )?;
            }
        }
        Ok(())
    }
}

fn strip(batch: &mut Batch, rect: [f32; 4], mut colors: [[u8; 4]; 4], opacity: u8) {
    for color in &mut colors {
        color[3] = (u16::from(color[3]) * u16::from(opacity) / u16::from(OPACITY)) as u8;
    }
    party::slanted_quad(batch, rect, [0.5; 4], 6., colors);
}

#[expect(
    clippy::too_many_arguments,
    reason = "Glyph dimensions, slant, colors, and opacity are independent drawing attributes."
)]
fn italic(
    batch: &mut Batch,
    font: &BitmapFont,
    label: &str,
    [x, y]: [f32; 2],
    [width, height]: [f32; 2],
    skew: f32,
    mut colors: [[u8; 4]; 2],
    opacity: u8,
) -> Result<()> {
    for color in &mut colors {
        color[3] = opacity;
    }
    text::italic(
        batch,
        font,
        label,
        [x, y],
        [width, height],
        width,
        skew,
        colors,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::field_ui::battle_ui::fixtures;
    use resonance_battle::Cue;

    #[test]
    fn finished_combo_keeps_a_visible_origin_across_camera_cuts() -> Result<()> {
        let actor = ActorId::from_index(0)?;
        let mut frame = fixtures::frame(fixtures::actor(Default::default()));
        frame.actors[0].position = [50., 0., 0.];
        frame.camera_fov_degrees = Some(90.);
        frame.camera.as_mut().unwrap().eye = [0., 0., 500.];
        let visible = frame.camera.unwrap();
        let mut hidden = visible;
        hidden.focus[2] = 1000.;
        for (start, end) in [(hidden, visible), (visible, hidden)] {
            let mut combos = Combos::default();
            for (hits, camera) in [(2, start), (3, hidden)] {
                frame.camera = Some(camera);
                frame.actors[0].reaction.combo_hits = hits;
                frame.cues = vec![Cue::Combo {
                    actor,
                    hits,
                    damage: 25,
                }];
                combos.advance(&frame, 1)?;
            }
            frame.cues.clear();
            frame.camera = Some(end);
            frame.actors[0].reaction.combo_hits = 0;
            combos.advance(&frame, 1)?;
            let summary = combos.displayed[0].as_ref().unwrap();
            assert_eq!(summary.origin, Some([344., 240.]));
        }
        Ok(())
    }

    #[test]
    fn completed_damage_travels_holds_and_fades_without_advancing_while_paused() -> Result<()> {
        let mut frame = fixtures::frame(fixtures::actor(Default::default()));
        frame.actors[0].reaction.combo_hits = 3;
        let hit = Cue::Combo {
            actor: ActorId::from_index(0)?,
            hits: 3,
            damage: 25,
        };
        frame.cues.push(hit.clone());
        let mut combos = Combos::default();
        combos.advance(&frame, 1)?;
        frame.cues.clear();
        combos.advance(&frame, 200)?;
        assert!(combos.displayed[0].as_ref().unwrap().finish_age.is_none());
        assert!(combos.displayed[1].is_none());
        frame.actors[0].reaction.combo_hits = 0;
        combos.advance(&frame, 0)?;
        assert!(combos.displayed[0].as_ref().unwrap().finish_age.is_none());
        combos.advance(&frame, 1)?;
        assert_eq!(combos.displayed[0].as_ref().unwrap().finish_age, Some(0));
        combos.advance(&frame, 109)?;
        assert!(combos.displayed[0].is_some());
        combos.advance(&frame, 0)?;
        assert!(combos.displayed[0].is_some());
        combos.advance(&frame, 1)?;
        assert!(combos.displayed[0].is_none());

        frame.cues.push(hit);
        combos.advance(&frame, 1)?;
        assert!(combos.displayed[0].is_some());
        frame.enemy_defeat_started = true;
        combos.advance(&frame, 1)?;
        assert!(combos.displayed[0].is_none());
        Ok(())
    }
}
