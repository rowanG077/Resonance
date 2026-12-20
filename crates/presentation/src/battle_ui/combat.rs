//! Battle notices, enemy roster, combo summaries, and meters.
use super::*;
#[path = "combo.rs"]
mod combo;
#[path = "markers.rs"]
mod markers;
#[path = "technical_smash.rs"]
mod technical_smash;

const ENEMY_NUMBERS: usize = 0;
const ENEMY_PAGE_SIZE: usize = 8;
const ENEMY_COLUMNS: usize = 4;
const COMBO_PANEL: usize = 1;
const COMBO_TEXT: usize = 2;
const TECHNICAL_SMASH: usize = 3;
const METERS: usize = 4;
const TARGET_ORNAMENTS: usize = 5;

#[derive(Default)]
pub(super) struct Hud {
    pub(super) layers: Vec<HudLayer>,
    pub(super) enemies: Vec<EnemyHud>,
    stack_enemies: bool,
    icon_layers: Vec<Option<usize>>,
    // Contiguous batches for the roster ornaments followed by the world markers.
    ornaments: usize,
    combos: combo::Combos,
    technical_smash: technical_smash::Notice,
    markers: markers::Markers,
    motion_tick: u16,
    motion_steps: u32,
    ui_steps: u32,
}

impl Hud {
    pub fn load(
        art: &Art,
        enemies: &[EnemyHud],
        stack_enemies: bool,
        palette: &mut Palette,
    ) -> Result<Self> {
        art.font.validate_text("0123456789.%")?;
        let mut layers = vec![
            palette.font.at(Depth::Enemies, 1.),
            palette.solid.at(Depth::Combo, 0.),
            palette.font.at(Depth::Combo, 1.),
            palette.font.at(Depth::TechnicalSmash, 0.),
            palette.solid.at(Depth::Meters, 0.),
            palette.font.at(Depth::Meters, 4.),
        ];
        for (index, texture) in std::iter::once(&art.feedback.unison_frame)
            .chain(&art.feedback.escape)
            .enumerate()
        {
            let mut definition = palette.hud(texture, Depth::Meters, true);
            definition.depth += [1., 2., 3., 1.][index];
            layers.push(definition);
        }
        layers.push(layers[METERS + 2].material.at(Depth::Meters, -1.));
        let mut icon_layers = vec![None; enemy_group_count(enemies)];
        for enemy in enemies {
            let layer = icon_layers
                .get_mut(usize::from(enemy.group))
                .context("unknown battle HUD enemy group")?;
            if layer.is_none()
                && let Some(icon) = &enemy.icon
            {
                *layer = Some(layers.len());
                layers.push(
                    palette
                        .texture(&icon.texture, Depth::Enemies, false, false)
                        .nearest(palette),
                );
            }
        }
        let ornaments = layers.len();
        let targets = art
            .targets
            .each_ref()
            .map(|texture| palette.hud(texture, Depth::Labels, false));
        layers.extend(
            targets
                .iter()
                .enumerate()
                .map(|(i, target)| target.material.at(Depth::Enemies, 2. + i as f32)),
        );
        layers.extend(
            targets
                .into_iter()
                .enumerate()
                .map(|(i, target)| target.offset_depth(i as f32)),
        );
        layers.push(palette.font.at(Depth::Labels, markers::LABELS as f32));
        layers.push(
            palette
                .hud(&art.stun, Depth::Labels, true)
                .offset_depth(markers::PARALYSIS as f32),
        );
        Ok(Self {
            layers,
            enemies: enemies.to_vec(),
            stack_enemies,
            icon_layers,
            ornaments,
            ..default()
        })
    }

    pub fn advance(&mut self, frame: &BattleFrame, elapsed: u32) -> Result<()> {
        self.motion_steps = self.motion_steps.saturating_add(elapsed);
        self.ui_steps = self.ui_steps.saturating_add(1);
        self.technical_smash.advance(frame, elapsed);
        self.combos.advance(frame, elapsed)
    }

