//! Saved keys identify content independently of which layer supplied it. Reconcile
//! only references used by gameplay. History such as use counts, mastery, flags
//! and discoveries can keep its keys even while their definitions are absent.
use super::*;
use crate::party::new_game_plus::carry_fields;
use crate::prelude::*;
use resonance_content::{grade::Benefit, input::ArteBinding};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Inactive {
    members: Vec<(usize, Member)>,
    formation: Vec<(usize, CharacterKey)>,
    // Missing recruits need their starting definitions before a new run can reset them.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pending_recruits: BTreeMap<CharacterKey, BTreeSet<Benefit>>,
    loadouts: BTreeMap<CharacterKey, Loadout>,
    items: BTreeMap<ItemKey, u8>,
    recipes: BTreeSet<RecipeKey>,
    recipe: Option<RecipeKey>,
    figurines: BTreeSet<resonance_content::figurine::Key>,
    pub(crate) script_assets: Vec<crate::AssetCell>,
    pub(crate) script_state: symphonia_script::authored::ScriptState,
}

impl Inactive {
    pub(in crate::party) fn return_doll(&mut self, key: ItemKey) {
        self.items.insert(key, 1);
    }
    pub(crate) fn is_empty(&self) -> bool {
        self.members.is_empty()
            && self.formation.is_empty()
            && self.pending_recruits.is_empty()
            && self.loadouts.is_empty()
            && self.items.is_empty()
            && self.recipes.is_empty()
            && self.recipe.is_none()
            && self.figurines.is_empty()
            && self.script_assets.is_empty()
            && self.script_state.is_empty()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Loadout {
    title: Option<TitleKey>,
    titles: BTreeSet<TitleKey>,
    costume: Option<CostumeKey>,
    equipment: [Option<ItemKey>; 6],
    techniques: BTreeSet<ArteKey>,
    disabled_techniques: BTreeSet<ArteKey>,
    unison_arte: Option<ArteKey>,
    arte_bindings: Vec<(usize, ArteBinding)>,
    ex_gems: [u8; 4],
    ex_skills: [Option<ExSkillKey>; 4],
    compound_ex_skills: BTreeSet<ExSkillKey>,
    recent_compound_ex_skills: BTreeSet<ExSkillKey>,
}

// Saved indices count both active and missing entries. Rebuild that order
// before partitioning again, even if only one of several entries has returned.
fn merge<T>(active: &mut Vec<T>, inactive: &mut Vec<(usize, T)>) {
    for (index, value) in inactive.drain(..) {
        active.insert(index.min(active.len()), value);
    }
}

fn park<T>(active: &mut Vec<T>, inactive: &mut Vec<(usize, T)>, unavailable: impl Fn(&T) -> bool) {
    debug_assert!(inactive.is_empty());
    let Some(first) = active.iter().position(&unavailable) else {
        return;
    };
    for (offset, value) in active.split_off(first).into_iter().enumerate() {
        if offset == 0 || unavailable(&value) {
            inactive.push((first + offset, value));
        } else {
            active.push(value);
        }
    }
}

fn reconcile<T: Ord>(
    active: &mut BTreeSet<T>,
    inactive: &mut BTreeSet<T>,
    available: impl Fn(&T) -> bool,
) {
    active.append(inactive);
    inactive.extend(active.extract_if(.., |key| !available(key)));
}

// A player may have filled the slot with another choice during the absence.
fn selection<T>(active: &mut Option<T>, inactive: &mut Option<T>, available: impl Fn(&T) -> bool) {
    if active.as_ref().is_some_and(|key| !available(key)) {
        *inactive = active.take();
    } else if let Some(key) = inactive.take_if(|key| available(key)) {
        active.get_or_insert(key);
    }
}

fn required<T: Eq + Clone>(
    active: &mut T,
    inactive: &mut Option<T>,
    default: &T,
    available: impl Fn(&T) -> bool,
) {
    if !available(active) {
        *inactive = Some(std::mem::replace(active, default.clone()));
    } else if let Some(key) = inactive.take_if(|key| available(key))
        && active == default
    {
        *active = key;
    }
}

impl Training {
    // A doll can disappear even when its artes remain in the catalogue.
    fn binding_available(&self, data: &SessionData, key: &ArteKey) -> bool {
        data.rules.techniques.contains_key(key) && self.can_bind_arte(data, key)
    }
}

impl PartyData {
    /// An absent owner can still have a command for a caster who forgets an arte.
    pub(in crate::party) fn clear_arte_assignments(&mut self, member: usize, id: &ArteKey) {
        let caster = self.members[member].character.clone();
        self.members[member].disabled_techniques.remove(id);
        let keep = |owner: &CharacterKey, binding: &ArteBinding| {
            assignments::binding_target(owner, binding) != (&caster, id)
        };
        let clear = |owner: &mut Member| {
            let owner = &mut **owner;
            owner
                .training
                .arte_bindings
                .retain(|b| keep(&owner.character, b));
        };
        self.members.iter_mut().for_each(clear);
        if !self.inactive.is_empty() {
            let inactive = &mut *self.inactive;
            for (_, owner) in &mut inactive.members {
                clear(owner);
            }
            for (owner, saved) in &mut inactive.loadouts {
                saved.arte_bindings.retain(|(_, b)| keep(owner, b));
            }
        }
    }

    pub(super) fn recover_content(&mut self, data: &SessionData) -> anyhow::Result<()> {
        self.recover_roster(data)?;
        let inactive = &mut *self.inactive;
        let monsters = data.catalogue::<resonance_content::monster::Monster>()?;
        for (key, knowledge) in &mut self.monsters {
            let definition = monsters.get(key).ok();
            if knowledge.variant >= 16
                || definition.is_some_and(|m| usize::from(knowledge.variant) >= m.statistics.len())
            {
                knowledge.variant = 0;
            }
        }
        let recipes = data.catalogue::<resonance_content::cooking::Recipe>()?;
        reconcile(&mut self.cooking.known, &mut inactive.recipes, |key| {
            recipes.resolve(key).is_ok()
        });
        selection(&mut self.cooking.recipe, &mut inactive.recipe, |key| {
            !inactive.recipes.contains(key)
        });
        let figures = data.catalogue::<resonance_content::figurine::Figurine>()?;
        reconcile(&mut self.figurines, &mut inactive.figurines, |key| {
            figures.resolve(key).is_ok()
        });
        inactive.recover_loadouts(&mut self.members, data)?;
        for (key, count) in self
            .items
            .extract_if(.., |key, _| !data.rules.items.contains_key(key))
        {
            add_item(&mut inactive.items, key, count);
        }
        // A returned piece of equipment may no longer fit in a full inventory.
        // Leave the excess in the save until a later load has room.
        inactive.items.retain(|key, count| {
            if let Ok(item) = data.rules.items.get(key) {
                let limit = self.new_game_plus.item_limit(item);
                let held = self.items.entry(key.clone()).or_default();
                let added = (*count).min(limit.saturating_sub(*held));
                *held += added;
                *count -= added;
            }
            *count != 0
        });
        Ok(())
    }

    fn recover_roster(&mut self, data: &SessionData) -> anyhow::Result<()> {
        let inactive = &mut *self.inactive;
        for (_, member) in &mut inactive.members {
            if !data.characters.contains_key(&member.character) {
                continue;
            }
            if let Some(benefits) = inactive.pending_recruits.remove(&member.character) {
                let mut fresh = Member::new(data, &member.character)?;
                fresh.apply_starting_hp(&self.new_game_plus.benefits);
                fresh.inherit(member, &benefits, data);
                *member = fresh;
            }
            if let Some(presets) = &mut self.strategy_presets {
                for preset in presets {
                    preset
                        .members
                        .entry(member.character.clone())
                        .or_insert(member.strategy);
                }
            }
        }
        merge(&mut self.members, &mut inactive.members);
        park(&mut self.members, &mut inactive.members, |m| {
            !data.characters.contains_key(&m.character)
        });
        let missing =
            |key: &CharacterKey| inactive.members.iter().any(|(_, m)| &m.character == key);
        // Keep any new recruits the player added while the formation was smaller.
        let mut occupied = self.formation.iter().filter(|key| !missing(key)).count();
        inactive.formation.retain(|(_, key)| {
            if missing(key) {
                return true;
            }
            occupied += 1;
            occupied <= MAX_FORMATION_SIZE
        });
        merge(&mut self.formation, &mut inactive.formation);
        park(&mut self.formation, &mut inactive.formation, missing);
        for (_, member) in &mut inactive.members {
            member.rules = None;
        }
        if !inactive.members.is_empty() {
            if self.formation.is_empty() {
                let key = self
                    .members
                    .first()
                    .map_or(&data.initial.leader, |member| &member.character)
                    .clone();
                self.add_member(data, &key).runtime()?;
            }
            if !data.characters.contains_key(&self.cooking.chef) {
                self.cooking.chef = self.formation[0].clone();
            }
            if self
                .field_leader
                .as_ref()
                .is_some_and(|key| !data.characters.contains_key(key))
            {
                self.restore_field_leader();
            }
        }
        Ok(())
    }
}

impl Inactive {
    pub(in crate::party) fn carry_over(&self, selected: &BTreeSet<Benefit>) -> Self {
        let mut next = Self::default();
        carry_fields!(selected, self => next, Recipes(recipes), Figurines(figurines));
        for (index, member) in &self.members {
            let mut benefits = selected.clone();
            if let Some(previous) = self.pending_recruits.get(&member.character) {
                benefits.retain(|benefit| previous.contains(benefit));
            }
            next.pending_recruits
                .insert(member.character.clone(), benefits);
            next.members.push((*index, member.clone()));
        }
        for (owner, saved) in &self.loadouts {
            let mut carried = Loadout::default();
            carry_fields!(selected, saved => carried,
                Tech(techniques),
                Titles(title, titles),
                ExSkills(ex_gems, ex_skills, compound_ex_skills),
            );
            if carried != Loadout::default() {
                next.loadouts.insert(owner.clone(), carried);
            }
        }
        next
    }

    fn recover_loadouts(
        &mut self,
        members: &mut [Member],
        data: &SessionData,
    ) -> anyhow::Result<()> {
        for member in members.iter_mut() {
            let saved = self.loadouts.entry(member.character.clone()).or_default();
            saved.reconcile(member, data, &mut self.items)?;
        }
        // A binding can depend on another caster's restored repertoire.
        for index in 0..members.len() {
            let member = &mut members[index];
            let saved = self.loadouts.get_mut(&member.character).unwrap();
            saved.restore_bindings(member);
            let mut slots = BTreeSet::new();
            member
                .training
                .arte_bindings
                .iter()
                .all(|binding| {
                    assignments::valid_shape(binding)
                        && binding
                            .chord
                            .shortcut_slot()
                            .is_none_or(|slot| slots.insert(slot))
                })
                .require("invalid saved arte assignment")?;
            let mut bindings = std::mem::take(&mut member.training.arte_bindings);
            park(&mut bindings, &mut saved.arte_bindings, |binding| {
                if let Some(caster) = &binding.caster {
                    return !members.iter().any(|m| {
                        &m.character == caster && m.training.can_bind_arte(data, &binding.technique)
                    });
                }
                !members[index]
                    .training
                    .binding_available(data, &binding.technique)
            });
            members[index].training.arte_bindings = bindings;
        }
        self.loadouts
            .retain(|_, saved| *saved != Loadout::default());
        Ok(())
    }
}

fn add_item(items: &mut BTreeMap<ItemKey, u8>, key: ItemKey, count: u8) {
    let held = items.entry(key).or_default();
    *held = held.saturating_add(count);
}

impl Loadout {
    fn restore_bindings(&mut self, member: &mut Member) {
        // Only this owner's new choices can supersede a missing chord or command.
        if self.arte_bindings.is_empty() {
            return;
        }
        let mut chords: BTreeSet<_> = member
            .training
            .arte_bindings
            .iter()
            .filter_map(|b| b.chord.stored_inputs())
            .collect();
        self.arte_bindings.retain(|(_, old)| {
            let (caster, arte) = assignments::binding_target(&member.character, old);
            (old.chord.is_logical() || member.recorded_binding(caster, arte).is_none())
                && old
                    .chord
                    .stored_inputs()
                    .is_none_or(|inputs| chords.insert(inputs))
        });
        merge(&mut member.training.arte_bindings, &mut self.arte_bindings);
    }

    fn reconcile(
        &mut self,
        member: &mut Member,
        data: &SessionData,
        items: &mut BTreeMap<ItemKey, u8>,
    ) -> anyhow::Result<()> {
        let member = &mut **member;
        let owner = &member.character;
        let character = &data.characters[owner];
        let initial = &character.initial;
        // Pair each live field with its parked counterpart. The policy determines
        // how to merge a player's replacement with a returning saved choice.
        macro_rules! restore {
            ($policy:ident, $field:ident $(in $training:ident)?, $($arg:expr),+) => {
                $policy(&mut member.$($training.)?$field, &mut self.$field, $($arg),+)
            };
        }
        let title_available = |key: &TitleKey| owns_title(&data.rules, owner, key);
        restore!(reconcile, titles, title_available);
        restore!(required, title, &initial.title, title_available);
        let costumes = data.catalogue::<resonance_content::costumes::Entry>()?;
        restore!(required, costume, &initial.costume, |key| {
            key == &initial.costume
                || costumes
                    .get(key)
                    .is_ok_and(|entry| &entry.character == owner)
        });

        for index in 0..member.equipment.len() {
            let slot = &mut member.equipment[index];
            let old = &mut self.equipment[index];
            if let Some(key) = slot.take_if(|key| !fits(data, owner, index, key)) {
                // A second removed mod can occupy the same slot. Keep both items.
                if let Some(previous) = old.replace(key) {
                    add_item(items, previous, 1);
                }
            }
            if let Some(key) = old.take_if(|key| data.rules.items.contains_key(key)) {
                if slot.is_none() && data.rules.items[&key].fits_slot(owner, index) {
                    *slot = Some(key);
                } else {
                    add_item(items, key, 1);
                }
            }
        }

        restore!(reconcile, techniques in training, |key| character
            .allowed_techniques
            .contains(key));
        restore!(reconcile, disabled_techniques, |key| member
            .training
            .binding_available(data, key));
        restore!(selection, unison_arte in training, |key| !self.techniques.contains(key));
        let ex = data.rules.ex_skills.characters.get(owner);
        let (from, to) = if ex.is_none() {
            (&mut member.training.ex_gems, &mut self.ex_gems)
        } else {
            (&mut self.ex_gems, &mut member.training.ex_gems)
        };
        if *from != [0; 4] {
            *to = std::mem::take(from);
        }
        let training = &mut member.training;
        for (index, old) in self.ex_skills.iter_mut().enumerate() {
            // The player may have assigned this skill to another gem.
            if old.is_some() && training.ex_skills.contains(old) {
                *old = None;
            }
            selection(&mut training.ex_skills[index], old, |key| {
                ex.is_some_and(|board| board.choices(training.ex_gems[index]).contains(key))
            });
        }
        let compound = |key: &ExSkillKey| ex.is_some_and(|rules| rules.compounds.contains_key(key));
        restore!(reconcile, compound_ex_skills in training, compound);
        restore!(reconcile, recent_compound_ex_skills in training, compound);
        Ok(())
    }
}
