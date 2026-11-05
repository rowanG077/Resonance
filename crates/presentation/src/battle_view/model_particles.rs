//! Shared model recipes and reusable render objects for live particles.
use super::*;
use crate::{model_asset::Skin, native::MeshMaterial3d};
use resonance_battle::ParticleFrame;
use resonance_battle::ResourceId;

#[derive(Clone, Copy, Debug, Default, serde::Serialize)]
pub(crate) struct Stats {
    pub templates: usize,
    pub active_particles: usize,
    pub active_draws: usize,
    pub active_joints: usize,
    pub retained_draws: usize,
    pub retained_joints: usize,
    pub created_draws: usize,
    pub created_joints: usize,
}

#[derive(Clone, Copy)]
struct Pose {
    bone: Option<usize>,
    suffix: Mat4,
}

impl Pose {
    fn sample(self, world: Mat4, bones: &[Matrix]) -> Result<GlobalTransform> {
        let bone = self.bone.map_or(Ok(Mat4::IDENTITY), |index| {
            bones
                .get(index)
                .map(Mat4::from_cols_array_2d)
                .context("model particle draw bone outside sampled pose")
        })?;
        let matrix = world * bone * self.suffix;
        ensure!(matrix.is_finite(), "invalid model particle transform");
        Ok(GlobalTransform::from(bevy::math::Affine3A::from_mat4(
            matrix,
        )))
    }
}

struct DrawRecipe {
    mesh: Handle<Mesh>,
    pose: Pose,
    skin: Option<Skin>,
    base: TitleSurface,
    styles: BTreeMap<ModelStyle, TitleSurface>,
    order: u32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TemplateState {
    Pending,
    Ready,
    Disabled,
}

struct Template {
    sources: Vec<(PartSource, usize)>,
    required_bones: usize,
    suppressed: BTreeSet<usize>,
    joints: Vec<Pose>,
    draws: Vec<DrawRecipe>,
    state: TemplateState,
}

struct Draw {
    entity: Entity,
    material: Handle<TitleSurface>,
}

#[derive(Default)]
struct Instance {
    draws: Vec<Draw>,
    joints: Vec<Entity>,
    style: Option<ModelStyle>,
}

/// A live particle owns its draws and joints directly. Retirement moves them
/// back to the same pool, so a rigid model can immediately reuse a skin draw.
#[derive(Default)]
pub(super) struct Pool {
    pub(super) placement: Option<effects::Placement>,
    templates: BTreeMap<ResourceId, Template>,
    active: BTreeMap<(ParticleId, ResourceId), Instance>,
    idle: Instance,
    retired: Vec<Instance>,
    held_pose: Vec<(Entity, GlobalTransform)>,
}

impl Pool {
    pub fn load(
        &mut self,
        resource: ResourceId,
        parts: Vec<PartSource>,
        bone_offsets: Vec<usize>,
        suppressed: BTreeSet<usize>,
    ) -> Result<()> {
        ensure!(
            !self.templates.contains_key(&resource),
            "duplicate model particle template"
        );
        ensure!(
            parts.len() == bone_offsets.len(),
            "particle layer bone mappings differ"
        );
        let required_bones = parts
            .iter()
            .zip(&bone_offsets)
            .map(|(part, offset)| offset + part.spec.scene.bone_names.len())
            .max()
            .unwrap_or(0);
        self.templates.insert(
            resource,
            Template {
                sources: parts.into_iter().zip(bone_offsets).collect(),
                required_bones,
                suppressed,
                joints: Vec::new(),
                draws: Vec::new(),
                state: TemplateState::Pending,
            },
        );
        Ok(())
    }

    pub fn images(&self) -> impl Iterator<Item = &Handle<Image>> {
        self.templates
            .values()
            .flat_map(|t| &t.sources)
            .flat_map(|(source, _)| &source.textures)
    }

