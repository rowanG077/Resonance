//! Enumerate live field interactions from independent exploration checkpoints.
//! Run discovered choice branches through scripts, dialogue and the real silent mixer.
use super::{field_audio::validation::Playback, new_game};
use anyhow::{Context as ContextExt, Result, ensure};
use resonance_content::font::{BitmapFont, DialogueArt};
use resonance_content::requirements;
use resonance_events::input::{Button, Buttons};
use resonance_game::{
    clock::{UPDATE_RATE_DENOMINATOR, UPDATE_RATE_NUMERATOR},
    field::{FieldCheckpoint, FieldEntry, FieldInput, FieldSession},
};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    fs,
    path::Path,
};
use symphonia_constants::{PartyCharacterId, StoryStage};

#[derive(Clone, Copy, Debug, serde::Serialize)]
pub(crate) enum Target {
    Entry,
    Actor(i32),
    Trigger { key: u32, confirmed: bool },
}

// Voiced multi-scene branches may exceed the old hundred-second replay limit.
const EVENT_LIMIT: u32 = (600 * UPDATE_RATE_NUMERATOR / UPDATE_RATE_DENOMINATOR) as u32;
const STALL_LIMIT: u32 = (30 * UPDATE_RATE_NUMERATOR / UPDATE_RATE_DENOMINATOR) as u32;

pub fn check_field_events(
    root: &Path,
    key: &resonance_content::field::document::Key,
    story: i32,
    output: &Path,
) -> Result<()> {
    let package = new_game::FieldPackage::prepare(root, key, &mut Default::default())?;
    let files = &package.menu.files;
    let definition = files.resource(key)?;
    let library = files
        .library()
        .context("field probe requires a content namespace")?;
    let initial_party: &[_] = if story >= StoryStage::ColetteFirstTempleEscortStarted.raw() as i32 {
        &[
            PartyCharacterId::Lloyd,
            PartyCharacterId::Colette,
            PartyCharacterId::Genis,
        ]
    } else {
        &[PartyCharacterId::Lloyd]
    };
    let formation = initial_party
        .iter()
        .map(|&id| library.native_key::<resonance_content::characters::Entry>(id.into()))
        .collect::<Result<Vec<_>>>()?;
    files
        .document::<resonance_content::field::settings::Settings>(&package.assets.effects)?
        .effects
        .validate()?;
    let data = &package.menu.session;
    let (_, font) = DialogueArt::select(library, |path| files.read(path))?;
    // Registry probes need a valid floor point even for rooms whose authored
    // entrances have not yet been captured by a navigation replay.
    let floor = package
        .assets
        .ground
        .iter()
        .flat_map(|group| {
            group
                .triangles
                .iter()
                .map(move |triangle| triangle.map(|i| group.vertices[usize::from(i)]))
        })
        .max_by(|a, b| floor_area(a).total_cmp(&floor_area(b)))
        .context("field has no ground triangle")?;
    let position = std::array::from_fn(|axis| floor.iter().map(|p| p[axis]).sum::<f32>() / 3.);
    let new = |checkpoint: Option<&FieldCheckpoint>| -> Result<(FieldSession, Playback)> {
        let mut field = if let Some(checkpoint) = checkpoint {
            package.restore(checkpoint, files.catalogue()?.clone())?.0
        } else {
            let mut persistent = new_game::story_progress(data, story)?;
            let party = persistent.party.as_mut().unwrap();
            party.formation.clone_from(&formation);
            party.restore_field_leader();
            let mut field = package.enter(FieldEntry {
                persistent,
                position,
                available_fields: files.catalogue()?.clone(),
                ..Default::default()
            })?;
            package.queue_entry(&mut field, resonance_game::field::EntryKind::Arrival);
            field
        };
        let mut audio = Playback::new(package.audio.clone(), &mut field);
        for _ in 0..1000 {
            check_effects(&field, &package)?;
            audio.step(&mut field)?;
            if field.player_has_control() || !field.dialogue.is_empty() || field.menu_is_open() {
                return Ok((field, audio));
            }
            field.step(FieldInput::default())?;
        }
        anyhow::bail!("field {key} story {story} initialization stalled")
    };
    let mut targets = VecDeque::from([Target::Entry]);
    let mut checkpoint = None;
    let mut reports = Vec::new();
    while let Some(target) = targets.pop_front() {
        let mut pending = VecDeque::from([Vec::<u8>::new()]);
        let mut tried = BTreeSet::new();
        while let Some(path) = pending.pop_front() {
            if !tried.insert(path.clone()) {
                continue;
            }
            requirements!("event choice search exceeds 128 branches" => tried.len() <= 128);
            let (mut field, mut audio) = new(if matches!(target, Target::Entry) {
                None
            } else {
                checkpoint.as_ref()
            })?;
            let origin = target.origin(&field.events.world);
            let mut branch = Branch::default();
            let result = branch.run(target, &mut field, &mut audio, &package, font, &path);
            if matches!(target, Target::Entry)
                && path.is_empty()
                && result.is_ok()
                && field.player_has_control()
            {
                checkpoint = Some(field.checkpoint()?);
                targets.extend(Target::available(&field));
            }
            pending.append(&mut branch.alternatives);
            let world = &field.events.world;
            reports.push(serde_json::json!({"target":target,"origin":origin,"choices":branch.chosen,"ticks":branch.ticks,"error":result.err().map(|e|format!("{e:#}")),
                "audio":audio.report(),
                "menus":branch.menus,"shops":branch.shops,
                "story":field.story_progress()?,"event_flags":world.event_flags,
                "transition":world.field_transition.as_ref().map(|t|serde_json::json!({"map":t.map,"position":t.position,"heading":t.heading})),
                "pages":branch.pages.values().collect::<Vec<_>>(),"items":world.party.as_ref().map(|p|&p.items),
                "titles":world.party.as_ref().map(|p|p.members.iter().map(|m|&m.titles).collect::<Vec<_>>())}));
        }
    }
    let failures = reports.iter().filter(|r| !r["error"].is_null()).count();
    fs::write(
        output,
        serde_json::to_vec_pretty(
            &serde_json::json!({"field":key,"story":story,"branches":reports,"failures":failures,
        "definition":key.entry_path(),"audio":definition.audio,
        "budgets":{"event_updates":EVENT_LIMIT,"stalled_updates":STALL_LIMIT},
        "dialogue_policy":"Wait for complete text and voice before confirming; enumerate every choice; cancel menus through normal input.",
        "scope":"All entry choices, then active actors/triggers from the default completed entry and their discovered choices. Real field initialization, native services, dialogue glyphs, emitted effect recipes/textures and PCM synthesis against the captured named content. Registry invocation; does not establish natural navigation, destination entry or image/audio equivalence."}),
        )?,
    )?;
    requirements!("{failures} field event branches failed; see report" => failures == 0);
    Ok(())
}

