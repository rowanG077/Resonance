//! A retained body and its carried meshes, driven by the menu's clock.
//! Meshes, textures and shaders share the battle renderer's asset handles.
//! Each appearance owns its pose and mutable material leases.
use super::*;
use crate::{battle::appearance, loading::Resident, model_preview::material::Transition};
use resonance_content::model_preview::document::TOON_RAMP;
use resonance_game::{
    battle::encounter::preview::{ARTE_HEIGHT, Player, Prepared},
    menu::script::Pose,
};

#[derive(SystemParam)]
pub(crate) struct Renderer<'w, 's> {
    pub(crate) mixer: Option<Res<'w, crate::audio_output::OutputMixer>>,
    pub(crate) assets: AssetsForView<'w>,
    pub(crate) server: Res<'w, AssetServer>,
    pub(crate) resident: Option<Res<'w, Resident>>,
    pub(crate) commands: Commands<'w, 's>,
    pub(crate) globals: Query<'w, 's, &'static mut GlobalTransform>,
    sampled: ResMut<'w, crate::scene::SampledImages>,
}

pub(crate) struct Actor {
    pub(crate) audio: crate::battle_audio::Preview,
    models: BTreeMap<resonance_battle::ResourceId, Model>,
    wings: Option<accessories::State>,
    effects: Option<effects::Effects>,
    appearance: appearance::Appearance,
    stage: stage_color::State,
    particles: model_particles::Pool,
    player: Player,
    pub(crate) front_yaw: f32,
    toon: Handle<Image>,
    layer: usize,
    diagnostics: Diagnostics,
    order: ActorOrder,
    draws: Vec<Entity>,
    ready: bool,
}

// In the authored battle skeleton the bind-pose face points down -Y.
// Average a cycle so turning the entire actor never cancels idle head motion.
fn front_yaw(player: &Player) -> Result<f32> {
    let (skeleton, idle) = player.idle_motion();
    let Some(head) = skeleton.bone("head").map(usize::from) else {
        return Ok(0.);
    };
    let rest = Mat4::from_cols_array_2d(&skeleton.bind_pose()?.global[head]);
    if rest.determinant().abs() < f32::EPSILON {
        return Ok(0.);
    }
    let local = rest.inverse().transform_vector3(Vec3::NEG_Y);
    let mut direction = Vec2::ZERO;
    for i in 0..8 {
        let frame = skeleton.sample(idle, idle.duration_frames * (i as f32 / 8.))?;
        let head_pose = Mat4::from_cols_array_2d(&frame.global[head]);
        direction += head_pose
            .transform_vector3(local)
            .truncate()
            .normalize_or_zero();
    }
    Ok(if direction.length_squared() > f32::EPSILON {
        (-direction.x).atan2(-direction.y).to_degrees()
    } else {
        0.
    })
}

/// Keep the scripted shot until a dash or jump would leave the viewport.
/// Track feet instead of animated bones so idle motion cannot move the camera.
fn frame_action(transform: Mat4, size: Vec2, feet: impl Iterator<Item = Vec3>) -> Mat4 {
    let scale = transform.y_axis.length();
    let mut low = Vec2::splat(f32::INFINITY);
    let mut high = Vec2::splat(f32::NEG_INFINITY);
    for point in feet {
        let projected = transform.transform_point3(point).truncate();
        low = low.min(projected);
        high = high.max(projected);
    }
    // Allow room for the standing bodies and their weapons on both sides.
    low -= Vec2::new(80., 35.) * scale;
    high += Vec2::new(80., 210.) * scale;
    let half = size * 0.5;
    if low.cmpge(-half).all() && high.cmple(half).all() {
        return transform;
    }
    let span = high - low;
    let zoom = (size / span).min_element().min(1.);
    let room = (size - span * zoom).max(Vec2::ZERO) * 0.5;
    let pivot = transform.w_axis.xy();
    let center = pivot.lerp((low + high) * 0.5, zoom);
    let pan = center.clamp(-room, room) - center;
    Mat4::from_translation((pan + pivot * (1. - zoom)).extend(0.))
        * Mat4::from_scale(Vec3::splat(zoom))
        * transform
}

