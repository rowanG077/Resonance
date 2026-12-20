//! A retained body and its carried meshes, driven by the menu's clock.
//! Meshes, textures and shaders share the battle renderer's asset handles.
//! Each appearance owns its pose and mutable material leases.
use super::*;
use crate::{loading::Resident, model_preview::material::Transition};
use resonance_game::battle::appearance;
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
    pub(crate) batches: Query<'w, 's, &'static mut Batch>,
    sampled: ResMut<'w, crate::scene::SampledImages>,
}

pub(crate) struct Actor {
    pub(crate) audio: crate::battle_audio::Preview,
    models: Models,
    wings: Option<accessories::State>,
    effects: Option<effects::Effects>,
    appearance: appearance::Appearance,
    stage: stage_color::State,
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
    let Some(head) = skeleton.bone("head") else {
        return Ok(0.);
    };
    let rest = Mat4::from_cols_array_2d(&skeleton.sample_adjusted_matrix(
        &[],
        head,
        false,
        &|_, _, bone| bone,
    )?);
    if rest.determinant().abs() < f32::EPSILON {
        return Ok(0.);
    }
    let local = rest.inverse().transform_vector3(Vec3::NEG_Y);
    let mut direction = Vec2::ZERO;
    for i in 0..8 {
        let frame = idle.duration_frames * (i as f32 / 8.);
        let head_pose = Mat4::from_cols_array_2d(&skeleton.sample_matrix(idle, frame, head)?);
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
        let loader = Loader::new(resident, &renderer.server, prepared.files);
        let (models, particles) = Models::load(prepared.models, &loader, &resident.diagnostics)?;
        let effects = if prepared.effects.is_empty() && prepared.wings.is_none() {
            None
        } else {
            let mut effects = effects::Effects::load(
                prepared.effects,
                prepared.wings.as_ref(),
                &loader,
                resident.diagnostics.clone(),
            )?;
            effects.models = particles;
            Some(effects)
        };
        let toon = loader.toon();
        Ok(Self {
            audio,
            models,
            wings: prepared.wings.map(accessories::State::new),
            effects,
            appearance: default(),
            stage: stage_color::State::new([64, 64, 64, 255]),
            front_yaw: front_yaw(&prepared.player)?,
            player: prepared.player,
            toon,
            layer,
            diagnostics: resident.diagnostics.clone(),
            // Each preview owns a performer and an optional training target.
            order: ActorOrder::preview(vec![0, 0]),
            draws: Vec::new(),
            ready: false,
        })
    }

    fn prepare(&mut self, renderer: &mut Renderer) -> Result<bool> {
        let images = std::iter::once(&self.toon)
            .chain(
                self.models
                    .pending
                    .iter()
                    .flat_map(|(_, source)| source.images()),
            )
            .chain(self.effects.iter().flat_map(effects::Effects::images));
        for image in images {
            if !crate::field_view::image_ready(&renderer.server, &renderer.assets.images, image)? {
                return Ok(false);
            }
        }
        let ready = Preparation {
            commands: &mut renderer.commands,
            server: &renderer.server,
            assets: &mut renderer.assets,
            sampled: &mut renderer.sampled,
            toon: &self.toon,
            layer: self.layer,
            battle: None,
        }
        .prepare(&mut self.models)?;
        // Newly queued instances start hidden. Wait for deferred spawns
        // before publishing any pose, including weapon attachments.
        let mut ready = ready
            && self
                .models
                .parts()
                .all(|part| renderer.batches.contains(part.root));
        if ready && let Some(effects) = &mut self.effects {
            ready = effects.prepare(
                &renderer.server,
                &mut renderer.assets,
                &mut renderer.sampled,
                &self.toon,
                None,
            )?;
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
                if let Some(wings) = &mut self.wings {
                    wings.advance(frame)?;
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
        self.order.ranks.fill(order * 2);
        let performer = bodies.first().context("missing menu performer")?;
        let layers = match (&mut self.wings, self.player.battle_frame()) {
            (Some(wings), Some(frame)) => wings.sample(frame)?,
            (Some(wings), None) => {
                let mut history = None;
                wings.sample_idle(performer, tick, |birth| {
                    let player = history.get_or_insert_with(|| self.player.clone());
                    Ok(player.sample_idle(matches!(pose, Pose::WeakIdle), birth)?.0)
                })?
            }
            _ => Vec::new(),
        };
        let accessories = self.wings.iter().flat_map(|wings| {
            layers.iter().map(move |wing| {
                let key = wings.attached_key(wing.pass);
                (wings.source.resource, key, wing)
            })
        });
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
                self.order.ranks[front] += 1;
            }
        }
        let light = (transform.w_axis.truncate() + Vec3::new(-500., 800., 1000.)).to_array();
        let mut draw = ModelDraw {
            models: &mut self.models.fixed,
            diagnostics: &self.diagnostics,
            light,
            order: &self.order,
            target: DrawTarget::Portrait(transform, &mut self.draws),
        };
        draw.draw(
            is_arte,
            &bodies,
            &weapons,
            accessories,
            self.player.battle_frame(),
            None,
            |actor| {
                bodies
                    .iter()
                    .any(|body| body.actor == actor && body.visible)
            },
            &mut renderer.commands,
            &mut renderer.batches,
            &mut renderer.assets.surfaces,
        )?;
        if let Some(effects) = &mut self.effects {
            let placement = effects::Placement {
                layer: self.layer,
                transform,
            };
            effects.apply(
                effects::View::Menu(&bodies, placement),
                &self.models.fixed,
                &particles,
                self.wings
                    .as_ref()
                    .map(|wings| wings.sparkles(&layers))
                    .unwrap_or_default(),
                light,
                &self.order,
                &mut renderer.commands,
                &mut renderer.batches,
                &mut renderer.assets.surfaces,
            )?;
        }
        Ok(true)
    }

