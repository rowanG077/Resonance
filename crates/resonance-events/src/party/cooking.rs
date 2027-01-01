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
        Ingredient::Item(id) => std::slice::from_ref(id),
        Ingredient::Any(group) => &data.cooking.groups[group].items,
    }
}

impl PartyData {
    pub fn ingredient_count(&self, data: &MenuData, ingredient: &Ingredient) -> u16 {
        candidates(data, ingredient)
            .iter()
            .map(|id| u16::from(self.item_count(id)))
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
            if usize::from(self.item_count(id)) <= used {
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
            .is_ok_and(|r| self.can_supply(data, &r.required, &mut Vec::new()))
    }
    /// The available chef's member index, shared by meal admission and result prompts.
    pub fn cooking_chef_index(&self, data: &MenuData) -> Result<usize, CookingError> {
        self.cooking_selection(data).map(|(chef, _)| chef)
    }
    fn cooking_selection(&self, data: &MenuData) -> Result<(usize, &RecipeKey), CookingError> {
        use CookingError::*;
        let cook = &self.cooking;
        let chef = self.member_index(&cook.chef).map_err(|_| UnavailableCook)?;
        if !self.can_lead(&cook.chef) {
            return Err(UnavailableCook);
        }
        let recipe = cook
            .recipe
            .as_ref()
            .filter(|id| cook.knows(id))
            .ok_or(UnknownRecipe)?;
        let definition = data
            .cooking
            .recipes
            .get(recipe)
            .map_err(|_| UnknownRecipe)?;
        if !definition.cooks.contains_key(&cook.chef) {
            return Err(UnavailableCook);
        }
        if self.cooking.full {
            return Err(Full);
        }
        if !self.can_supply(data, &definition.required, &mut Vec::new()) {
            return Err(MissingIngredients);
        }
        Ok((chef, recipe))
    }
    /// Rejected meals consume neither ingredients nor random draws. Successful
    /// attempts, including failed dishes, consume food and train the cook.
    pub fn cook(
        &mut self,
        data: &MenuData,
        mut random: impl FnMut() -> u32,
    ) -> Result<Meal, CookingError> {
        let (chef, recipe) = self.cooking_selection(data)?;
        let recipe_id = recipe.clone();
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
        let amount = |effect| {
            use MealEffect::*;
            match effect {
                HpRecovery | TpRecovery | CurePoison | CureParalysis | CurePetrify | CureCurse
                | Revive | AttackBoost => u16::from(extra.recovery),
                DefenseBoost | AccuracyBoost | MagicAttackBoost | MagicDefenseBoost => 0,
            }
        };
        let mut meal = Meal {
            success: (random() % 100) as i32 <= chance,
            ingredients: Vec::new(),
            effects: recipe
                .effects
                .iter()
                .map(|&effect| (effect, amount(effect)))
                .collect(),
        };
        for (slot, ingredient) in recipe.required.iter().chain(&extra.extras).enumerate() {
            let id = match ingredient {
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
            if !self.consume(id, 1) {
                continue;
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
        let percent = match (meal.success, random() % 100) {
            (true, 0..50) => 100,
            (true, 50..85) => 105,
            (true, _) => 110,
            (false, 0..15) => 0,
            (false, 15..85) => 20,
            (false, _) => 50,
        };
        let skill = self.members[chef].cooking.entry(recipe_id).or_default();
        *skill = (*skill + if meal.success { 1 } else { 2 }).min(8);
        if percent == 0 {
            meal.effects.clear();
        } else {
            let bonus = u16::from(data.cooking.bonus_skill.as_ref().is_some_and(|skill| {
                self.active_members()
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
                let dead = member.hp == 0;
                let mut queue = |buff| {
                    member.queued_buffs.insert(buff);
                };
                match effect {
                    HpRecovery | TpRecovery if dead => continue,
                    HpRecovery => {
                        recover(&mut member.hp, hp, amount);
                    }
                    TpRecovery => {
                        recover(&mut member.tp, tp, amount);
                    }
                    CurePoison => member.ailments.poison = Poison::None,
                    CureParalysis => member.ailments.paralysis = false,
                    CurePetrify => member.ailments.petrified = false,
                    CureCurse => member.ailments.curse = false,
                    Revive => {
                        member.revive(35);
                    }
                    AttackBoost => queue(StatBuff::AttackUp),
                    DefenseBoost => queue(StatBuff::DefenseUp),
                    AccuracyBoost => queue(StatBuff::AccuracyUp),
                    MagicAttackBoost => queue(StatBuff::MagicAttackUp),
                    MagicDefenseBoost => queue(StatBuff::MagicDefenseUp),
                };
            }
        }
        self.cooking.full = true;
        self.cooking.last_success = meal.success;
        Ok(meal)
    }
}
