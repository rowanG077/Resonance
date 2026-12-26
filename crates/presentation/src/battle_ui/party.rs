//! Compact party portraits, slanted vitals, and matching gauges.
use super::*;
use resonance_battle::conditions::{Condition, ConditionSet, POISON};

pub(super) const TOP: f32 = 388.;
const CARD_SPACING: f32 = 112.;
const BAR_SIZE: [f32; 2] = [56., 8.];
const NUMBER_SIZE: [f32; 2] = [16., 24.];
const NUMBER_ADVANCE: f32 = 13.;
pub(super) const PORTRAIT_SIZE: f32 = 64.;
const HP_WARNING: [[u8; 4]; 2] = [[128, 96, 96, 255], [128, 80, 80, 255]];
const HP_CRITICAL: [[u8; 4]; 2] = [[128, 80, 80, 255], [128, 48, 48, 255]];
const HP_POISON: [[u8; 4]; 2] = [[64, 128, 64, 255], [32, 96, 32, 255]];
const VITAL_PATTERN_ORIGIN: [f32; 2] = [448., 0.];
const VITAL_PATTERN_SIZE: u64 = 32;

// Order of the party status palettes in the artwork descriptor.
#[derive(Clone, Copy)]
#[repr(usize)]
pub(super) enum StatusIcon {
    Attack,
    Defense,
    UpArrow,
    MagicAttack,
    PhysicalBarrier,
    MagicalBarrier,
    Accuracy,
    Item,
    HolySong,
    DownArrow,
}

fn status_badges(batches: &mut [Batch], active: ConditionSet, [x, y]: [f32; 2], tick: u64) {
    use Condition::*;
    use StatusIcon as Icon;
    const SIZE: f32 = 24.;
    const SPACING: f32 = 22.;
    const ARROW_ALPHA: f32 = 208. / 255.;
    let badges = [
        (AttackUp, Some(AttackDown), Icon::Attack, [288., 136.]),
        (DefenseUp, Some(DefenseDown), Icon::Defense, [352., 56.]),
        (AccuracyUp, Some(AccuracyDown), Icon::Accuracy, [0., 72.]),
        (
            MagicAttackUp,
            Some(MagicAttackDown),
            Icon::MagicAttack,
            [328., 80.],
        ),
        (HolySong, None, Icon::HolySong, [352., 80.]),
        (Curse, None, Icon::Accuracy, [0., 72.]),
        (ReduceItemEffect, None, Icon::Item, [32., 72.]),
        (PhysicalBarrier, None, Icon::PhysicalBarrier, [256., 56.]),
        (MagicalBarrier, None, Icon::MagicalBarrier, [280., 56.]),
    ];
    let visible = badges.into_iter().filter(|(up, down, _, _)| {
        active.contains(*up) || down.is_some_and(|down| active.contains(down))
    });
    let count = visible.clone().count();
    let two_rows = count >= 6;
    let columns = if two_rows { count / 2 } else { count };
    let phase = (tick / 16 % 2) as f32;
    for (index, (up, down, icon, [u, v])) in visible.enumerate() {
        let lower_row = two_rows && index >= columns;
        let column = if lower_row { index - columns } else { index };
        let left = x + column as f32 * SPACING;
        let top = y - if two_rows && !lower_row { SIZE } else { 0. };
        let rect = [left, top, left + SIZE, top + SIZE];
        batches[icon as usize].quad(rect, [u, v, u + SIZE, v + SIZE], [1.; 4]);
        if up == Curse && phase != 0. {
            batches[icon as usize].quad(rect, [256., 80., 280., 104.], [1., 1., 1., ARROW_ALPHA]);
        }
        let arrow = if down.is_some() {
            Some(if active.contains(up) {
                Icon::UpArrow
            } else {
                Icon::DownArrow
            })
        } else {
            (up == ReduceItemEffect).then_some(Icon::DownArrow)
        };
        if let Some(arrow) = arrow {
            let u = if matches!(arrow, Icon::UpArrow) {
                304.
            } else {
                328.
            };
            let left = left + 4.;
            let top = top + 2. - phase * 2.;
            batches[arrow as usize].quad(
                [left, top, left + SIZE, top + SIZE],
                [u, 56., u + SIZE, 80.],
                [1., 1., 1., ARROW_ALPHA],
            );
        }
    }
}

fn left(slot: usize) -> f32 {
    12. + slot as f32 * CARD_SPACING
}

