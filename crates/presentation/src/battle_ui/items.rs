//! Shared inventory and authored enemy inspection from immutable battle snapshots.
use super::*;
use resonance_battle::{ActorId, Affinity, Cue};

const SCAN_HOLD: u32 = 240;
const SCAN_SLIDE: u32 = 15;
const SCAN_WIDTH: f32 = 176.;
const INSPECTION_LINES: usize = 12;
const INSPECTION_GLYPHS: usize = INSPECTION_LINES + 1;
pub(super) const SCAN_LAYERS: usize = INSPECTION_GLYPHS + 1;
const AFFINITY_ICON_ADVANCES: [f32; 9] = [24., 24., 24., 24., 21., 17., 14.5, 13.5, 12.];
const INSPECTION_VITALS: [[[u8; 4]; 2]; 2] = [
    [[128, 128, 128, 255], [128, 64, 64, 255]],
    [[128, 128, 128, 255], [64, 64, 128, 255]],
];
const INSPECTION_SHADOW: [u8; 4] = [16, 16, 64, 255];

#[derive(Clone, Copy)]
pub(super) struct Scan {
    target: ActorId,
    age: u32,
}

pub(super) fn layers(art: &Art, palette: &mut Palette) -> [HudLayer; SCAN_LAYERS] {
    std::array::from_fn(|slot| match slot {
        0 => palette.font.at(Depth::Scan, 0.),
        1 => palette.main_font.at(Depth::Scan, 0.),
        INSPECTION_LINES => palette.solid.at(Depth::Scan, 0.),
        INSPECTION_GLYPHS => palette.font.at(Depth::Scan, 1.).nearest(palette),
        _ => {
            let index = slot - 2;
            let icons = &art.feedback.scan_icons;
            // Later symbols cover earlier ones without overtaking inspection text.
            let layer = palette
                .hud(&icons[index], Depth::Scan, true)
                .offset_depth((index + 1) as f32 / (icons.len() + 1) as f32);
            // Only the final weakness/resistance headings use smooth sampling.
            if index < AFFINITY_ICON_ADVANCES.len() {
                layer.nearest(palette)
            } else {
                layer
            }
        }
    })
}

fn inspection_line(batch: &mut Batch, from: [f32; 2], to: [f32; 2], color: [u8; 4]) {
    let delta = Vec2::from_array(to) - Vec2::from_array(from);
    let normal = Vec2::new(-delta.y, delta.x).normalize_or_zero() * 1.5;
    let line = batch.quad([0.; 4], [0.5; 4], hud_color(color));
    for (position, point) in line.positions.iter_mut().zip([
        Vec2::from_array(from) - normal,
        Vec2::from_array(to) - normal,
        Vec2::from_array(to) + normal,
        Vec2::from_array(from) + normal,
    ]) {
        *position = [point.x - 320., 240. - point.y, 0.];
    }
}

/// Selection uses a callout beside the actor; the timed item receipt is a separate panel.
fn draw_inspection(
    input: HudInput,
    target: ActorId,
    anchor: [f32; 3],
    presentation_tick: u64,
    font: &BitmapFont,
    batches: &mut [HudLayer; SCAN_LAYERS],
) -> Result<()> {
    let frame = input.frame;
    let actor = frame
        .actors
        .get(target.index())
        .context("inspection target is not in battle frame")?;
    let Some(camera) = input
        .projection
        .filter(|_| input.marker_visible(target.index()))
    else {
        return Ok(());
    };
    let Some([x, y]) = camera.point(anchor) else {
        return Ok(());
    };
    let y = y + 16.;
    let ground = [actor.position[0], 0., actor.position[2]];
    let ground_x = camera.point(ground).map_or(x, |[x, _]| x);
    let direction = if ground_x <= 400. { 1. } else { -1. };
    let phase = ((presentation_tick % 90) as f32 + input.time.visit) * 4.;
    let color = [
        (128. + 95. * phase.to_radians().sin()) as u8,
        (128. + 95. * phase.to_radians().cos()) as u8,
        (128. + 95. * (phase * 2.).to_radians().sin()) as u8,
        160,
    ];
    for (side, left) in [x - 25., x + 1.].into_iter().enumerate() {
        let shade = 96 + (((presentation_tick >> 4) as usize + side) % 2) as u8 * 96;
        let u = 256. + side as f32 * 24.;
        batches[INSPECTION_GLYPHS].quad(
            [left, y - 66., left + 24., y - 42.],
            [u, 0., u + 24., 24.],
            hud_color([shade, shade, shade, 255]),
        );
    }
    let corners = [
        [x - 40., y - 40.],
        [x + 40., y - 40.],
        [x + 40., y + 40.],
        [x - 40., y + 40.],
    ];
    for edge in 0..4 {
        inspection_line(
            &mut batches[INSPECTION_LINES],
            corners[edge],
            corners[(edge + 1) % 4],
            color,
        );
    }
    if !actor.scanned {
        return Ok(());
    }
    let joint = [x + 56. * direction, y - 16.];
    let end = [joint[0] + 96. * direction, joint[1]];
    for (from, to) in [([x + 40. * direction, y], joint), (joint, end)] {
        inspection_line(&mut batches[INSPECTION_LINES], from, to, color);
    }
    let text_x = joint[0].min(end[0]) - 8.;
    for (row, caption) in [
        format!("{:5}/{}", actor.hp, actor.equipment.max_hp),
        format!("{:5}/{}", actor.tp, actor.equipment.max_tp),
    ]
    .into_iter()
    .enumerate()
    {
        let text_y = joint[1] - 24. + row as f32 * 28.;
        batches[INSPECTION_GLYPHS].shadowed(
            font,
            &caption,
            [text_x, text_y],
            ([16., 18.], 12., 6.),
            (2., INSPECTION_SHADOW),
            INSPECTION_VITALS[row],
        )?;
    }
    Ok(())
}

