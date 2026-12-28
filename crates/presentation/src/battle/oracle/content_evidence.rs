//! Oracle-only input pins. Current cooked documents use the production readers;
//! original byte identities belong to independent evidence, never to mod files.
use super::random_inputs::Pin;
use anyhow::{Context as ContextExt, Result, ensure};
use resonance_content::{battle_effect, battle_scene, diagnostics::Diagnostics, media};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::Arc};

/// Current rules and their selected dependencies retain separate identities.
#[derive(Serialize)]
pub(super) struct EnemyEvidence {
    pub rules: resonance_content::battle_enemy::document::Rules,
    pub actions: BTreeMap<resonance_content::action::Key, resonance_content::action::Definition>,
    pub native_executions: BTreeMap<
        resonance_content::action::Key,
        Arc<resonance_content::battle_action::EnemyExecution>,
    >,
}

impl EnemyEvidence {
    pub fn native_execution(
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
            .and_then(|key| self.native_executions.get(key))
            .map(AsRef::as_ref))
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
        ensure!(
            evidence.version == 1,
            "unsupported named-content evidence version"
        );
        resonance_content::library::validate_path(&evidence.entry)?;
        ensure!(
            evidence.files.contains_key(&evidence.entry),
            "unpinned evidence entry {}",
            evidence.entry
        );
        for path in evidence.files.keys() {
            resonance_content::library::validate_path(path)?;
        }
        for name in evidence.media.keys() {
            media::validate_name(name)?;
        }
        for pin in evidence.source_inputs.values() {
            pin.read_bytes()?;
        }
        Ok(evidence)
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
        let (scene, bank) =
            battle_scene::document::read(&self.entry, &Diagnostics::new(true), self)?;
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
        ensure!(
            mappings.target(u32::from(id))?.entry_path() == self.entry,
            "enemy evidence does not match its machine ID"
        );
        let entry: enemy::Entry = self.json(&self.entry)?;
        let artwork = entry.artwork.context("enemy evidence has no artwork")?;
        let rules = entry.rules;
        let mut actions = BTreeMap::new();
        let mut native_executions = BTreeMap::new();
        for key in rules
            .actions
            .rows
            .iter()
            .filter_map(|row| row.execution.as_ref())
        {
            if actions.contains_key(key) {
                continue;
            }
            let action: resonance_content::action::Definition = self.json(&key.entry_path())?;
            if let resonance_content::action::Execution::NativeEnemy {
                original_enemy,
                attack,
            } = &action.execution
            {
                let bindings: resonance_content::resources::NativeBindings<enemy::NativeActions> =
                    self.json(enemy::NATIVE_ACTIONS)?;
                let native: enemy::NativeActions =
                    self.json(&bindings.target(u32::from(*original_enemy))?.entry_path())?;
                native_executions.insert(
                    key.clone(),
                    native
                        .0
                        .get(attack)
                        .context("missing selected native enemy execution")?
                        .clone(),
                );
            }
            actions.insert(key.clone(), action);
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
                native_executions,
            },
            preview,
        ))
    }

    pub fn recoil(&self) -> Result<serde_json::Value> {
        ensure!(
            self.entry == resonance_content::battle_recoil::PATH,
            "wrong current recoil entry"
        );
        let declaration: resonance_content::battle_rules::Recoil = self.json(&self.entry)?;
        Ok(serde_json::to_value(declaration.prepare()?)?)
    }

    pub fn projectiles(&self) -> Result<serde_json::Value> {
        ensure!(
            self.entry == resonance_content::battle_projectile::PATH,
            "wrong current projectile entry"
        );
        let table: resonance_content::battle_projectile::Table = self.json(&self.entry)?;
        ensure!(
            table.version == resonance_content::battle_projectile::VERSION,
            "unsupported observed projectile table"
        );
        Ok(serde_json::to_value(table)?)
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

pub(super) fn enemy_rules(
    trace: &super::Trace,
) -> Result<resonance_content::battle_enemy::document::Rules> {
    ensure!(
        trace.case.starts_with("enemy:"),
        "enemy rules require an original enemy binding"
    );
    let pin: Pin = serde_json::from_value(trace.setup["catalogue"].clone())?;
    let bytes = pin.read_bytes()?;
    let entry: resonance_content::battle_enemy::document::Entry =
        resonance_content::library::decode(&bytes)?;
    Ok(entry.rules)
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

pub(super) fn enemy_execution(
    trace: &super::Trace,
    row: usize,
) -> Result<Option<serde_json::Value>> {
    let id = trace
        .case
        .split(':')
        .nth(1)
        .context("missing enemy selector")?
        .parse()?;
    let evidence = Evidence::parse(&trace.setup["enemy_content"])?;
    let pin: Pin = serde_json::from_value(trace.setup["catalogue"].clone())?;
    ensure!(
        pin.read_bytes()?.as_slice() == evidence.read(&evidence.entry)?.as_ref(),
        "enemy catalogue and selected dependencies disagree"
    );
    let (enemy, _) = evidence.enemy(id)?;
    enemy
        .native_execution(row)?
        .map(serde_json::to_value)
        .transpose()
        .map_err(Into::into)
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