impl Target {
    fn available(field: &FieldSession) -> impl Iterator<Item = Self> + '_ {
        let events = &field.events;
        let world = &events.world;
        let actors = world
            .actors
            .keys()
            .filter(|&&id| events.has_interaction(id))
            .copied()
            .map(Self::Actor);
        actors.chain(world.triggers.iter().map(|t| Self::Trigger {
            key: t.key,
            confirmed: t.transition.is_some(),
        }))
    }

    fn origin(self, world: &resonance_events::GameWorld) -> serde_json::Value {
        match self {
            Target::Entry => serde_json::json!({"initialization":true}),
            Target::Actor(id) => {
                let actor = &world.actors[&id];
                serde_json::json!({"position":actor.position,"resource":actor.resource,"visible":actor.visible,"model_hidden":actor.appearance.model_hidden})
            }
            Target::Trigger { key, .. } => {
                serde_json::json!({"shape":format!("{:?}",world.triggers.iter().find(|t|t.key==key).unwrap().shape)})
            }
        }
    }

    pub(crate) fn start(self, field: &mut FieldSession) -> Result<()> {
        let started = match self {
            Self::Entry => true,
            Self::Actor(id) => field.events.interact(id)?,
            Self::Trigger { key, confirmed } => field.events.trigger(key, confirmed)?,
        };
        ensure!(started, "registered field target did not start");
        Ok(())
    }
}

/// Keep the same button cadence for exhaustive probes and recorded routes.
/// Moving the choice cursor and confirming are separate input edges.
pub(crate) fn prompt(field: &FieldSession, tick: u32, vertical: f32) -> FieldInput {
    if tick % 30 != 10 {
        return FieldInput::default();
    }
    let menu = field.menu_is_open();
    let ready = field.dialogue.values().any(|page| page.finished_page())
        || field
            .events
            .world
            .choices
            .values()
            .any(|choice| choice.operation.is_pending());
    FieldInput {
        direction: [0., vertical],
        pressed_buttons: Buttons::default()
            .with(Button::Accept, !menu && vertical == 0. && ready)
            .with(Button::Cancel, menu),
        ..Default::default()
    }
}

#[derive(Default)]
struct Branch {
    pages: BTreeMap<(u64, usize), String>,
    choices: BTreeSet<u64>,
    menus: BTreeSet<String>,
    shops: BTreeSet<resonance_content::menu_data::world_map::ShopKey>,
    chosen: Vec<u8>,
    alternatives: VecDeque<Vec<u8>>,
    ticks: u32,
}