fn scan_rect(scan: Scan, actor: &resonance_battle::ActorFrame, fraction: f32) -> [f32; 4] {
    let weak = actor.equipment.affinities.contains(&Affinity::Weak);
    let resist = actor
        .equipment
        .affinities
        .iter()
        .any(|a| matches!(a, Affinity::Resistant | Affinity::Absorb | Affinity::Immune));
    let rows = usize::from(weak) + usize::from(resist);
    let age = scan.age as f32 + fraction;
    let x = if age < SCAN_SLIDE as f32 {
        (640. - age * 12.).max(464.)
    } else {
        464. + (age - (SCAN_SLIDE + SCAN_HOLD) as f32).max(0.) * 12.
    };
    [
        x,
        376. - rows as f32 * 24.,
        SCAN_WIDTH,
        72. + rows as f32 * 24.,
    ]
}

impl Artwork {
    pub(super) fn advance_scan(&mut self, frame: &BattleFrame, elapsed: u32) {
        if frame.recognized_result.is_some() {
            self.scan = None;
            return;
        }
        if let Some(scan) = &mut self.scan {
            scan.age += elapsed;
            if scan.age >= SCAN_HOLD + SCAN_SLIDE * 2 {
                self.scan = None;
            }
        }
        for cue in &frame.cues {
            if let Cue::EnemyScanned { actor } = *cue {
                self.scan = Some(Scan {
                    target: actor,
                    age: 0,
                });
            }
        }
    }

    #[cfg(test)]
    pub(super) fn scan_batches(&mut self, frame: &BattleFrame) -> Result<[Batch; SCAN_LAYERS]> {
        self.draw_scan(HudInput::new(frame), self.scan, None)?;
        Ok(self.ui.scan.each_ref().map(|layer| layer.batch.clone()))
    }

    fn draw_scan(
        &mut self,
        input: HudInput,
        scan: Option<Scan>,
        inspection: Option<(ActorId, [f32; 3])>,
    ) -> Result<()> {
        layers::paint(&mut self.ui.scan, |batches| {
            // The callout and timed panel have disjoint layers, submitted in depth order.
            if let Some((target, anchor)) = inspection {
                draw_inspection(
                    input,
                    target,
                    anchor,
                    self.numbers.presentation_tick,
                    &self.art.font,
                    batches,
                )?;
            }
            let frame = input.frame;
            let Some(scan) = scan else {
                return Ok(());
            };
            let actor = frame
                .actors
                .get(scan.target.index())
                .context("scan target is not in battle frame")?;
            let name = &self
                .combat
                .enemies
                .iter()
                .find(|enemy| enemy.actor == scan.target)
                .context("scan enemy name was not prepared")?
                .name;
            let [x, y, _, _] = scan_rect(scan, actor, input.time.feedback);
            batches[1].caption(
                &self.font,
                name,
                [x + 4., y + 4.],
                ([16., 22.], text::Advance::Atlas(15, 24), 0.),
                [[128, 128, 128, 255]; 2],
            )?;
            for (row, caption) in [
                format!("{:5}/{}", actor.hp, actor.equipment.max_hp),
                format!("{:5}/{}", actor.tp, actor.equipment.max_tp),
            ]
            .iter()
            .enumerate()
            {
                batches[0].caption(
                    &self.art.font,
                    caption,
                    [x + 8., y + 30. + row as f32 * 24.],
                    ([14., 18.], 12., 0.),
                    self.art.feedback.scan_vitals[row],
                )?;
            }
            let mut top = y + 74.;
            for weak in [true, false] {
                let elements =
                    actor
                        .equipment
                        .affinities
                        .iter()
                        .enumerate()
                        .filter_map(|(i, affinity)| match affinity {
                            Affinity::Weak if weak => Some(i),
                            Affinity::Resistant | Affinity::Absorb | Affinity::Immune if !weak => {
                                Some(i)
                            }
                            _ => None,
                        });
                let count = elements.clone().count();
                if count == 0 {
                    continue;
                }
                let u = if weak { 214. } else { 238. };
                batches[11].tile([x + 4., top], [u, 136., 24., 24.], [1.; 4]);
                let advance = AFFINITY_ICON_ADVANCES[count - 1];
                for (column, element) in elements.enumerate() {
                    let left = x + 32. + (column as f32 * advance).floor();
                    let u = element as f32 * 24.;
                    batches[element + 2].tile([left, top], [u, 136., 24., 24.], [1.; 4]);
                }
                top += 24.;
            }
            Ok(())
        })
    }

