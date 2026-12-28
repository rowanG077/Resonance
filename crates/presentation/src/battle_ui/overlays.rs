//! Actor labels and screen feedback owned by presentation.
use super::{Art, Batch, BattleFrame, BitmapFont, text};
use anyhow::{Context, Result};
use bevy::math::Vec2;
use resonance_battle::{ActorId, conditions::ConditionLabel};
use resonance_content::battle_ui::Captions;
use std::collections::BTreeMap;

const HOLD_TICKS: u32 = 60;
const LABEL_FADE_STEP: u64 = 8;
const CONDITION_HOLD_TICKS: u32 = 45;
const COLLAPSE_TICKS: u64 = 12;

pub(super) fn project_anchor(
    (committed, rendered): (&BattleFrame, &BattleFrame),
    next: Option<(&BattleFrame, f32)>,
    origin: impl Fn(&BattleFrame) -> Option<[f32; 3]>,
) -> Result<Option<[f32; 2]>> {
    let camera = committed.camera.context("battle label has no camera")?;
    let project = |frame: &BattleFrame, point| {
        let (pose, lens) = frame
            .camera
            .map(|pose| (pose, frame.camera_fov_degrees))
            .unwrap_or((camera, committed.camera_fov_degrees));
        pose.project_point(point, lens).map(Vec2::from)
    };
    let position = origin(committed).context("battle label has no position")?;
    let Some(shown) = project(rendered, origin(rendered).unwrap_or(position)) else {
        return Ok(None);
    };
    let Some((next, fraction)) = next else {
        return Ok(Some(shown.trunc().to_array()));
    };
    let target_frame = if next
        .camera
        .is_some_and(|c| crate::battle::continuous_camera(camera, c))
    {
        next
    } else {
        committed
    };
    let target = origin(next)
        .filter(|&p| crate::battle::nearby(position, p))
        .unwrap_or(position);
    // At an eye-plane crossing only the rendered point decides visibility.
    let from = project(committed, position).unwrap_or(shown);
    let to = project(target_frame, target).unwrap_or(shown);
    Ok(Some(
        super::super::pixel_aligned_position(from, to, shown, fraction).to_array(),
    ))
}

#[derive(Clone, Copy, Debug)]
pub(super) enum LabelKind {
    Applied,
    OverLimit,
    GuardBreak,
    ExSkill,
    StatusDown,
    Custom,
    StatUp,
    EquipmentEffect,
    Revive,
    RevivalEffect,
}

pub(super) struct ActorLabel {
    pub position: [f32; 3],
    kind: LabelKind,
    lines: [String; 2],
    age: u64,
    duration: u32,
}

pub(super) fn condition(
    labels: &mut BTreeMap<ActorId, ActorLabel>,
    captions: &Captions,
    owner: ActorId,
    kind: ConditionLabel,
    position: [f32; 3],
) {
    if let ConditionLabel::StatUp(condition) = kind {
        use resonance_battle::conditions::Condition::*;
        let stat = match condition {
            AttackUp => &captions.attack_up,
            DefenseUp => &captions.defense_up,
            AccuracyUp => &captions.accuracy_up,
            MagicAttackUp => &captions.magic_attack_up,
            MagicDefenseUp => &captions.magic_defense_up,
            _ => return,
        };
        labels.insert(
            owner,
            ActorLabel::new(LabelKind::StatUp, position, stat.clone()),
        );
        return;
    }
    let mut custom = |lines: &[String; 2]| {
        request_custom(labels, owner, lines.clone(), position, CONDITION_HOLD_TICKS)
    };
    let kind = match kind {
        ConditionLabel::StatUp(_) => unreachable!(),
        ConditionLabel::Drain(resonance_battle::RecoveryKind::Hp) => {
            return custom(&captions.drain_hp);
        }
        ConditionLabel::Drain(resonance_battle::RecoveryKind::Tp) => {
            return custom(&captions.drain_tp);
        }
        ConditionLabel::RecoverDown => return custom(&captions.recover_down),
        ConditionLabel::StatusCancel => return custom(&captions.status_cancel),
        ConditionLabel::StatusUp => return custom(&captions.status_up),
        ConditionLabel::SpeedUp => return custom(&captions.speed_up),
        ConditionLabel::StatusSet => return custom(&captions.status_set),
        ConditionLabel::SummonAccuracyUp => return custom(&captions.summon_accuracy_up),
        ConditionLabel::SummonMagicUp => return custom(&captions.summon_magic_up),
        ConditionLabel::Applied => LabelKind::Applied,
        ConditionLabel::StatusDown => LabelKind::StatusDown,
        ConditionLabel::ExSkillEffect => LabelKind::ExSkill,
        ConditionLabel::EquipmentEffect => LabelKind::EquipmentEffect,
        ConditionLabel::Revive => LabelKind::Revive,
        ConditionLabel::RevivalEffect => LabelKind::RevivalEffect,
    };
    request_at(labels, captions, owner, kind, position)
}