impl Branch {
    /// Follow the fixed prefix, then queue one path for each untried answer.
    fn observe(&mut self, field: &mut FieldSession, font: &BitmapFont, path: &[u8]) -> Result<()> {
        for page in field.dialogue.values().filter(|page| !page.closed) {
            let key = (page.operation.id(), page.page);
            let current = page.current();
            // The dialogue player validates controller prompts against the input
            // atlas. Only text glyphs need an entry in the bitmap font.
            for glyph in &current.glyphs {
                let c = glyph.character;
                ensure!(
                    glyph.input_glyph.is_some()
                        || matches!(c, '\n' | '\r' | '\u{c}')
                        || font.glyphs.contains_key(&c),
                    "uncooked glyph {c:?} in {:?}",
                    current.text()
                );
            }
            self.pages.insert(key, current.text());
        }
        for choice in field.events.world.choices.values_mut() {
            if !choice.operation.is_pending() || !self.choices.insert(choice.operation.id()) {
                continue;
            }
            let Some(lines) = choice.selection.lines_mut() else {
                continue;
            };
            let depth = self.chosen.len();
            ensure!(depth < 32, "event choice path exceeds 32 decisions");
            let options = lines.first_line..=lines.last_line;
            let selected = path.get(depth).copied().unwrap_or(lines.first_line);
            ensure!(
                options.contains(&selected),
                "choice branch changed unexpectedly"
            );
            if depth >= path.len() {
                for alternative in options.filter(|&answer| answer != selected) {
                    let mut next = self.chosen.clone();
                    next.push(alternative);
                    self.alternatives.push_back(next);
                }
            }
            self.chosen.push(selected);
            lines.selected_line = selected;
        }
        if let Some(menu) = &field.menu {
            self.menus.insert(format!("{:?}", menu.page()));
        }
        if let Some(shop) = field.shop() {
            self.shops.insert(shop.id.clone());
        }
        Ok(())
    }
    fn run(
        &mut self,
        target: Target,
        field: &mut FieldSession,
        audio: &mut Playback,
        package: &new_game::FieldPackage,
        font: &BitmapFont,
        path: &[u8],
    ) -> Result<()> {
        target.start(field)?;
        let entry = matches!(target, Target::Entry);
        if entry && field.checkpoint().is_ok() {
            return audio.finish();
        }
        let mut last_progress = None;
        let mut progress_tick = 0;
        while self.ticks < EVENT_LIMIT {
            self.observe(field, font, path)?;
            field.step(prompt(field, self.ticks, 0.))?;
            self.ticks += 1;
            check_effects(field, package)?;
            audio.step(field)?;
            // Looping music and idle animations do not count as event
            // progress. Spoken PCM, text reveal and scripted motion do.
            let world = &field.events.world;
            let progress = (
                self.chosen.len(),
                field.story_progress()?,
                world.input_enabled,
                field
                    .dialogue
                    .values()
                    .filter(|page| !page.closed)
                    .map(|page| {
                        (
                            page.operation.id(),
                            page.page,
                            page.visible,
                            page.voice_finished(),
                        )
                    })
                    .collect::<Vec<_>>(),
                audio.voice_position(),
                world
                    .field_camera
                    .as_ref()
                    .and_then(|camera| camera.motion.as_ref())
                    .map(|motion| (motion.position.value, motion.angles.value, motion.fov.value)),
                world
                    .actors
                    .iter()
                    .filter(|(_, actor)| !world.input_enabled && actor.motion.is_some())
                    .map(|(&id, actor)| (id, actor.position, actor.heading))
                    .collect::<Vec<_>>(),
            );
            if last_progress.as_ref() != Some(&progress) {
                last_progress = Some(progress);
                progress_tick = self.ticks;
            }
            ensure!(
                self.ticks - progress_tick < STALL_LIMIT,
                "event made no presentation progress for thirty seconds: {:?}",
                field.events.pending_operations()
            );
            if let Some(camera) = &world.field_camera {
                ensure!(
                    camera
                        .position
                        .iter()
                        .chain(&camera.target)
                        .all(|v| v.is_finite())
                        && (1. ..179.).contains(&camera.fov_degrees())
                        && camera.position != camera.target,
                    "invalid field camera at tick {}",
                    field.events.tick()
                );
            }
            if (field.player_has_control() && (!entry || field.checkpoint().is_ok()))
                || world.field_transition.is_some()
            {
                return audio.finish();
            }
        }
        anyhow::bail!(
            "event exceeded ten minutes: {:?}",
            field.events.pending_operations()
        )
    }
}
fn check_effects(field: &FieldSession, package: &new_game::FieldPackage) -> Result<()> {
    let effects = &package.effects;
    let files = &package.menu.files;
    let world = &field.events.world;
    if !world.emotes.is_empty() {
        files.read(&effects.emote_texture)?;
    }
    for billboard in world.effects.billboards.values() {
        if let Some(index) = billboard.palette {
            ensure!(
                effects.palette.get(usize::from(index)).is_some(),
                "uncooked effect palette {index}"
            );
        }
        let texture = effects
            .sprites
            .get(&billboard.recipe)
            .map(|r| &r.texture)
            .with_context(|| {
                format!(
                    "uncooked emitted billboard {} at tick {}",
                    billboard.recipe, world.tick
                )
            })?;
        files.read(texture)?;
    }

    Ok(())
}

fn floor_area(points: &[[f32; 3]; 3]) -> f32 {
    let [a, b, c] = *points;
    ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs()
}