    pub fn images_mut(&mut self) -> impl Iterator<Item = &mut Handle<Image>> {
        self.templates
            .values_mut()
            .flat_map(|t| &mut t.sources)
            .flat_map(|(source, _)| &mut source.textures)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn prepare(
        &mut self,
        mut report: Option<&mut gpu::Report>,
        server: &AssetServer,
        assets: &mut AssetsForView,
        sampled: &mut crate::scene::SampledImages,
        toon: &Handle<Image>,
        styles: &BTreeSet<ModelStyle>,
        diagnostics: &Diagnostics,
    ) -> Result<bool> {
        let mut ready = true;
        for (&resource, template) in &mut self.templates {
            if template.state != TemplateState::Pending {
                continue;
            }
            let result = template.compile(server, assets, sampled, toon, styles);
            template.state = match diagnostics.attempt(
                &format!("battle model particle template {resource}"),
                result,
            )? {
                None => TemplateState::Disabled,
                Some(false) => {
                    ready = false;
                    continue;
                }
                Some(true) => {
                    if let Some(report) = report.as_deref_mut() {
                        for draw in &template.draws {
                            for surface in std::iter::once(&draw.base).chain(draw.styles.values()) {
                                report.prepare(
                                    gpu::View::Battle,
                                    draw.mesh.id(),
                                    surface,
                                    false,
                                    None,
                                );
                            }
                        }
                    }
                    TemplateState::Ready
                }
            };
        }
        Ok(ready)
    }

    pub fn retain(
        &mut self,
        particles: &[ParticleFrame],
        commands: &mut Commands,
        surfaces: &mut Assets<TitleSurface>,
    ) {
        self.held_pose.clear();
        self.active.retain(|&(id, resource), instance| {
            // Simulation and interpolation both publish in particle ID order.
            if let Ok(index) = particles.binary_search_by_key(&id, |p| p.id)
                && particles[index]
                    .model
                    .as_ref()
                    .is_some_and(|m| m.resource == resource)
            {
                return true;
            }
            for draw in &instance.draws {
                commands
                    .entity(draw.entity)
                    .insert((Visibility::Hidden, NoCpuCulling))
                    .remove::<(Mesh3d, SkinnedMesh, MeshMaterial3d<TitleSurface>)>();
                if let Some(mut surface) = surfaces.get_mut(&draw.material) {
                    *surface = TitleSurface::default();
                }
            }
            self.idle.draws.append(&mut instance.draws);
            self.idle.joints.append(&mut instance.joints);
            self.retired.push(std::mem::take(instance));
            false
        });
    }

    pub fn hide(&self, key: (ParticleId, ResourceId), commands: &mut Commands) {
        if let Some(instance) = self.active.get(&key) {
            for draw in &instance.draws {
                commands.entity(draw.entity).insert(Visibility::Hidden);
            }
        }
    }

    pub(super) fn hide_all(&self, commands: &mut Commands) {
        for draw in self.active.values().flat_map(|i| &i.draws) {
            commands.entity(draw.entity).insert(Visibility::Hidden);
        }
    }

    pub fn held_pose(&self) -> &[(Entity, GlobalTransform)] {
        &self.held_pose
    }

    #[allow(clippy::too_many_arguments)]
    pub fn apply(
        &mut self,
        particle: &ParticleFrame,
        style: ModelStyle,
        layer: Layer,
        order: usize,
        light: [f32; 3],
        commands: &mut Commands,
        surfaces: &mut Assets<TitleSurface>,
    ) -> Result<()> {
        let model = particle
            .model
            .as_ref()
            .context("particle has no model pose")?;
        let template = self
            .templates
            .get(&model.resource)
            .context("unprepared model particle template")?;
        match template.state {
            TemplateState::Pending => anyhow::bail!("model particle template is not ready"),
            TemplateState::Disabled => return Ok(()),
            TemplateState::Ready => {}
        }
        ensure!(
            model.bones.len() >= template.required_bones,
            "model particle pose differs from template skeleton"
        );
        let key = (particle.id, model.resource);
        let render_layer = self.placement.map_or(LAYER, |p| p.layer);
        let instance = self.active.entry(key).or_insert_with(|| {
            let mut instance = self.retired.pop().unwrap_or_default();
            instance.style = None;
            instance.joints.extend(template.joints.iter().map(|_| {
                self.idle.joints.pop().unwrap_or_else(|| {
                    commands
                        .spawn((Transform::default(), GlobalTransform::default()))
                        .id()
                })
            }));
            instance.draws.extend(template.draws.iter().map(|_| {
                self.idle.draws.pop().unwrap_or_else(|| Draw {
                    entity: commands
                        .spawn((
                            Transform::default(),
                            GlobalTransform::default(),
                            Visibility::Hidden,
                            NoFrustumCulling,
                            RenderLayers::layer(render_layer),
                        ))
                        .id(),
                    material: surfaces.add(TitleSurface::default()),
                })
            }));
            instance
        });
        let world = Mat4::from_cols_array_2d(&model.world);
        let world = self.placement.map_or(world, |p| p.transform * world);
        for (pose, &entity) in template.joints.iter().zip(&instance.joints) {
            let pose = pose.sample(world, &model.bones)?;
            commands.entity(entity).insert(pose);
            self.held_pose.push((entity, pose));
        }
        for (recipe, draw) in template.draws.iter().zip(&instance.draws) {
            let surface = recipe
                .styles
                .get(&style)
                .context("unprepared model particle style")?;
            if instance.style != Some(style) {
                *surfaces
                    .get_mut(&draw.material)
                    .context("missing particle material slot")? = surface.clone();
                let mut entity = commands.entity(draw.entity);
                entity
                    .insert((
                        Mesh3d(recipe.mesh.clone()),
                        MeshMaterial3d(draw.material.clone()),
                        RenderLayers::layer(render_layer),
                    ))
                    .remove::<NoCpuCulling>();
                if let Some(skin) = &recipe.skin {
                    entity.insert(SkinnedMesh {
                        inverse_bindposes: skin.inverse_bindposes.clone(),
                        joints: skin
                            .joints
                            .iter()
                            .map(|&joint| instance.joints[joint])
                            .collect(),
                    });
                } else {
                    entity.remove::<SkinnedMesh>();
                }
            }
            appearance(&draw.material, surface, particle, style, light, surfaces)?;
            let pose = recipe.pose.sample(world, &model.bones)?;
            commands.entity(draw.entity).insert((
                pose,
                Visibility::Inherited,
                DrawOrder(layer, order, recipe.order),
            ));
            self.held_pose.push((draw.entity, pose));
        }
        instance.style = Some(style);
        Ok(())
    }

    pub fn stats(&self) -> Stats {
        let active_draws = self.active.values().map(|i| i.draws.len()).sum::<usize>();
        let active_joints = self.active.values().map(|i| i.joints.len()).sum::<usize>();
        let retained_draws = active_draws + self.idle.draws.len();
        let retained_joints = active_joints + self.idle.joints.len();
        Stats {
            templates: self.templates.len(),
            active_particles: self.active.len(),
            active_draws,
            active_joints,
            retained_draws,
            retained_joints,
            created_draws: retained_draws,
            created_joints: retained_joints,
        }
    }

    pub fn despawn(self, commands: &mut Commands) {
        for instance in self.active.into_values().chain([self.idle]) {
            for entity in instance
                .draws
                .into_iter()
                .map(|d| d.entity)
                .chain(instance.joints)
            {
                commands.entity(entity).despawn();
            }
        }
    }
}

impl Template {
    fn compile(
        &mut self,
        server: &AssetServer,
        assets: &mut AssetsForView,
        sampled: &mut crate::scene::SampledImages,
        toon: &Handle<Image>,
        styles: &BTreeSet<ModelStyle>,
    ) -> Result<bool> {
        for (source, _) in &self.sources {
            if !source.loaded(server)? {
                return Ok(false);
            }
        }
        let mut draws = Vec::new();
        let mut joints = Vec::new();
        for (source, bone_offset) in &self.sources {
            let gltf = assets
                .gltfs
                .get(&source.gltf)
                .context("missing loaded particle model")?;
            ensure!(
                gltf.meshes.len() == source.spec.scene.materials.len(),
                "particle material count differs from geometry"
            );
            let materials = source.surfaces(&mut assets.images, sampled, Some(toon), None)?;
            let scene = assets
                .scenes
                .get(gltf.scenes.first().context("model particle has no scene")?)
                .context("missing loaded particle scene")?;
            let layout = crate::model_asset::prepared(scene)?;
            ensure!(
                layout.bones.len() == source.spec.scene.bone_names.len(),
                "particle skeleton differs from declared bones"
            );
            let pose = |node: &crate::model_asset::Node| Pose {
                bone: node.bone.map(|bone| bone_offset + bone),
                suffix: node.suffix,
            };
            let mut joint_indices = BTreeMap::new();
            for node in &layout.nodes {
                let Some(draw) = &node.draw else { continue };
                let index = draw.slot.index(materials.len())?;
                let base = materials[index].clone();
                validate_draw_mesh(
                    assets
                        .meshes
                        .get(&draw.mesh)
                        .context("missing particle mesh")?,
                    &base,
                    draw.skin.is_some(),
                )?;
                let draw_pose = pose(node);
                if draw_pose
                    .bone
                    .is_some_and(|bone| self.suppressed.contains(&bone))
                {
                    continue;
                }
                let skin = draw
                    .skin
                    .as_ref()
                    .map(|skin| -> Result<_> {
                        ensure!(
                            assets
                                .inverse_bindposes
                                .get(&skin.inverse_bindposes)
                                .context("missing particle inverse bind poses")?
                                .len()
                                == skin.joints.len(),
                            "particle skin binding count differs"
                        );
                        let indices = skin
                            .joints
                            .iter()
                            .map(|&node| {
                                *joint_indices.entry(node).or_insert_with(|| {
                                    let index = joints.len();
                                    joints.push(pose(&layout.nodes[node]));
                                    index
                                })
                            })
                            .collect();
                        Ok(Skin {
                            inverse_bindposes: skin.inverse_bindposes.clone(),
                            joints: indices,
                        })
                    })
                    .transpose()?;
                draws.push(DrawRecipe {
                    mesh: draw.mesh.clone(),
                    pose: draw_pose,
                    skin,
                    base: base.clone(),
                    styles: styles
                        .iter()
                        .map(|&style| (style, style.surface(base.clone(), toon)))
                        .collect(),
                    order: source.spec.scene.materials[index].draw_order,
                });
            }
            ensure!(
                layout.nodes.iter().any(|node| node.draw.is_some()) || gltf.meshes.is_empty(),
                "particle scene has no declared mesh draws"
            );
        }
        // A model may contain only attachment transforms, or have every draw
        // deliberately suppressed. Its sampled pose can still drive children.
        self.draws = draws;
        self.joints = joints;
        Ok(true)
    }
}

fn appearance(
    handle: &Handle<TitleSurface>,
    base: &TitleSurface,
    particle: &ParticleFrame,
    style: ModelStyle,
    light: [f32; 3],
    surfaces: &mut Assets<TitleSurface>,
) -> Result<()> {
    let color = particle.state.colors[0].map(|value| value as u8);
    let (ambient, tint, field_light) = model_colors(
        base.tint,
        color,
        (style.lit && base.toon_ramp.is_some()).then_some(light),
    );
    let uv = model_uv(particle.state.uv, particle.uv_offset);
    let uv_offsets = base.uv_offsets + Vec4::new(uv[0], uv[1], uv[0], uv[1]);
    let surface = surfaces
        .get(handle)
        .context("missing model particle material")?;
    if surface.ambient_scale != ambient
        || surface.tint != tint
        || surface.field_light != field_light
        || surface.uv_offsets != uv_offsets
    {
        let mut surface = surfaces.get_mut(handle).unwrap();
        surface.ambient_scale = ambient;
        surface.tint = tint;
        surface.field_light = field_light;
        surface.uv_offsets = uv_offsets;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    use super::super::fixtures::{particle_model, particles};
    fn template(style: ModelStyle, skinned: bool) -> Template {
        let pose = Pose {
            bone: skinned.then_some(0),
            suffix: Mat4::IDENTITY,
        };
        let surface = TitleSurface {
            color: skinned.then(Handle::default),
            blend: Some(style.blend),
            cull: resonance_content::CullFace::None,
            ..default()
        };
        Template {
            sources: vec![],
            required_bones: usize::from(skinned),
            suppressed: BTreeSet::new(),
            joints: if skinned { vec![pose] } else { vec![] },
            draws: vec![DrawRecipe {
                mesh: Handle::default(),
                pose,
                skin: skinned.then(|| Skin {
                    inverse_bindposes: Handle::default(),
                    joints: vec![0],
                }),
                base: surface.clone(),
                styles: [(style, surface)].into(),
                order: 7,
            }],
            state: TemplateState::Ready,
        }
    }

    #[test]
    fn overlapping_models_reuse_global_slots_and_publish_the_birth_pose() -> Result<()> {
        let style = ModelStyle {
            lit: false,
            blend: Blend::Additive,
            depth_test: true,
            depth_write: false,
            cull_back: false,
        };
        let mut pool = Pool::default();
        pool.templates.insert(ResourceId(10), template(style, true));
        pool.templates
            .insert(ResourceId(11), template(style, false));
        let mut particles = particles(2)?;
        for (index, particle) in particles.iter_mut().enumerate() {
            particle.model = Some(particle_model(10, Vec3::X * (index as f32 * 20.)));
            particle.state.colors[0] = [64, 64, 64, 100 + index as i16];
            particle.state.uv = [index as i16, 0, 2, 2];
        }
        let mut world = World::new();
        let initial_entities: BTreeSet<_> = world.query::<Entity>().iter(&world).collect();
        let mut surfaces = Assets::<TitleSurface>::default();
        let draw_particles = |pool: &mut Pool,
                              world: &mut World,
                              surfaces: &mut Assets<TitleSurface>,
                              particles: &[ParticleFrame],
                              first: usize|
         -> Result<()> {
            for (order, particle) in particles.iter().enumerate() {
                pool.apply(
                    particle,
                    style,
                    Layer::Effects,
                    first + order,
                    [0.; 3],
                    &mut world.commands(),
                    surfaces,
                )?;
            }
            Ok(())
        };
        draw_particles(&mut pool, &mut world, &mut surfaces, &particles, 0)?;
        assert_eq!(pool.held_pose.len(), 4);
        let bindings: Vec<_> = pool.active.values().flat_map(|i| &i.draws).collect();
        let draws: Vec<_> = bindings.iter().map(|draw| draw.entity).collect();
        // These entities have not entered the World yet, but their birth poses
        // are already retained for publication and paused-frame restoration.
        assert!(world.get::<GlobalTransform>(draws[0]).is_none());
        world.flush();
        assert_eq!(pool.stats().active_particles, 2);
        assert_eq!(pool.stats().retained_draws, 2);
        assert_eq!(pool.stats().retained_joints, 2);
        assert_eq!(
            world
                .get::<GlobalTransform>(draws[1])
                .unwrap()
                .translation()
                .x,
            20.
        );
        let first = surfaces.get(&bindings[0].material).unwrap();
        let second = surfaces.get(&bindings[1].material).unwrap();
        assert_ne!(first.tint, second.tint);
        assert_ne!(first.uv_offsets, second.uv_offsets);
        assert_eq!(
            pool.templates[&ResourceId(10)].draws[0].styles[&style].tint,
            Vec4::ONE
        );
        let a = world.get::<SkinnedMesh>(draws[0]).unwrap();
        let b = world.get::<SkinnedMesh>(draws[1]).unwrap();
        assert_ne!(a.joints, b.joints);
        assert_eq!(world.get::<DrawOrder>(draws[1]).unwrap().1, 1);
        for &(entity, pose) in pool.held_pose() {
            assert_eq!(*world.get::<GlobalTransform>(entity).unwrap(), pose);
        }

        let placement = effects::Placement {
            layer: LAYER + 1,
            transform: Mat4::from_translation(Vec3::Y * 7.) * Mat4::from_scale(Vec3::splat(2.)),
        };
        let mut menu = Pool {
            placement: Some(placement),
            ..default()
        };
        menu.templates.insert(ResourceId(10), template(style, true));
        draw_particles(&mut menu, &mut world, &mut default(), &particles[1..], 0)?;
        world.flush();
        let preview = &menu.active[&(particles[1].id, ResourceId(10))];
        let sprite = preview.draws[0].entity;
        assert_eq!(
            world.get::<RenderLayers>(sprite),
            Some(&RenderLayers::layer(placement.layer))
        );
        for entity in [sprite, preview.joints[0]] {
            assert_eq!(
                world.get::<GlobalTransform>(entity).unwrap().translation(),
                Vec3::new(40., 7., 0.)
            );
        }
        menu.hide_all(&mut world.commands());
        world.flush();
        assert_eq!(world.get::<Visibility>(sprite), Some(&Visibility::Hidden));
        assert_eq!(
            world.get::<Visibility>(draws[1]),
            Some(&Visibility::Inherited)
        );
        menu.despawn(&mut world.commands());

        pool.retain(&[], &mut world.commands(), &mut surfaces);
        world.flush();
        assert_eq!(pool.stats().active_draws, 0);
        assert!(
            pool.idle.draws.iter().all(|draw| surfaces
                .get(&draw.material)
                .unwrap()
                .color
                .is_none())
        );
        // Rebind a previous skin draw to an unrelated rigid model in the same
        // update as retirement. Neither the draw pool nor materials grow.
        particles[0].model.as_mut().unwrap().resource = ResourceId(11);
        particles[0].model.as_mut().unwrap().bones = super::super::fixtures::bones([]);
        particles[0].state.uv = [0; 4];
        draw_particles(&mut pool, &mut world, &mut surfaces, &particles[..1], 4)?;
        world.flush();
        let key = (particles[0].id, ResourceId(11));
        let draw = &pool.active[&key].draws[0];
        assert!(world.get::<SkinnedMesh>(draw.entity).is_none());
        assert_eq!(
            world.get::<Visibility>(draw.entity),
            Some(&Visibility::Inherited)
        );
        assert_eq!(surfaces.get(&draw.material).unwrap().uv_offsets, Vec4::ZERO);
        assert!(surfaces.get(&draw.material).unwrap().color.is_none());
        assert_eq!(pool.stats().retained_draws, 2);
        assert_eq!(surfaces.len(), 2);
        pool.hide(key, &mut world.commands());
        world.flush();
        assert_eq!(
            world.get::<Visibility>(draw.entity),
            Some(&Visibility::Hidden)
        );
        let mut hidden = template(style, false);
        hidden.draws.clear();
        pool.templates.insert(ResourceId(12), hidden);
        particles[0].model.as_mut().unwrap().resource = ResourceId(12);
        pool.retain(&particles[..1], &mut world.commands(), &mut surfaces);
        draw_particles(&mut pool, &mut world, &mut surfaces, &particles[..1], 0)?;
        assert_eq!(pool.stats().active_particles, 1);
        assert_eq!(pool.stats().active_draws, 0);
        assert_eq!(pool.stats().active_joints, 0);

        // Dense overlaps grow the reusable pool instead of dropping model draws.
        particles[0].model.as_mut().unwrap().resource = ResourceId(11);
        let overlapping: Vec<_> = self::particles(300)?
            .into_iter()
            .map(|particle| ParticleFrame {
                id: particle.id,
                ..particles[0].clone()
            })
            .collect();
        for _ in 0..2 {
            pool.retain(&[], &mut world.commands(), &mut surfaces);
            draw_particles(&mut pool, &mut world, &mut surfaces, &overlapping, 0)?;
            world.flush();
            assert_eq!(pool.stats().active_particles, overlapping.len());
            assert_eq!(pool.stats().active_draws, overlapping.len());
            assert_eq!(pool.stats().created_draws, overlapping.len());
            assert_eq!(surfaces.len(), overlapping.len());
        }
        let owned: Vec<_> = pool
            .active
            .values()
            .chain([&pool.idle])
            .flat_map(|i| {
                i.draws
                    .iter()
                    .map(|d| d.entity)
                    .chain(i.joints.iter().copied())
            })
            .collect();
        pool.despawn(&mut world.commands());
        world.flush();
        let remaining: BTreeSet<_> = world.query::<Entity>().iter(&world).collect();
        assert_eq!(remaining, initial_entities);
        assert!(
            owned
                .iter()
                .all(|&entity| !world.entities().contains_spawned(entity))
        );
        Ok(())
    }
}
