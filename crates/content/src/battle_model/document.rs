//! Named battle bodies and their context-specific motion banks.
use super::*;
use crate::media::Reader;

pub mod enemy;
pub mod trails;
pub use trails::{TrailDefinition, TrailStyle};
#[cfg(test)]
mod tests;

#[symphonia_script::asset(sparse, strict)]
pub struct Model {
    pub attachment_nodes: BTreeMap<u8, String>,
    /// Layers with their own motion clock and rig; all others use the first layer.
    pub independent_layers: BTreeSet<u16>,
    #[required]
    pub layers: Vec<crate::model_preview::PreviewPart>,
}

impl TryFrom<ModelPart> for Model {
    type Error = anyhow::Error;
    fn try_from(model: ModelPart) -> Result<Self> {
        Ok(Self {
            attachment_nodes: model.rig.attachment_names()?,
            independent_layers: model.layer_skeletons.into_keys().collect(),
            layers: model.layers,
        })
    }
}

impl Model {
    pub fn prepare(mut self, mut read: impl Reader) -> Result<ModelPart> {
        for layer in &mut self.layers {
            prepare_part(layer, &mut read)?;
        }
        self.assemble()
    }

    /// Assemble only the rigs needed by these prepared layers. Geometry, rest
    /// transforms and attachment sampling have one editable owner: the GLB.
    fn assemble(self) -> Result<ModelPart> {
        (!self.layers.is_empty()).require("empty battle model")?;
        let primary = &self.layers[0].scene;
        (!self.independent_layers.contains(&primary.resource))
            .require("primary layer cannot be independent")?;
        let rig = Rig::bind(primary.captured_skeleton()?, &self.attachment_nodes)?;
        let mut layer_skeletons = BTreeMap::new();
        for resource in self.independent_layers {
            let mut matching = self
                .layers
                .iter()
                .filter(|layer| layer.scene.resource == resource);
            let layer = matching.next().context("independent layer is absent")?;
            matching
                .next()
                .is_none()
                .require("independent layer is ambiguous")?;
            layer_skeletons.insert(resource, layer.scene.captured_skeleton()?);
        }
        Ok(ModelPart {
            rig,
            layer_skeletons,
            layers: self.layers,
        })
    }
}

#[symphonia_script::asset(sparse(trails, uv_animation), strict)]
#[serde(bound(deserialize = "M: Deserialize<'de>, T: Deserialize<'de>"))]
pub struct WeaponDefinition<M = Model, T = TrailDefinition> {
    pub parts: BTreeMap<u8, M>,
    pub trails: BTreeMap<u8, T>,
    pub uv_animation: BTreeMap<u8, AttachmentAnimation>,
}

resource_paths!(WeaponDefinition as EquipmentKey; "equipment_model", "meshes/equipment", "equipment.jsonc");

/// Capture the actual selected model. Item emptiness and physical equipment kind
/// belong to the caller's declared Item metadata, not to this model resource.
pub fn capture_equipment(snapshot: &mut Snapshot, key: &EquipmentKey) -> Result<Weapon> {
    let definition = snapshot.capture_resource(key)?;
    let path = key.entry_path();
    let policy = snapshot.diagnostics.clone();
    let weapon = read_weapon(definition, &policy, &mut *snapshot).with_context(|| path.clone())?;
    snapshot.textures(&path, weapon.parts.values(), &policy)?;
    Ok(weapon)
}

/// A missing mesh can only be recovered when the whole preview is optional.
/// Texture and motion failures are independent of the underlying geometry.
impl Snapshot<'_> {
    /// Effect banks, equipment, and scene weapons share traversal order.
    pub(crate) fn textures<'m>(
        &mut self,
        path: &str,
        models: impl Iterator<Item = &'m SharedPart>,
        diagnostics: &Diagnostics,
    ) -> Result<()> {
        let textures = models
            .flat_map(|model| &model.layers)
            .flat_map(|layer| &layer.scene.textures);
        self.images(path, textures, diagnostics)
    }

    fn images<'m>(
        &mut self,
        path: &str,
        textures: impl IntoIterator<Item = &'m String>,
        diagnostics: &Diagnostics,
    ) -> Result<()> {
        for texture in textures {
            let result = self.read(texture, ASSET_LIMIT);
            self.check()?;
            diagnostics.attempt(path, result)?;
        }
        self.check()
    }

    pub(crate) fn scene(&mut self, path: &str, part: &mut crate::ScenePart) -> Result<()> {
        self.mesh(path, part)?;
        self.assets(path, part)
    }
    fn mesh(&mut self, path: &str, part: &mut crate::ScenePart) -> Result<()> {
        let mesh = self
            .read(&part.mesh, ASSET_LIMIT)
            .with_context(|| format!("{path} mesh {}", part.mesh))?;
        part.prepare_bones(mesh).with_context(|| path.to_owned())
    }
    fn assets(&mut self, path: &str, part: &mut crate::ScenePart) -> Result<()> {
        part.validate_textures(&mut *self)
            .and_then(|_| part.validate(|_| true))
            .with_context(|| path.to_owned())?;
        self.images(path, &part.textures, &self.diagnostics.clone())?;
        let mut slots = BTreeSet::new();
        let mut sources = crate::MotionSources::new();
        for clip in &mut part.clips {
            slots
                .insert((clip.animation_resource, clip.resource_slot))
                .require_with(|| format!("duplicate battle motion slot in {path}"))?;
            let bound = clip.prepare(&part.geometry, &mut *self, &mut sources);
            self.check()?;
            self.diagnostics.attempt(&clip.motion, bound)?;
        }
        self.check()
    }

    fn parts(&mut self, path: &str, parts: &mut [crate::ScenePart]) -> Result<()> {
        parts.iter_mut().try_for_each(|part| self.scene(path, part))
    }
}

