//! Stored Steam spell, skill and combination packages into shared scene owners.
use crate::{
    battle_effects, battle_projectiles::scene_hit, effect_atlas, pe, preview_model, source::Source,
    ui_images,
};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    battle_effect::document::Artwork,
    battle_scene::{
        self, SceneProjectile,
        document::{self, Definition, Key},
    },
    font::UiTexture,
    resources::NativeBindings,
};
use resonance_importer::{
    authoring, battle_effect_media::effect_model, battle_projectiles::scene_record,
    battle_trails::Palette, output,
};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

mod actions;
mod settings;
pub(crate) fn unison_points(image: &pe::Image, native: u16) -> Result<Vec<[f32; 3]>> {
    settings::unison_points::read(image, native)
}

pub(super) fn member(bytes: &[u8], field: usize) -> Result<Option<&[u8]>> {
    ensure!(
        bytes.len() >= 0x1b0 && (4..0x1b0).contains(&field) && field.is_multiple_of(4),
        "invalid scene pointer directory"
    );
    let start = pe::word(bytes, field)? as usize;
    if start == 0 {
        return Ok(None);
    }
    ensure!(
        (0x1b0..bytes.len()).contains(&start),
        "scene member pointer exceeds package"
    );
    let end = (4..0x1b0)
        .step_by(4)
        .map(|at| pe::word(bytes, at).map(|v| v as usize))
        .collect::<Result<Vec<_>>>()?
        .into_iter()
        .filter(|&at| at > start)
        .min()
        .unwrap_or(bytes.len());
    Ok(Some(
        bytes
            .get(start..end)
            .context("scene member exceeds package")?,
    ))
}

fn reference(bytes: &[u8], field: usize) -> Result<Option<&str>> {
    member(bytes, field)?
        .map(|bytes| pe::string(bytes, 0))
        .transpose()
}

fn projectiles(
    source: &Source,
    bytes: &[u8],
    image: &pe::Image,
    id: u16,
) -> Result<Vec<SceneProjectile>> {
    let Some(rows) = member(bytes, 0x18c)? else {
        return Ok(Vec::new());
    };
    let parameters = member(bytes, 0x190)?.context("scene contacts have no parameters")?;
    let start = pe::word(parameters, 0)? as usize;
    let end = pe::word(parameters, 4)? as usize;
    let rules = parameters
        .get(start..end)
        .context("scene contacts exceed parameters")?;
    ensure!(rules.len().is_multiple_of(28), "misaligned scene contacts");
    let length = rows.len() / 400 * 400;
    ensure!(
        length > 0 && (length == rows.len() || length.next_multiple_of(32) == rows.len()),
        "misaligned scene projectile member"
    );
    let reset = f64::from_le_bytes(image.slice(0x882b38, 8)?.try_into()?) as f32;
    rows[..length]
        .chunks_exact(400)
        .enumerate()
        .map(|(index, row)| {
            let mut projectile = scene_record(row, reset)?;
            // Skill-local banks are the same stored-scene scope in the cooked format.
            if id < 200 {
                let bindings = &mut projectile.bindings;
                for effect in [&mut bindings.birth_effect, &mut bindings.trail_effect] {
                    if effect.bank == 8 {
                        effect.bank = 6;
                    }
                }
            }
            let kind = resonance_importer::battle_party_native::damage_kind(row[17])?;
            let mut hit_errors = BTreeMap::new();
            let mut hits = rules
                .chunks_exact(28)
                .enumerate()
                .map(|(index, rule)| match scene_hit(rule, row[19], id < 200) {
                    Ok(mut hit) => {
                        hit.kind = kind;
                        Some(hit)
                    }
                    Err(error) => {
                        hit_errors.insert(index, format!("{error:#}"));
                        None
                    }
                })
                .collect::<Vec<_>>();
            // Spell callbacks that replace the primary hit carry that
            // selection in their individual contact records.
            let selected = usize::from(row[18]);
            let selected = if matches!(id, 305..=308 | 311) && hits.len() == 1 && selected == 1 {
                0
            } else {
                selected
            };
            if index == 1
                && u32::from(id)
                    == pe::word(image.slice(0x8d84b0 + 51 * 96 + 0x58, 4)?, 0)?
                        .checked_add(1)
                        .context("invalid Grand Fall bank")?
            {
                ensure!(
                    selected == 1 && hits.len() == 1,
                    "Grand Fall projectile contacts changed"
                );
                let usual = source.require("btlusual.pac")?;
                let actions = crate::package::Package::parse(&usual)?
                    .member(8)?
                    .context("missing martial directory")?;
                let offset = pe::word(actions, 4 + 51 * 4)? as usize;
                let member = actions.get(offset..).context("missing Grand Fall action")?;
                hits.push(Some(crate::battle_callbacks::grand_fall_hit(member, row)?));
            }
            let hit = hits.get(selected).copied().flatten();
            let unsupported_reason = if hit.is_none() && !hits.is_empty() {
                Some(format!(
                    "scene contact {selected}: {}",
                    hit_errors
                        .get(&selected)
                        .map(String::as_str)
                        .unwrap_or("absent rule")
                ))
            } else {
                None
            };
            Ok(SceneProjectile {
                projectile,
                hit,
                hits,
                hit_errors,
                unsupported_reason,
            })
        })
        .collect()
}