impl Actor {
    pub(crate) fn period(&self) -> Option<u32> {
        self.player.period()
    }

    pub(crate) fn load(
        prepared: Prepared,
        audio: crate::battle_audio::Preview,
        renderer: &mut Renderer,
        layer: usize,
    ) -> Result<Self> {
        let resident = renderer
            .resident
            .as_deref()
            .context("missing party asset reader")?;
        // Tickets on the loaders outlive a rapid close or equipment change.
        // Never replace the files of the suspended field or world.
        let loads = resident.scope(prepared.files);
        let mut particles = model_particles::Pool::default();
        let models = Model::load(
            prepared.models,
            &renderer.server,
            &resident.diagnostics,
            &mut particles,
            Some(&loads),
        )?;
        let effects = if prepared.effects.is_empty() && prepared.wings.is_none() {
            None
        } else {
            let startup = resident.common.get();
            let common = startup.as_ref().and_then(|s| s.battle.as_deref());
            Some(effects::Effects::load_with(
                prepared.effects,
                prepared.wings.as_ref(),
                resident.diagnostics.clone(),
                |page| {
                    Ok(effects::load_sprite(
                        &renderer.server,
                        common,
                        page,
                        Some(&loads),
                    ))
                },
            )?)
        };
        let toon = renderer
            .server
            .load_builder()
            .with_guard(loads.ticket())
            .with_settings(|settings: &mut ImageLoaderSettings| {
                settings.sampler = ImageSampler::linear();
            })
            .load(TOON_RAMP);
        Ok(Self {
            audio,
            models,
            wings: prepared.wings.map(accessories::State::new),
            effects,
            appearance: default(),
            stage: stage_color::State::new([64, 64, 64, 255]),
            particles,
            front_yaw: front_yaw(&prepared.player)?,
            player: prepared.player,
            toon,
            layer,
            diagnostics: resident.diagnostics.clone(),
            order: ActorOrder {
                // Each preview owns a performer and an optional training target.
                actors: vec![0, 0],
                independent: Vec::new(),
            },
            draws: Vec::new(),
            ready: false,
        })
    }

    fn parts(&self) -> impl Iterator<Item = &Part> {
        self.models
            .values()
            .flat_map(|m| &m.instances)
            .flat_map(|i| &i.parts)
    }

    fn prepare(&mut self, renderer: &mut Renderer) -> Result<bool> {
        let images = std::iter::once(&self.toon)
            .chain(self.parts().flat_map(|p| &p.textures))
            .chain(self.particles.images())
            .chain(self.effects.iter().flat_map(effects::Effects::images));
        for image in images {
            if !crate::field_view::image_ready(&renderer.server, &renderer.assets.images, image)? {
                return Ok(false);
            }
        }
        let mut ready = true;
        for model in self.models.values_mut() {
            for part in model.instances.iter_mut().flat_map(|i| &mut i.parts) {
                part.prepare(
                    &mut renderer.commands,
                    &renderer.server,
                    &mut renderer.assets,
                    &mut renderer.sampled,
                    &self.toon,
                    model.lit,
                    model.bone_count,
                    model.weapon_style,
                    &model.suppressed_nodes,
                    model.weapon_style.is_none(),
                    self.layer,
                    None,
                )?;
                // Newly queued instances start hidden. Wait for deferred spawns
                // before publishing any pose, including weapon attachments.
                ready &= part.bound && part.root.is_some_and(|e| renderer.globals.contains(e));
            }
        }
        if let Some(effects) = &mut self.effects {
            ready &= self.particles.prepare(
                &mut default(),
                &renderer.server,
                &mut renderer.assets,
                &mut renderer.sampled,
                &self.toon,
                &effects.model_styles(),
                &self.diagnostics,
            )?;
            if ready {
                effects.prepare_menu(
                    &mut renderer.commands,
                    &mut renderer.assets,
                    &mut renderer.sampled,
                    self.layer,
                )?;
            }
        }
        Ok(ready)
    }