/// Match the Strategy rows, which follow party rotation and omit absent actors.
pub(super) fn formation_number(
    batch: &mut Batch,
    font: &BitmapFont,
    frame: &BattleFrame,
    slot: usize,
    [x, y]: [f32; 2],
    tint: [f32; 4],
) -> Result<()> {
    let row = frame
        .actors
        .iter()
        .filter(|actor| {
            actor.side == Side::Party
                && actor.availability != resonance_battle::ActorAvailability::Absent
                && actor.control_slot.index() < slot
        })
        .count();
    let glyph = font
        .glyphs
        .get(&['1', '2', '3', '4'][row])
        .context("missing formation number")?;
    let [u, v, w, h] = glyph.rect.map(|n| n as f32);
    let uv = [u, v, u + w, v + h];
    batch.quad([x + 2., y + 2., x + 22., y + 26.], uv, [0., 0., 0., 0.5]);
    batch.quad([x, y, x + 20., y + 24.], uv, tint);
    Ok(())
}

#[cfg(test)]
pub(super) fn card_rect(slot: usize) -> [f32; 4] {
    let x = left(slot);
    [x, TOP + 8., x + CARD_SPACING, TOP + 72.]
}

fn vital_position(slot: usize, row: usize) -> [f32; 2] {
    [left(slot) + 50., TOP + 16. + row as f32 * 28.]
}

