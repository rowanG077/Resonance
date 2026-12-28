//! Resolve optional authored presentation into the existing action event stream.
use crate::battle::encounter::resources::Resources;
use anyhow::{Context, Result, ensure};
use resonance_battle::{AttackEvent, AttackOrigin, ModelDefinition, SpellCamera, StageTint};
use resonance_content::battle_martial::Presentation;

impl Resources<'_> {
    pub(in crate::battle) fn skill_presentation(
        &mut self,
        owner: Option<&resonance_content::characters::Key>,
        skill: Option<u16>,
        model: Option<&ModelDefinition>,
        event: Presentation,
    ) -> Result<AttackEvent> {
        Ok(match event {
            Presentation::Notice { text, duration } => {
                ensure!(duration > 0 && !text.is_empty(), "empty martial notice");
                AttackEvent::EffectNotice { text, duration }
            }
            Presentation::SkillEffect { member, bone } => {
                let skill = skill.context("skill effect requires an arte")?;
                let bank = self
                    .arte_scenes
                    .get(&resonance_battle::ArteScene::Skill(skill))
                    .and_then(|scene| scene.bank.as_ref())
                    .context("authored presentation has no stored skill artwork")?;
                let appearance = self.prepared.effect_member(bank, member)?;
                if let Some(name) = bone {
                    let model = model.context("skill presentation requires an actor model")?;
                    let bone = model
                        .skeleton
                        .bones
                        .iter()
                        .position(|bone| bone.name == name)
                        .with_context(|| format!("authored effect is missing bone {name}"))?;
                    AttackEvent::EffectAt {
                        appearance,
                        origin: AttackOrigin::Bone(resonance_battle::MeleeAnchor {
                            group: None,
                            resource: model.resource,
                            bone: bone.try_into()?,
                        }),
                        heading: None,
                        scale: Some(1.),
                        follow: false,
                    }
                } else {
                    AttackEvent::InitializedActionEffect {
                        appearance,
                        origin: AttackOrigin::ActorRoot,
                    }
                }
            }
            Presentation::StageTint { color, duration } => {
                ensure!(duration > 0, "empty authored stage tint");
                AttackEvent::StageTint(StageTint { color, duration })
            }
            Presentation::Camera { bounds, duration } => {
                bounds.validate()?;
                ensure!(duration > 0, "empty authored scene camera");
                AttackEvent::SceneCamera(SpellCamera { bounds, duration })
            }
            Presentation::Cutin {
                image,
                costume_images,
                duration,
                hold_ticks,
            } => {
                let skill = skill.context("cut-in requires an arte")?;
                let image = match owner {
                    Some(owner) => self
                        .costumes
                        .get(owner)
                        .and_then(|costume| costume_images.get(*costume))
                        .copied()
                        .unwrap_or(image),
                    _ => image,
                };
                ensure!(
                    self.arte_scenes
                        .get(&resonance_battle::ArteScene::Skill(skill))
                        .and_then(|scene| scene.choreography.cutin.as_ref())
                        .and_then(|cutin| cutin.images.get(usize::from(image)))
                        .is_some(),
                    "skill {skill} cut-in image {image} is missing"
                );
                ensure!(duration > 0, "empty authored cut-in");
                AttackEvent::Cutin {
                    scene: resonance_battle::ArteScene::Skill(skill),
                    image,
                    hold_ticks,
                    duration,
                }
            }
            Presentation::EquipSkillWeapon => AttackEvent::TemporaryWeapons(
                self.skill_weapons
                    .get(&(
                        owner
                            .context("skill weapon requires a party owner")?
                            .clone(),
                        skill.context("skill weapon requires an arte")?,
                    ))
                    .context("authored presentation has no stored skill weapon")?
                    .clone(),
            ),
            Presentation::RestoreWeapons => AttackEvent::RestoreWeapons,
            Presentation::WeaponVisibility { slot, visible } => {
                AttackEvent::WeaponVisibility(vec![(Some(slot), visible)])
            }
        })
    }
}
