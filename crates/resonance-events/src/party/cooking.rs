use super::stats::recover;
use super::*;
use resonance_content::menu_data::{Ingredient, MealEffect, MenuData};
use symphonia_constants::ItemCategory;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Cooking {
    pub known: BTreeSet<RecipeKey>,
    pub recipe: Option<RecipeKey>,
    /// Character identity, independent of formation order.
    pub chef: CharacterKey,
    pub full: bool,
    #[serde(default)]
    pub last_success: bool,
}
impl Cooking {
    pub fn knows(&self, recipe: &RecipeKey) -> bool {
        self.known.contains(recipe)
    }
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct Meal {
    pub success: bool,
    pub ingredients: Vec<ItemKey>,
    /// Each active effect carries its recovery percentage, where applicable.
    pub effects: BTreeMap<MealEffect, u16>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CookingError {
    UnavailableCook,
    UnknownRecipe,
    MissingIngredients,
    Full,
}

fn candidates<'a>(data: &'a MenuData, ingredient: &'a Ingredient) -> &'a [ItemKey] {
    match ingredient {
        Ingredient::None => &[],
        Ingredient::Item(id) => std::slice::from_ref(id),
        Ingredient::Any(group) => &data.cooking.groups[group].items,
    }
}

impl Party {
    pub fn ingredient_count(&self, data: &MenuData, ingredient: &Ingredient) -> u16 {
        candidates(data, ingredient)
            .iter()
            .map(|id| u16::from(self.items.get(id).copied().unwrap_or(0)))
            .fold(0, u16::saturating_add)
    }
    // A recipe has at most three required slots. A group choice must leave
    // enough inventory to fill the remaining slots, including repeated items.
    fn can_supply<'a>(
        &self,
        data: &'a MenuData,
        slots: &'a [Ingredient],
        reserved: &mut Vec<&'a ItemKey>,
    ) -> bool {
        let Some((slot, rest)) = slots.split_first() else {
            return true;
        };
        candidates(data, slot).iter().any(|id| {
            let used = reserved.iter().filter(|&&other| other == id).count();
            if usize::from(self.items.get(id).copied().unwrap_or(0)) <= used {
                return false;
            }
            reserved.push(id);
            let complete = self.can_supply(data, rest, reserved);
            reserved.pop();
            complete
        })
    }
    pub fn has_ingredients(&self, data: &MenuData, recipe: &RecipeKey) -> bool {
        data.cooking
            .recipes
            .get(recipe)
            .is_some_and(|r| self.can_supply(data, &r.required, &mut Vec::new()))
    }
    /// The available chef's member index, shared by meal admission and result prompts.
    pub fn cooking_chef_index(&self, data: &MenuData) -> Result<usize, CookingError> {
        use CookingError::*;
        let chef = self
            .member_index(&self.cooking.chef)
            .map_err(|_| UnavailableCook)?;
        if !self.formation.contains(&self.cooking.chef) || !self.members[chef].can_lead_field() {
            return Err(UnavailableCook);
        }
        let recipe = self.cooking.recipe.as_ref().ok_or(UnknownRecipe)?;
        if !self.cooking.knows(recipe) || !data.cooking.recipes.contains_key(recipe) {
            return Err(UnknownRecipe);
        }
        if !data.cooking.recipes[recipe]
            .cooks
            .contains_key(&self.cooking.chef)
        {
            return Err(UnavailableCook);
        }
        if self.cooking.full {
            return Err(Full);
        }
        if !self.has_ingredients(data, recipe) {
            return Err(MissingIngredients);
        }
        Ok(chef)
    }
    /// Rejected meals consume neither ingredients nor random draws. Successful
    /// attempts, including failed dishes, consume food and train the cook.
    pub fn cook(
        &mut self,
        data: &MenuData,
        mut random: impl FnMut() -> u32,
    ) -> Result<Meal, CookingError> {
        let chef = self.cooking_chef_index(data)?;
        let recipe_id = self
            .cooking
            .recipe
            .as_ref()
            .ok_or(CookingError::UnknownRecipe)?
            .clone();
        let recipe = &data.cooking.recipes[&recipe_id];
        let member = &self.members[chef];
        let grade = usize::from(member.cooking.get(&recipe_id).copied().unwrap_or(0) / 3);
        let extra = &recipe.cooks[&self.cooking.chef].grades[grade];
        let available_extras = extra
            .extras
            .iter()
            .filter(|v| self.ingredient_count(data, v) > 0)
            .count();
        // Derived luck is already in display units.
        let chance = 100 + i32::from(member.stats(data).luck) / 20
            - [15, 10, 5][grade]
            - recipe.required.len() as i32
            - available_extras as i32;
        let mut meal = Meal {
            success: (random() % 100) as i32 <= chance,
            ingredients: Vec::new(),
            effects: extra
                .effects
                .iter()
                .copied()
                .map(|effect| {
                    (
                        effect,
                        if effect <= MealEffect::AttackBoost {
                            u16::from(extra.recovery)
                        } else {
                            0
                        },
                    )
                })
                .collect(),
        };
        for (slot, ingredient) in recipe.required.iter().chain(&extra.extras).enumerate() {
            let id = match ingredient {
                Ingredient::None => continue,
                Ingredient::Item(id) => id,
                Ingredient::Any(group) => {
                    let remaining = recipe.required.get(slot + 1..).unwrap_or_default();
                    let owned: Vec<_> = data.cooking.groups[group]
                        .items
                        .iter()
                        .filter(|id| {
                            self.items.contains_key(*id)
                                && (remaining.is_empty()
                                    || self.can_supply(data, remaining, &mut vec![id]))
                        })
                        .collect();
                    if owned.is_empty() {
                        continue;
                    }
                    owned[random() as usize % owned.len()]
                }
            };
            let Some(count) = self.items.get_mut(id) else {
                continue;
            };
            *count -= 1;
            if *count == 0 {
                self.items.remove(id);
            }
            meal.ingredients.push(id.clone());
            let (mask, amount) = match data.items[id].category {
                ItemCategory::Meat => (1, 5),
                ItemCategory::Vegetable => (2, 5),
                ItemCategory::Fruit => (3, 3),
                ItemCategory::Carbs => (1, 3),
                ItemCategory::MiscellaneousFood if !data.items[id].meal_recovery_excluded => (3, 3),
                _ => (0, 0),
            };
            for (bit, effect) in [(1, MealEffect::HpRecovery), (2, MealEffect::TpRecovery)] {
                if mask & bit != 0 {
                    *meal.effects.entry(effect).or_default() += amount;
                }
            }
        }
        let roll = random() % 100;
        let percent = if meal.success {
            if roll < 50 {
                100
            } else if roll < 85 {
                105
            } else {
                110
            }
        } else if roll < 15 {
            0
        } else if roll < 85 {
            20
        } else {
            50
        };
        let skill = self.members[chef].cooking.entry(recipe_id).or_default();
        *skill = (*skill + if meal.success { 1 } else { 2 }).min(8);
        if percent == 0 {
            meal.effects.clear();
        } else {
            let bonus = u16::from(data.cooking.bonus_skill.as_ref().is_some_and(|skill| {
                self.formation
                    .iter()
                    .filter_map(|key| self.member(key))
                    .any(|member| member.equipped_ex(&data.ex_skills).any(|key| key == skill))
            })) * 5;
            for amount in meal.effects.values_mut() {
                *amount = ((*amount + bonus) * percent + 50) / 100;
            }
        }
        for id in &self.formation {
            let index = self.member_index(id).expect("validated formation");
            let member = &mut self.members[index];
            if let Some(preferences) = data.cooking.preferences.get(id) {
                for (foods, change) in [(&preferences.likes, 5), (&preferences.dislikes, -5)] {
                    if foods.iter().any(|food| meal.ingredients.contains(food)) {
                        member.overlimit =
                            (i16::from(member.overlimit) + change).clamp(0, 100) as u8;
                        if data.cooking.affinity_owner.as_ref() == Some(&self.cooking.chef) {
                            member.affinity =
                                (member.affinity + i32::from(change / 5)).clamp(-10000, 10000);
                        }
                    }
                }
            }
            if index == chef {
                member.overlimit = (i16::from(member.overlimit) + if meal.success { 5 } else { -5 })
                    .clamp(0, 100) as u8;
            }
            let [hp, tp] = member.maximum_vitals();
            for (&effect, &amount) in &meal.effects {
                use MealEffect::*;
                match effect {
                    HpRecovery if !member.knocked_out() => {
                        recover(&mut member.hp, hp, amount);
                    }
                    TpRecovery if !member.knocked_out() => {
                        recover(&mut member.tp, tp, amount);
                    }
                    CurePoison => member.ailments.poison = Poison::None,
                    CureParalysis => member.ailments.paralysis = false,
                    CurePetrify => member.ailments.petrified = false,
                    CureCurse => member.ailments.curse = false,
                    Revive => {
                        member.revive(35);
                    }
                    AttackBoost => {
                        member.queued_buffs.insert(StatBuff::AttackUp);
                    }
                    DefenseBoost => {
                        member.queued_buffs.insert(StatBuff::DefenseUp);
                    }
                    AccuracyBoost => {
                        member.queued_buffs.insert(StatBuff::AccuracyUp);
                    }
                    MagicAttackBoost => {
                        member.queued_buffs.insert(StatBuff::MagicAttackUp);
                    }
                    MagicDefenseBoost => {
                        member.queued_buffs.insert(StatBuff::MagicDefenseUp);
                    }
                    _ => {}
                }
            }
        }
        self.cooking.full = true;
        self.cooking.last_success = meal.success;
        Ok(meal)
    }
}