pub(super) fn request_at(
    labels: &mut BTreeMap<ActorId, ActorLabel>,
    captions: &Captions,
    owner: ActorId,
    kind: LabelKind,
    position: [f32; 3],
) {
    let lines = match kind {
        LabelKind::OverLimit => &captions.over_limit,
        LabelKind::GuardBreak => &captions.guard_break,
        LabelKind::Applied => &captions.status_effect,
        LabelKind::ExSkill => &captions.ex_skill,
        LabelKind::StatusDown => &captions.status_down,
        LabelKind::EquipmentEffect => &captions.item_effect,
        LabelKind::Revive => &captions.magic_effect,
        LabelKind::RevivalEffect => &captions.revival_effect,
        LabelKind::Custom | LabelKind::StatUp => unreachable!("explicit label text required"),
    };
    labels.insert(owner, ActorLabel::new(kind, position, lines.clone()));
}

pub(super) fn request_custom(
    labels: &mut BTreeMap<ActorId, ActorLabel>,
    owner: ActorId,
    lines: [String; 2],
    position: [f32; 3],
    duration: u32,
) {
    if duration == 0 {
        labels.remove(&owner);
        return;
    }
    let mut label = ActorLabel::new(LabelKind::Custom, position, lines);
    label.duration = duration;
    labels.insert(owner, label);
}

impl ActorLabel {
    fn new(kind: LabelKind, position: [f32; 3], lines: [String; 2]) -> Self {
        Self {
            position,
            kind,
            lines,
            age: 0,
            duration: match kind {
                LabelKind::Custom => HOLD_TICKS,
                _ => CONDITION_HOLD_TICKS,
            },
        }
    }

    pub fn advance(&mut self, elapsed: u32) {
        self.age = self.age.saturating_add(u64::from(elapsed));
    }

    fn fade_age(&self, fraction: f32) -> f32 {
        self.age
            .checked_sub(u64::from(self.duration))
            .map_or(0., |ticks| ticks as f32 + fraction)
    }

    fn alpha(&self, fraction: f32) -> u8 {
        (255. - self.fade_age(fraction) * LABEL_FADE_STEP as f32).round() as u8
    }

    pub fn visible(&self) -> bool {
        self.alpha(0.) != 0
    }

    pub(super) fn runs_during_hold(
        &self,
        owner: ActorId,
        clock: resonance_battle::BattleClock,
    ) -> bool {
        use resonance_battle::BattleClock::{Rescue, TimedHold};
        matches!(clock, Rescue(actor) if actor == owner)
            || (matches!(clock, TimedHold | Rescue(_)) && matches!(self.kind, LabelKind::OverLimit))
    }

    fn text(&self) -> String {
        self.lines.join(" ")
    }