pub(super) fn recovery_position(slot: usize, row: usize) -> [f32; 2] {
    [104. + slot as f32 * 110., TOP + 8. + row as f32 * 24.]
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Portrait {
    pub row: u8,
    pub color: [f32; 4],
    pub offset_y: f32,
}

pub(super) fn portrait(
    actor: &resonance_battle::ActorFrame,
    showing_results: bool,
    tick: u64,
    future: Option<(&resonance_battle::ActorFrame, f32)>,
) -> Portrait {
    let activity = if actor.cast_releasing && actor.hp > 0 && actor.available() {
        Activity::Action
    } else {
        actor.activity
    };
    let conditions = actor.conditions.effective();
    let tint = if conditions.intersects(POISON) {
        [64, 128, 64]
    } else if conditions.contains(Condition::Weak) {
        [128, 80, 80]
    } else {
        [128; 3]
    };
    let pulse = |tick| {
        let angle = ((tick % 360_u64) * 32 % 360) as f32;
        (160. + 32. * angle.to_radians().sin()) as u16
    };
    let brightness = match activity {
        Activity::Casting { held: false } => pulse(tick),
        Activity::Casting { held: true } => 128 + (tick / 2 % 2) as u16 * 64,
        _ if actor.hp <= 0 || !actor.available() => 96,
        _ => 128,
    };
    let shade = |brightness| tint.map(|channel| f32::from(channel * brightness / 128) / 128.);
    let mut color = shade(brightness);
    if let Some((next, fraction)) = future
        && matches!(activity, Activity::Casting { held: false })
        && next.activity == activity
        && !next.cast_releasing
    {
        let next = shade(pulse(tick.wrapping_add(1)));
        color = std::array::from_fn(|i| color[i].lerp(next[i], fraction));
    }
    let shake = actor.reaction.hit_shake_remaining();
    Portrait {
        row: if actor.neutral_portrait {
            0
        } else if actor.hp > 0 && actor.available() && showing_results {
            3
        } else {
            match activity {
                Activity::Action => 1,
                Activity::Recovering if actor.normal_landing_attack => 1,
                Activity::Hurt if actor.paralysis_recoil => 0,
                Activity::Hurt | Activity::Defeated => 2,
                _ => 0,
            }
        },
        color: [color[0], color[1], color[2], 1.],
        offset_y: portrait_shake(
            shake,
            future.map(|(a, t)| (a.reaction.hit_shake_remaining(), t)),
        ),
    }
}

fn portrait_shake(shake: u8, future: Option<(u8, f32)>) -> f32 {
    let offset = |ticks: u8| -f32::from(ticks * (ticks % 2));
    let current = offset(shake);
    match future {
        Some((next, fraction)) if shake.checked_sub(1) == Some(next) => {
            current.lerp(offset(next), fraction)
        }
        _ => current,
    }
}

fn hp_colors(actor: &resonance_battle::ActorFrame, normal: [[u8; 4]; 2]) -> [[u8; 4]; 2] {
    let conditions = actor.conditions.effective();
    if actor.hp <= 0 || conditions.contains(Condition::Weak) {
        HP_CRITICAL
    } else if conditions.intersects(POISON) {
        HP_POISON
    } else if actor.hp <= actor.equipment.max_hp / 4 {
        HP_WARNING
    } else {
        normal
    }
}

/// Four corners use the same order as the authored color data: TL, TR, BL, BR.
pub(super) fn slanted_quad(
    batch: &mut Batch,
    rect: [f32; 4],
    uv: [f32; 4],
    skew: f32,
    colors: [[u8; 4]; 4],
) {
    let start = batch.positions.len();
    batch.quad(rect, uv, [1.; 4]);
    batch.positions[start][0] += skew;
    batch.positions[start + 1][0] += skew;
    for (vertex, color) in [0, 1, 3, 2].into_iter().zip(colors) {
        batch.colors[start + vertex] = hud_color(color);
    }
}

/// A colored strip with separately feathered edges and optional slant.
pub(super) fn backdrop(
    batch: &mut Batch,
    [left, top, right, bottom]: [f32; 4],
    colors: [[u8; 4]; 4],
    edge: f32,
    skew: f32,
) {
    let clear = colors.map(|[r, g, b, _]| [r, g, b, 0]);
    for (rect, colors) in [
        ([left, top, right, bottom], colors),
        (
            [left + skew, top - edge, right + skew, top],
            [clear[0], clear[1], colors[0], colors[1]],
        ),
        (
            [left - skew, bottom, right - skew, bottom + edge],
            [colors[2], colors[3], clear[2], clear[3]],
        ),
        (
            [left - edge, top, left, bottom],
            [clear[0], colors[0], clear[2], colors[2]],
        ),
        (
            [right, top, right + edge, bottom],
            [colors[1], clear[1], colors[3], clear[3]],
        ),
    ] {
        slanted_quad(batch, rect, [0.5; 4], skew, colors);
    }
}

fn gauge_width(percent: i16) -> f32 {
    f32::from(percent.clamp(0, 100) * BAR_SIZE[0] as i16 / 100)
}

fn bar(
    batch: &mut Batch,
    [x, y]: [f32; 2],
    current: i16,
    trail_width: f32,
    row: usize,
    colors: &resonance_content::battle_ui::MeterColors,
) {
    let rect = |width| [x, y, x + width, y + BAR_SIZE[1]];
    let [left, top, right, bottom] = rect(BAR_SIZE[0]);
    slanted_quad(
        batch,
        [left + 1., top + 4., right + 1., bottom + 4.],
        [0.5; 4],
        8.,
        [colors.shadow; 4],
    );
    let current = gauge_width(current);
    if current > 0. {
        slanted_quad(batch, rect(current), [0.5; 4], 8., colors.bars[row]);
    }
    if trail_width > current {
        slanted_quad(
            batch,
            [x + current, y, x + trail_width, y + BAR_SIZE[1]],
            [0.5; 4],
            8.,
            [colors.trail; 4],
        );
    }
}

fn vital(
    (batch, patterned): (&mut Batch, &mut Batch),
    font: &BitmapFont,
    value: i32,
    [x, y]: [f32; 2],
    colors: [[u8; 4]; 2],
    shadow: [u8; 4],
    pattern_offset: Option<f32>,
) -> Result<()> {
    let text = format!("{:4}", value.clamp(0, 9999));
    for (offset, gradient) in [
        (1., [shadow; 4]),
        (0., [colors[0], colors[0], colors[1], colors[1]]),
    ] {
        let target = if offset == 0. && pattern_offset.is_some() {
            &mut *patterned
        } else {
            &mut *batch
        };
        for (column, ch) in text.chars().enumerate().filter(|(_, ch)| *ch != ' ') {
            let glyph = font.glyphs.get(&ch).context("missing battle numeral")?;
            let [u, v, w, h] = glyph.rect.map(|v| v as f32);
            let left = x + column as f32 * NUMBER_ADVANCE + offset;
            let top = y + offset;
            slanted_quad(
                target,
                [left, top, left + NUMBER_SIZE[0], top + NUMBER_SIZE[1]],
                [u, v, u + w, v + h],
                10.,
                gradient,
            );
            if offset == 0.
                && let Some(offset) = pattern_offset
            {
                let [u, v] = VITAL_PATTERN_ORIGIN;
                let u = u + offset;
                let size = VITAL_PATTERN_SIZE as f32;
                target.pattern_uv.extend([
                    [u, v],
                    [u + size, v],
                    [u + size, v + size],
                    [u, v + size],
                ]);
            }
        }
    }
    Ok(())
}

fn reserve_label(batch: &mut Batch, art: &Art, x: f32, phase: f32) -> Result<()> {
    let alpha = (160. + 80. * (phase * 6.).to_radians().sin()) as u8;
    for (offset, colors) in [
        (2., [[0, 0, 0, alpha / 2]; 2]),
        (0., [[112, 112, 48, alpha], [96, 96, 128, alpha]]),
    ] {
        text::italic(
            batch,
            &art.font,
            &art.captions.reserve,
            [x - 4. + offset, TOP + 34. + offset],
            [13., 16.],
            10.,
            8.,
            colors,
        )?;
    }
    Ok(())
}

fn cast_target_label(
    batch: &mut Batch,
    art: &Art,
    x: f32,
    caster: usize,
    eligible: bool,
    tick: f32,
) -> Result<()> {
    let white = [128, 128, 128, 255];
    let target_color = if eligible {
        [64, 64, 128, 255]
    } else {
        [128, 64, 64, 255]
    };
    let alpha = (160. + 80. * ((tick + caster as f32 * 15.) * 6.).to_radians().sin()) as u8;
    let mut player_color = CONTROLLER_COLORS[caster];
    player_color[3] = alpha;
    let player = art
        .commands
        .player_format
        .replace("%d", &(caster + 1).to_string());
    for (label, left, colors) in [
        (&art.captions.target, x + 28., [target_color, white]),
        (&player, x, [player_color, [128, 128, 128, alpha]]),
    ] {
        let scale = text::fit_columns(label, 7);
        for (offset, colors) in [(2., [[0, 0, 0, colors[0][3] / 2]; 2]), (0., colors)] {
            text::italic(
                batch,
                &art.font,
                label,
                [left + offset, TOP + offset],
                [14. * scale, 16.],
                11. * scale,
                6.,
                colors,
            )?;
        }
    }
    Ok(())
}

impl Artwork {
    pub(super) fn render_party(
        &mut self,
        frame: &BattleFrame,
        party: PartyHudInput<'_>,
        time: HudTime,
        commands: &mut Commands,
    ) -> Result<()> {
        let actors: Vec<_> = frame
            .actors
            .iter()
            .enumerate()
            .filter(|(_, actor)| actor.side == Side::Party)
            .collect();
        ensure!(
            actors.len() <= 4
                && actors.len() == party.characters.len()
                && actors.len() == party.queued_techniques.len()
                && actors.len() == party.names.len(),
            "battle HUD party differs from frame"
        );
        let mut portraits: [Batch; 9] = std::array::from_fn(|_| Batch::default());
        let mut petrified_portraits: [Batch; 9] = std::array::from_fn(|_| Batch::default());
        let mut stat_icons = self.art.stat_icons.each_ref().map(|_| Batch::default());
        let mut rhythm_prompt = Batch::default();
        let mut gauges = Batch::default();
        let mut digits = Batch::default();
        let mut patterned_digits = Batch::default();
        let mut reserved_commands = Batch::default();
        let mut cast_targets = Vec::new();
        for (((id, actor), character), &queued) in actors
            .into_iter()
            .zip(party.characters)
            .zip(party.queued_techniques)
        {
            if actor.availability == resonance_battle::ActorAvailability::Absent {
                continue;
            }
            let slot = actor.control_slot.index();
            let x = left(slot);
            let portrait = self.party_portrait(
                frame,
                id,
                time.next
                    .and_then(|n| n.frame.actors.get(id))
                    .map(|a| (a, time.visit)),
            );
            let role = self.character_role(character)?;
            if let Some(character) = role.map(|role| role.index())
                && self.art.portraits[character].is_some()
            {
                let source_top = f32::from(portrait.row) * 64.;
                let top = TOP + 8. + portrait.offset_y;
                let portraits = if actor.conditions.effective().contains(Condition::Petrified) {
                    &mut petrified_portraits
                } else {
                    &mut portraits
                };
                portraits[character].quad(
                    [x, top, x + PORTRAIT_SIZE, top + PORTRAIT_SIZE],
                    [1., source_top + 1., 63., source_top + 63.],
                    portrait.color,
                );
            } else if role.is_none() {
                formation_number(
                    &mut digits,
                    &self.art.font,
                    frame,
                    slot,
                    [x + 14., TOP + 22. + portrait.offset_y],
                    portrait.color,
                )?;
            }
            status_badges(
                &mut stat_icons,
                actor.conditions.effective(),
                [x, TOP - 6. + portrait.offset_y],
                self.numbers.presentation_tick,
            );
            if actor.equipment.casting.rhythm
                && actor.control != resonance_battle::Control::Auto
                && matches!(actor.activity, Activity::Casting { held: false })
                && !actor.cast_releasing
            {
                let top = TOP + 48.;
                let [u, v, w, h] = crate::input_icons::action_rect_state(
                    self.windows.input_atlas(),
                    &self.settings.keymap,
                    resonance_content::input::StandardAction::Confirm,
                    !(self.numbers.presentation_tick / 8).is_multiple_of(2),
                    self.windows.prompt_device(),
                )
                .map(|v| v as f32);
                rhythm_prompt.quad([x, top, x + 32., top + 32.], [u, v, u + w, v + h], [1.; 4]);
            }
            if actor.control_label_ticks != 0 {
                let name = match actor.control {
                    resonance_battle::Control::Manual => &self.art.captions.manual,
                    resonance_battle::Control::SemiAuto => &self.art.captions.semi_auto,
                    resonance_battle::Control::Auto => &self.art.captions.auto,
                    resonance_battle::Control::Enemy => anyhow::bail!("invalid party control mode"),
                };
                let scale = text::fit_columns(name, 8);
                for (offset, colors) in [
                    (2., [self.art.commands.shadow_color; 2]),
                    (0., [[64, 128, 64, 255], [128, 128, 128, 255]]),
                ] {
                    text::italic(
                        &mut reserved_commands,
                        &self.art.font,
                        name,
                        [x + 28. + offset, TOP - 1. + offset],
                        [16. * scale, 16.],
                        12. * scale,
                        4.,
                        colors,
                    )?;
                }
            }
            let tick = self.numbers.presentation_tick;
            if let Some(cursor) = actor.cast_target {
                cast_targets.push((slot, cursor));
            }
            if queued {
                reserve_label(
                    &mut reserved_commands,
                    &self.art,
                    x,
                    (tick % 60) as f32 + time.visit,
                )?;
            }
            let numbers = self.numbers.actors.get(id);
            let values = numbers
                .and_then(|numbers| numbers.vitals)
                .unwrap_or([actor.hp, i32::from(actor.tp)]);
            for (row, (value, current)) in values
                .into_iter()
                .zip([actor.hp_percent(), actor.tp_percent()])
                .enumerate()
            {
                let trail = numbers.map_or(current, |numbers| numbers.trails[row]);
                let next_target = time
                    .next
                    .and_then(|next| next.frame.actors.get(id))
                    .map_or(actor.gauge_trail_targets[row], |a| {
                        a.gauge_trail_targets[row]
                    });
                // A refill is published on commit. Only the existing trailing edge decays.
                let next_trail = (trail - 1).max(next_target).min(trail);
                let trail_width = gauge_width(trail).lerp(gauge_width(next_trail), time.feedback);
                let position = vital_position(slot, row);
                bar(
                    &mut gauges,
                    [x + 48., position[1] + 18.],
                    current,
                    trail_width,
                    row,
                    &self.art.meters,
                );
                vital(
                    (&mut digits, &mut patterned_digits),
                    &self.art.font,
                    value,
                    position,
                    if row == 0 {
                        hp_colors(actor, self.art.meters.numbers[0])
                    } else {
                        self.art.meters.numbers[1]
                    },
                    self.art.meters.shadow,
                    (row == 0
                        && (actor.conditions.effective().intersects(POISON)
                            || actor.conditions.effective().contains(Condition::Weak)))
                    .then_some(
                        (tick / 2 % VITAL_PATTERN_SIZE) as f32 + (tick % 2) as f32 * time.visit,
                    ),
                )?;
            }
        }
        // Players can mark the same portrait. Draw their labels in controller order
        // above the recipient's control-mode label, including after a party reorder.
        cast_targets.sort_by_key(|&(slot, _)| slot);
        for (slot, cursor) in cast_targets {
            let recipient = &frame.actors[cursor.actor.index()];
            cast_target_label(
                &mut reserved_commands,
                &self.art,
                left(recipient.control_slot.index()),
                slot,
                cursor.eligible,
                (self.numbers.presentation_tick % 60) as f32 + time.visit,
            )?;
        }
        for (layer, batch) in self.ui.portraits.iter_mut().zip(portraits) {
            layer.upload(batch, commands)?;
        }
        for (layer, batch) in self
            .ui
            .petrified_portraits
            .iter_mut()
            .zip(petrified_portraits)
        {
            layer.upload(batch, commands)?;
        }
        for (layer, batch) in self.ui.stat_icons.iter_mut().zip(stat_icons) {
            layer.upload(batch, commands)?;
        }
        self.ui.rhythm_prompt.upload(rhythm_prompt, commands)?;
        self.ui.gauges.upload(gauges, commands)?;
        self.ui
            .patterned_vitals
            .upload(patterned_digits, commands)?;
        self.ui.font.upload(digits, commands)?;
        // Command labels cover both ordinary and patterned vitals.
        self.ui
            .reserved_commands
            .upload(reserved_commands, commands)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portraits_follow_actions_and_outcomes() {
        let fixed = |actor: &resonance_battle::ActorFrame, result, tick| {
            portrait(actor, result, tick, None)
        };
        let mut actor = fixtures::actor(Default::default());
        actor.activity = Activity::Casting { held: false };
        assert_eq!(fixed(&actor, false, 0).row, 0);
        assert_eq!(fixed(&actor, false, 0).color, [1.25, 1.25, 1.25, 1.]);
        assert!(fixed(&actor, false, 3).color[0] > 1.4);
        let pulsing = portrait(&actor, false, 0, Some((&actor, 0.5)));
        assert_eq!(pulsing.color[0], (160. + 176.) / 256.);
        assert_eq!(portrait_shake(3, Some((2, 0.5))), -1.5);
        assert_eq!(portrait_shake(3, Some((3, 0.5))), -3.);
        assert_eq!(portrait_shake(3, Some((10, 0.5))), -3.);
        actor.activity = Activity::Casting { held: true };
        assert_eq!(
            portrait(&actor, false, 1, Some((&actor, 0.5))).color,
            [1.; 4]
        );
        assert_eq!(fixed(&actor, false, 2).color, [1.5, 1.5, 1.5, 1.]);
        actor.cast_releasing = true;
        assert_eq!(fixed(&actor, false, 2).row, 1);
        assert_eq!(fixed(&actor, false, 2).color, [1.; 4]);
        actor.hp = 0;
        assert_eq!(fixed(&actor, false, 2).row, 0);
        actor.hp = actor.equipment.max_hp;
        actor.cast_releasing = false;
        actor.activity = Activity::Action;
        assert_eq!(fixed(&actor, false, 0).row, 1);
        assert_eq!(fixed(&actor, true, 0).row, 3);
        actor.neutral_portrait = true;
        assert_eq!(fixed(&actor, false, 0).row, 0);
        assert_eq!(fixed(&actor, true, 0).row, 0);
        actor.activity = Activity::Hurt;
        assert_eq!(fixed(&actor, false, 0).row, 0);
        actor.neutral_portrait = false;
        actor.activity = Activity::Recovering;
        actor.normal_landing_attack = true;
        assert_eq!(fixed(&actor, false, 0).row, 1);
        actor.normal_landing_attack = false;
        assert_eq!(fixed(&actor, false, 0).row, 0);
        actor.activity = Activity::Hurt;
        actor.paralysis_recoil = true;
        assert_eq!(fixed(&actor, false, 0).row, 0);
        actor.paralysis_recoil = false;
        assert_eq!(fixed(&actor, false, 0).row, 2);
        actor.activity = Activity::Idle;
        actor.hp = 0;
        assert_eq!(fixed(&actor, true, 0).row, 0);
        assert_eq!(fixed(&actor, false, 0).color, [0.75, 0.75, 0.75, 1.]);
        actor.activity = Activity::Defeated;
        assert_eq!(fixed(&actor, false, 0).row, 2);
        let defeated = fixed(&actor, false, 0);
        actor.neutral_portrait = true;
        assert_eq!(fixed(&actor, false, 0), Portrait { row: 0, ..defeated });
        actor.neutral_portrait = false;
        let normal = [[128; 4]; 2];
        assert_eq!(hp_colors(&actor, normal), HP_CRITICAL);
        actor.hp = actor.equipment.max_hp / 4;
        assert_eq!(hp_colors(&actor, normal), HP_WARNING);
        actor.hp += 1;
        assert_eq!(hp_colors(&actor, normal), normal);
        actor.conditions =
            resonance_battle::conditions::Conditions::new(resonance_battle::conditions::Layers {
                base: POISON,
                ..Default::default()
            });
        actor.activity = Activity::Idle;
        assert_eq!(hp_colors(&actor, normal), HP_POISON);
        assert_eq!(fixed(&actor, false, 0).color, [0.5, 1., 0.5, 1.]);
        actor.conditions =
            resonance_battle::conditions::Conditions::new(resonance_battle::conditions::Layers {
                base: Condition::Weak.into(),
                ..Default::default()
            });
        assert_eq!(hp_colors(&actor, normal), HP_CRITICAL);
        assert_eq!(fixed(&actor, false, 0).color, [1., 0.625, 0.625, 1.]);
    }

    #[test]
    #[ignore = "requires current battle artwork; CPU character-switch HUD regression"]
    fn portraits_and_recovery_follow_rotated_slots() -> Result<()> {
        let (mut artwork, _, _app) = test_artwork()?;
        let mut world = World::new();
        let mut queue = bevy::ecs::world::CommandQueue::default();
        artwork.prepare(
            &mut Commands::new(&mut queue, &world),
            crate::Resolution::default(),
        );
        queue.apply(&mut world);
        let mut frame = fixtures::frame(fixtures::actor(Default::default()));
        frame.actors.push(frame.actors[0].clone());
        frame.actors[0].control_slot = resonance_battle::ControllerPort::Two;
        frame.actors[1].control_slot = resonance_battle::ControllerPort::One;
        frame.actors[0].control = resonance_battle::Control::SemiAuto;
        frame.actors[1].control = resonance_battle::Control::Manual;
        for actor in &mut frame.actors {
            actor.control_label_ticks = 1;
            actor.cast_target = Some(resonance_battle::CastTarget {
                actor: ActorId::from_index(1)?,
                eligible: true,
            });
        }
        frame.cues.push(resonance_battle::Cue::Recovered {
            floating: true,
            actor: resonance_battle::ActorId::from_index(0)?,
            kind: resonance_battle::RecoveryKind::Hp,
            nominal: 7,
            applied: 7,
        });
        artwork.numbers.advance(&frame, 0);
        artwork.render_party(
            &frame,
            PartyHudInput {
                characters: &fixtures::party_keys(
                    &artwork,
                    &[Character::Lloyd, Character::Colette],
                )?,
                queued_techniques: &[true, false],
                names: &[None; 2],
            },
            HudTime::default(),
            &mut Commands::new(&mut queue, &world),
        )?;
        for (character, slot) in [(Character::Lloyd, 1), (Character::Colette, 0)] {
            let batch = &artwork.ui.portraits[character.index()]
                .rendered
                .as_ref()
                .unwrap()
                .uploaded
                .as_ref()
                .unwrap()
                .0;
            let actual = batch
                .positions
                .iter()
                .map(|p| p[0])
                .fold(f32::INFINITY, f32::min);
            assert_eq!(actual, left(slot) - 320.);
        }
        let markers = &artwork
            .ui
            .reserved_commands
            .rendered
            .as_ref()
            .unwrap()
            .uploaded
            .as_ref()
            .unwrap()
            .0;
        // Both players select Colette. Her mode label is underneath both selectors,
        // and the player in slot two draws over the player in slot one.
        let mut start = 0;
        for (label, x, y) in [
            ("SEMIAUTO", left(1) + 28., TOP - 1.),
            ("RESERVE.", left(1) - 4., TOP + 34.),
            ("MANUAL", left(0) + 28., TOP - 1.),
            ("TARGET", left(0) + 28., TOP),
            ("1P", left(0), TOP),
            ("TARGET", left(0) + 28., TOP),
            ("2P", left(0), TOP),
        ] {
            let end = start + label.len() * 8;
            let glyphs = &markers.positions[start..end];
            for (quad, ch) in (start..).step_by(4).zip(label.chars()) {
                let [u, v, ..] = artwork.art.font.glyphs[&ch].rect;
                assert_eq!(markers.uv[quad], [u as f32, v as f32], "{label}");
            }
            let left = glyphs.iter().map(|p| p[0]).fold(f32::INFINITY, f32::min);
            let top = glyphs
                .iter()
                .map(|p| p[1])
                .fold(f32::NEG_INFINITY, f32::max);
            assert_eq!([left, top], [x - 320., 240. - y], "{label}");
            start = end;
        }
        assert_eq!(start, markers.positions.len());
        assert!(artwork.ui.reserved_commands.definition.depth < Depth::Commands.value());
        let mut number_positions = |time| -> Result<_> {
            artwork.render_numbers(&frame, time, &mut Commands::new(&mut queue, &world))?;
            Ok([&artwork.ui.floating, &artwork.ui.recovery].map(|layer| {
                layer
                    .rendered
                    .as_ref()
                    .unwrap()
                    .uploaded
                    .as_ref()
                    .unwrap()
                    .0
                    .positions
                    .clone()
            }))
        };
        let [hit, recovered] = number_positions(HudTime::default())?;
        let [hit_half, recovery_half] = number_positions(HudTime {
            feedback: 0.5,
            ..Default::default()
        })?;
        let mut next = crate::battle::prediction::Endpoint::default();
        next.frame.clock = resonance_battle::BattleClock::DefeatHold;
        let [defeat_hit, defeat_recovery] = number_positions(HudTime {
            next: Some(&next),
            visit: 0.5,
            ..Default::default()
        })?;
        assert_eq!(defeat_hit, hit_half);
        assert_eq!(defeat_recovery, recovered);
        // Over the first update the floating glyph shrinks four pixels and recovery moves one.
        let width = |positions: &[[f32; 3]]| positions[1][0] - positions[0][0];
        assert!((width(&hit) - width(&hit_half) - 2.).abs() < 0.001);
        assert_eq!(recovery_half[0][0] - recovered[0][0], 0.5);
        assert!(!recovered.is_empty());
        assert!(
            recovered
                .iter()
                .all(|p| { (left(1) - 320. ..left(2) - 320.).contains(&p[0]) })
        );
        Ok(())
    }

    #[test]
    #[ignore = "requires current battle artwork; CPU party HUD drawing only"]
    fn vitals_and_recovery_remain_visible_without_portraits() -> Result<()> {
        use resonance_content::diagnostics::Diagnostics;

        let edit = |document: &mut serde_json::Value| {
            document["portraits"]["lloyd"] = serde_json::json!("ui/dialogue.jsonc");
        };
        let path = resonance_content::battle_ui::document::PATH;
        assert!(test_artwork_with(path, edit, &Diagnostics::new(true)).is_err());
        let diagnostics = Diagnostics::new(false);
        let (mut artwork, materials, app) = test_artwork_with(path, edit, &diagnostics)?;
        assert!(artwork.layers().all(|layer| {
            app.world()
                .resource::<Assets<Image>>()
                .contains(&layer.definition.image)
        }));
        assert!(diagnostics.has_errors());
        let mut world = World::new();
        let mut queue = bevy::ecs::world::CommandQueue::default();
        artwork.prepare(
            &mut Commands::new(&mut queue, &world),
            crate::Resolution::default(),
        );
        queue.apply(&mut world);
        let count = materials.len();
        let mut frame = fixtures::frame(fixtures::actor(Default::default()));
        frame.actors = vec![frame.actors[0].clone(); 4];
        for (slot, actor) in frame.actors.iter_mut().enumerate() {
            actor.control_slot = resonance_battle::ControllerPort::from_index(slot)?;
        }
        frame.actors[0].hp = 1234;
        frame.actors[0].equipment.max_hp = 2000;
        frame.actors[0].conditions =
            resonance_battle::conditions::Conditions::new(resonance_battle::conditions::Layers {
                base: POISON,
                ..Default::default()
            });
        frame.cues.push(resonance_battle::Cue::Recovered {
            floating: true,
            actor: resonance_battle::ActorId::from_index(0)?,
            kind: resonance_battle::RecoveryKind::Hp,
            nominal: 25,
            applied: 25,
        });
        artwork.advance(&frame, false)?;
        for queued in [true, false] {
            artwork.render(
                (&frame, &frame),
                PartyHudInput {
                    characters: &fixtures::party_keys(
                        &artwork,
                        &[
                            Character::Lloyd,
                            Character::Sheena,
                            Character::Zelos,
                            Character::Kratos,
                        ],
                    )?,
                    queued_techniques: &[queued, false, false, false],
                    names: &[Some("Custom Name"), None, None, None],
                },
                None,
                None,
                &[super::ActorMarkers::default(); 4],
                Default::default(),
                &mut Commands::new(&mut queue, &world),
            )?;
            queue.apply(&mut world);
            assert!(
                artwork.ui.portraits[0]
                    .rendered
                    .as_ref()
                    .unwrap()
                    .uploaded
                    .as_ref()
                    .unwrap()
                    .0
                    .indices
                    .is_empty()
            );
            assert!(
                !artwork.ui.portraits[4]
                    .rendered
                    .as_ref()
                    .unwrap()
                    .uploaded
                    .as_ref()
                    .unwrap()
                    .0
                    .indices
                    .is_empty()
            );
            for layer in [
                &artwork.ui.font,
                &artwork.ui.patterned_vitals,
                &artwork.ui.gauges,
                &artwork.ui.recovery,
            ] {
                let batch = &layer
                    .rendered
                    .as_ref()
                    .unwrap()
                    .uploaded
                    .as_ref()
                    .unwrap()
                    .0;
                assert!(!batch.indices.is_empty());
                assert!(batch.positions.iter().all(
                    |p| (-320. ..=320.).contains(&p[0]) && (-240. ..=240.).contains(&p[1])
                ));
            }
            let markers = &artwork
                .ui
                .reserved_commands
                .rendered
                .as_ref()
                .unwrap()
                .uploaded
                .as_ref()
                .unwrap()
                .0;
            assert_eq!(markers.positions.len(), if queued { 8 * 4 * 2 } else { 0 });
            for vitals in [&artwork.ui.font, &artwork.ui.patterned_vitals] {
                assert!(artwork.ui.reserved_commands.definition.depth > vitals.definition.depth);
            }
            assert_eq!(materials.len(), count);
        }
        Ok(())
    }
}
