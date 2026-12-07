//! One preparation path for resident, edited and encounter-local effects.
//! Programs keep their captured source alive. Only the particle bindings,
//! sound order and model dependencies need indexing.
use super::*;
use crate::{ParticleDefinition, PreparedEffectModel, Sound};
use resonance_content::battle_effect::declaration::Declaration;
use std::collections::{BTreeSet, btree_map::Entry};
#[cfg(any(test, feature = "test-support"))]
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

type Models = BTreeMap<u8, PreparedEffectModel>;
type Particles = BTreeMap<u8, Arc<ParticleDefinition>>;

#[derive(Default)]
pub struct EffectLibrary {
    banks: BTreeMap<usize, Resident>,
    #[cfg(any(test, feature = "test-support"))]
    hits: AtomicU64,
    #[cfg(any(test, feature = "test-support"))]
    validations: AtomicU64,
}

struct Resident {
    // Keep this allocation distinct even when all schedules fail validation.
    source: Arc<SourceBank>,
    models: Models,
    particles: Particles,
    programs: BTreeMap<u16, Recipe>,
}

struct Recipe {
    program: Arc<EffectDefinition>,
    models: BTreeSet<u8>,
}

impl EffectDefinition {
    fn read(source: &Arc<SourceBank>, member: u16, shared: &mut Particles) -> Result<Arc<Self>> {
        let mut program = Self::new(source, member);
        for event in source.program(usize::from(member))? {
            let Some(particle) = program.index(event) else {
                continue;
            };
            let definition = match shared.entry(particle) {
                Entry::Occupied(slot) => slot.into_mut(),
                Entry::Vacant(slot) => {
                    let declaration = &source.actors[usize::from(particle)];
                    let model = match declaration {
                        Declaration::ModelParticle { binding, .. } => Some(*binding),
                        _ => None,
                    };
                    slot.insert(Arc::new(ParticleDefinition {
                        member: particle.into(),
                        model,
                        data: declaration.template()?.clone(),
                    }))
                }
            };
            program.particles.insert(particle, definition.clone());
        }
        Ok(Arc::new(program))
    }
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
        let bank = self
            .banks
            .entry(Arc::as_ptr(source) as usize)
            .or_insert_with(|| Resident {
                source: source.clone(),
                models: models.clone(),
                particles: Particles::new(),
                programs: BTreeMap::new(),
            });
        for (member, _) in (0..=u16::MAX).zip(&source.programs) {
            if cancelled() {
                break;
            }
            let Entry::Vacant(entry) = bank.programs.entry(member) else {
                continue;
            };
            let Ok(program) = EffectDefinition::read(source, member, &mut bank.particles) else {
                continue;
            };
            let mut used = BTreeSet::new();
            if program
                .validate(
                    &mut |slot| {
                        used.insert(slot);
                        bank.models.get(&slot)
                    },
                    &|_| true,
                )
                .is_ok()
            {
                entry.insert(Recipe {
                    program,
                    models: used,
                });
            }
        }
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
        let resident = self
            .banks
            .get(&(Arc::as_ptr(source) as usize))
            .filter(|bank| {
                Arc::ptr_eq(&bank.source, source)
                    && members
                        .iter()
                        .all(|member| bank.programs.contains_key(member))
            });
        let mut shared = Particles::new();
        let mut selected = Vec::with_capacity(members.len());
        for member in members {
            if let Some(bank) = resident {
                let recipe = &bank.programs[&member];
                let same = recipe.models.iter().all(|slot| {
                    models
                        .get(slot)
                        .is_some_and(|model| bank.models[slot].same_definition(model))
                });
                #[cfg(any(test, feature = "test-support"))]
                {
                    self.hits.fetch_add(1, Relaxed);
                    self.validations.fetch_add(u64::from(same), Relaxed);
                }
                selected.push((member, recipe.program.clone(), same));
            } else if let Some(program) = diagnostics.attempt(
                &format!("battle effect {resource}:{member}"),
                EffectDefinition::read(source, member, &mut shared),
            )? {
                selected.push((member, program, false));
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
    use crate::{
        effect::tests::model_binding,
        tests::{effect_model, model_definition, particle_spawn},
    };
    use resonance_content::{
        battle_effect::{EffectOperation, visual::ModelVisual},
        observe,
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
            self.library.banks.values().map(|b| b.programs.len()).sum()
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