    pub fn draw(
        &self,
        art: &Art,
        fraction: f32,
        projected: [f32; 2],
        solid: &mut Batch,
        text_batch: &mut Batch,
    ) -> Result<()> {
        if !self.visible() {
            return Ok(());
        }
        let lines = &self.lines;
        const GLYPH: [f32; 2] = [18., 24.];
        const ADVANCE: f32 = 14.;
        const SKEW: f32 = 12.;
        const ALIGNMENT_CELL: f32 = 12.;
        const ROW_ADVANCE: f32 = 22.;
        const BASELINE_ABOVE_ANCHOR: f32 = 10.;
        const ECHO_TICKS: u64 = 8;
        const ECHO_STEP: f32 = 4.;
        const ECHO_START_ALPHA: u64 = 128;
        const STRIP_PADDING: [f32; 2] = [24., 8.];
        const STRIP_EXTRA_WIDTH: f32 = 40.;
        const STRIP_GROWTH: f32 = 4.;
        let columns = lines.each_ref().map(|line| line.chars().count());
        let alignment = [columns[0].div_ceil(2), columns[1].saturating_sub(1) / 2];
        let [x, y] = projected;
        let strip_width = (columns[0] as f32 * ALIGNMENT_CELL + STRIP_EXTRA_WIDTH)
            .max(columns[1] as f32 * ADVANCE + STRIP_PADDING[1]);
        let collapse = self.fade_age(fraction).min(COLLAPSE_TICKS as f32);
        let alpha = self.alpha(fraction);
        let height = GLYPH[1] * (1. - collapse / COLLAPSE_TICKS as f32);
        let skew = SKEW + GLYPH[1] - height;
        let mut colors = art.stat_colors;
        for color in &mut colors {
            color[3] = alpha;
        }
        for (row, line) in lines.iter().enumerate() {
            if line.is_empty() {
                continue;
            }
            let baseline = y - BASELINE_ABOVE_ANCHOR + row as f32 * ROW_ADVANCE;
            let top = baseline - height;
            let text_left = x - alignment[row] as f32 * ALIGNMENT_CELL;
            let left = text_left - STRIP_PADDING[row];
            let expansion = collapse * STRIP_GROWTH;
            let strip = if row == 0 {
                [left - expansion, left + strip_width]
            } else {
                [left, left + strip_width + expansion]
            };
            let mut backdrop = art.stat_backdrops[row];
            for (corner, color) in backdrop.iter_mut().enumerate() {
                color[3] = if corner < 2 {
                    0
                } else {
                    (u16::from(alpha) * 128 / 255) as u8
                };
            }
            super::party::slanted_quad(
                solid,
                [strip[0], baseline - height, strip[1], baseline],
                [0.5; 4],
                skew,
                backdrop,
            );
            text::italic(
                text_batch,
                &art.font,
                line,
                [text_left, baseline - height],
                [GLYPH[0], height],
                ADVANCE,
                skew,
                colors,
            )?;
            if self.age <= ECHO_TICKS {
                let age = self.age as f32 + fraction;
                let extra = (ECHO_TICKS as f32 - age).max(0.) * ECHO_STEP;
                let opacity = ((ECHO_START_ALPHA as f32 * (1. + age / ECHO_TICKS as f32)).min(255.)
                    * (ECHO_TICKS as f32 + 1. - age).min(1.)) as u16;
                let mut echo_colors = colors;
                for color in &mut echo_colors {
                    color[3] = (u16::from(color[3]) * opacity / 255) as u8;
                }
                text::italic(
                    text_batch,
                    &art.font,
                    line,
                    [text_left, top],
                    [GLYPH[0] + extra, GLYPH[1] + extra],
                    ADVANCE + extra,
                    (GLYPH[1] + extra) / 2.,
                    echo_colors,
                )?;
            }
        }
        Ok(())
    }
}

pub(super) struct TpWarning {
    remaining: u32,
}
impl TpWarning {
    fn new() -> Self {
        Self { remaining: 60 }
    }

    fn advance(&mut self, elapsed: u32) {
        self.remaining = self.remaining.saturating_sub(elapsed);
    }

    pub(super) fn draw(
        &self,
        font: &BitmapFont,
        tp: &str,
        [x, y]: [f32; 2],
        batch: &mut Batch,
    ) -> Result<()> {
        let color = if self.remaining & 4 == 0 {
            [128, 128, 128, 255]
        } else {
            [96, 96, 128, 255]
        };
        for (label, offset, size, skew) in [
            (tp, [-28., 0.], [16., 20.], 8.),
            ("XX", [2., 6.], [14., 14.], 6.),
        ] {
            text::italic(
                batch,
                font,
                label,
                [x + offset[0], y + offset[1]],
                size,
                14.,
                skew,
                [color; 2],
            )?;
        }
        Ok(())
    }
}

pub(super) fn advance_tp_warnings(
    warnings: &mut BTreeMap<ActorId, TpWarning>,
    frame: &resonance_battle::BattleFrame,
    elapsed: u32,
) -> Result<()> {
    use resonance_battle::{Cue, Rejection, Side};
    if frame.recognized_result.is_some()
        || frame
            .cues
            .iter()
            .any(|cue| matches!(cue, Cue::CombatRetired))
    {
        warnings.clear();
        return Ok(());
    }
    warnings.retain(|_, warning| {
        warning.advance(elapsed);
        warning.remaining != 0
    });
    for cue in &frame.cues {
        if let Cue::Rejected {
            actor,
            reason: Rejection::InsufficientTp,
        } = cue
        {
            let owner = frame
                .actors
                .get(actor.index())
                .ok_or_else(|| anyhow::anyhow!("unknown TP warning actor"))?;
            if owner.side == Side::Party {
                warnings.insert(*actor, TpWarning::new());
            }
        }
    }
    Ok(())
}

