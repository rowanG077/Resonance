//! One preparation path for resident, edited and encounter-local effects.
//! Programs keep their captured source alive. Only the particle bindings,
//! sound order and model dependencies need indexing.
use super::*;
use crate::{PreparedEffectModel, Sound};
use std::collections::{BTreeSet, btree_map::Entry};
#[cfg(any(test, feature = "test-support"))]
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

type Models = BTreeMap<u8, PreparedEffectModel>;

#[derive(Default)]
pub struct EffectLibrary {
    // A cached program owns its source, so no other capture can reuse its address.
    programs: BTreeMap<(usize, u16), Arc<EffectDefinition>>,
    #[cfg(any(test, feature = "test-support"))]
    hits: AtomicU64,
    #[cfg(any(test, feature = "test-support"))]
    validations: AtomicU64,
}

impl EffectLibrary {
    /// Only successful full-cue validation can be reused with muted cues.
    /// A failed or cancelled preload leaves the ordinary selected path available.
    pub fn warm(
        &mut self,
        source: &Arc<SourceBank>,
        models: &Models,
        cancelled: &impl Fn() -> bool,
    ) {
        let key = Arc::as_ptr(source) as usize;
        for (member, _) in (0..=u16::MAX).zip(&source.programs) {
            if cancelled() {
                break;
            }
            let Entry::Vacant(entry) = self.programs.entry((key, member)) else {
                continue;
            };
            let Ok(mut program) = EffectDefinition::read(source, member) else {
                continue;
            };
            let mut checked = BTreeMap::new();
            if program
                .validate(
                    &mut |slot| {
                        let model = models.get(&slot)?;
                        checked
                            .entry(slot)
                            .or_insert_with(|| model.definition().clone());
                        Some(model)
                    },
                    &|_| true,
                )
                .is_ok()
            {
                program.checked_models = checked;
                entry.insert(Arc::new(program));
            }
        }
    }

