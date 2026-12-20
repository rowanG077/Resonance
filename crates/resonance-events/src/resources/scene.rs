//! Build the models, animation slots and selector bindings a script can use.
//! Field entry, runtime additions and battle events share the same model rules.
use super::*;
use resonance_content::{
    SceneClip, ScenePart,
    field::{ActorAssets, FieldAssets, FieldModel, LOCAL_MODEL_RESOURCES, settings::Settings},
    prepared::Files,
};

fn service_animation(model: &ScenePart, resource: u32, declared: &SceneClip) -> Result<Animation> {
    // A field can replace a bank's file or reuse it in a different bank.
    let clip = model
        .clips
        .iter()
        .find(|clip| {
            clip.animation_resource == declared.animation_resource
                && clip.resource_slot == declared.resource_slot
        })
        .context("missing prepared service motion")?;
    let (source, resource) = match clip.animation_resource {
        Some(id) => (AnimationSource::Resource, id),
        None => (AnimationSource::Model, resource),
    };
    Ok(Animation {
        source,
        ..Animation::new(resource, clip.resource_slot, clip.duration_ticks(), 0)
    })
}

impl ResourceLibrary {
    pub fn field(assets: &FieldAssets, files: &Files) -> Result<Self> {
        let library = files.library().context("field namespace is missing")?;
        let effects = &library.document::<Settings>(&assets.effects)?.effects;
        let mut resources = Self {
            content: library.clone().into(),
            dynamic_resources: assets.dynamic_resources,
            local_resources: assets.local_resources.clone(),
            joint_mappings: assets.joint_mappings.clone(),
            memory_circle_text: assets.save_point.clone(),
            blink: Some(assets.blink.clone()),
            single_tick_column_stacks: effects.single_tick_column_stacks,
            halve_actor_tint_writes: effects.halve_actor_tint_writes,
            particle_only_actor_blend: effects.particle_only_actor_blend,
            texture_animations: assets.texture_animations.clone(),
            field_wind: assets.environment.wind.clone(),
            doors: assets.doors.clone(),
            camera_tracks: assets.camera_tracks.clone(),
            particles: assets
                .particles
                .iter()
                .map(|(&id, recipe)| (id, ParticleKind::Flutter(recipe.clone())))
                .collect(),
            ..Default::default()
        };
        let mut bind = |id: u32, kind| {
            resources.bindings.insert(id as i32, (kind, id));
        };
        for &id in assets.camera_tracks.keys() {
            bind(id, ResourceKind::Camera);
        }
        for geometry in &assets.unbound_geometry {
            bind(geometry.resource, ResourceKind::UnboundGeometry);
        }
        for &id in assets.overlays.keys() {
            bind(id as u32, ResourceKind::Overlay);
        }
        resources.locators.insert(24);
        resources.bind_models(assets, files, assets.models())?;
        Ok(resources)
    }

    pub fn extend_field(
        &mut self,
        assets: &FieldAssets,
        files: &Files,
        selection: &ResourceSelection,
        changed: &[Arc<ActorAssets>],
    ) -> Result<()> {
        if let ResourceSelection::NativeCamera { resource, .. } = selection {
            self.camera_tracks
                .insert(*resource, assets.camera_tracks[resource].clone());
            self.bindings
                .entry(*resource as i32)
                .or_insert((ResourceKind::Camera, *resource));
        } else {
            self.bind_models(assets, files, changed.iter().map(|a| FieldModel::Actor(a)))?;
            self.memory_circle_text = assets.save_point.clone();
        }
        Ok(())
    }