fn crimson_equipped_axe(image: &pe::Image, bank: &[u8]) -> Result<()> {
    // Native skill 254 (shared catalogue 261) loads Presea's current primary
    // weapon into common model 14. Encounter preparation supplies that dynamic
    // dependency through the same equipped-weapon binding as Colette's chakram.
    ensure!(
        pe::word(image.slice(0x8d84b0 + 254 * 96 + 0x58, 4)?, 0)? + 1 == 5
            && image.slice(0x444786, 2)? == [0xb1, 0x07]
            && image.slice(0x4447c5, 6)? == [0x8d, 0xb2, 0xb0, 0x27, 0x01, 0x00]
            && image.slice(0x4447cb, 5)? == [0xe8, 0xb0, 0x88, 0x03, 0x00]
            && image.slice(0x47d0c9, 3)? == [0x80, 0xf9, 0x07],
        "Crimson Devastation current-axe callback changed"
    );
    let actors = pe::word(bank, 8)? as usize;
    for index in [41, 42] {
        let row = bank
            .get(actors + index * 360..actors + (index + 1) * 360)
            .context("missing Crimson Devastation axe particle")?;
        ensure!(
            row[0] == 3 && row[2] == 0 && row[220] == 14,
            "Crimson Devastation current-axe particle changed"
        );
    }
    Ok(())
}

type Audio<'a> =
    dyn Fn(resonance_content::battle_voice::Sound) -> Result<resonance_content::sound::Key> + 'a;
type Voice<'a> = dyn Fn(u32) -> Result<resonance_content::sound::Key> + 'a;

// Several independent scenes ship identical portraits under different names.
// Keep their image order local to each package and share only the bitmap.
#[derive(Default)]
struct Portraits(BTreeMap<(u32, u32, [u8; 32]), UiTexture>);

impl Portraits {
    fn read(
        &mut self,
        source: &Source,
        library: &Path,
        bytes: &[u8],
        owner: &str,
    ) -> Result<Option<battle_scene::Texture>> {
        let mut images = Vec::new();
        for field in [0x194, 0x198, 0x19c] {
            // A weapon model may be embedded between portrait references.
            let Some(name) = member(bytes, field)?
                .and_then(|part| part.split(|&byte| byte == 0).next())
                .filter(|name| {
                    name.get(name.len().saturating_sub(9)..)
                        .is_some_and(|suffix| suffix.eq_ignore_ascii_case(b".totexb_d"))
                })
            else {
                if field == 0x194 {
                    return Ok(None);
                }
                continue;
            };
            let pixels = ui_images::read(source, std::str::from_utf8(name)?)?;
            let key = (
                pixels.width(),
                pixels.height(),
                Sha256::digest(pixels.as_raw()).into(),
            );
            let image = match self.0.entry(key) {
                std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
                std::collections::btree_map::Entry::Vacant(entry) => {
                    let (_, slug) = owner.rsplit_once('/').context("missing scene name")?;
                    let path = format!("battle/cutins/{slug}-{}.ktx2", images.len());
                    entry.insert(ui_images::write(library, &path, &pixels)?)
                }
            };
            images.push(image.clone());
        }
        Ok(Some(battle_scene::Texture {
            images,
            sampler: Default::default(),
        }))
    }
}