    pub(super) fn draw(&mut self, input: HudInput, art: &Art) -> Result<()> {
        layers::clear(&mut self.layers);
        self.draw_frame(input, art)
            .inspect_err(|_| layers::clear(&mut self.layers))
    }

    fn draw_frame(&mut self, input: HudInput, art: &Art) -> Result<()> {
        use resonance_game::battle::command::View;
        let frame = input.frame;
        let time = input.time;
        // Selection keeps its own ornaments moving while gameplay waits.
        let (elapsed, fraction) = if input.command.is_some() || frame.target_selector.is_some() {
            (self.ui_steps, time.visit)
        } else {
            (self.motion_steps, time.feedback)
        };
        self.ui_steps = 0;
        self.motion_steps = 0;
        self.motion_tick = ((u32::from(self.motion_tick) + elapsed) % 360) as u16;
        meters::draw(input, art, &mut self.layers[METERS..METERS + meters::COUNT])?;
        let selection = input.command_target();
        self.draw_enemies(frame, selection, &art.font, fraction)?;
        let batch = &mut self.layers;
        self.markers.draw_into(
            input,
            selection,
            elapsed,
            fraction,
            &mut batch[self.ornaments + TARGET_ORNAMENTS..],
        )?;
        if frame.recognized_result.is_none() && frame.target_selector.is_none() {
            let (left, right) = batch.split_at_mut(COMBO_TEXT);
            self.combos
                .draw(art, time.feedback, &mut left[COMBO_PANEL], &mut right[0])?;
        }
        if !input
            .command
            .is_some_and(|command| matches!(command.view, View::Inventory(..) | View::Editor(_)))
        {
            self.technical_smash
                .draw(art, time.hit_feedback(), &mut batch[TECHNICAL_SMASH])?;
        }
        Ok(())
    }
}