    pub(super) fn render_scan(
        &mut self,
        input: HudInput,
        inspection: Option<(ActorId, [f32; 3])>,
        commands: &mut Commands,
    ) -> Result<()> {
        let HudInput {
            frame,
            command,
            time,
            ..
        } = input;
        let scan = if frame.recognized_result.is_some() || command.is_some() {
            None
        } else {
            self.scan
        };
        if let Some(scan) = scan {
            self.windows.render_battle_scan_panel(
                scan_rect(scan, &frame.actors[scan.target.index()], time.feedback),
                &self.settings,
                commands,
            )?;
        }
        self.draw_scan(input, scan, inspection)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::battle::fixtures::actor_id;
    use resonance_content::observe;
    use resonance_game::battle::command::{Frame, View};

    fn inspection_target(frame: &BattleFrame, command: Option<&Frame>) -> Option<ActorId> {
        HudInput {
            command,
            ..HudInput::new(frame)
        }
        .inspection_target()
    }

    #[test]
    fn inspection_tracks_manual_and_command_targets_and_dismisses() -> Result<()> {
        let owner = actor_id(0);
        let first = actor_id(1);
        let second = actor_id(2);
        let mut frame = fixtures::frame(1, 0);
        for actor in &mut frame.actors {
            actor.target = None;
        }
        frame.actors[0].target = Some(first);
        assert_eq!(inspection_target(&frame, None), None);
        frame.target_selector = Some(owner);
        assert_eq!(inspection_target(&frame, None), Some(first));
        frame.actors[0].target = Some(second);
        assert_eq!(inspection_target(&frame, None), Some(second));
        let mut command = fixtures::strip_state();
        command.view = View::Enemy {
            target: first,
            draft: resonance_game::battle::command::Draft {
                user: owner,
                item: 1,
            },
        };
        assert_eq!(inspection_target(&frame, Some(&command)), Some(first));
        command.view = fixtures::tech_target(owner);
        assert_eq!(inspection_target(&frame, Some(&command)), None);
        command.view = View::Strip;
        assert_eq!(inspection_target(&frame, Some(&command)), None);
        frame.target_selector = None;
        assert_eq!(inspection_target(&frame, None), None);
        frame.target_selector = Some(owner);
        frame.recognized_result = Some(resonance_battle::BattleResult::Victory);
        assert_eq!(inspection_target(&frame, None), None);
        Ok(())
    }

    #[test]
    #[ignore = "requires the battle font; CPU target inspection drawing only"]
    fn scanned_target_adds_floating_vitals_without_an_elemental_panel() -> Result<()> {
        let font = fixtures::battle_font()?;
        let target = actor_id(0);
        let mut frame = fixtures::frame(1, 0);
        let draw = |frame: &BattleFrame| -> Result<[Batch; SCAN_LAYERS]> {
            let mut batches: [HudLayer; SCAN_LAYERS] = default();
            draw_inspection(
                HudInput::new(frame),
                target,
                frame.actors[0].target_center(),
                0,
                &font,
                &mut batches,
            )?;
            Ok(batches.map(|l| l.batch))
        };
        let unscanned = draw(&frame)?;
        assert_eq!(unscanned[INSPECTION_GLYPHS].len(), 2, "two target chevrons");
        assert_eq!(unscanned[INSPECTION_LINES].len(), 4);
        frame.actors[target].scanned = true;
        let scanned = draw(&frame)?;
        observe!("scanning preserves the chevrons";
            scanned[INSPECTION_GLYPHS].len() > 2, "revealed HP and TP";
            scanned[INSPECTION_LINES].len() => 6;
            fixtures::blank(&scanned[..INSPECTION_LINES]);
            scanned[INSPECTION_GLYPHS].positions()[..8] => unscanned[INSPECTION_GLYPHS].positions();
        );
        frame.actors[0].hp -= 1;
        let damaged = draw(&frame)?;
        observe!("taking damage";
            damaged[INSPECTION_GLYPHS] != scanned[INSPECTION_GLYPHS], "vitals stay live";
            damaged[INSPECTION_LINES] == scanned[INSPECTION_LINES];
        );
        frame.actors[0].position[0] += 10.;
        assert!(
            draw(&frame)? != damaged,
            "callout follows the selected actor"
        );
        frame.actors[0].hp = 0;
        assert!(fixtures::blank(&draw(&frame)?));
        Ok(())
    }
}