    /// A hidden actor can prepare its meshes without sampling a pose or
    /// blocking the visible frame. Draw the body and weapons in one placement.
    pub(crate) fn draw(
        &mut self,
        renderer: &mut Renderer,
        placement: Option<(&Pose, Mat4, Vec2)>,
        menu_tick: u32,
        order: usize,
        transition: &mut Transition,
    ) -> Result<bool> {
        self.draws.clear();
        if !self.ready {
            self.ready = self.prepare(renderer)?;
        }
        let Some((pose, mut transform, size)) = placement else {
            self.hide(renderer);
            return Ok(true);
        };
        if !self.ready {
            return Ok(false);
        }
        // An arte keeps its script clock even when it falls back to the idle motion.
        let (tick, is_arte) = match pose {
            Pose::Arte { tick, .. } => (*tick, true),
            Pose::Idle | Pose::WeakIdle => (menu_tick, false),
        };
        let (bodies, weapons, particles) = if is_arte {
            if let Some((height, caster_z)) = self.player.spell_framing() {
                transform *= Mat4::from_scale(Vec3::splat(ARTE_HEIGHT / height))
                    * Mat4::from_translation(-Vec3::Z * caster_z);
            }
            self.player.sample_arte_with(tick, |frame| {
                // Looping and seeking revisit the first battle update.
                if frame.update == 1 {
                    self.stage = stage_color::State::new([64, 64, 64, 255]);
                    self.appearance = default();
                }
                self.audio.dispatch(frame, transform, size)?;
                self.stage.advance(frame.clock, &frame.cues);
                let paused = frame.clock.feedback_paused();
                self.appearance.advance(frame, paused, &[], &default());
                Ok(())
            })?
        } else {
            let (body, weapons) = self
                .player
                .sample_idle(matches!(pose, Pose::WeakIdle), tick)?;
            (vec![body], weapons, Vec::new())
        };
        // Resource and actor IDs are local to this sampler. Only the draw
        // order is shared with the other actors in this viewport.
        self.order.actors.fill(order * 2);
        let mut accessories = Vec::new();
        let performer = bodies.first().context("missing menu performer")?;
        if let Some(wings) = &mut self.wings {
            let layers = match self.player.battle_frame() {
                Some(frame) => wings.sample_menu(frame)?,
                None => wings.sample_idle(performer, tick)?,
            };
            for wing in layers {
                let key = Key::Accessory(wings.source.owner, wing.pass, false);
                accessories.push((wings.source.resource, key, wing));
            }
        }
        if is_arte {
            let feet =
                |body: &resonance_battle::ModelFrame| Vec4::from_array(body.world[3]).truncate();
            // The stage lives in the menu's paint layer. Darken it without
            // tinting the actors or particles drawn in front of it.
            let [r, g, b, _] = self.stage.color();
            let light = f32::from(r) + f32::from(g) + f32::from(b);
            transition.shade = transition.shade.max(1. - light / (3. * 64.));
            if let Some(summon) = self.player.battle_frame().and_then(|frame| frame.summon) {
                transition.dissolve = transition.dissolve.max(summon.dissolve);
                if summon.flash_active {
                    transition.flash = transition.flash.max(summon.flash);
                }
            }
            transform = frame_action(transform, size, bodies.iter().map(feet));
            if let [performer, target] = bodies.as_slice() {
                let depth = |body| transform.transform_point3(feet(body)).z;
                let front = usize::from(depth(target) > depth(performer));
                self.order.actors[front] += 1;
            }
        }
        let light = (transform.w_axis.truncate() + Vec3::new(-500., 800., 1000.)).to_array();
        let mut draw = ModelDraw {
            models: &mut self.models,
            diagnostics: &self.diagnostics,
            light,
            order: &self.order,
            placement: Some(transform),
            visible_draws: Some(&mut self.draws),
        };
        if is_arte {
            draw.begin(&bodies, &weapons, &accessories, &mut renderer.commands);
        }
        for body in &bodies {
            let alpha = body.tint[3];
            let outline = self.player.battle_frame().map_or_else(
                || default_outline(alpha),
                |frame| {
                    appearance::outline(
                        &frame.actors[body.actor.index()],
                        !frame.clock.paused(),
                        frame.update,
                        alpha,
                    )
                },
            );
            draw.body(
                body,
                true,
                outline,
                None,
                &mut renderer.commands,
                &mut renderer.globals,
                &mut renderer.assets.surfaces,
            )?;
        }
        for weapon in &weapons {
            draw.weapon(
                weapon,
                bodies
                    .iter()
                    .any(|body| body.actor == weapon.owner && body.visible),
                &mut renderer.commands,
                &mut renderer.globals,
                &mut renderer.assets.surfaces,
            )?;
        }
        draw.accessories(
            &accessories,
            &mut renderer.commands,
            &mut renderer.globals,
            &mut renderer.assets.surfaces,
        )?;
        if let Some(effects) = &mut self.effects {
            let placement = effects::Placement {
                layer: self.layer,
                transform,
            };
            self.particles.placement = Some(placement);
            effects.apply_models(
                &mut self.particles,
                &particles,
                &self.order,
                light,
                &mut renderer.commands,
                &mut renderer.assets.surfaces,
            )?;
            let sparkles = self
                .wings
                .as_ref()
                .map(accessories::State::sparkles)
                .unwrap_or_default();
            effects.apply_particles(
                &bodies,
                &self.models,
                (&particles, sparkles),
                effects::View::Menu(placement),
                &mut renderer.commands,
                &self.order,
            )?;
        }
        Ok(true)
    }