    fn bind_models<'a>(
        &mut self,
        assets: &FieldAssets,
        files: &Files,
        models: impl Iterator<Item = FieldModel<'a>>,
    ) -> Result<()> {
        let catalogue = files.catalogue::<Model>()?;
        let mut motions = BTreeMap::new();
        for entry in models {
            let (resource, parts) = entry.parts();
            let (primary, rest) = parts.split_first().context("character has no model")?;
            let kind = match entry {
                FieldModel::Actor(_) => ModelKind::Actor,
                FieldModel::Scenery(_) => ModelKind::Scenery,
            };
            let model = self.bind_model(resource, primary, rest, kind)?;
            model.attachments =
                resonance_content::field::attachments::read(primary, &mut motions, files)?;
            if let FieldModel::Actor(actor) = entry {
                let (key, declaration) = catalogue.entry(resource as usize)?;
                model.key = Some(key.clone());
                model.character = actor.character.clone();
                model.native_resource = actor.native_resource;
                model.collision = Arc::new(actor.collision.clone());
                model
                    .hidden_nodes
                    .extend(actor.hidden_nodes.iter().copied());
                for (&role, binding) in &declaration.service_motions {
                    let declared = declaration
                        .parts
                        .first()
                        .and_then(|part| part.clips.iter().find(|clip| binding.matches(clip)))
                        .context("missing declared service motion")?;
                    let animation = service_animation(primary, resource, declared)
                        .with_context(|| format!("model {key} service_motions.{role:?}"))?;
                    model.service_motions.insert(role, animation);
                }
            }
        }
        for (&original, &handle) in &assets.model_bindings {
            let model = self.models.get_mut(&handle).with_context(|| {
                format!(
                    "original model {original:#x} refers to an unprepared model handle {handle}"
                )
            })?;
            // Field-local models get their selector from this scene's bindings.
            // Ring contacts use it to distinguish assemblies from individual targets.
            if LOCAL_MODEL_RESOURCES.contains(&original) && model.native_resource.is_none() {
                Arc::make_mut(model).native_resource = Some(original);
            }
            self.bindings
                .insert(original as i32, (ResourceKind::Model, handle));
        }
        Ok(())
    }

    pub fn battle_event(
        scene: &resonance_content::battle_event::Scene,
        files: &Files,
    ) -> Result<Self> {
        let blink = scene
            .blink
            .clone()
            .context("battle event has no captured blink cycle")?;
        blink.validate()?;
        let library = files.library().context("battle event namespace missing")?;
        library.validate_message_names(files.diagnostics())?;
        let mut resources = Self {
            content: library.clone().into(),
            joint_mappings: scene.joint_mappings.clone(),
            blink: Some(blink),
            ..Default::default()
        };
        for (&resource, model) in &scene.actors {
            let mut rig = Inputs::new(model.skeleton.clone())?;
            let (part, rest) = model
                .parts
                .split_first()
                .context("battle event actor lacks body")?;
            part.matches_skeleton(&model.skeleton)
                .require("battle event body bindings differ")?;
            for (index, clip) in part.clips.iter().enumerate() {
                let motion = part.motion_for_skeleton(index, files, &rig.skeleton)?;
                rig.bind(clip.animation_resource, clip.resource_slot, motion)?;
            }
            resources
                .bind_model(resource, part, rest, ModelKind::Battle)?
                .attachments = Some(rig);
        }
        Ok(resources)
    }

    pub fn bind_model(
        &mut self,
        owner: u32,
        primary: &ScenePart,
        other_parts: &[ScenePart],
        kind: ModelKind,
    ) -> anyhow::Result<&mut ModelResource> {
        let battle = kind == ModelKind::Battle;
        let actor = kind != ModelKind::Scenery;
        let mut model = ModelResource {
            reset_pose: !battle && primary.reset_pose,
            names: primary.bone_names.clone(),
            has_eyes: actor
                && primary
                    .appearance
                    .as_ref()
                    .is_some_and(|a| a.eyes.is_some()),
            toon_lighting: actor
                && std::iter::once(primary)
                    .chain(other_parts)
                    .any(|p| p.outline_color.is_some()),
            ..Default::default()
        };
        // A field's external bank can also target secondary parts. Only the
        // primary body supplies local slots and battle event controllers.
        let external = other_parts
            .iter()
            .flat_map(|p| &p.clips)
            .filter(|clip| !battle && clip.animation_resource.is_some());
        for clip in primary.clips.iter().chain(external) {
            let slot = clip.resource_slot;
            let duration = clip.duration_ticks();
            if let Some(bank) = clip.animation_resource {
                if battle {
                    self.bindings
                        .insert(bank as i32, (ResourceKind::Animation, bank));
                }
                let clips = self.animations.entry(bank).or_default();
                let key = (bank, slot);
                if actor && self.scenery_slots.remove(&key) {
                    clips.insert(slot, duration);
                }
                let shared = clips.entry(slot).or_insert_with(|| {
                    if !actor {
                        self.scenery_slots.insert(key);
                    }
                    duration
                });
                if !actor || duration != *shared {
                    (!battle).require("inconsistent battle event animation duration")?;
                    model.bank_durations.insert(key, duration);
                }
            } else {
                let previous = model.clips.insert(slot, duration);
                (!battle || previous.is_none()).require("duplicate battle event model clip")?;
            }
        }
        // Field actors acquire aliases from the field's own model bindings.
        if kind != ModelKind::Actor {
            self.bindings
                .insert(owner as i32, (ResourceKind::Model, owner));
        }
        let slot = self.models.entry(owner).insert_entry(Arc::new(model));
        Ok(Arc::make_mut(slot.into_mut()))
    }
}