fn cook_one(
    source: &Source,
    library: &Path,
    image: &pe::Image,
    (atlases, residents): (&effect_atlas::Directory, &BTreeMap<u8, String>),
    portraits: &mut Portraits,
    (id, key, palette): (u16, &Key, &Palette),
    audio: &Audio<'_>,
) -> Result<()> {
    let owner = key.as_str();
    let pointer = pe::word(image.slice(0x8e98a8 + u32::from(id) * 4, 4)?, 0)?;
    let bytes = source.require(image.text(pointer)?)?;
    let bank = member(&bytes, 4)?.context("stored scene has no effects")?;
    let mut effects =
        battle_effects::decode_including(bank, &[], &[], battle_effects::bind_stride)?;
    let mut models = BTreeMap::new();
    for slot in 0..16 {
        let Some(body) = reference(&bytes, 12 + slot * 4)? else {
            continue;
        };
        let mut motions = Vec::new();
        for motion in 0..4 {
            if let Some(name) = reference(&bytes, 0x8c + slot * 16 + motion * 4)? {
                motions.push((motion as u16, name.to_owned()));
            }
        }
        let label = format!("{owner}/models/model-{slot}");
        let (scene, mut native) =
            preview_model::part(source, library, body, &label, "body", &motions)?;
        battle_effects::normalize_model_color(library, &scene, &mut native)?;
        let mut layers = vec![scene];
        if let Some(outline) = reference(&bytes, 0x4c + slot * 4)? {
            let (mut scene, _) =
                preview_model::part(source, library, outline, &label, "outline", &motions)?;
            crate::actor_model::style_outline(&mut scene, resonance_content::CullFace::Front);
            layers.push(scene);
        }
        models.insert(slot as u8, effect_model(layers));
    }
    if id == 5 {
        crimson_equipped_axe(image, bank)?;
        ensure!(
            !models.contains_key(&14),
            "current axe overlaps a local scene model"
        );
    }
    let slots = effects
        .templates
        .iter()
        .filter_map(|declaration| declaration.particle_visual().ok()?.texture.slot())
        .collect::<BTreeSet<_>>();
    let mut textures = BTreeMap::new();
    let mut sheets = effect_atlas::Sheets::new(owner);
    for slot in slots {
        let resource = if slot == 6 {
            reference(&bytes, 8)?.context("scene atlas is absent")?
        } else {
            residents
                .get(&slot)
                .context("unbound scene resident atlas")?
        };
        let texture = effect_atlas::cook(
            source,
            &mut sheets,
            &mut effects,
            resource,
            atlases.get(resource),
            slot,
            effect_atlas::Layer::Color,
        )?;
        textures.insert(slot, vec![texture]);
    }
    sheets.write(library)?;
    effects.artwork = Some(Artwork { textures, models });
    battle_effects::bind_scene_opacity(&mut effects)?;
    let path = format!("{owner}/effects.jsonc");
    output::json(&library.join(&path), &effects)?;
    let parameters = member(&bytes, 0x190)?;
    let mut scene = Definition {
        effects: Some(path),
        unison: None,
        cutin: portraits.read(source, library, &bytes, owner)?,
        weapon: None,
        projectiles: projectiles(source, &bytes, image, id)?,
        actions: BTreeMap::new(),
        actions_error: None,
        duration: parameters
            .map(|p| pe::half(p, 16))
            .transpose()?
            .unwrap_or(0),
        stage_color: None,
        camera: None,
        caster_protection: None,
        recovery: None,
        spell_recipe: None,
        spell_reservation: None,
        effect_paths: Vec::new(),
    };
    settings::bind(source, image, id, &mut scene, audio)?;
    if id >= 300 {
        match parameters.map(actions::read).transpose() {
            Ok(Some(actions)) => scene.actions = actions,
            Ok(None) => {}
            Err(error) => scene.actions_error = Some(format!("{error:#}")),
        }
        for (variant, action) in &scene.actions {
            if let battle_scene::SceneAction::Unsupported { reason } = action {
                eprintln!("  Stored scene {id} participant {variant} unavailable: {reason}");
            }
        }
        if let Some(reason) = &scene.actions_error {
            eprintln!("  Stored scene {id} participant table unavailable: {reason}");
        }
    }
    for field in [0x194, 0x198] {
        let Some(part) = member(&bytes, field)? else {
            continue;
        };
        let external;
        let bytes = if (5..=7).contains(&pe::word(part, 0)?) {
            part
        } else {
            let name = pe::string(part, 0)?;
            if !name.to_ascii_lowercase().ends_with(".pac") {
                continue;
            }
            external = source.require(name)?;
            &external
        };
        ensure!(
            scene.weapon.is_none(),
            "stored scene has multiple temporary weapons"
        );
        let mut weapon =
            crate::equipment::package(source, library, bytes, &format!("{owner}/weapon"), &[])?;
        palette.assign(weapon.trails.values_mut());
        scene.weapon = Some(weapon);
    }
    output::resource(library, key, &scene)
}

/// Summon announcements and Holy Judgment reveal localized captions.
pub(crate) fn localized(source: &Source, english: &Path, stage: &Path) -> Result<()> {
    let image = source.executable.as_ref();
    let audio = resonance_importer::battle_audio::sound_keys(english)?;
    for id in (284..=293u16).chain([296]) {
        let key: Key = authoring::native_key(english, document::TECHNIQUES, u32::from(id))?;
        let mut scene: Definition = authoring::read_json(english, &key.entry_path())?;
        settings::bind(source, image, id, &mut scene, &audio)?;
        output::resource(stage, &key, &scene)?;
    }
    Ok(())
}