    pub(crate) fn visible_draws(&self) -> impl Iterator<Item = Entity> + '_ {
        self.draws.iter().copied()
    }

    pub(crate) fn hide(&mut self, renderer: &mut Renderer) {
        self.audio.stop();
        for part in self.parts() {
            part.visible(&mut renderer.commands, false);
        }
        if let Some(effects) = &self.effects {
            effects.hide(&mut renderer.commands);
            self.particles.hide_all(&mut renderer.commands);
        }
    }

    pub(crate) fn release(self, renderer: &mut Renderer) {
        for part in self.parts() {
            for lease in &part.resident_materials {
                lease.reset(&mut renderer.assets.surfaces);
            }
            if let Some(root) = part.root {
                renderer.commands.entity(root).try_despawn();
            }
        }
        if let Some(effects) = self.effects {
            effects.despawn(&mut renderer.commands);
        }
        self.particles.despawn(&mut renderer.commands);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use resonance_battle::{ResourceId, WeaponSlot};
    use resonance_content::animation::pose::Palette;

    #[test]
    fn training_shot_stays_still_in_reach_and_tracks_long_dashes_and_jumps() {
        let size = Vec2::new(854., 480.);
        let shot = Mat4::from_translation(Vec3::new(-147., -115., 0.))
            * Mat4::from_rotation_x(7_f32.to_radians())
            * Mat4::from_rotation_y(68_f32.to_radians())
            * Mat4::from_scale(Vec3::splat(1.5));
        let target = Vec3::Z * 220.;
        let frame = |actor| frame_action(shot, size, [actor, target].into_iter());
        assert_eq!(frame(Vec3::ZERO), shot);
        assert_eq!(frame(Vec3::Z * 160.), shot);
        for actor in [Vec3::Z * 800., Vec3::Y * 411., Vec3::NEG_Z * 450.] {
            let fitted = frame(actor);
            for feet in [actor, target] {
                for point in [feet, feet + Vec3::Y * 180.] {
                    let projected = fitted.transform_point3(point).truncate();
                    assert!(projected.abs().cmplt(size * 0.5).all());
                }
            }
        }
    }

    #[test]
    fn viewport_places_carried_layers_together_and_fences_only_visible_meshes() -> Result<()> {
        let mut world = World::new();
        let mut surfaces = Assets::<TitleSurface>::default();
        let spec = PreviewPart {
            scene: serde_json::from_value(serde_json::json!({
                "resource": 0, "mesh": "mock.glb", "textures": [],
                "materials": [{"meshes": [0]}],
                "translation": [0, 0, 0], "clips": [], "autoplay": false,
                "texture_animations": []
            }))?,
            animation: None,
            attached_to: None,
            additive: false,
            uv_offsets: vec![],
        };
        let mut part = Part::unbound(spec.into(), Handle::default(), vec![]);
        let root = world.spawn(GlobalTransform::IDENTITY).id();
        part.root = Some(root);
        part.materials.push(surfaces.add(TitleSurface::default()));
        let [blade, hidden, suppressed] = std::array::from_fn(|_| {
            world
                .spawn((GlobalTransform::IDENTITY, Visibility::Inherited))
                .id()
        });
        for (entity, bone) in [(blade, 0), (hidden, 1), (suppressed, 0)] {
            part.nodes.push(Node {
                entity,
                bone: Some(bone),
                suffix: Mat4::IDENTITY,
            });
            part.draws.push((entity, 0, Some(bone as u16)));
        }
        part.suppressed_draws.push(suppressed);
        part.bound = true;
        let model = Model {
            bone_count: 2,
            effect_groups: default(),
            shadow_bounds: shadows::Bounds::prepare(&Skeleton { bones: vec![] }),
            target_anchor: None,
            lit: false,
            texture_channels: vec![],
            weapon_style: None,
            suppressed_nodes: default(),
            instances: vec![Instance {
                key: None,
                parts: vec![part],
            }],
        };
        let mut models = BTreeMap::from([(ResourceId(0), model)]);
        let visible = world
            .run_system_once(
                move |mut commands: Commands, mut globals: Query<&mut GlobalTransform>| {
                    let mut visible = Vec::new();
                    let mut draw = ModelDraw {
                        models: &mut models,
                        diagnostics: &Diagnostics::new(true),
                        light: [0.; 3],
                        order: &ActorOrder {
                            actors: vec![3],
                            independent: vec![],
                        },
                        placement: Some(
                            Mat4::from_translation(Vec3::X * 50.)
                                * Mat4::from_scale(Vec3::splat(2.)),
                        ),
                        visible_draws: Some(&mut visible),
                    };
                    let weapon = resonance_battle::WeaponFrame {
                        normal_draw_override: None,
                        owner: ActorId::from_index(0).unwrap(),
                        slot: Some(WeaponSlot(1)),
                        attachment: None,
                        visible: true,
                        tint: [64, 64, 64, 255],
                        material: ModelMaterial::Normal,
                        resource: ResourceId(0),
                        clip: None,
                        frame: 0.,
                        world: Mat4::from_translation(Vec3::Y * 4.).to_cols_array_2d(),
                        bones: Arc::new(
                            Palette::independent(vec![
                                Mat4::from_translation(Vec3::X * 3.).to_cols_array_2d(),
                                Mat4::IDENTITY.to_cols_array_2d(),
                            ])
                            .with_hidden(vec![1]),
                        ),
                        links: vec![],
                        texture: None,
                    };
                    draw.weapon(&weapon, true, &mut commands, &mut globals, &mut surfaces)
                        .unwrap();
                    // The next pose drops the temporary arte weapon.
                    draw.begin(&[], &[], &[], &mut commands);
                    assert!(draw.models[&weapon.resource].instances[0].key.is_none());
                    visible
                },
            )
            .unwrap();
        assert_eq!(visible, [blade]);
        assert_eq!(world.get::<Visibility>(root), Some(&Visibility::Hidden));
        assert_eq!(
            world.get::<GlobalTransform>(blade).unwrap().translation(),
            Vec3::new(56., 8., 0.)
        );
        assert_eq!(
            world.get::<DrawOrder>(blade).unwrap().0,
            Layer::Actor(3, ActorLayer::FrontWeapon(1, false))
        );
        assert_eq!(world.get::<Visibility>(hidden), Some(&Visibility::Hidden));
        assert_eq!(
            world.get::<RenderLayers>(suppressed),
            Some(&RenderLayers::none())
        );
        Ok(())
    }
}
