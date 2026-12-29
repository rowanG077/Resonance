//! Saved keys identify content independently of which layer supplied it. Reconcile
//! only references used by gameplay. History such as use counts, mastery, flags
//! and discoveries can keep its keys even while their definitions are absent.
use super::*;
use resonance_content::{grade::Benefit, input::ArteBinding};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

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
    pub(crate) script_assets: Vec<crate::SavedAssetCell>,
    pub(crate) script_state: symphonia_script::authored::ScriptState,
}

impl Inactive {
    /// An absent owner can still have a command for a caster who forgets an arte.
    pub(in crate::party) fn retain_bindings(
        &mut self,
        keep: impl Fn(&CharacterKey, &ArteBinding) -> bool,
    ) {
        for (_, owner) in &mut self.members {
            owner.arte_bindings.retain(|b| keep(&owner.character, b));
        }
        for (owner, saved) in &mut self.loadouts {
            saved.arte_bindings.retain(|(_, b)| keep(owner, b));
        }
    }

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
    if active.iter().any(&unavailable) {
        for (index, value) in std::mem::take(active).into_iter().enumerate() {
            if unavailable(&value) {
                inactive.push((index, value));
            } else {
                active.push(value);
            }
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

// A doll can disappear even when its artes remain in the catalogue.
// Without rules, only park known missing techniques and let validation
// reject invalid assignments.
fn binding_available(
    data: &SessionData,
    learned: &BTreeSet<ArteKey>,
    missing: &BTreeSet<ArteKey>,
    key: &ArteKey,
) -> bool {
    match &data.rules {
        Some(rules) => {
            rules.techniques.contains_key(key) && techniques::can_bind_arte(data, learned, key)
        }
        None => !missing.contains(key),
    }
}

impl Party {
    pub(super) fn recover_content(&mut self, data: &SessionData) -> anyhow::Result<()> {
        self.recover_roster(data)?;
        let inactive = Arc::make_mut(&mut self.inactive);
        if let Some(library) = &data.namespace {
            let monsters = library.catalogue::<resonance_content::monster::Monster>()?;
            for (key, knowledge) in &mut self.monsters {
                if monsters
                    .get(key)
                    .is_ok_and(|monster| usize::from(knowledge.variant) >= monster.statistics.len())
                {
                    knowledge.variant = 0;
                }
            }
            let recipes = library.catalogue::<resonance_content::cooking::Recipe>()?;
            reconcile(&mut self.cooking.known, &mut inactive.recipes, |key| {
                recipes.resolve(key).is_ok()
            });
            selection(&mut self.cooking.recipe, &mut inactive.recipe, |key| {
                !inactive.recipes.contains(key)
            });
            let figures = library.catalogue::<resonance_content::figurine::Figurine>()?;
            reconcile(&mut self.figurines, &mut inactive.figurines, |key| {
                figures.resolve(key).is_ok()
            });
        }
        inactive.recover_loadouts(&mut self.members, data)?;
        let mut items = std::mem::take(&mut inactive.items);
        for (key, count) in self
            .items
            .extract_if(.., |key, _| !data.items.contains_key(key))
        {
            add_item(&mut items, key, count);
        }
        // A returned piece of equipment may no longer fit in a full inventory.
        // Leave the excess in the save until a later load has room.
        items.retain(|key, count| {
            if let Some(item) = data.items.get(key) {
                let limit = self.item_limit(item);
                let held = self.items.entry(key.clone()).or_default();
                let added = (*count).min(limit.saturating_sub(*held));
                *held += added;
                *count -= added;
            }
            *count != 0
        });
        Arc::make_mut(&mut self.inactive).items = items;
        Ok(())
    }

    fn recover_roster(&mut self, data: &SessionData) -> anyhow::Result<()> {
        let inactive = Arc::make_mut(&mut self.inactive);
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
                self.add_member(data, &key).map_err(anyhow::Error::msg)?;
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
        if selected.contains(&Benefit::Recipes) {
            next.recipes.clone_from(&self.recipes);
        }
        if selected.contains(&Benefit::Figurines) {
            next.figurines.clone_from(&self.figurines);
        }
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
            if selected.contains(&Benefit::Tech) {
                carried.techniques.clone_from(&saved.techniques);
            }
            if selected.contains(&Benefit::Titles) {
                carried.title.clone_from(&saved.title);
                carried.titles.clone_from(&saved.titles);
            }
            if selected.contains(&Benefit::ExSkills) {
                carried.ex_gems = saved.ex_gems;
                carried.ex_skills.clone_from(&saved.ex_skills);
                carried
                    .compound_ex_skills
                    .clone_from(&saved.compound_ex_skills);
            }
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
            anyhow::ensure!(
                member.arte_bindings.iter().all(|binding| {
                    assignments::valid_shape(binding)
                        && binding
                            .chord
                            .shortcut_slot()
                            .is_none_or(|slot| slots.insert(slot))
                }),
                "invalid saved arte assignment"
            );
            let mut bindings = std::mem::take(&mut member.arte_bindings);
            park(&mut bindings, &mut saved.arte_bindings, |binding| {
                if let Some(caster) = &binding.caster {
                    return !members.iter().any(|m| {
                        &m.character == caster && m.can_bind_arte(data, &binding.technique)
                    });
                }
                !binding_available(
                    data,
                    &members[index].techniques,
                    &saved.techniques,
                    &binding.technique,
                )
            });
            members[index].arte_bindings = bindings;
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
            .arte_bindings
            .iter()
            .filter_map(|b| b.chord.stored_inputs())
            .collect();
        self.arte_bindings.retain(|(_, old)| {
            let caster = old.caster.as_ref().unwrap_or(&member.character);
            (old.chord.is_logical() || member.recorded_binding(caster, &old.technique).is_none())
                && old
                    .chord
                    .stored_inputs()
                    .is_none_or(|inputs| chords.insert(inputs))
        });
        merge(&mut member.arte_bindings, &mut self.arte_bindings);
    }

    fn reconcile(
        &mut self,
        member: &mut Member,
        data: &SessionData,
        items: &mut BTreeMap<ItemKey, u8>,
    ) -> anyhow::Result<()> {
        let owner = &member.character;
        let initial = &data.characters[owner];
        let title_available = |key: &TitleKey| match &data.rules {
            Some(rules) => rules
                .titles
                .get(key)
                .is_some_and(|title| &title.character == owner),
            None => key == &initial.title || initial.titles.contains(key),
        };
        reconcile(&mut member.titles, &mut self.titles, title_available);
        required(
            &mut member.title,
            &mut self.title,
            &initial.title,
            title_available,
        );
        let costumes = data
            .namespace
            .as_ref()
            .map(|library| library.catalogue::<resonance_content::costumes::Entry>())
            .transpose()?;
        required(
            &mut member.costume,
            &mut self.costume,
            &initial.costume,
            |key| {
                key == &initial.costume
                    || costumes
                        .is_some_and(|c| c.get(key).is_ok_and(|entry| &entry.character == owner))
            },
        );

        for (index, (slot, old)) in member
            .equipment
            .iter_mut()
            .zip(&mut self.equipment)
            .enumerate()
        {
            if let Some(key) = slot.take_if(|key| {
                !data
                    .items
                    .get(key)
                    .is_some_and(|item| item.fits_slot(owner, index))
            }) {
                // A second removed mod can occupy the same slot. Keep both items.
                if let Some(previous) = old.replace(key) {
                    add_item(items, previous, 1);
                }
            }
            if let Some(key) = old.take_if(|key| data.items.contains_key(key)) {
                if slot.is_none() && data.items[&key].fits_slot(owner, index) {
                    *slot = Some(key);
                } else {
                    add_item(items, key, 1);
                }
            }
        }

        reconcile(&mut member.techniques, &mut self.techniques, |key| {
            initial.allowed_techniques.contains(key)
        });
        let available = |key: &ArteKey| !self.techniques.contains(key);
        reconcile(
            &mut member.disabled_techniques,
            &mut self.disabled_techniques,
            |key| binding_available(data, &member.techniques, &self.techniques, key),
        );
        selection(&mut member.unison_arte, &mut self.unison_arte, available);
        let ex = data
            .rules
            .as_ref()
            .and_then(|rules| rules.ex_skills.characters.get(owner));
        if ex.is_none() {
            if member.ex_gems != [0; 4] {
                self.ex_gems = std::mem::take(&mut member.ex_gems);
            }
        } else if self.ex_gems != [0; 4] {
            member.ex_gems = std::mem::take(&mut self.ex_gems);
        }
        for (index, old) in self.ex_skills.iter_mut().enumerate() {
            // The player may have assigned this skill to another gem.
            if old.is_some() && member.ex_skills.contains(old) {
                *old = None;
            }
            selection(&mut member.ex_skills[index], old, |key| {
                ex.is_some_and(|rules| {
                    ex_skills::skill_allowed(&rules.levels, member.ex_gems[index], key)
                })
            });
        }
        let compound = |key: &ExSkillKey| ex.is_some_and(|rules| rules.compounds.contains_key(key));
        reconcile(
            &mut member.compound_ex_skills,
            &mut self.compound_ex_skills,
            compound,
        );
        reconcile(
            &mut member.recent_compound_ex_skills,
            &mut self.recent_compound_ex_skills,
            compound,
        );
        Ok(())
    }
}