#[derive(Default)]
pub(crate) struct Skills {
    pub(crate) by_arte: BTreeMap<u32, Key>,
    packages: BTreeMap<u16, Key>,
}

/// Artes sharing a physical package use its first owner's stable scene key.
pub(crate) fn skills(image: &pe::Image) -> Result<Skills> {
    let mut skills = Skills::default();
    for (id, row) in crate::techniques::technique_rows(image)? {
        let slot = pe::word(row, 0x58)?;
        if slot == 0 {
            continue;
        }
        let physical = u16::try_from(slot.checked_add(1).context("invalid skill slot")?)?;
        let logical = crate::techniques::logical_id(id.into());
        let technique = crate::techniques::logical_key(logical)?;
        let (_, name) = technique
            .as_str()
            .rsplit_once('/')
            .context("missing skill arte name")?;
        let owner = skills
            .packages
            .entry(physical)
            .or_insert(Key::new(format!("battle/skills/{name}-{logical:04}"))?);
        skills.by_arte.insert(logical, owner.clone());
    }
    Ok(skills)
}

pub(crate) fn cook(source: &Source, library: &Path) -> Result<()> {
    let image = source.executable.as_ref();
    let atlases = effect_atlas::Directory::read(image)?;
    let residents = effect_atlas::residents(source, image)?;
    let scenes: NativeBindings<Definition> = authoring::read_json(library, document::TECHNIQUES)?;
    let skills = skills(image)?;
    let mut work = skills.packages;
    for (id, key) in scenes.iter() {
        ensure!(
            work.insert(id.try_into()?, key.clone()).is_none(),
            "skill owner crosses category"
        );
    }
    // Some native callbacks load a package directly rather than through an
    // inventory arte row (including the last stored skill package).
    for physical in 2..=9u16 {
        if pe::word(image.slice(0x8e98a8 + u32::from(physical) * 4, 4)?, 0)? != 0 {
            work.entry(physical).or_insert(Key::new(format!(
                "battle/skills/packages/package-{physical:03}"
            ))?);
        }
    }
    let audio = resonance_importer::battle_audio::sound_keys(library)?;
    let palette = Palette::read(library)?;
    let mut portraits = Portraits::default();
    let mut failures = Vec::new();
    for (id, owner) in work {
        let result = cook_one(
            source,
            library,
            image,
            (&atlases, &residents),
            &mut portraits,
            (id, &owner, &palette),
            &audio,
        );
        if let Err(error) = result {
            eprintln!("  Stored scene {id} ({owner}): {error:#}");
            failures.push(id);
        }
    }
    output::json(
        &library.join(document::SKILLS),
        &NativeBindings::new(skills.by_arte)?,
    )?;
    ensure!(
        failures.is_empty(),
        "stored scenes remain unconverted: {failures:?}"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires RESONANCE_TEST_STEAM with the installed martial and scene banks"]
    fn grand_fall_uses_its_martial_contact_for_the_second_projectile() -> Result<()> {
        let source = crate::tests::english_source()?;
        let image = source.executable.as_ref();
        let rows = projectiles(source, &source.require("BTLskill_002.pac")?, image, 3)?;
        let [first, falling] = rows.as_slice() else {
            anyhow::bail!("unexpected Grand Fall projectiles")
        };
        assert!(first.hit.is_some() && falling.hit.is_some());
        assert_ne!(first.hit, falling.hit);
        assert_eq!(falling.hit, falling.hits[1]);
        assert!(falling.unsupported_reason.is_none());
        Ok(())
    }

    #[test]
    #[ignore = "requires RESONANCE_TEST_LIBRARY with cooked ordinary/combination scene owners"]
    fn cooked_ordinary_and_combination_scenes_prepare_shared_artwork() -> Result<()> {
        let library = crate::tests::cooked_library()?;
        let diagnostics = resonance_content::diagnostics::Diagnostics::new(true);
        for id in [201, 213, 251, 301, 321] {
            let (scene, bank) = document::capture(
                &mut library.snapshot(),
                document::Kind::Technique,
                id,
                &diagnostics,
                &|| false,
            )
            .with_context(|| format!("prepare stored scene {id}"))?;
            ensure!(
                !bank.programs.is_empty(),
                "stored scene lost its effect programs"
            );
            if id == 213 {
                ensure!(
                    !scene.projectiles.is_empty(),
                    "ordinary casting scene lost its contacts"
                );
            }
            if id == 301 {
                ensure!(
                    scene.weapon.is_some() && !scene.actions.is_empty(),
                    "combination scene lost weapon or participant tracks"
                );
            }
        }
        Ok(())
    }
}