/// A scene-owned temporary weapon uses the same editable model bindings as an
/// equipment weapon, without inventing an equipment item ID.
pub fn read_weapon(
    definition: WeaponDefinition,
    diagnostics: &Diagnostics,
    mut read: impl Reader,
) -> Result<Weapon> {
    let parts: BTreeMap<u8, SharedPart> = definition
        .parts
        .into_iter()
        .map(|(slot, model)| Ok((slot, model.prepare(&mut read)?.into())))
        .collect::<Result<_>>()?;
    let trails = trails::prepare_trails(definition.trails, &parts, diagnostics, |path| {
        read.read(path)
    })?;
    Ok(Weapon {
        parts,
        trails,
        uv_animation: definition.uv_animation,
    })
}

/// Derive timing from current clips; runtime admission checks indexed rig and
/// attachment compatibility. Image payload errors remain independently optional.
pub fn prepare_part(
    part: &mut crate::model_preview::PreviewPart,
    mut read: impl Reader,
) -> Result<()> {
    part.prepare_mesh(&mut read)?;
    part.scene.prepare_motions(read, "decode battle motion")?;
    part.scene.validate(|_| true)?;
    part.selected_clip()?;
    Ok(())
}

#[symphonia_script::asset(sparse(null_motions), omit_none, strict)]
#[serde(bound(deserialize = "B: Deserialize<'de> + Default, W: Deserialize<'de>"))]
pub struct PartyDefinition<B = BTreeMap<u8, String>, W = crate::field::document::ModelKey> {
    #[serde(default, rename = "attachment_nodes")]
    pub body: B,
    pub parts: Vec<crate::ScenePart>,
    pub null_motions: BTreeSet<u16>,
    pub wings: Option<W>,
    pub weapon_prop: Option<WeaponProp>,
    pub victory: crate::battle_victory::document::Selection,
}

/// Costume-owned visual replacement selected at encounter entry. Combat
/// attributes and inventory continue to use the equipped item.
#[symphonia_script::asset(strict, Copy, PartialEq, Eq)]
pub struct WeaponProp<I = EquipmentKey> {
    pub equipment: I,
    pub minimum_game_clears: u8,
    pub one_in: std::num::NonZeroU16,
}

pub type PartyKey = crate::resources::Key<PartyDefinition>;

impl crate::resources::Resource for PartyDefinition {
    resource_paths!("party_model", "battle/party", "party.jsonc");

    fn validate(&self) -> Result<()> {
        if let Some(prop) = &self.weapon_prop {
            (prop.minimum_game_clears <= 100).require("invalid costume weapon prop clear count")?;
        }
        (!self.parts.is_empty()).require("party model needs at least one GLB part")?;
        for part in &self.parts {
            crate::library::validate_path(&part.mesh)?;
        }
        Ok(())
    }
}

pub fn capture_party(snapshot: &mut Snapshot, key: &PartyKey) -> Result<Party> {
    let path = key.entry_path();
    let definition = snapshot.capture_resource(key)?;
    crate::library::validate_path(&definition.victory.file)?;
    (!definition.victory.costume.is_empty())
        .require_with(|| format!("empty victory costume in {path}"))?;
    let mut parts = definition.parts;
    (!parts.is_empty()).require_with(|| format!("party has no model parts in {path}"))?;
    snapshot.parts(&path, &mut parts)?;
    let body =
        Rig::bind(parts[0].captured_skeleton()?, &definition.body).with_context(|| path.clone())?;
    parts
        .iter()
        .flat_map(|part| &part.clips)
        .all(|clip| !definition.null_motions.contains(&clip.resource_slot))
        .require_with(|| format!("party motion is both empty and populated in {path}"))?;
    let wings = if let Some(key) = &definition.wings {
        let path = key.entry_path();
        snapshot.preload(&path, |snapshot| {
            let mut parts = snapshot.capture_resource(key)?.parts;
            (!parts.is_empty()).require_with(|| format!("invalid party model in {path}"))?;
            snapshot.parts(&path, &mut parts)?;
            (parts.len() == 1).require_with(|| format!("party wings need one model in {path}"))?;
            Ok(parts.remove(0))
        })?
    } else {
        None
    };
    snapshot.check()?;
    Ok(Party {
        victory: definition.victory,
        body,
        parts,
        wings,
        null_motions: definition.null_motions,
        weapon_prop: definition.weapon_prop,
    })
}
