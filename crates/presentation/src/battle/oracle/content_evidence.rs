//! Oracle-only input pins. Current cooked documents use the production readers;
//! original byte identities belong to independent evidence, never to mod files.
use super::random_inputs::Pin;
use anyhow::{Context as ContextExt, Result, ensure};
use resonance_content::{
    action, arte, battle_effect, battle_scene, diagnostics::Diagnostics, media,
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::Arc};

/// Current rules and their selected dependencies retain separate identities.
pub(super) struct EnemyEvidence {
    pub rules: resonance_content::battle_enemy::document::Rules,
    pub actions: BTreeMap<action::Key, action::Definition>,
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
        Ok(row
            .execution
            .as_ref()
            .and_then(|choice| choice.action())
            .and_then(|key| self.actions.get(key))
            .and_then(action::Definition::enemy))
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
        let action = self.actions.get(self.spells.get(spell)?)?;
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
        ensure!(
            self.version == 1,
            "unsupported named-content evidence version"
        );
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
        ensure!(
            self.version == 1 && self.files.contains_key(&self.entry),
            "invalid current content evidence"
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
        ensure!(
            self.version == 1 && self.files.contains_key(&self.entry),
            "invalid current content evidence"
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
        let (index, _) = super::exactly_one(
            templates
                .iter()
                .enumerate()
                .filter(|(_, aliases)| aliases.contains(&original)),
        )
        .context("missing unique current template for observed behavior")?;
        Ok(index as u64)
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
        ensure!(
            self.source_digest()? == observed.source_digest()?,
            "effect source differs from independently captured evidence"
        );
        self.includes(&observed)?;
        observed.includes(self)?;
        ensure!(
            self.effect_templates == observed.effect_templates,
            "original effect bindings differ"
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
        ensure!(
            bindings.target(original.into())?.entry_path() == self.entry,
            "formation evidence does not match original selector"
        );
        self.json(&self.entry)
    }

    pub fn verify_catalogue(&self, trace: &super::Trace) -> Result<()> {
        let pin: Pin = serde_json::from_value(trace.setup["catalogue"].clone())?;
        ensure!(
            pin.read_bytes()?.as_slice() == self.read(&self.entry)?.as_ref(),
            "enemy catalogue and selected dependencies disagree"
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
            resources::Resource,
        };
        let mappings: resonance_content::resources::NativeBindings<enemy::Entry> =
            self.json(enemy::MAPPINGS)?;
        ensure!(
            mappings.target(u32::from(id))?.entry_path() == self.entry,
            "enemy evidence does not match its machine ID"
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
        let mut actions = BTreeMap::new();
        for key in keys {
            let action: action::Definition = self.json(&key.entry_path())?;
            action.validate()?;
            actions.insert(key, action);
        }
        let mut preview = previews::read(&artwork.model.entry_path(), |path| self.read(path))?;
        previews::prepare(&mut preview, self)?;
        preview.validate()?;
        battle_model::Rig::from_glb(
            &self.read(&preview.parts[0].scene.mesh)?,
            &artwork.attachment_nodes,
        )?;
        ensure!(
            preview.parts[0]
                .scene
                .clips
                .iter()
                .all(|clip| !rules.null_motions.contains(&clip.resource_slot)),
            "enemy evidence declares a populated motion as empty"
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
        ensure!(
            self.entry == resonance_content::battle_recoil::PATH,
            "wrong current recoil entry"
        );
        let declaration: resonance_content::battle_rules::Recoil = self.json(&self.entry)?;
        declaration.prepare()
    }

    pub fn projectiles(&self) -> Result<resonance_content::battle_projectile::Table> {
        ensure!(
            self.entry == resonance_content::battle_projectile::PATH,
            "wrong current projectile entry"
        );
        self.json(&self.entry)
    }

    /// A subresource proof must refer to the same captured current documents.
    pub fn includes(&self, child: &Self) -> Result<()> {
        ensure!(
            self.source_inputs.iter().all(|(path, pin)| child
                .source_inputs
                .get(path)
                .is_some_and(|other| pin.sha256 == other.sha256)),
            "evidence metadata generations differ"
        );
        for (pins, required) in [(&self.files, &child.files), (&self.media, &child.media)] {
            for (name, pin) in required {
                ensure!(
                    pins.get(name)
                        .is_some_and(|parent| parent.sha256 == pin.sha256),
                    "evidence snapshots disagree at {name}"
                );
            }
        }
        Ok(())
    }

    /// Range proof is ordinary byte slicing, with no original-format parser.
    pub fn contains_source(&self, child: &Self, range: [usize; 2]) -> Result<()> {
        let source = self.source()?;
        let child = child.source()?;
        ensure!(
            source.get(range[0]..range[1]) == Some(child.as_slice()),
            "original child evidence differs from its parent byte range"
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
    ensure!(
        source.setup["stored_scenes"] == native.setup["stored_scenes"],
        "spell registration differs"
    );
    let Some(slot) = source.setup["source_actor_map"]
        .as_array()
        .and_then(|actors| {
            actors
                .iter()
                .find(|actor| actor["actor"] == source.setup["owner"])
                .and_then(|actor| actor["source_slot"].as_u64())
        })
    else {
        return Ok(None);
    };
    if !source.setup["initial_battle"]["actors"]
        .as_array()
        .is_some_and(|actors| {
            actors.iter().any(|actor| {
                actor["slot"] == slot
                    && actor["address"] == registration["owner"]
                    && actor["address"].is_u64()
            })
        })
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
    ensure!(
        registration["package_sha256"] == scene.source_digest()?
            && registration["bank_sha256"] == effects.source_digest()?,
        "registered scene original byte identities differ"
    );
    scene.includes(&effects)?;
    scene.contains_source(
        &effects,
        serde_json::from_value(registration["effects_range"].clone())?,
    )?;
    let (document, bank) = scene.scene()?;
    ensure!(
        document.effects.as_deref() == Some(effects.entry.as_str()),
        "registered effects do not belong to the current scene"
    );
    Ok((document, bank))
}

pub(super) fn effect_value(bank: battle_effect::SourceBank) -> Result<serde_json::Value> {
    let art = bank
        .art
        .map(|art| serde_json::json!({"textures": art.textures, "models": art.models}));
    Ok(serde_json::json!({"programs": bank.programs, "actors": bank.actors, "art": art}))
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
    let receipt = super::exactly_one(
        receipts
            .values()
            .filter(|value| value["source"]["sha256"] == bank),
    )
    .context("missing unique effect observation")?;
    let templates = receipt["effect_templates"]
        .as_array()
        .context("missing observed template bindings")?;
    let index = super::exactly_one(templates.iter().enumerate().filter(|(_, aliases)| {
        aliases
            .as_array()
            .is_some_and(|ids| ids.iter().any(|id| id.as_u64() == Some(original as u64)))
    }))
    .context("missing unique current template for observed behavior")?
    .0;
    Ok(index as u64)
}
