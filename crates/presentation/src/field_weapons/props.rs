//! Some scripts stage an equipment prop directly in the world. There is no
//! preceding attach operation from which to remember its character and slot.
use resonance_content::{characters, field::LOCAL_MODEL_RESOURCES};
use resonance_events::{Actor, FieldWeapon, ResourceLibrary};
use std::{collections::BTreeMap, sync::Arc};
use symphonia_constants::{FieldEquipmentModelId as Model, PartyCharacterId as Character};

fn standalone(model: Model) -> FieldWeapon {
    let (character, slot) = match model {
        Model::LloydSword => (Character::Lloyd, 0),
        Model::LloydSecondSword => (Character::Lloyd, 1),
        Model::ColetteChakram => (Character::Colette, 0),
        Model::GenisKendama | Model::GenisKendamaField => (Character::Genis, 0),
        Model::RaineStaff => (Character::Raine, 0),
        Model::SheenaCard => (Character::Sheena, 0),
        Model::SheenaSecondCard => (Character::Sheena, 1),
        Model::ZelosSword => (Character::Zelos, 0),
        Model::ZelosShield => (Character::Zelos, 1),
        Model::PreseaAxe => (Character::Presea, 0),
        Model::RegalGreave => (Character::Regal, 0),
        Model::RegalSecondGreave => (Character::Regal, 1),
        Model::KratosSword => (Character::Kratos, 0),
        Model::KratosShield => (Character::Kratos, 1),
    };
    FieldWeapon { character, slot }
}

#[test]
fn staged_weapons_match_the_grip_and_leave_unrelated_props_alone() {
    let axe = Model::PreseaAxe;
    let original = ["PRE000_AXE01_OUTLINE", "PRE000_AXE01"].map(String::from);
    let held = ["KI00_BONE01", "PRE000_AXE01", "PRE000_AXE01_OUTLINE"].map(String::from);
    let split = [
        "PRE000_AXE_A01",
        "PRE000_AXE_BASE01",
        "PRE000_AXE_OUTLINE_BASE01",
    ]
    .map(String::from);
    assert_eq!(local_grip(axe, &original, &held), Some(Grip::Held(1)));
    assert_eq!(
        local_grip(axe, &original, &split),
        Some(Grip::Breakable { base: 1, shard: 0 })
    );
    assert_eq!(local_grip(axe, &original, &split[..2]), None);
    let cylinders = ["CYLINDER01", "CYLINDER02"].map(String::from);
    let unrelated = ["KI00_BONE01", "CYLINDER01", "CYLINDER02"].map(String::from);
    assert_eq!(local_grip(Model::RaineStaff, &cylinders, &unrelated), None);
}

/// A separate animation rig can still contain the original body and outline.
/// The breakable axe instead has a base joint and independently moving shards.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Grip {
    Held(u16),
    Breakable { base: u16, shard: u16 },
}

fn local_grip(model: Model, original: &[String], local: &[String]) -> Option<Grip> {
    let index =
        |name: &str| u16::try_from(local.iter().position(|n| n.eq_ignore_ascii_case(name))?).ok();
    if model == Model::PreseaAxe
        && let Some(base) = index("PRE000_AXE_BASE01")
    {
        index("PRE000_AXE_OUTLINE_BASE01")?;
        return Some(Grip::Breakable {
            base,
            shard: index("PRE000_AXE_A01")?,
        });
    }
    // Generic names like CYLINDER01 occur on unrelated props. Require the
    // weapon's named mesh pair, carried by a distinct grip rig.
    let [a, b] = original else { return None };
    let (body, outline) = if a.len() < b.len() { (a, b) } else { (b, a) };
    if local.len() <= original.len() || !outline.eq_ignore_ascii_case(&format!("{body}_outline")) {
        return None;
    }
    index(outline)?;
    Some(Grip::Held(index(body)?))
}

struct Binding {
    native: u32,
    placeholder: Model,
    owner: characters::Key,
    grip: Option<Grip>,
}

#[derive(Default)]
pub(super) struct Bindings {
    revision: Option<Arc<()>>,
    models: BTreeMap<u32, Binding>,
}

impl Bindings {
    pub(super) fn refresh(&mut self, revision: &Arc<()>, resources: &ResourceLibrary) {
        if self
            .revision
            .as_ref()
            .is_some_and(|old| Arc::ptr_eq(old, revision))
        {
            return;
        }
        self.models.clear();
        self.revision = Some(revision.clone());
        let Ok(library) = resources.namespace() else {
            return;
        };
        let originals = resources
            .models
            .values()
            .filter_map(|model| Some((Model::try_from(model.native_resource?).ok()?, &model.names)))
            .collect::<Vec<_>>();
        for (&resource, model) in &resources.models {
            let Some(native) = model.native_resource else {
                continue;
            };
            let (placeholder, grip) = if let Ok(placeholder) = Model::try_from(native) {
                (placeholder, None)
            } else if LOCAL_MODEL_RESOURCES.contains(&native) {
                let mut matches = originals
                    .iter()
                    .filter_map(|&(id, names)| Some((id, local_grip(id, names, &model.names)?)));
                let Some(found) = matches.next() else {
                    continue;
                };
                // Some characters share model names. Never guess between them.
                if matches.any(|other| other != found) {
                    continue;
                }
                (found.0, Some(found.1))
            } else {
                continue;
            };
            let weapon = standalone(placeholder);
            let Ok(owner) = library.native_key::<characters::Entry>(weapon.character.into()) else {
                continue;
            };
            self.models.insert(
                resource,
                Binding {
                    native,
                    placeholder,
                    owner,
                    grip,
                },
            );
        }
    }

    pub(super) fn staged(&self, actor: &Actor) -> Option<(FieldWeapon, &characters::Key)> {
        let binding = self.models.get(&actor.resource?)?;
        if actor.native_resource != Some(binding.native) || actor.model_resource() != actor.resource
        {
            return None;
        }
        let weapon = standalone(binding.placeholder);
        if let Some(attachment) = &actor.attachment {
            // Only the local rig lacks the ordinary weapon attachment record.
            binding.grip?;
            return Some((
                FieldWeapon::from_attachment(
                    binding.placeholder.raw(),
                    weapon.character.into(),
                    &attachment.bone,
                )?,
                &binding.owner,
            ));
        }
        Some((weapon, &binding.owner))
    }

    pub(super) fn grip(&self, resource: u32) -> Option<Grip> {
        self.models.get(&resource)?.grip
    }
}