impl super::Artwork {
    pub(super) fn advance_labels(&mut self, clock: resonance_battle::BattleClock, elapsed: u32) {
        self.labels.retain(|owner, label| {
            label.advance(if label.runs_during_hold(*owner, clock) {
                1
            } else {
                elapsed
            });
            label.visible()
        });
    }

    pub(crate) fn overlays_diagnostic(&self) -> serde_json::Value {
        serde_json::json!({
            "actor_labels": self.labels.iter().map(|(actor, label)| serde_json::json!({
                "actor": actor.index(), "kind": format!("{:?}", label.kind), "position": label.position,
                "age": label.age, "duration": label.duration,
                "alpha": label.alpha(0.), "text": label.text(),
            })).collect::<Vec<_>>(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_follow_the_displayed_lens_and_hold_it_across_camera_cuts() -> Result<()> {
        use super::super::fixtures;
        let mut frame = fixtures::frame(fixtures::actor(Default::default()));
        let camera = frame.camera.as_mut().unwrap();
        camera.eye = [0., 0., 500.];
        camera.focus = [0.; 3];
        frame.camera_fov_degrees = Some(90.);
        let origin = |_: &BattleFrame| Some([51., 50., 0.]);
        let fixed = project_anchor((&frame, &frame), None, origin)?;
        assert_eq!(fixed, Some([344., 201.]));
        for z in [500., 600.] {
            let hidden = project_anchor((&frame, &frame), None, |_| Some([0., 0., z]))?;
            assert_eq!(hidden, None);
        }

        let mut next = frame.clone();
        next.camera_fov_degrees = Some(60.);
        let mut shown = frame.clone();
        shown.camera_fov_degrees = Some(75.);
        let middle = project_anchor((&frame, &shown), Some((&next, 0.5)), origin)?;
        assert!((middle.unwrap()[0] - 351.463).abs() < 0.001);
        let end = project_anchor((&frame, &next), Some((&next, 1.)), origin)?;
        assert_eq!(end, Some([362., 185.]));

        next.camera.as_mut().unwrap().eye[2] += 300.;
        let cut = project_anchor((&frame, &frame), Some((&next, 1.)), origin)?;
        assert_eq!(cut, fixed);
        Ok(())
    }

    #[test]
    fn tp_warnings_filter_refresh_pause_and_expire_independently() -> Result<()> {
        use super::super::fixtures;
        use resonance_battle::{Cue, Rejection, Side};
        let mut warnings = BTreeMap::new();
        let actor = ActorId::from_index(0)?;
        let ally = ActorId::from_index(1)?;
        let enemy = ActorId::from_index(2)?;
        let mut frame = fixtures::frame(fixtures::actor(Default::default()));
        frame.actors.push(frame.actors[0].clone());
        frame.actors.push(frame.actors[0].clone());
        frame.actors[2].side = Side::Enemy;
        frame.cues.push(Cue::Rejected {
            actor,
            reason: Rejection::Busy,
        });
        frame.cues.push(Cue::Rejected {
            actor: enemy,
            reason: Rejection::InsufficientTp,
        });
        advance_tp_warnings(&mut warnings, &frame, 1)?;
        assert!(warnings.is_empty());
        frame.cues = [actor, ally]
            .map(|actor| Cue::Rejected {
                actor,
                reason: Rejection::InsufficientTp,
            })
            .into();
        advance_tp_warnings(&mut warnings, &frame, 1)?;
        assert_eq!(warnings.len(), 2);
        assert_eq!(warnings[&actor].remaining, 60);
        frame.cues.truncate(1);
        advance_tp_warnings(&mut warnings, &frame, 59)?;
        assert_eq!(warnings[&actor].remaining, 60);
        assert_eq!(warnings[&ally].remaining, 1);
        frame.cues.clear();
        advance_tp_warnings(&mut warnings, &frame, 0)?;
        assert_eq!(warnings[&actor].remaining, 60);
        assert_eq!(warnings[&ally].remaining, 1);
        advance_tp_warnings(&mut warnings, &frame, 1)?;
        assert!(!warnings.contains_key(&ally));
        Ok(())
    }

    #[test]
    fn battle_end_clears_tp_warnings_even_with_a_rejection() -> Result<()> {
        use super::super::fixtures;
        use resonance_battle::{BattleResult, Cue, Rejection};
        let actor = ActorId::from_index(0)?;
        for retired in [false, true] {
            let mut warnings = BTreeMap::from([(actor, TpWarning::new())]);
            let mut frame = fixtures::frame(fixtures::actor(Default::default()));
            frame.cues.push(Cue::Rejected {
                actor,
                reason: Rejection::InsufficientTp,
            });
            if retired {
                frame.cues.push(Cue::CombatRetired);
            } else {
                frame.recognized_result = Some(BattleResult::Victory);
            }
            advance_tp_warnings(&mut warnings, &frame, 0)?;
            assert!(warnings.is_empty());
        }
        Ok(())
    }

    #[test]
    fn tp_warning_draws_fixed_cells_and_blinks() -> Result<()> {
        use super::super::fixtures;
        let font = BitmapFont {
            texture: String::new(),
            width: 32,
            height: 32,
            line_height: 20,
            glyphs: ['T', 'P', 'X']
                .map(|ch| {
                    (
                        ch,
                        resonance_content::font::Glyph {
                            rect: [0, 0, 10, 20],
                            advance: 10,
                        },
                    )
                })
                .into(),
        };
        let mut frame = fixtures::frame(fixtures::actor(Default::default()));
        let camera = frame.camera.as_mut().unwrap();
        camera.eye = [0., 0., 500.];
        camera.focus = [0.; 3];
        let pixel = 500. * (resonance_battle::VERTICAL_FOV_DEGREES.to_radians() / 2.).tan() / 240.;
        frame.actors[0].position = [0.25 * pixel, 0., 0.];
        let origin = |frame: &BattleFrame| Some(frame.actors[0].condition_label_origin());
        let fixed = project_anchor((&frame, &frame), None, origin)?.unwrap();
        let mut next = frame.clone();
        next.actors[0].position[0] += pixel;
        let mut shown = frame.clone();
        shown.actors[0].position[0] += pixel / 2.;
        let midpoint = project_anchor((&frame, &shown), Some((&next, 0.5)), origin)?.unwrap();
        assert_eq!((fixed[0], midpoint[0]), (320., 320.5));
        let mut warning = TpWarning::new();
        let mut batch = Batch::default();
        warning.draw(&font, "TP", midpoint, &mut batch)?;
        assert_eq!(batch.positions.len(), 16);
        assert_eq!(batch.positions[0][0] + 320., midpoint[0] - 20.);
        assert_eq!(batch.positions[8][0] + 320., midpoint[0] + 8.);
        let initial_colors = batch.colors.clone();
        warning.advance(4);
        let mut batch = Batch::default();
        warning.draw(&font, "TP", fixed, &mut batch)?;
        assert_ne!(batch.colors, initial_colors);
        warning.advance(4);
        let mut batch = Batch::default();
        warning.draw(&font, "TP", fixed, &mut batch)?;
        assert_eq!(batch.colors, initial_colors);
        Ok(())
    }

    #[test]
    fn labels_replace_cancel_and_expire() {
        let mut labels = BTreeMap::new();
        let owner = ActorId::from_index(2).unwrap();
        let captions = Captions::default();
        condition(
            &mut labels,
            &captions,
            owner,
            ConditionLabel::Applied,
            [1., 2., 3.],
        );
        labels.get_mut(&owner).unwrap().advance(0);
        assert!(labels[&owner].visible());
        request_at(
            &mut labels,
            &captions,
            owner,
            LabelKind::OverLimit,
            [4., 5., 6.],
        );
        assert_eq!(labels.len(), 1);
        assert_eq!(labels[&owner].position, [4., 5., 6.]);
        assert_eq!(labels[&owner].text(), "OVER LIMIT");
        labels.get_mut(&owner).unwrap().advance(HOLD_TICKS);
        assert!(labels[&owner].visible());
        labels.get_mut(&owner).unwrap().advance(HOLD_TICKS);
        assert!(!labels[&owner].visible());
        request_custom(
            &mut labels,
            owner,
            ["CUSTOM".into(), "LABEL".into()],
            [0.; 3],
            10,
        );
        assert_eq!(labels[&owner].text(), "CUSTOM LABEL");
        assert_eq!(labels[&owner].lines, ["CUSTOM", "LABEL"]);
        request_custom(&mut labels, owner, Default::default(), [0.; 3], 0);
        assert!(labels.is_empty());
    }
}