    /// Look up the programs admitted for this exact capture during warm-up.
    pub fn lookup<'a>(
        &'a self,
        source: &Arc<SourceBank>,
    ) -> impl Fn(u16) -> Option<&'a Arc<EffectDefinition>> {
        let key = Arc::as_ptr(source) as usize;
        move |member| self.programs.get(&(key, member))
    }

    pub fn prepare(
        &self,
        source: &Arc<SourceBank>,
        resource: ResourceId,
        members: &[u16],
        models: Models,
        sound: &mut impl FnMut(u16) -> Result<Option<Sound>>,
        diagnostics: &Diagnostics,
    ) -> Result<EffectBank> {
        let members = members.iter().copied().collect::<BTreeSet<_>>();
        let lookup = self.lookup(source);
        let mut selected = Vec::with_capacity(members.len());
        for member in members {
            if let Some(program) = lookup(member) {
                let same = program.checked_models.iter().all(|(slot, expected)| {
                    models
                        .get(slot)
                        .is_some_and(|model| Arc::ptr_eq(expected, model.definition()))
                });
                #[cfg(any(test, feature = "test-support"))]
                {
                    self.hits.fetch_add(1, Relaxed);
                    self.validations.fetch_add(u64::from(same), Relaxed);
                }
                selected.push((member, program.clone(), same));
            } else if let Some(program) = diagnostics.attempt(
                &format!("battle effect {resource}:{member}"),
                EffectDefinition::read(source, member),
            )? {
                selected.push((member, Arc::new(program), false));
            }
        }
        EffectBank::select(resource, models, selected, sound, diagnostics)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn hits(&self) -> u64 {
        self.hits.load(Relaxed)
    }
    #[cfg(any(test, feature = "test-support"))]
    pub fn validations(&self) -> u64 {
        self.validations.load(Relaxed)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::prelude::*;
    use crate::{
        effect::tests::model_binding,
        tests::{effect_model, particle_spawn},
    };
    use resonance_content::battle_effect::{
        EffectOperation, declaration::Declaration, visual::ModelVisual,
    };

    fn model(clip: Option<u16>) -> Result<PreparedEffectModel> {
        match clip {
            Some(clip) => PreparedEffectModel::from_test_body(model_definition(1, [(clip, 8.)])),
            None => effect_model(1),
        }
    }

    fn sound(at: u32, id: u16) -> ScheduledEvent {
        ScheduledEvent {
            at,
            operation: EffectOperation::Sound { id, priority: 0 },
        }
    }

    fn notice(at: u32, text: &str) -> ScheduledEvent {
        ScheduledEvent {
            at,
            operation: EffectOperation::Notice { text: text.into() },
        }
    }

    #[derive(Default)]
    struct Fixture {
        source: Arc<SourceBank>,
        library: EffectLibrary,
        diagnostics: Diagnostics,
    }

    impl Fixture {
        fn new(programs: Vec<Vec<ScheduledEvent>>) -> Self {
            let bank = SourceBank {
                programs,
                ..SourceBank::default()
            };
            Self {
                source: Arc::new(bank),
                diagnostics: Diagnostics::new(true),
                ..Self::default()
            }
        }

        fn repeated() -> Result<Self> {
            let mut events = vec![particle_spawn(0, 0, Default::default())];
            events.extend([9, 5, 9, 0].map(|id| sound(0, id)));
            let mut fixture = Self::new(vec![events.clone(), events]);
            let json: serde_json::Value = serde_json::from_str(include_str!(
                "../../tests/fixtures/stun-particle-source.json"
            ))?;
            fixture
                .bank()
                .actors
                .push(serde_json::from_value(json["declaration"].clone())?);
            Ok(fixture)
        }

        fn bank(&mut self) -> &mut SourceBank {
            Arc::make_mut(&mut self.source)
        }

        fn warm(&mut self, models: Models) {
            self.library.warm(&self.source, &models, &|| false)
        }

        fn count(&self) -> usize {
            self.library.programs.len()
        }

        fn select(
            &self,
            id: u32,
            members: &[u16],
            mut resolve: impl FnMut(u16) -> Option<Sound>,
        ) -> Result<EffectBank> {
            self.library.prepare(
                &self.source,
                ResourceId(id),
                members,
                Models::new(),
                &mut |id| Ok(resolve(id)),
                &self.diagnostics,
            )
        }
    }

    #[test]
    fn validation_reuse_checks_current_models_while_banks_share_recipes() -> Result<()> {
        let original = model(Some(7))?;
        let mut fixture = Fixture::repeated()?;
        let data = fixture.bank();
        data.actors[0] = Declaration::ModelParticle {
            template: data.actors[0].particle()?,
            binding: model_binding(0, Some(7)),
            visual: serde_json::from_str::<ModelVisual>(r#"{"blend":"alpha"}"#)?,
        };
        fixture.warm([(0, original.clone()), (1, model(None)?)].into());
        let bind = |resource, model: Option<PreparedEffectModel>| {
            let models = model.into_iter().map(|m| (0, m)).collect();
            fixture.library.prepare(
                &fixture.source,
                ResourceId(resource),
                &[0],
                models,
                &mut |_| Ok(None),
                &fixture.diagnostics,
            )
        };
        let bank = bind(99, Some(original.with_resource(ResourceId(22))))?;
        observe!(bank.resource()=>ResourceId(99), fixture.library.validations()=>1);
        for invalid in [None, Some(model(None)?)] {
            assert!(bind(99, invalid).is_err());
        }
        let other = bind(100, Some(model(Some(7))?))?;
        observe!(
            Arc::ptr_eq(bank.member(0).unwrap(),other.member(0).unwrap()),
            fixture.library.validations()=>1,
        );
        Ok(())
    }

    resonance_content::scenarios! {
        setup { let mut fixture = Fixture::repeated()?; }
        selected_child_closure_is_checked_even_for_a_validated_library {
            let template = fixture.bank().actors[0].template_mut()?;
            template.ground_restitution = Some(0.5);
            template.bounce_effect = Some(2);
            fixture.warm(Models::new());
            assert!(fixture.select(99, &[0], |_| None).is_err());
            fixture.diagnostics = Diagnostics::default();
            let bank = fixture.select(99, &[0], |_| None)?;
            observe!(
                bank.member(0).is_none(),
                fixture.diagnostics.entries().len()=>1,
                fixture.library.validations()=>2,
            );
        }

        cached_programs_share_timelines_and_bind_audio_per_bank {
            fixture.warm(Models::new());
            assert_eq!(fixture.count(), 2);
            let mut calls = Vec::new();
            let first = fixture.select(7, &[1, 0, 1], |id| {
                calls.push(id);
                (id == 5).then_some(Sound::Cue(105))
            })?;
            observe!("initial sound binding";
                calls => [9, 5], "resolve in first-use order, once per bank";
                (first.sound(9), first.sound(5)) => (None, Some(Sound::Cue(105)));
            );
            let second = fixture.select(99, &[0, 1], |id| Some(Sound::Stream(id + 100)))?;
            observe!("second sound binding";
                second.sound(9) => Some(Sound::Stream(109));
                Arc::ptr_eq(first.member(0).unwrap(), second.member(0).unwrap());
                fixture.library.hits() => 4;
            );

            // An edited source is prepared afresh, with ordinary diagnostics.
            fixture.bank().programs[0].push(notice(1, ""));
            fixture.diagnostics = Diagnostics::default();
            let edited = fixture.select(7, &[0, 1], |id| Some(Sound::Cue(id)))?;
            observe!("edited source";
                edited.member(0).is_none() && edited.member(1).is_some();
                fixture.diagnostics.entries().len()=>1;
                (fixture.library.hits(),fixture.count())=>(4,2);
            );
        }
    }

    #[test]
    fn unavailable_audio_takes_no_part_in_timeline_order_validation() {
        let fixture = Fixture::new(vec![vec![sound(100, 7), notice(0, "Ready")]]);
        for available in [false, true] {
            let bank = fixture.select(77, &[0], |_| available.then_some(Sound::Cue(7)));
            assert_eq!(bank.is_ok(), !available);
        }
    }

    #[test]
    fn unavailable_effects_and_sounds_leave_other_visuals_usable() -> Result<()> {
        let unsupported = ScheduledEvent {
            at: 0,
            operation: EffectOperation::Unsupported {
                reason: "unavailable animation".into(),
            },
        };
        let mut fixture = Fixture::new(vec![vec![sound(0, 7)], vec![unsupported], vec![]]);
        fixture.diagnostics = Diagnostics::default();
        let bank = fixture.select(77, &[0, 1, 2, 2], |_| None)?;
        observe!("unavailable effects";
            bank.member(0).is_some() && bank.sound(7).is_none();
            bank.member(1).is_none();
            bank.member(2).is_some();
            fixture.diagnostics.entries().len() => 1;
        );
        fixture.diagnostics = Diagnostics::new(true);
        assert!(fixture.select(77, &[1], |_| unreachable!()).is_err());
        Ok(())
    }
}
