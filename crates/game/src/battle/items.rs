//! Prepared ordinary-item resources and a borrowed view of the session inventory.
use super::{model::ModelSource, voice};
use anyhow::{Context, Result, ensure};
use resonance_battle::{ActorId, EffectAppearance, ModelDefinition, Sound, item};
use resonance_content::{battle_effect::Tints, battle_profile::ProfileBody};
use std::{collections::BTreeMap, sync::Arc};
use symphonia_constants::BattleCue;
use symphonia_constants::CommonEffect;

/// Menu observations borrow the same Party that the synchronous release spends.
/// Live conditions, availability and vitals belong to Battle.
pub struct Inventory<'a> {
    pub party: &'a resonance_events::party::Party,
    pub menus: &'a resonance_content::menu_data::MenuData,
    pub roster: &'a [(ActorId, resonance_content::characters::Key)],
}
impl Inventory<'_> {
    pub fn name(&self, owner: &resonance_content::characters::Key) -> Result<&str> {
        let member = self
            .party
            .member(owner)
            .context("missing inventory actor owner")?;
        member
            .display_name(self.menus)
            .context("missing inventory actor caption")
    }
}

/// Scene feedback for committed item releases. Each use requests one user voice.
#[derive(Clone)]
pub struct Feedback {
    pub use_effect: EffectAppearance,
    pub revival_effect: EffectAppearance,
    pub sound: Option<Sound>,
    pub buff_tint: Option<[u8; 3]>,
    pub scan_tint: Option<[u8; 3]>,
    pub actors: Vec<ActorFeedback>,
}

#[derive(Default, Clone)]
pub struct ActorFeedback {
    pub use_offset: [f32; 3],
    pub used: Option<Sound>,
    pub discovery: Option<Sound>,
}

/// Bind item timing and optional scene feedback in the same actor visit.
pub fn prepare<'a>(
    resolver: &voice::Resolver<'_>,
    tints: Option<&Tints>,
    actors: impl IntoIterator<
        Item = (
            ModelSource,
            Option<&'a ModelDefinition>,
            &'a ProfileBody,
            bool,
        ),
    >,
    common_resource: resonance_battle::ResourceId,
    policies: Arc<BTreeMap<u16, item::Policy>>,
    mut resolve: impl FnMut(voice::Sound) -> Result<Option<Sound>>,
) -> Result<(item::Definition, Feedback)> {
    let mut rows = Vec::new();
    let mut targets = Vec::new();
    let mut feedback = Vec::new();
    for (source, model, profile, quick) in actors {
        targets.push(item::TargetDefinition {
            inactive_selectable: profile.traits.inactive_item_target,
            excluded: profile.traits.item_target_excluded,
        });
        let ModelSource::Party(ref character) = source else {
            ensure!(
                matches!(source, ModelSource::Enemy(_)),
                "item roster contains a non-actor"
            );
            rows.push(None);
            feedback.push(ActorFeedback::default());
            continue;
        };
        rows.push(Some(item::ActorDefinition {
            motion: super::model::common_motion(model, super::model::MotionRole::Item),
            quick,
        }));
        feedback.push(ActorFeedback {
            use_offset: resolver.party_table().member(character)?.item_use_offset,
            used: resolver.select(source.clone(), |v| v.item_use.clone(), &mut resolve)?,
            discovery: if resolver.original_role(&source)? == Some(super::party::Character::Raine) {
                resolver.original_voice(
                    source.clone(),
                    Some(voice::Sound::from(BattleCue::RaineLearnedArte)),
                    &mut resolve,
                )?
            } else {
                None
            },
        });
    }
    Ok((
        item::Definition {
            policies,
            actors: rows,
            targets,
        },
        Feedback {
            use_effect: EffectAppearance {
                resource: common_resource,
                member: CommonEffect::ItemUse.raw(),
            },
            revival_effect: EffectAppearance {
                resource: common_resource,
                member: CommonEffect::Revival.raw(),
            },
            sound: resolve(voice::Sound::from(BattleCue::ItemUse))?,
            scan_tint: tints.map(|tints| tints.actors.scan[..3].try_into().unwrap()),
            buff_tint: tints.map(|tints| tints.actors.buff[..3].try_into().unwrap()),
            actors: feedback,
        },
    ))
}

/// The picker, simulation, inventory and notices all use the same one-based handle.
pub(super) fn policies(
    menus: &resonance_content::menu_data::MenuData,
) -> Result<BTreeMap<u16, item::Policy>> {
    use resonance_battle::{
        conditions::{Buff, Cure},
        item::Effect,
    };
    use resonance_content::items::BattleUse as Source;
    menus
        .items
        .values()
        .enumerate()
        .filter_map(|(handle, entry)| entry.battle_use.map(|policy| (handle, policy)))
        .map(|(handle, policy)| {
            let effect = match policy.effect {
                Source::Recover {
                    hp,
                    tp,
                    party: false,
                } => Effect::Recover { hp, tp },
                Source::Recover {
                    hp,
                    tp,
                    party: true,
                } => Effect::PartyRecover { hp, tp },
                Source::FullRecovery => Effect::FullRecovery,
                Source::Revive => Effect::Revive,
                Source::Cure => Effect::Cure(Cure::Physical),
                Source::CureAll => Effect::Cure(Cure::All),
                Source::AntiMagic => Effect::Cure(Cure::AntiMagic),
                Source::Flare => Effect::Buff(Buff::Flare),
                Source::Guard => Effect::Buff(Buff::Guard),
                Source::Acuity => Effect::Buff(Buff::Acuity),
                Source::PhysicalAilmentGuard => Effect::Buff(Buff::PhysicalAilmentGuard),
                Source::MagicalAilmentGuard => Effect::Buff(Buff::MagicalAilmentGuard),
                Source::PhysicalBarrier { persistent } => {
                    Effect::Buff(Buff::PhysicalBarrier { persistent })
                }
                Source::MagicalBarrier { persistent } => {
                    Effect::Buff(Buff::MagicalBarrier { persistent })
                }
                Source::Quartz { element } => Effect::Buff(Buff::Quartz(element)),
                Source::Scan => Effect::Scan,
                Source::AllDivide => Effect::AllDivide,
                Source::AllMultiply => Effect::AllMultiply,
                Source::UnisonGauge => Effect::UnisonGauge,
                Source::OverLimit => Effect::Overlimit,
                Source::Hourglass => Effect::Hourglass,
                Source::Haste { percent, duration } => Effect::Haste {
                    percent,
                    updates: duration,
                },
            };
            Ok((
                resonance_content::menu_data::ui_handle(handle)?,
                item::Policy {
                    effect,
                    records_gel_use: policy.records_gel_use,
                    records_potion_use: policy.records_potion_use,
                },
            ))
        })
        .collect()
}