    pub(crate) fn visible_draws(&self) -> impl Iterator<Item = Entity> + '_ {
        self.draws.iter().copied()
    }

    pub(crate) fn hide(&mut self, renderer: &mut Renderer) {
        self.audio.stop();
        for part in self.models.parts() {
            part.visible(&mut renderer.commands, false);
        }
        if let Some(effects) = &self.effects {
            effects.hide(&mut renderer.commands);
        }
    }

    pub(crate) fn release(self, renderer: &mut Renderer) {
        self.models
            .release(&mut renderer.commands, &mut renderer.assets.surfaces);
        if let Some(effects) = self.effects {
            effects.despawn(&mut renderer.commands);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::battle::fixtures::actor_id;
    use crate::test_support::prelude::*;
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
        observe!(frame(Vec3::ZERO) => shot, frame(Vec3::Z * 160.) => shot);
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
        let mut part = super::super::tests::test_part(serde_json::json!([{"draw_order":0}]))?;
        let slots = vec![Slot::new(surfaces.add(TitleSurface::default()))];
        // Suppress a parent's own mesh without hiding the carried blade beneath it.
        let mut data = Data::fixture([0, 0, 0]);
        for (bone, node) in data.nodes.iter_mut().enumerate() {
            node.bone = Some(bone);
        }
        data.nodes[0].parent = Some(2);
        let root = world.spawn_node((Visibility::Hidden, Batch::sampled(Arc::new(data), slots)));
        part.root = root;
        let model = Model {
            bone_count: 3,
            effect_groups: default(),
            shadow_bounds: shadows::Bounds::prepare(&Skeleton {
                bones: Default::default(),
            }),
            target_anchor: None,
            lit: false,
            texture_channels: vec![],
            weapon_style: None,
            suppressed_nodes: [2].into(),
            instances: vec![Instance {
                key: None,
                parts: vec![part],
            }],
        };
        let mut models = BTreeMap::from([(ResourceId(0), model)]);
        let visible = world
            .run_system_once(
                move |mut commands: Commands, mut batches: Query<&mut Batch>| {
                    let mut visible = Vec::new();
                    let mut draw = ModelDraw {
                        models: &mut models,
                        diagnostics: &Diagnostics::new(true),
                        light: [0.; 3],
                        order: &ActorOrder::preview(vec![3]),
                        target: DrawTarget::Portrait(
                            Mat4::from_translation(Vec3::X * 50.)
                                * Mat4::from_scale(Vec3::splat(2.)),
                            &mut visible,
                        ),
                    };
                    let weapon = resonance_battle::WeaponFrame {
                        slot: Some(WeaponSlot(1)),
                        tint: [64, 64, 64, 255],
                        resource: ResourceId(0),
                        world: Mat4::from_translation(Vec3::Y * 4.).to_cols_array_2d(),
                        bones: Arc::new(
                            Palette::independent(vec![
                                Mat4::from_translation(Vec3::X * 3.).to_cols_array_2d(),
                                Mat4::IDENTITY.to_cols_array_2d(),
                                Mat4::IDENTITY.to_cols_array_2d(),
                            ])
                            .with_hidden(vec![1]),
                        ),
                        ..crate::battle::fixtures::weapon(actor_id(0))
                    };
                    // The next pose drops the temporary arte weapon.
                    for (retire, weapons) in [(false, std::slice::from_ref(&weapon)), (true, &[])] {
                        draw.draw(
                            retire,
                            &[],
                            weapons,
                            std::iter::empty(),
                            None,
                            None,
                            |_| true,
                            &mut commands,
                            &mut batches,
                            &mut surfaces,
                        )
                        .unwrap();
                    }
                    assert!(draw.models[&weapon.resource].instances[0].key.is_none());
                    visible
                },
            )
            .unwrap();
        let batch = world.component::<Batch>(root);
        observe!("carried weapon after retirement";
            visible => [root];
            world.component::<Visibility>(root) => &Visibility::Hidden;
            batch.transforms[0].translation() => Vec3::new(56., 8., 0.);
            batch.slots[0].order.0 => Layer::Actor(3, ActorLayer::FrontWeapon(1,false));
            batch.visible => [true,false,false];
        );
        Ok(())
    }
}