/// Stacked HUD icons and the name ribbon follow the same living formations.
/// An explicit target wins over the first surviving member of its group.
pub(super) fn living_groups<'a>(
    enemies: &'a [EnemyHud],
    frame: &BattleFrame,
    selected: Option<ActorId>,
) -> impl Iterator<Item = (&'a EnemyHud, usize)> + Clone + use<'a> {
    let mut groups = vec![None; enemy_group_count(enemies)];
    for enemy in enemies.iter().filter(|e| e.alive(frame)) {
        let (portrait, count) = groups[usize::from(enemy.group)].get_or_insert((enemy, 0));
        *count += 1;
        if selected == Some(enemy.actor) {
            *portrait = enemy;
        }
    }
    groups.into_iter().flatten()
}

impl Hud {
    fn draw_enemies(
        &mut self,
        frame: &BattleFrame,
        selection: Option<(ActorId, ActorId)>,
        font: &BitmapFont,
        fraction: f32,
    ) -> Result<()> {
        let batch = &mut self.layers;
        if frame.recognized_result.is_some() {
            return Ok(());
        }
        let selection = selection.or_else(|| manual_target(frame));
        let selected = selection.map(|(_, target)| target).or_else(|| {
            let owner = frame.actors.iter().position(|actor| {
                actor.side == Side::Party
                    && actor.control_slot == resonance_battle::ControllerPort::One
            })?;
            frame.actors.get(owner).and_then(|a| a.target)
        });
        let mut portraits = Vec::with_capacity(self.enemies.len());
        let mut group_count = 0;
        if self.stack_enemies {
            portraits.extend(living_groups(&self.enemies, frame, selected));
        } else {
            // Individual portraits keep their formation position and ordinal after a KO.
            let mut counts = [0; 256];
            for enemy in &self.enemies {
                let number = &mut counts[usize::from(enemy.group)];
                *number += 1;
                group_count += usize::from(*number == 1);
                portraits.push((enemy, *number));
            }
        }
        let motion_tick = self.motion_tick;
        let columns = if self.stack_enemies || (group_count > 2 && portraits.len() <= 4) {
            ENEMY_COLUMNS
        } else {
            portraits.len().div_ceil(2)
        };
        let page = selected
            .and_then(|target| {
                portraits
                    .iter()
                    .position(|(enemy, _)| enemy.actor == target)
            })
            .unwrap_or(0)
            / ENEMY_PAGE_SIZE;
        if portraits.len() > ENEMY_PAGE_SIZE {
            text::glyphs(
                &mut batch[ENEMY_NUMBERS],
                font,
                &format!("{}/{}", page + 1, portraits.len().div_ceil(ENEMY_PAGE_SIZE)),
                [464., 370.],
                [12., 12.],
                [128, 128, 128, 255],
            )?;
        }
        let separate_rows = group_count == 2 && portraits.iter().all(|(_, n)| *n <= ENEMY_COLUMNS);
        for (index, &(enemy, number)) in portraits.iter().enumerate() {
            let group = usize::from(enemy.group);
            if !enemy.alive(frame)
                || (portraits.len() > ENEMY_PAGE_SIZE && index / ENEMY_PAGE_SIZE != page)
            {
                continue;
            }
            let (column, row) = if portraits.len() > ENEMY_PAGE_SIZE {
                let slot = index % ENEMY_PAGE_SIZE;
                (slot % ENEMY_COLUMNS, slot / ENEMY_COLUMNS)
            } else if separate_rows {
                (number - 1, group)
            } else {
                (index % columns, index / columns)
            };
            let x = 464. + column as f32 * 36.;
            let y = 388. + row as f32 * 36.;
            if let (Some(layer), Some(icon)) = (self.icon_layers[group], &enemy.icon) {
                let mut rect = [x, y, x + 32., y + 32.];
                let mut uv = icon.roster_uv;
                if selected == Some(enemy.actor) {
                    let pulse = |tick: u16| {
                        (4. + 4. * (f32::from(tick % 60) * 6.).to_radians().sin()) as u16
                    };
                    let from = pulse(motion_tick);
                    let to = pulse(motion_tick + 1);
                    let size = 32. + f32::from(from).lerp(f32::from(to), fraction);
                    let shift = f32::from(from / 2).lerp(f32::from(to / 2), fraction);
                    let (sine, cosine) = ((f32::from(motion_tick % 72) + fraction) * 5.)
                        .to_radians()
                        .sin_cos();
                    let center = x - shift + size / 2. - sine / 2.;
                    let half_width = size * cosine.abs() / 2.;
                    rect = [
                        center - half_width,
                        y - shift,
                        center + half_width,
                        y - shift + size,
                    ];
                    if cosine < 0. {
                        uv.swap(0, 2);
                    }
                }
                batch[layer].quad(rect, uv, [1.; 4]);
            }
            let number = number.to_string();
            text::glyphs(
                &mut batch[ENEMY_NUMBERS],
                font,
                &number,
                [x + 34. - number.len() as f32 * 12., y + 20.],
                [12., 12.],
                [128, 128, 128, 255],
            )?;
            if let Some((owner, _)) = selection.filter(|(_, target)| *target == enemy.actor) {
                let owner = frame
                    .actors
                    .get(owner.index())
                    .context("roster target owner is not in battle frame")?;
                let slot = owner.control_slot.index();
                let frame = self.ornaments;
                let pointer = frame + slot + 1;
                for (layer, dx, u, color) in [
                    (frame, 4., 0., [0, 0, 0, 128]),
                    (frame, 2., 0., [128, 128, 128, 255]),
                    (pointer, 2., 48., [128, 128, 128, 255]),
                ] {
                    let [x, y] = [x + dx, y + dx];
                    batch[layer].quad(
                        [x, y - 20., x + 28., y + 16.],
                        [u, 256., u + 48., 320.],
                        hud_color(color),
                    );
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::battle::fixtures::actor_id;
    use resonance_battle::{BattleResult, ControllerPort, Cue};
    use resonance_content::observe;

    fn sample<const N: usize>(
        hud: &mut Artwork,
        frame: &BattleFrame,
        feedback: f32,
        layers: [usize; N],
    ) -> Result<[Batch; N]> {
        let mut input = HudInput::new(frame);
        input.time.feedback = feedback;
        hud.combat.draw(input, &hud.art)?;
        Ok(layers.map(|i| hud.combat.layers[i].batch.clone()))
    }

    fn enemy(index: usize, group: u8) -> EnemyHud {
        EnemyHud {
            actor: actor_id(index),
            group,
            name: String::new(),
            icon: None,
        }
    }

    fn combo(actor: ActorId, hits: i32, damage: i32) -> Cue {
        Cue::Combo {
            actor,
            hits,
            damage,
        }
    }

    #[test]
    #[ignore = "requires current HUD assets; CPU layer composition only"]
    fn feedback_layers_preserve_draw_order_in_the_same_frame() -> Result<()> {
        let (mut hud, _app) = test_artwork()?;

        let mut frame = fixtures::frame(1, 1);
        frame.cues.push(resonance_battle::Cue::TechnicalSmash {
            bonuses: resonance_battle::TechnicalSmash::default(),
            total_percent: 5,
        });
        hud.combat.advance(&frame, 0)?;
        frame.cues.clear();
        hud.combat.advance(&frame, 16)?;
        let [smash, combo] = sample(&mut hud, &frame, 0., [TECHNICAL_SMASH, COMBO_TEXT])?;
        assert!(smash.colors().iter().any(|color| color[3] > 0.));
        assert!(combo.is_empty());
        let smash_depth = hud.combat.layers[TECHNICAL_SMASH].depth;
        assert!(smash_depth > Depth::Results.value());

        let mut world = hud.prepare_world();

        let canvas = hud.canvas.as_ref().unwrap().data.clone();
        let cover = resonance_battle::TransitionFrame {
            color: [255; 3],
            alpha: 255,
            wipe: None,
        };
        for victory_fade in [false, true, false] {
            hud.render_transition(Some(&cover), victory_fade, 0, None)?;
            hud.publish(&mut world.commands())?;
            world.flush();
            let visible = canvas.draws();
            let at_depth = |batch: &Batch| {
                visible
                    .iter()
                    .find(|draw| draw.batch == *batch)
                    .unwrap()
                    .pose
                    .translation
                    .z
            };
            let depth = at_depth(&hud.ui.transition);
            assert_eq!(at_depth(&smash), smash_depth);
            assert_eq!(depth < smash_depth, victory_fade);
            assert!(hud.ui.results.iter().all(|layer| layer.depth < depth));
        }
        let party = &fixtures::party_keys(&hud, &[Character::Lloyd])?;
        // Depth must update in the same frame, without transform propagation.
        for actor in [0, 1, 0] {
            hud.notice(actor_id(actor), Notice::Effect("Fire Ball"), 90, &frame)?;
            hud.render_notices(&frame, party, 0.)?;
            hud.publish(&mut world.commands())?;
            world.flush();
            let expected = hud
                .layers()
                .filter(|l| !l.is_empty())
                .map(|layer| layer.depth);
            let visible = canvas.draws();
            assert!(
                visible
                    .iter()
                    .map(|draw| draw.pose.translation.z)
                    .eq(expected)
            );
            assert!(hud.ui.notice.iter().all(|layer| layer.depth < smash_depth));
        }
        Ok(())
    }

    #[test]
    fn combined_enemy_portraits_count_survivors_and_follow_individual_targets() -> Result<()> {
        use resonance_battle::ActorAvailability;

        let mut frame = fixtures::frame(14, 0);
        // Interleave two enemy types, as when their formations are combined.
        let enemies = (0..14)
            .map(|actor| enemy(actor, u8::from(actor % 7 == 1)))
            .collect::<Vec<_>>();
        let selected = Some(actor_id(13));
        let roster = |frame: &BattleFrame| {
            living_groups(&enemies, frame, selected)
                .map(|(enemy, number)| (enemy.group, enemy.actor.index(), number))
                .collect::<Vec<_>>()
        };
        assert_eq!(roster(&frame), [(0, 13, 12), (1, 1, 2)]);
        frame.actors[0].hp = 0;
        frame.actors[8].availability = ActorAvailability::Absent;
        assert_eq!(roster(&frame), [(0, 13, 11), (1, 1, 1)]);
        frame.actors[13].hp = 0;
        assert_eq!(roster(&frame), [(0, 2, 10), (1, 1, 1)]);
        frame.actors[1].hp = 0;
        assert_eq!(roster(&frame), [(0, 2, 10)]);
        frame.actors[0].hp = 100;
        assert_eq!(roster(&frame), [(0, 0, 11)]);
        for actor in &mut frame.actors {
            actor.hp = 0;
        }
        assert!(roster(&frame).is_empty());
        Ok(())
    }

    #[test]
    #[ignore = "requires current HUD assets; CPU feedback integration only"]
    fn feedback_draws_replaces_holds_and_expires() -> Result<()> {
        use resonance_battle::Affinity;
        use resonance_game::battle::lifecycle::Request;

        let (mut hud, _app) = test_artwork()?;
        let mut frame = fixtures::frame(1, 2);
        frame.camera = None;
        hud.combat.enemies = (1..=2)
            .map(|i| EnemyHud {
                name: format!("Slime {i} %s"),
                ..enemy(i, 0)
            })
            .collect();
        hud.combat.icon_layers = vec![None];
        let party = &fixtures::party_keys(&hud, &[Character::Lloyd])?;
        let combos = |hud: &mut Artwork, frame: &BattleFrame, t| {
            sample(hud, frame, t, [COMBO_PANEL, COMBO_TEXT])
        };
        let hero = actor_id(0);
        let enemy = actor_id(1);
        hud.notice(hero, Notice::Item(1), 12, &frame)?;
        assert_eq!(
            hud.party_notice_text(),
            Some(hud.session.rules.item_ui_text(1)?.name.as_str())
        );
        hud.notice(hero, Notice::Effect("Indignation Judgment"), 12, &frame)?;
        hud.notice(enemy, Notice::Effect("Enemy action"), 12, &frame)?;
        frame.cues = vec![combo(enemy, 3, 27), combo(hero, 2, 10)];
        hud.advance(&frame, true)?;
        let notices = hud.draw_notices(&frame, party, 0.)?;
        let first = combos(&mut hud, &frame, 0.)?;
        assert!(!fixtures::blank(&notices));
        fixtures::assert_bounds(&notices, [-320., 109., 320., 240.]);
        observe!("simultaneous combos";
            first[0].len() => 2, "both corners have a hit-count strip";
            !first[1].is_empty();
        );
        fixtures::assert_bounds(&first, [-320., 128., 320., 232.]);
        assert!(
            combos(&mut hud, &frame, 0.)? == first,
            "drawing consumes no time"
        );
        frame.cues = vec![combo(enemy, 12, 140)];
        hud.advance(&frame, true)?;
        frame.cues.clear();
        let replaced = combos(&mut hud, &frame, 0.)?;
        assert!(
            first != replaced,
            "the count and its strip expand for another digit"
        );
        hud.advance_ticks(&frame, 100, true)?;
        assert!(hud.draw_notices(&frame, party, 0.)? == notices);
        assert!(combos(&mut hud, &frame, 0.)? == replaced);
        hud.advance(&frame, false)?; // Completed damage starts travelling from the victim.
        let start = combos(&mut hud, &frame, 0.)?;
        let middle = combos(&mut hud, &frame, 0.5)?;
        hud.advance(&frame, false)?;
        let next = combos(&mut hud, &frame, 0.)?;
        // The last glyph belongs to DAMAGE, after the corner hit count and its pop.
        let x = |batches: &[Batch; 2]| batches[1].last().unwrap().positions[3][0];
        assert_ne!(x(&start), x(&next));
        assert!((x(&middle) - (x(&start) + x(&next)) * 0.5).abs() < 0.001);
        hud.advance_ticks(&frame, 10, false)?;
        let entered = hud.draw_notices(&frame, party, 0.)?;
        assert!(
            entered != notices,
            "notices fade in while the battle advances"
        );
        hud.advance_ticks(&frame, 10, false)?;
        let fading = hud.draw_notices(&frame, party, 0.)?;
        assert!(fading != entered && !fading[1].is_empty());
        hud.advance_ticks(&frame, 120, false)?;
        assert!(fixtures::blank(&hud.draw_notices(&frame, party, 0.)?));
        assert!(fixtures::blank(&combos(&mut hud, &frame, 0.)?));

        frame.cues.push(Cue::EnemyScanned { actor: enemy });
        hud.advance(&frame, false)?;
        frame.cues.clear();
        hud.advance_ticks(&frame, 15, false)?;
        let mut scanned = hud.scan_batches(&frame)?;
        assert!(scanned[..2].iter().all(|b| !b.is_empty()));
        hud.notice(hero, Notice::Effect("Fire Ball"), 90, &frame)?;
        hud.notice(enemy, Notice::Effect("Poisonous Pollen"), 12, &frame)?;
        hud.advance(&frame, false)?;
        let active_notices = hud.draw_notices(&frame, party, 0.)?;
        assert!(!fixtures::blank(&active_notices));
        let scan = hud.scan.take();
        assert!(
            hud.draw_notices(&frame, party, 0.)? == active_notices,
            "party and enemy artes remain visible during a scan"
        );
        hud.scan = scan;
        hud.advance_ticks(&frame, 300, true)?;
        assert!(
            hud.scan_batches(&frame)? == scanned,
            "a five-second hold preserves the scan"
        );
        frame.actors[1].hp = 400_000;
        frame.actors[1].equipment.max_hp = 400_000;
        frame.actors[1].tp = 999;
        frame.actors[1].equipment.max_tp = 999;
        for affinity in [Affinity::Normal, Affinity::Weak, Affinity::Resistant] {
            frame.actors[1].equipment.affinities.fill(affinity);
            let current = hud.scan_batches(&frame)?;
            assert!(
                current != scanned,
                "live vitals and affinities change the display"
            );
            fixtures::assert_bounds(&current, [144., -214., 320., -88.]);
            scanned = current;
        }
        frame.cues.push(Cue::EnemyScanned { actor: actor_id(2) });
        hud.advance(&frame, false)?;
        frame.cues.clear();
        assert!(
            hud.scan_batches(&frame)? != scanned,
            "a new target replaces the scan"
        );
        hud.advance_ticks(&frame, 4 * 60 + 30, false)?;
        assert!(fixtures::blank(&hud.scan_batches(&frame)?));

        hud.notice(hero, Notice::Effect("Victory"), 90, &frame)?;
        frame.cues = vec![Cue::EnemyScanned { actor: enemy }, combo(enemy, 2, 8)];
        hud.advance(&frame, false)?;
        frame.cues.clear();
        frame.recognized_result = Some(BattleResult::Victory);
        hud.advance(&frame, false)?;
        assert!(fixtures::blank(&hud.scan_batches(&frame)?));
        assert!(fixtures::blank(&combos(&mut hud, &frame, 0.)?));
        assert!(fixtures::blank(&hud.draw_notices(&frame, party, 0.)?));
        frame.recognized_result = Some(BattleResult::Escaped);
        for request in [Request::EscapeNotice, Request::DefeatNotice] {
            hud.overlay_request(request)?;
            hud.notices.advance(&frame, 8);
            assert!(!fixtures::blank(&hud.draw_notices(&frame, party, 0.)?));
        }
        Ok(())
    }

    #[test]
    fn enemy_icons_keep_their_slots_when_an_enemy_is_defeated() -> Result<()> {
        use resonance_content::battle_effect::EffectImage;

        let font = fixtures::font("12", 12, 12, 12);
        let mut frame = fixtures::frame(3, 0);
        let bytes = resonance_formats::ktx2::encode_rgba8(128, 64, &[255; 128 * 64 * 4])?;
        let mut page = EffectImage {
            path: "enemy/sprites#icon".into(),
            size: [64, 32],
            source: None,
            region: Some([8, 16, 96, 16]),
        };
        let packed = EnemyIcon::prepare(&page, &bytes)?;
        observe!(
            HudLayer::texture(default(), &packed.texture, Depth::Notice).material.size => [128, 64],
            packed.notice_uv => [8., 16., 104., 32.],
        );
        page.region = None;
        let whole = EnemyIcon::prepare(&page, &bytes)?;
        observe!(
            HudLayer::texture(default(), &whole.texture, Depth::Notice).material.size => [64, 32],
            whole.notice_uv => [0., 0., 64., 32.],
        );
        let enemies = [packed.clone(), packed, whole]
            .into_iter()
            .enumerate()
            .map(|(i, icon)| EnemyHud {
                icon: Some(icon),
                ..enemy(i, u8::from(i == 2))
            })
            .collect::<Vec<_>>();
        let owner = actor_id(frame.actors.len());
        let mut party = frame.actors[0].clone();
        party.control_slot = ControllerPort::Three;
        frame.actors.push(party);
        for actor in &mut frame.actors {
            actor.target = None;
        }
        let mut hud = Hud {
            layers: vec![default(); 8],
            enemies,
            icon_layers: vec![Some(1), Some(2), None, None],
            ornaments: 3,
            ..default()
        };
        let mut draw = |frame: &BattleFrame, selection| -> Result<[Batch; 8]> {
            layers::clear(&mut hud.layers);
            hud.draw_enemies(frame, selection, &font, 0.)?;
            Ok(std::array::from_fn(|i| hud.layers[i].batch.clone()))
        };
        let all = draw(&frame, None)?;
        observe!(
            all[1].len() => 2,
            all[2].len() => 1,
            all[1][0].uv => [[8., 16.], [56., 16.], [56., 32.], [8., 32.]],
            all[2].only().uv => [[0., 0.], [32., 0.], [32., 32.], [0., 32.]],
            fixtures::blank(&all[3..]),
        );
        frame.target_selector = Some(owner);
        frame.actors[owner.index()].target = Some(actor_id(1));
        let selected = draw(&frame, None)?;
        observe!("manual target selection";
            selected[3].len() => 2, "frame and shadow";
            selected[6].len() => 1, "controller three pointer";
            selected[3][1].positions => selected[6].only().positions;
            selected[0] == all[0], "selection retains the ordinals";
            selected[1][0].positions => all[1][0].positions;
            selected[1].positions()[4..] != all[1][1].positions, "selected thumbnail pulses";
        );
        frame.target_selector = None;
        assert!(
            fixtures::blank(&draw(&frame, None)?[3..]),
            "release hides the ornament"
        );
        let recipient = Some((owner, actor_id(2)));
        let command = draw(&frame, recipient)?;
        observe!("item recipient";
            command[6].positions() != selected[6].positions();
            command[0] == all[0];
            command[2].positions() != all[2].positions();
        );
        let hp = frame.actors[2].hp;
        frame.actors[2].hp = 0;
        assert!(
            fixtures::blank(&draw(&frame, recipient)?[3..]),
            "a defeated recipient has no target ornament"
        );
        frame.actors[2].hp = hp;
        frame.actors[0].hp = 0;
        let remaining = draw(&frame, None)?;
        assert_eq!(remaining[1].only().positions, all[1][1].positions);
        assert_eq!(remaining[2].positions(), all[2].positions());
        frame.recognized_result = Some(BattleResult::Victory);
        assert!(fixtures::blank(&draw(&frame, recipient)?));
        Ok(())
    }

    #[test]
    #[ignore = "requires the battle font; CPU meter drawing only"]
    fn native_meters_draw_live_progress_and_clear_on_defeat_or_results() -> Result<()> {
        use resonance_battle::item::ITEM_COOLDOWN_TICKS;
        use resonance_battle::{BattleResult, EscapeFrame, MAX_ESCAPE_GAUGE, MAX_UNISON_GAUGE};
        let art = fixtures::battle_art()?;
        let sample = |frame: &BattleFrame, time| -> Result<[Batch; meters::COUNT]> {
            let mut batches: [HudLayer; meters::COUNT] = default();
            meters::draw(
                HudInput {
                    time,
                    ..HudInput::new(frame)
                },
                &art,
                &mut batches,
            )?;
            Ok(batches.map(|layer| layer.batch))
        };
        let mut frame = fixtures::frame(1, 0);
        let draw = |frame: &BattleFrame| sample(frame, HudTime::default());
        assert!(fixtures::blank(&draw(&frame)?));
        frame.item_cooldown = ITEM_COOLDOWN_TICKS / 2;
        frame.escape = Some(EscapeFrame {
            requested: true,
            gauge: MAX_ESCAPE_GAUGE / 2,
        });
        frame.unison_available = true;
        frame.unison_gauge = MAX_UNISON_GAUGE / 2;
        let half = draw(&frame)?;
        assert!(half.iter().all(|batch| !batch.is_empty()));
        assert!(draw(&frame)? == half, "drawing does not advance meters");
        let mut next = crate::battle::prediction::Endpoint {
            frame: frame.clone(),
            ..Default::default()
        };
        next.frame.escape.as_mut().unwrap().gauge += 16;
        next.frame.item_cooldown -= 2;
        let end = draw(&next.frame)?;
        let mid = sample(
            &frame,
            HudTime {
                visit: 0.5,
                next: Some(&next),
                ..Default::default()
            },
        )?;
        // Each bar's second vertex is its right edge. The item fill follows its shadow quad.
        for (layer, quad) in [(0, 1), (5, 0)] {
            let edge = |batches: &[Batch; meters::COUNT]| batches[layer][quad].positions[1][0];
            assert_ne!(edge(&half), edge(&end));
            assert_eq!(edge(&mid), (edge(&half) + edge(&end)) * 0.5);
        }
        assert_ne!(mid[4].positions(), half[4].positions());
        frame.item_cooldown = 0;
        let cooling = draw(&frame)?;
        assert!(cooling[0].len() < half[0].len());
        frame.escape.as_mut().unwrap().requested = false;
        let charging = draw(&frame)?;
        assert!(
            charging == cooling,
            "canceled escape retains its remaining progress"
        );
        frame.unison_gauge = MAX_UNISON_GAUGE;
        frame.enemy_presentation = Some(Default::default());
        let ready = draw(&frame)?;
        observe!("unison ready";
            ready[0] != charging[0], "meter follows live progress";
            ready[1].len() > charging[1].len(), "ready caption is added";
        );
        frame.escape.as_mut().unwrap().gauge = 0;
        assert!(fixtures::blank(&draw(&frame)?[3..6]));
        frame.unison_available = false;
        assert!(fixtures::blank(&draw(&frame)?));
        frame.unison_available = true;
        frame.enemy_presentation = Some(resonance_battle::EnemyPresentationFrame {
            hide_combat_indicators: true,
            ..Default::default()
        });
        assert!(fixtures::blank(&draw(&frame)?));
        frame.enemy_presentation = None;
        frame.enemy_defeat_started = true;
        assert!(
            fixtures::blank(&draw(&frame)?),
            "the ready gauge clears when the final boss falls"
        );
        frame.enemy_defeat_started = false;
        for result in [
            BattleResult::Victory,
            BattleResult::Defeat,
            BattleResult::Escaped,
        ] {
            frame.recognized_result = Some(result);
            assert!(fixtures::blank(&draw(&frame)?));
        }
        Ok(())
    }
}
