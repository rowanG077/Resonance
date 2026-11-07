use super::*;
use crate::skit::{Media, Portrait};
use symphonia_constants::{ActorProperty, PortraitTalkMode, WaitCondition};

impl ResourceLibrary {
    /// The native selector, when supplied, is also reported by the media clock.
    pub(super) fn resolve_skit_voice(
        &self,
        value: &NativeValue,
    ) -> Result<(Option<u32>, resonance_content::sound::Key), String> {
        match value {
            NativeValue::Scalar(id) => {
                let original = *id as u32;
                let catalog = self.skits.as_ref().ok_or("skit catalogue missing")?;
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
    pub(super) fn request_skit(
        &mut self,
        op: NativeCall,
        a: &[NativeValue],
        _: &mut Memory,
    ) -> Result<NativeResult, String> {
        let catalog = self
            .resources
            .skits
            .as_ref()
            .ok_or("skit catalogue missing")?;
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
            return Ok(NativeResult::Continue(None));
        }
        require(
            self.world.skit_request.is_none() && self.world.skit.is_none(),
            "nested skit request",
        )?;
        let skippable = preview || a[1].as_scalar()? != 0;
        let operation = self.world.queue_skit(key, skippable, preview, None)?;
        *self.wait = Some(Wait::Complete(operation));
        Ok(NativeResult::Suspend)
    }

    pub(crate) fn skit_voice(&mut self, value: &NativeValue) -> Result<NativeResult, String> {
        if value == &NativeValue::Scalar(-1) {
            self.world
                .skit
                .as_mut()
                .ok_or("voice outside a skit")?
                .media = None;
            self.world
                .audio_commands
                .push(crate::AudioCommand::StopVoice);
            return Ok(NativeResult::Continue(None));
        }
        let catalog = self
            .resources
            .skits
            .as_ref()
            .ok_or("skit catalogue missing")?;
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
        let catalog = self
            .resources
            .skits
            .as_ref()
            .ok_or("skit catalogue missing")?;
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

    pub(super) fn skit_values(
        &mut self,
        op: NativeCall,
        args: &[NativeValue],
        _: &mut Memory,
    ) -> Result<NativeResult, String> {
        let resource = match op {
            NativeCall::LoadPortrait => {
                let resource = self.portrait_source(&args[0])?;
                let scene = self.world.skit.as_mut().ok_or("portrait outside a skit")?;
                return Ok(NativeResult::Continue(Some(scene.load_portrait(resource)?)));
            }
            NativeCall::CreatePortrait => self.portrait_resource(&args[1])?,
            _ => return Err("unsupported typed portrait service".into()),
        };
        let args = args
            .iter()
            .enumerate()
            .map(
                |(index, value)| {
                    if index == 1 { Ok(0) } else { value.as_scalar() }
                },
            )
            .collect::<Result<Vec<_>, _>>()?;
        self.create_portrait(&args, resource)
    }

    fn create_portrait(&mut self, a: &[i32], resource: u32) -> Result<NativeResult, String> {
        let catalog = self
            .resources
            .skits
            .as_ref()
            .ok_or("skit catalogue missing")?;
        let random = [
            (self.world.random() as u16 % 100) as i16,
            (self.world.random() as u16 % 100) as i16,
            0,
        ];
        let scene = self
            .world
            .skit
            .as_mut()
            .ok_or("portrait service outside a skit")?;
        let asset = catalog
            .portraits
            .get(&resource)
            .ok_or("portrait handle is not loaded")?;
        let timeline = ((a[12] as u32) >> 16 == 13).then_some((a[12] & 0xffff) as u16);
        require(
            timeline.is_none_or(|index| catalog.native_portraits.recipes.contains_key(&index)),
            "portrait timeline is not cooked",
        )?;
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
                counters: random,
                ..Portrait::from_tiles(a[0], resource, asset)
            },
        );
        Ok(NativeResult::Continue(None))
    }

    pub(super) fn skit(
        &mut self,
        op: NativeCall,
        a: &[i32],
        memory: &mut Memory,
    ) -> Result<NativeResult, String> {
        if op == NativeCall::SetSkitSubtitle {
            require(self.world.skit.is_some(), "portrait service outside a skit")?;
            let resolved = self.resolve_message(a[2], memory)?;
            let mut subtitle = String::new();
            for token in resolved.tokens {
                match token {
                    crate::dialogue::TextToken::Text { text } => subtitle.push_str(&text),
                    other => return Err(format!("unsupported skit subtitle token {other:?}")),
                }
            }
            let scene = self.world.skit.as_mut().unwrap();
            scene.set_subtitle(subtitle, self.world.tick);
            return Ok(NativeResult::Continue(None));
        }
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
                use ActorProperty::*;
                let property =
                    ActorProperty::try_from(a[1]).map_err(|_| "unsupported portrait property")?;
                require(
                    matches!(
                        property,
                        PositionX
                            | PositionY
                            | WanderRadius
                            | ScaleX
                            | ScaleY
                            | TiltX
                            | TiltY
                            | ImmediateHeading
                            | PortraitTimeline
                            | PortraitEyes
                            | PortraitMouth
                    ),
                    "unsupported portrait property",
                )?;
                if let Some(portrait) = scene.portraits.values_mut().find(|p| p.id == a[0]) {
                    let scalar = match property {
                        PositionX | PositionY => Some(
                            &mut portrait.position[(property.raw() - PositionX.raw()) as usize],
                        ),
                        // Portraits reuse the radius slot for a signed fade
                        // rate and the scale axes for current and target size.
                        WanderRadius => Some(&mut portrait.fade_step),
                        ScaleX => Some(&mut portrait.scale),
                        ScaleY => Some(&mut portrait.scale_target),
                        TiltX | TiltY => {
                            Some(&mut portrait.tilt[(property.raw() - TiltX.raw()) as usize])
                        }
                        ImmediateHeading => Some(&mut portrait.angle),
                        _ => None,
                    };
                    if let Some(scalar) = scalar {
                        let units = if matches!(property, ScaleX | ScaleY) {
                            100.
                        } else {
                            1.
                        };
                        // Convert scale to a percentage in double precision
                        // before truncating to an integer.
                        let old = (f64::from(*scalar) * units) as i32;
                        if op == NativeCall::SetActorProperty {
                            *scalar = (f64::from(a[2]) / units) as f32;
                        }
                        return Ok(NativeResult::Continue(Some(old)));
                    }
                    if property == PortraitTimeline {
                        if op == NativeCall::SetActorProperty {
                            let timeline =
                                ((a[2] as u32) >> 16 == 13).then_some((a[2] & 0xffff) as u16);
                            require(
                                timeline.is_none_or(|index| {
                                    catalog.native_portraits.recipes.contains_key(&index)
                                }),
                                "portrait timeline is not cooked",
                            )?;
                            portrait.timeline = timeline;
                        }
                        return Ok(NativeResult::Continue(Some(0)));
                    }
                    let channel = (property.raw() - PortraitEyes.raw()) as usize;
                    if op == NativeCall::SetActorProperty {
                        let cursor = a[2] as u8;
                        let forced = (cursor != u8::MAX).then_some(usize::from(cursor));
                        if let Some(index) = portrait.timeline {
                            let track = &catalog.native_portraits.recipes[&index].tracks[channel];
                            require(
                                track.is_empty()
                                    || forced.is_none_or(|cursor| cursor < track.len()),
                                "portrait expression index out of range",
                            )?;
                        }
                        portrait.forced[channel] = forced;
                    }
                }
                return Ok(NativeResult::Continue(Some(0)));
            }
            NativeCall::SetActorPosition => {
                if let Some(portrait) = scene.portraits.values_mut().find(|p| p.id == a[0]) {
                    portrait.position = [a[1] as f32, a[2] as f32, a[3] as f32];
                }
            }
            NativeCall::MoveActor => {
                if let Some(portrait) = scene.portraits.values_mut().find(|p| p.id == a[0]) {
                    let target = [a[1] as f32, a[2] as f32, a[3] as f32];
                    portrait.motion =
                        Some(crate::ActorMotion::toward(portrait.position, target, a[4])?);
                }
            }
            NativeCall::ScalePortrait => {
                let Some(portrait) = scene.portraits.values_mut().find(|p| p.id == a[0]) else {
                    return Ok(NativeResult::Continue(None));
                };
                portrait.scale_target = a[1] as f32 / 100.;
                portrait.scale_step = (portrait.scale_target - portrait.scale) / a[2].max(1) as f32;
            }
            NativeCall::SetPortraitTalking => {
                let mode = PortraitTalkMode::try_from(a[1] as u32).ok();
                if matches!(
                    mode,
                    Some(PortraitTalkMode::Exclusive | PortraitTalkMode::StopAll)
                ) {
                    for portrait in scene.portraits.values_mut() {
                        portrait.talking = false;
                    }
                }
                if mode != Some(PortraitTalkMode::StopAll)
                    && let Some(portrait) = scene.portraits.values_mut().find(|p| p.id == a[0])
                {
                    portrait.talking = true;
                }
            }
            NativeCall::WaitMediaPosition => {
                return self
                    .yield_command(WaitCondition::MediaPosition, &NativeValue::Scalar(a[0]));
            }
            _ => return Err(format!("unsupported skit native {op:?}")),
        }
        Ok(NativeResult::Continue(None))
    }
}
