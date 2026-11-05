//! Stored Steam spell, skill and combination packages into shared scene owners.
use crate::{
    authoring, battle_effect_media::effect_model, battle_projectiles::scene_record,
    battle_trails::Palette, output,
};
use crate::{
    battle_audio::Audio,
    battle_effects::{self, AtlasBank, Atlases},
    battle_projectiles::scene_hit,
    package::{scene_member as member, scene_reference as reference},
    pe, preview_model,
    source::Source,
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
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, path::Path};

mod actions;
mod settings;
pub(crate) use settings::unison_points;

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
    let rules = crate::le::section(parameters, 0, "scene contacts exceed parameters")?;
    ensure!(rules.len().is_multiple_of(28), "misaligned scene contacts");
    let size = rows.len();
    let (rows, padding) = rows.as_chunks::<400>();
    let length = size - padding.len();
    ensure!(
        !rows.is_empty() && (padding.is_empty() || length.next_multiple_of(32) == size),
        "misaligned scene projectile member"
    );
    let reset = image.double_as_float(0x882b38)?;
    // A hit rule's damage kind and recoil come from each projectile. Decode
    // everything else once, including failures for unselected hit variants.
    let mut hit_errors = BTreeMap::new();
    let hits = rules
        .as_chunks::<28>()
        .0
        .iter()
        .enumerate()
        .map(|(index, rule)| match scene_hit(rule, 0, id < 200) {
            Ok(hit) => Some(hit),
            Err(error) => {
                hit_errors.insert(index, format!("{error:#}"));
                None
            }
        })
        .collect::<Vec<_>>();
    rows.iter()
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
            let kind = crate::battle_party_native::damage_kind(row[17])?;
            let mut hits = hits.clone();
            for hit in hits.iter_mut().flatten() {
                hit.kind = kind;
                hit.recoil = row[19];
            }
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
                    == image
                        .word(0x8d84b0 + 51 * 96 + 0x58)?
                        .checked_add(1)
                        .context("invalid Grand Fall bank")?
            {
                ensure!(
                    selected == 1 && hits.len() == 1,
                    "Grand Fall projectile contacts changed"
                );
                let actions = source.battle()?.data(8, "missing martial directory")?;
                let offset = pe::word(actions, 4 + 51 * 4)? as usize;
                let member = actions.get(offset..).context("missing Grand Fall action")?;
                hits.push(Some(crate::battle_callbacks::grand_fall_hit(member, row)?));
            }
            Ok(SceneProjectile {
                projectile,
                default_hit: (!hits.is_empty()).then_some(selected),
                hits,
                hit_errors: hit_errors.clone(),
            })
        })
        .collect()
}

fn crimson_equipped_axe(image: &pe::Image, bank: &[u8]) -> Result<()> {
    // Native skill 254 (shared catalogue 261) loads Presea's current primary
    // weapon into common model 14. Encounter preparation supplies that dynamic
    // dependency through the same equipped-weapon binding as Colette's chakram.
    ensure!(
        image.word(0x8d84b0 + 254 * 96 + 0x58)? + 1 == 5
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
    atlases: &Atlases<'_>,
    portraits: &mut Portraits,
    (id, key, palette): (u16, &Key, &Palette),
    audio: &Audio<'_>,
) -> Result<()> {
    let owner = key.as_str();
    let pointer = image.word(0x8e98a8 + u32::from(id) * 4)?;
    let bytes = source.require(image.text(pointer)?)?;
    let bank = member(&bytes, 4)?.context("stored scene has no effects")?;
    let mut effects =
        battle_effects::decode_including(bank, &[], &[], battle_effects::bind_stride)?;
    let mut models = BTreeMap::new();
    for slot in 0..16 {
        let Some(body) = reference(&bytes, 12 + slot * 4)? else {
            continue;
        };
        let motions =
            preview_model::motions(4, |motion| reference(&bytes, 0x8c + slot * 16 + motion * 4))?;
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
    let textures = atlases.textures(owner, &mut effects, AtlasBank::Scene(&bytes))?;
    effects.artwork = Some(Artwork { textures, models });
    battle_effects::bind_scene_opacity(&mut effects)?;
    let path = format!("{owner}/effects.jsonc");
    output::json(&library.join(&path), &effects)?;
    let parameters = member(&bytes, 0x190)?;
    let mut scene = Definition {
        effects: Some(path),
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
        recovery: Vec::new(),
        spell_recipe: None,
        spell_reservation: None,
        effect_paths: Vec::new(),
    };
    settings::bind(source, id, &mut scene, audio)?;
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
    let scenes: NativeBindings<Definition> = authoring::read_json(english, document::TECHNIQUES)?;
    for id in (284..=293u16).chain([296]) {
        let key = scenes.target(id.into())?;
        let mut scene: Definition = authoring::read_json(english, &key.entry_path())?;
        settings::localize_caption(source, id, &mut scene)?;
        output::resource(stage, key, &scene)?;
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

pub(crate) fn cook(source: &Source, library: &Path, audio: &Audio<'_>) -> Result<()> {
    let image = source.executable.as_ref();
    let atlases = Atlases::read(source, library)?;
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
        if image.word(0x8e98a8 + u32::from(physical) * 4)? != 0 {
            work.entry(physical).or_insert(Key::new(format!(
                "battle/skills/packages/package-{physical:03}"
            ))?);
        }
    }
    let palette = Palette::read(library)?;
    let mut portraits = Portraits::default();
    let mut failures = Vec::new();
    for (id, owner) in work {
        let result = cook_one(
            source,
            library,
            image,
            &atlases,
            &mut portraits,
            (id, &owner, &palette),
            audio,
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
        assert_eq!(falling.default_hit, Some(1));
        assert_ne!(first.hit(None)?, falling.hit(None)?);
        assert_eq!(falling.hit(None)?, falling.hit(Some(1))?);
        Ok(())
    }

    #[test]
    #[ignore = "requires RESONANCE_TEST_LIBRARY with cooked ordinary/combination scene owners"]
    fn cooked_ordinary_and_combination_scenes_prepare_shared_artwork() -> Result<()> {
        let library = crate::tests::cooked_library()?;
        let diagnostics = resonance_content::diagnostics::Diagnostics::new(true);
        let bindings = library.document::<NativeBindings<Definition>>(document::TECHNIQUES)?;
        for id in [201, 213, 251, 301, 321] {
            let key = bindings.target(id)?;
            let (scene, bank) =
                document::capture(&mut library.snapshot(), key, &diagnostics, &|| false)
                    .with_context(|| format!("prepare stored scene {key}"))?;
            let bank = bank.with_context(|| format!("missing effects for {key}"))?;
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
