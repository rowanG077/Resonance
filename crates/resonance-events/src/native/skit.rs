use super::*;
use crate::skit::{Media, Portrait};
use resonance_content::skit::SkitCatalog;
use symphonia_constants::{ActorProperty, PortraitTalkMode, WaitCondition};

fn native_timeline(catalog: &SkitCatalog, selector: i32) -> Result<Option<u16>, String> {
    let timeline = (selector as u32 >> 16 == 13).then_some(selector as u16);
    require(
        timeline.is_none_or(|index| catalog.native_portraits.recipes.contains_key(&index)),
        "portrait timeline is not cooked",
    )?;
    Ok(timeline)
}

impl ResourceLibrary {
    pub(crate) fn skit_catalogue(&self) -> Result<&SkitCatalog, String> {
        self.skits
            .as_deref()
            .ok_or_else(|| "skit catalogue missing".into())
    }

    /// The native selector, when supplied, is also reported by the media clock.
    pub(super) fn resolve_skit_voice(
        &self,
        value: &NativeValue,
    ) -> Result<(Option<u32>, resonance_content::sound::Key), String> {
        match value {
            NativeValue::Scalar(id) => {
                let original = *id as u32;
                let catalog = self.skit_catalogue()?;
                let sound = catalog
                    .voice_bindings
                    .target(original)
                    .map_err(|e| e.to_string())?;
                Ok((Some(original), sound.clone()))
            }
            NativeValue::Asset(_) => Ok((None, self.key(value)?)),
        }
    }
}

impl NativeHost<'_> {
    commands! { register_skits: typed;
        PlaySkit | PreviewSkit(h, a, op) => h.request_skit(op, a);
        LoadPortrait(h, args) => {
            let resource = h.portrait_source(&args[0])?;
            let scene = h.world.skit.as_mut().ok_or("portrait outside a skit")?;
            answer(scene.load_portrait(resource)?)
        };
        CreatePortrait(h, args) => {
            let resource = h.portrait_resource(&args[1])?;
            let mut a = [0; symphonia_script::vm::ARGUMENT_STACK_LIMIT];
            for (i, value) in args.iter().enumerate() {
                if i != 1 {
                    a[i] = value.as_scalar()?;
                }
            }
            h.create_portrait(&a, resource)
        };
    }

    fn request_skit(&mut self, op: NativeCall, a: &[NativeValue]) -> Reply {
        let catalog = self.resources.skit_catalogue()?;
        let key = self
            .resources
            .key::<resonance_content::skit::document::Definition>(&a[0])?;
        catalog.definitions.get(&key).map_err(|e| e.to_string())?;
        let preview = op == NativeCall::PreviewSkit;
        if !preview
            && a[2].as_scalar()? == 0
            && self
                .world
                .party
                .as_ref()
                .is_some_and(|p| p.viewed_skits.contains(&key))
        {
            return DONE;
        }
        require(
            self.world.skit_request.is_none() && self.world.skit.is_none(),
            "nested skit request",
        )?;
        let skippable = preview || a[1].as_scalar()? != 0;
        let operation = self.world.queue_skit(key, skippable, preview)?;
        self.suspend(Wait::Complete(operation))
    }

    pub(crate) fn skit_voice(&mut self, value: &NativeValue) -> Reply {
        if value == &NativeValue::Scalar(-1) {
            self.world
                .skit
                .as_mut()
                .ok_or("voice outside a skit")?
                .media = None;
            self.world
                .audio_commands
                .push(crate::AudioCommand::StopVoice);
            return DONE;
        }
        let catalog = self.resources.skit_catalogue()?;
        let (original, sound) = self.resources.resolve_skit_voice(value)?;
        let media = catalog
            .voices
            .get(&sound)
            .ok_or("skit voice is not prepared")?;
        let scene = self.world.skit.as_mut().ok_or("voice outside a skit")?;
        let definition = catalog
            .definitions
            .get(
                scene
                    .definition
                    .as_ref()
                    .ok_or("active skit definition missing")?,
            )
            .map_err(|e| e.to_string())?;
        let sample_rate = definition
            .media
            .playback_rate(media.sample_rate)
            .map_err(|e| e.to_string())?;
        scene.media = Some(Media::new(
            original,
            self.world.tick,
            sound,
            media,
            sample_rate,
        ));
        self.world
            .audio_commands
            .push(crate::AudioCommand::StopVoice);
        self.yield_command(WaitCondition::MediaReady, &NativeValue::Scalar(0))
    }

    pub(super) fn portrait_resource(&self, value: &NativeValue) -> Result<u32, String> {
        let scene = self.world.skit.as_ref().ok_or("portrait outside a skit")?;
        if let NativeValue::Scalar(handle) = value
            && crate::skit::Scene::is_portrait_handle(*handle)
        {
            return scene
                .loaded_portrait(*handle)
                .ok_or_else(|| "unloaded portrait handle".into());
        }
        self.portrait_source(value)
    }

    fn portrait_source(&self, value: &NativeValue) -> Result<u32, String> {
        let catalog = self.resources.skit_catalogue()?;
        let resource = match value {
            NativeValue::Scalar(original) => catalog.native_portrait(*original as u32),
            NativeValue::Asset(_) => {
                let key = self
                    .resources
                    .key::<resonance_content::skit::document::portraits::Document>(value)?;
                catalog.portrait_handle(&key)
            }
        }
        .map_err(|e| e.to_string())?;
        require(
            catalog.portraits.contains_key(&resource),
            "portrait is not prepared",
        )?;
        Ok(resource)
    }

    fn create_portrait(&mut self, a: &[i32], resource: u32) -> Reply {
        let catalog = self.resources.skit_catalogue()?;
        let counters = self.world.portrait_counters();
        let scene = self
            .world
            .skit
            .as_mut()
            .ok_or("portrait service outside a skit")?;
        let asset = catalog
            .portraits
            .get(&resource)
            .ok_or("portrait handle is not loaded")?;
        let timeline = native_timeline(catalog, a[12])?;
        let slot = scene.free_portrait_slot().ok_or("too many portraits")?;
        let color = std::array::from_fn(|i| a[7 + i] as u8 as f32 / 255.);
        let immediate = matches!(a[11], 0 | 1);
        scene.portraits.insert(
            slot,
            Portrait {
                position: [a[2] as f32, a[3] as f32, 0.],
                drawn_position: [a[2] as f32, a[3] as f32],
                size: std::array::from_fn(|i| {
                    if a[4 + i] == -1 {
                        asset.size[i] as f32
                    } else {
                        a[4 + i] as f32
                    }
                }),
                angle: a[6] as f32,
                color,
                opacity: if immediate { color[3] } else { 0. },
                fade_step: if immediate {
                    0.
                } else {
                    f32::from(a[10] as u8) / a[11] as f32
                },
                timeline,
                counters,
                ..Portrait::new(a[0], resource, asset)
            },
        );
        DONE
    }

    pub(super) fn skit(&mut self, op: NativeCall, a: &[i32]) -> Reply {
        let catalog = self
            .resources
            .skits
            .as_ref()
            .ok_or("skit catalog missing")?;
        let scene = self
            .world
            .skit
            .as_mut()
            .ok_or("portrait service outside a skit")?;
        match op {
            NativeCall::DespawnActor => {
                scene.portraits.retain(|_, p| p.id != a[0]);
            }
            NativeCall::SetActorProperty | NativeCall::GetActorProperty => {
                let portrait = scene.portraits.values_mut().find(|p| p.id == a[0]);
                return portrait_property(catalog, portrait, a);
            }
            NativeCall::SetActorPosition | NativeCall::MoveActor | NativeCall::ScalePortrait => {
                let Some(p) = scene.portraits.values_mut().find(|p| p.id == a[0]) else {
                    return DONE;
                };
                if op == NativeCall::ScalePortrait {
                    p.scale_target = a[1] as f32 / 100.;
                    p.scale_step = (p.scale_target - p.scale) / a[2].max(1) as f32;
                } else if op == NativeCall::MoveActor {
                    p.motion = Some(crate::ActorMotion::toward(p.position, xyz(a, 1), a[4])?);
                } else {
                    p.position = xyz(a, 1);
                }
            }
            NativeCall::SetPortraitTalking => {
                let mode = PortraitTalkMode::try_from(a[1] as u32).ok();
                if matches!(
                    mode,
                    Some(PortraitTalkMode::Exclusive | PortraitTalkMode::StopAll)
                ) {
                    for portrait in scene.portraits.values_mut() {
                        portrait.set_talking(false);
                    }
                }
                if mode != Some(PortraitTalkMode::StopAll)
                    && let Some(portrait) = scene.portraits.values_mut().find(|p| p.id == a[0])
                {
                    portrait.set_talking(true);
                }
            }
            NativeCall::WaitMediaPosition => {
                return self
                    .yield_command(WaitCondition::MediaPosition, &NativeValue::Scalar(a[0]));
            }
            _ => return Err(format!("unsupported skit native {op:?}")),
        }
        DONE
    }
}

