//! Resolve optional authored presentation into the existing action event stream.
use crate::battle::encounter::resources::Resources;
use anyhow::{Context, Result, ensure};
use resonance_battle::{AttackEvent, AttackOrigin, ModelDefinition, SpellCamera, StageTint};
use resonance_content::battle_action::Command as Op;
use resonance_content::battle_martial::Presentation;

impl Resources<'_> {
    pub(in crate::battle) fn skill_presentation(
        &mut self,
        owner: Option<super::Performer<'_>>,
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
                    .scenes
                    .artes
                    .get(&resonance_battle::ArteScene::Skill(skill))
                    .and_then(|scene| scene.bank.as_ref())
                    .context("authored presentation has no stored skill artwork")?;
                let appearance = self.prepared.effect_member(bank, member)?;
                if let Some(name) = bone {
                    let model = model.context("skill presentation requires an actor model")?;
                    let bone = model
                        .skeleton
                        .bone(&name)
                        .with_context(|| format!("authored effect is missing bone {name}"))?;
                    crate::battle::model::bone_effect(model, bone, appearance, Some(1.))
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
                let image = owner
                    .and_then(|owner| costume_images.get(owner.costume))
                    .copied()
                    .unwrap_or(image);
                ensure!(
                    self.scenes
                        .artes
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
                owner
                    .context("skill weapon requires a party owner")?
                    .skills
                    .get(&skill.context("skill weapon requires an arte")?)
                    .context("authored presentation has no stored skill weapon")?
                    .clone(),
            ),
            Presentation::RestoreWeapons => AttackEvent::RestoreWeapons,
            Presentation::WeaponVisibility { slot, visible } => {
                AttackEvent::Command(Op::WeaponVisibility(vec![(Some(slot), visible)]))
            }
        })
    }
}
