//! Oracle-only input pins. Current cooked documents use the production readers;
//! original byte identities belong to independent evidence, never to mod files.
use super::{Observation, Witness, random_inputs::Pin};
use anyhow::{Context as ContextExt, Result, ensure};
use resonance_content::battle_effect::{EffectOperation, ParticleBirth, ScheduledEvent};
use resonance_content::requirements;
use resonance_content::{
    action, arte, battle_effect, battle_scene, diagnostics::Diagnostics, media,
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::Arc};

/// Current rules and their selected dependencies retain separate identities.
pub(super) struct EnemyEvidence {
    pub rules: resonance_content::battle_enemy::document::Rules,
    pub actions: resonance_content::resources::Catalogue<action::Definition>,
    spells: BTreeMap<arte::document::Key, action::Key>,
}

impl EnemyEvidence {
    pub fn track(
        &self,
        row: usize,
    ) -> Result<Option<&resonance_content::battle_action::EnemyExecution>> {
        let row = self
            .rules
            .actions
            .rows
            .get(row)
            .context("missing enemy action row")?;
        Ok(super::enemy_track(row.execution.as_ref(), &self.actions))
    }

    pub fn spell_scene(&self, row: usize) -> Option<&battle_scene::document::Key> {
        let spell = self
            .rules
            .actions
            .rows
            .get(row)?
            .execution
            .as_ref()?
            .spell()?;
        let action = self.actions.get(self.spells.get(spell)?).ok()?;
        let action::Execution::Cast { release } = &action.execution else {
            return None;
        };
        match release.as_ref() {
            action::Release::Scene { scene } => Some(scene),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Evidence {
    version: u32,
    pub entry: String,
    files: BTreeMap<String, Pin>,
    /// The selected clip, sprite region or clock is pinned independently of shared bytes.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    media: BTreeMap<String, Pin>,
    source: Pin,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    source_inputs: BTreeMap<String, Pin>,
    /// Observer-only original pool selections, indexed by the current prepared template.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    effect_templates: Option<Vec<Vec<usize>>>,
}

impl media::Reader for &Evidence {
    fn read(&mut self, name: &str) -> Result<Arc<[u8]>> {
        Evidence::read(self, name)
    }

    fn resolve(&mut self, name: &str) -> Result<media::Binding> {
        Evidence::resolve(self, name)
    }
}

impl Evidence {
    pub fn is_declared(&self) -> bool {
        self.version == 1
            && resonance_content::library::validate_path(&self.entry).is_ok()
            && self.files.contains_key(&self.entry)
            && self.source.sha256.len() == 64
            && self
                .source
                .sha256
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit())
    }
    pub fn parse(value: &serde_json::Value) -> Result<Self> {
        let evidence: Self = serde_json::from_value(value.clone())?;
        evidence.validate()?;
        Ok(evidence)
    }

    pub fn validate(&self) -> Result<()> {
        requirements!("unsupported named-content evidence version" => self.version == 1);
        resonance_content::library::validate_path(&self.entry)?;
        ensure!(
            self.files.contains_key(&self.entry),
            "unpinned evidence entry {}",
            self.entry
        );
        for path in self.files.keys() {
            resonance_content::library::validate_path(path)?;
        }
        for name in self.media.keys() {
            media::validate_name(name)?;
        }
        for pin in self.source_inputs.values() {
            pin.read_bytes()?;
        }
        Ok(())
    }

    fn resolve(&self, name: &str) -> Result<media::Binding> {
        media::validate_reference(name)?;
        if !name.contains('#') {
            return Ok(media::Binding::file(name));
        }
        let pin = self
            .media
            .get(name)
            .with_context(|| format!("unpinned media binding {name}"))?;
        serde_json::from_slice(&pin.read_bytes()?)
            .with_context(|| format!("decode media binding {name}"))
    }

    pub fn read(&self, name: &str) -> Result<Arc<[u8]>> {
        requirements!("invalid current content evidence" =>
            self.version == 1, self.files.contains_key(&self.entry)
        );
        let binding = self.resolve(name)?;
        ensure!(
            binding.silence().is_none(),
            "silent recording {name} has no file"
        );
        let path = binding.source.as_str();
        resonance_content::library::validate_path(path)?;
        Ok(self
            .files
            .get(path)
            .with_context(|| format!("unpinned current evidence resource {path}"))?
            .read_bytes()?
            .into())
    }

    pub fn source(&self) -> Result<Vec<u8>> {
        requirements!("invalid current content evidence" =>
            self.version == 1, self.files.contains_key(&self.entry)
        );
        self.source.read_bytes()
    }

    pub fn source_digest(&self) -> Result<&str> {
        self.source()?;
        Ok(&self.source.sha256)
    }

    pub fn scene(&self) -> Result<(battle_scene::Scene, battle_effect::SourceBank)> {
        let key = battle_scene::document::Key::new(
            self.entry
                .strip_suffix("/scene.jsonc")
                .context("scene evidence must name its scene.jsonc entry")?,
        )?;
        let (scene, bank) = battle_scene::document::read(&key, &Diagnostics::new(true), self)?;
        Ok((
            scene,
            bank.context("native scene evidence requires its declared effects bank")?,
        ))
    }

    pub fn current_template(&self, original: usize) -> Result<u64> {
        let templates = self
            .effect_templates
            .as_ref()
            .context("missing observed template bindings")?;
        resolve_template(templates, original)
    }

    pub fn scene_bank(
        &self,
        effects: &Self,
        range: [usize; 2],
    ) -> Result<(battle_scene::Scene, battle_effect::SourceBank)> {
        self.includes(effects)?;
        self.contains_source(effects, range)?;
        let (scene, bank) = self.scene()?;
        requirements!("registered effects do not belong to the current scene" =>
            scene.effects.as_deref()==Some(effects.entry.as_str())
        );
        Ok((scene, bank))
    }

    pub fn source_template(&self, member: usize) -> Result<usize> {
        self.effect_templates
            .as_ref()
            .and_then(|templates| templates.get(member))
            .and_then(|aliases| aliases.first())
            .copied()
            .context("effect evidence lacks an original template binding")
    }

    pub fn effects(&self) -> Result<battle_effect::SourceBank> {
        battle_effect::document::read(&self.entry, &Diagnostics::new(true), self)
    }

    pub fn registered_effect(
        &self,
        setup: &serde_json::Value,
    ) -> Result<battle_effect::SourceBank> {
        let observed = Self::parse(&setup["effect_inputs"][&self.entry])?;
        requirements!("effect source differs from independently captured evidence" =>
            self.source_digest()? == observed.source_digest()?
        );
        self.includes(&observed)?;
        observed.includes(self)?;
        requirements!("original effect bindings differ" =>
            self.effect_templates == observed.effect_templates
        );
        self.effects()
    }

    pub(super) fn json<T: serde::de::DeserializeOwned>(&self, path: &str) -> Result<T> {
        resonance_content::library::decode(&self.read(path)?)
    }

    pub fn formation(&self, original: u16) -> Result<resonance_content::battle_rules::Formation> {
        let bindings: resonance_content::resources::NativeBindings<
            resonance_content::battle_rules::Formation,
        > = self.json("bindings/formations.jsonc")?;
        requirements!("formation evidence does not match original selector" =>
            bindings.target(original.into())?.entry_path() == self.entry
        );
        self.json(&self.entry)
    }

    pub fn verify_catalogue(&self, trace: &super::Trace) -> Result<()> {
        let pin: Pin = serde_json::from_value(trace.setup["catalogue"].clone())?;
        requirements!("enemy catalogue and selected dependencies disagree" =>
            pin.read_bytes()?.as_slice() == self.read(&self.entry)?.as_ref()
        );
        Ok(())
    }

    pub fn enemy(
        &self,
        id: u16,
    ) -> Result<(
        EnemyEvidence,
        resonance_content::model_preview::ModelPreview,
    )> {
        use resonance_content::{
            battle_enemy::document as enemy, battle_model, model_preview::document as previews,
        };
        let mappings: resonance_content::resources::NativeBindings<enemy::Entry> =
            self.json(enemy::MAPPINGS)?;
        requirements!("enemy evidence does not match its machine ID" =>
            mappings.target(u32::from(id))?.entry_path() == self.entry
        );
        let entry: enemy::Entry = self.json(&self.entry)?;
        let artwork = entry.artwork.context("enemy evidence has no artwork")?;
        let rules = entry.rules;
        let mut keys = rules
            .actions
            .rows
            .iter()
            .filter_map(|row| row.execution.as_ref()?.action().cloned())
            .collect::<std::collections::BTreeSet<_>>();
        let mut spells = BTreeMap::new();
        for key in rules.spells() {
            let arte: arte::document::Entry = self.json(&key.entry_path())?;
            keys.insert(arte.action.clone());
            spells.insert(key.clone(), arte.action);
        }
        let actions = resonance_content::resources::Catalogue::new(
            keys.into_iter()
                .map(|key| Ok((key.clone(), self.json(&key.entry_path())?)))
                .collect::<Result<Vec<_>>>()?,
        )?;
        let mut preview = previews::read(&artwork.preview.entry_path(), |path| self.read(path))?;
        previews::prepare(&mut preview, self)?;
        preview.validate()?;
        battle_model::Rig::from_glb(&self.read(&preview.parts[0].scene.mesh)?, &artwork.body)?;
        requirements!("enemy evidence declares a populated motion as empty" =>
            preview.parts[0]
                .scene
                .clips
                .iter()
                .all(|clip| !rules.null_motions.contains(&clip.resource_slot))
        );
        Ok((
            EnemyEvidence {
                rules,
                actions,
                spells,
            },
            preview,
        ))
    }

    pub fn recoil(&self) -> Result<resonance_content::battle_recoil::Table> {
        requirements!("wrong current recoil entry" =>
            self.entry == resonance_content::battle_recoil::PATH
        );
        self.json(&self.entry)
    }

    pub fn projectiles(&self) -> Result<resonance_content::battle_projectile::Table> {
        requirements!("wrong current projectile entry" =>
            self.entry == resonance_content::battle_projectile::PATH
        );
        self.json(&self.entry)
    }

    /// A subresource proof must refer to the same captured current documents.
    pub fn includes(&self, child: &Self) -> Result<()> {
        requirements!("evidence metadata generations differ" =>
            self.source_inputs.iter().all(|(path, pin)| child
                .source_inputs
                .get(path)
                .is_some_and(|other| pin.sha256 == other.sha256))
        );
        for (pins, required) in [(&self.files, &child.files), (&self.media, &child.media)] {
            for (name, pin) in required {
                requirements!("evidence snapshots disagree at {name}" =>
                    pins.get(name)
                        .is_some_and(|parent| parent.sha256 == pin.sha256)
                );
            }
        }
        Ok(())
    }

    /// Range proof is ordinary byte slicing, with no original-format parser.
    pub fn contains_source(&self, child: &Self, range: [usize; 2]) -> Result<()> {
        let source = self.source()?;
        let child = child.source()?;
        requirements!("original child evidence differs from its parent byte range" =>
            source.get(range[0]..range[1]) == Some(child.as_slice())
        );
        Ok(())
    }
}

/// A stored spell must belong to the selected actor in the captured battle.
pub(super) fn registered_spell(
    source: &super::Trace,
    native: &super::Trace,
    expected: Option<&battle_scene::document::Key>,
) -> Result<Option<battle_scene::Scene>> {
    let Some([registration]) = source.setup["stored_scenes"]["registrations"]
        .as_array()
        .map(Vec::as_slice)
    else {
        return Ok(None);
    };
    if registration["kind"] != "spell" || registration["physical_release"] != false {
        return Ok(None);
    }
    requirements!("spell registration differs" =>
        source.setup["stored_scenes"] == native.setup["stored_scenes"]
    );
    let Some(slot) = source.setup.source_slot(&source.setup["owner"]) else {
        return Ok(None);
    };
    let address = &registration["owner"];
    let owns = |actors: &Vec<serde_json::Value>| {
        select!(actors, slot, address = *address).next().is_some()
    };
    if !address.is_u64()
        || !source.setup["initial_battle"]["actors"]
            .as_array()
            .is_some_and(owns)
    {
        return Ok(None);
    }
    if let Some(scene) = expected {
        // The native selector belongs to the observed registration. The action names a scene.
        let evidence = Evidence::parse(&registration["scene"])?;
        let bindings: resonance_content::resources::NativeBindings<
            battle_scene::document::Definition,
        > = evidence.json(battle_scene::document::TECHNIQUES)?;
        let original = serde_json::from_value(registration["native"].clone())?;
        if evidence.entry != scene.entry_path() || bindings.find(original) != Some(scene) {
            return Ok(None);
        }
    }
    Ok(Some(registered_scene(registration)?.0))
}

pub(super) fn registered_scene(
    registration: &serde_json::Value,
) -> Result<(battle_scene::Scene, battle_effect::SourceBank)> {
    let scene = Evidence::parse(&registration["scene"])?;
    let effects = Evidence::parse(&registration["effects"])?;
    requirements!("registered scene original byte identities differ" =>
        registration["package_sha256"] == scene.source_digest()?,
        registration["bank_sha256"] == effects.source_digest()?
    );
    scene.scene_bank(&effects, registration.read("effects_range")?)
}

/// Spawn indices ignore sounds, motion changes and other non-emitting operations.
pub(super) fn spawns(events: &[ScheduledEvent]) -> impl Iterator<Item = (u32, u8, &ParticleBirth)> {
    events.iter().filter_map(|event| match &event.operation {
        EffectOperation::Spawn {
            particle, birth, ..
        } => Some((event.at, *particle, birth.as_ref())),
        _ => None,
    })
}

pub(super) fn single_birth(events: &[ScheduledEvent]) -> Option<(u8, &ParticleBirth)> {
    let (at, particle, birth) = spawns(events).next()?;
    (events.len() == 1 && at == 0).then_some((particle, birth))
}

/// Match against the same prepared declarations as playback. Keep numeric
/// selectors in the observation only, never decode an intermediate JSON bank.
pub(super) fn static_model(
    bank: &battle_effect::SourceBank,
    member: u64,
) -> Result<(&battle_effect::ParticleTemplate, u8)> {
    let Some(battle_effect::declaration::Declaration::ModelParticle {
        template, binding, ..
    }) = bank.actors.get(usize::try_from(member)?)
    else {
        anyhow::bail!("effect {member} is not a model particle")
    };
    ensure!(
        binding.animation.is_none(),
        "effect {member} has an animated model"
    );
    Ok((template, binding.slot))
}

pub(super) fn technique(trace: &super::Trace, original: u16) -> Result<serde_json::Value> {
    let evidence = Evidence::parse(&trace.setup["technique_content"])?;
    let bindings: resonance_content::resources::NativeBindings<
        resonance_content::arte::document::Entry,
    > = evidence.json("bindings/artes.jsonc")?;
    let entry: serde_json::Value =
        evidence.json(&bindings.target(original.into())?.entry_path())?;
    Ok(entry["rules"].clone())
}

pub(super) fn selected_enemy(trace: &super::Trace) -> Result<EnemyEvidence> {
    let id = trace
        .case
        .split(':')
        .nth(1)
        .context("missing enemy selector")?
        .parse()?;
    let evidence = Evidence::parse(&trace.setup["enemy_content"])?;
    evidence.verify_catalogue(trace)?;
    Ok(evidence.enemy(id)?.0)
}

/// Native constants identify observed behaviors; the editable bank uses local names.
/// Resolve that relationship from the external observation receipt only.
pub(super) fn template_member(trace: &super::Trace, bank: &str, original: usize) -> Result<u64> {
    let receipts = trace.setup["effect_inputs"]
        .as_object()
        .context("missing effect observations")?;
    let receipt = receipts
        .values()
        .filter(|value| value["source"]["sha256"] == bank)
        .witness("missing unique effect observation")?;
    resolve_template(&receipt.read::<Vec<_>>("effect_templates")?, original)
}

fn resolve_template(aliases: &[Vec<usize>], original: usize) -> Result<u64> {
    let (index, _) = aliases
        .iter()
        .enumerate()
        .filter(|(_, ids)| ids.contains(&original))
        .witness("missing unique current template for observed behavior")?;
    Ok(index as u64)
}