fn portrait_property(catalog: &SkitCatalog, portrait: Option<&mut Portrait>, a: &[i32]) -> Reply {
    use ActorProperty::*;
    let property = ActorProperty::try_from(a[1]).map_err(|_| "unsupported portrait property")?;
    let write = a.get(2).copied();
    let scalar = match property {
        PositionX | PositionY => {
            portrait.map(|p| &mut p.position[(property.raw() - PositionX.raw()) as usize])
        }
        // Portraits reuse the radius slot for a signed fade rate and the
        // scale axes for current and target size.
        WanderRadius => portrait.map(|p| &mut p.fade_step),
        ScaleX => portrait.map(|p| &mut p.scale),
        ScaleY => portrait.map(|p| &mut p.scale_target),
        TiltX | TiltY => portrait.map(|p| &mut p.tilt[(property.raw() - TiltX.raw()) as usize]),
        ImmediateHeading => portrait.map(|p| &mut p.angle),
        PortraitTimeline => {
            if let (Some(p), Some(value)) = (portrait, write) {
                p.timeline = native_timeline(catalog, value)?;
            }
            None
        }
        PortraitEyes | PortraitMouth => {
            if let (Some(p), Some(value)) = (portrait, write) {
                let channel = (property.raw() - PortraitEyes.raw()) as usize;
                let cursor = value as u8;
                let forced = (cursor != u8::MAX).then_some(usize::from(cursor));
                if let Some(index) = p.timeline {
                    let track = &catalog.native_portraits.recipes[&index].tracks[channel];
                    require(
                        track.is_empty() || forced.is_none_or(|cursor| cursor < track.len()),
                        "portrait expression index out of range",
                    )?;
                }
                p.forced[channel] = forced;
            }
            None
        }
        _ => return Err("unsupported portrait property".into()),
    };
    let Some(scalar) = scalar else {
        return answer(0);
    };
    // Convert scale to a percentage in double precision before truncation.
    let units = if matches!(property, ScaleX | ScaleY) {
        100.
    } else {
        1.
    };
    let old = (f64::from(*scalar) * units) as i32;
    if let Some(value) = write {
        *scalar = (f64::from(value) / units) as f32;
    }
    answer(old)
}
