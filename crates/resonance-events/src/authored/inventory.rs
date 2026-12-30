//! Party inventory and learning. Asset keys carry their full identity, including a title's owner.
use super::*;
use symphonia_constants::TitleLookup;

const ARTE: Type = Type::Asset("game::artes::Arte");
const TITLE: Type = Type::Asset("game::titles::Title");
const RECIPE: Type = Type::Asset("game::recipes::Recipe");
const SLOT: Type = field_enum!(
    "game::party::EquipmentSlot",
    EquipmentSlot,
    Weapon,
    Body,
    Head,
    Accessory1,
    Accessory2,
    Arm
);
const EQUIPPED_ITEM: Type = Type::Enum {
    name: "game::party::EquippedItem",
    variants: &[variant("Empty", 0, &[]), variant("Item", 1, &[ITEM])],
};

fn title_args(host: &NativeHost<'_>, title: &NativeValue) -> Result<[NativeValue; 2], String> {
    let key = host.key::<resonance_content::titles::Entry>(title)?;
    let owner = &host.resources.entry(&key)?.character;
    Ok([ResourceLibrary::asset(owner), title.clone()])
}

field_api! {
    party::item_count(item: ITEM) -> I32 => GetItemCount;
    party::item_stack_limit() -> I32 => GetItemStackLimit;
    // Native deductions clamp to zero. A purchase must either pay in full or leave stock intact.
    party::take_item(item: ITEM, count: I32) -> Bool => |h, a, m| {
        let count = a[1].as_scalar()?;
        if count <= 0 {
            return Err("item count must be positive".into());
        }
        let item = h.resources.item(&a[0])?;
        if i32::from(h.active_party()?.items.get(&item).copied().unwrap_or(0)) < count {
            return Ok(NativeResult::Continue(Some(0)));
        }
        h.scenario(NativeCall::ChangeItemCount, &[a[0].clone(), (-count).into()], m)
    };
    party::gald() -> I32 => |h, _a, _m| {
        Ok(NativeResult::Continue(Some(h.active_party()?.gald as i32)))
    };
    party::spend_gald(amount: I32) -> Bool => |h, a, m| {
        let amount = a[0].as_scalar()?;
        if amount <= 0 {
            return Err("gald amount must be positive".into());
        }
        if h.active_party()?.gald < amount as u32 {
            return Ok(NativeResult::Continue(Some(0)));
        }
        h.scenario(NativeCall::AddGald, &[(-amount).into()], m)?;
        Ok(NativeResult::Continue(Some(1)))
    };

    party::equip_item(character: CHARACTER, item: ITEM) => EquipItem;
    party::unequip_item(character: CHARACTER, slot: SLOT) => UnequipItem;
    party::equipped_item(character: CHARACTER, slot: SLOT) -> EQUIPPED_ITEM => |h, a, m| {
        Ok(NativeResult::TypedValues(match h.scenario(NativeCall::GetEquippedItem, a, m)? {
            NativeResult::Resource(NativeValue::Scalar(0)) => vec![0.into(), 0.into()],
            NativeResult::Resource(item @ NativeValue::Asset(_)) => vec![1.into(), item],
            _ => return Err("invalid equipment result".into()),
        }))
    };

    party::learn_arte(character: CHARACTER, arte: ARTE) => LearnTechnique;
    party::forget_arte(character: CHARACTER, arte: ARTE) => ForgetTechnique;
    party::has_arte(character: CHARACTER, arte: ARTE) -> Bool => HasTechnique;

    party::learn_title(title: TITLE) => LearnTitle;
    party::forget_title(title: TITLE) => ForgetTitle;
    party::has_title(title: TITLE) -> Bool => |h, a, m| {
        h.scenario(NativeCall::GetTitle, &title_args(h, &a[0])?, m)
    };
    party::equip_title(title: TITLE) -> TITLE => |h, a, m| {
        h.scenario(NativeCall::SetEquippedTitle, &title_args(h, &a[0])?, m)
    };
    party::equipped_title(character: CHARACTER) -> TITLE => |h, a, m| {
        let query = NativeValue::Scalar(TitleLookup::Equipped.into());
        h.scenario(NativeCall::GetTitle, &[a[0].clone(), query], m)
    };

    party::learn_recipe(recipe: RECIPE) => LearnRecipe;
    party::forget_recipe(recipe: RECIPE) => ForgetRecipe;
    party::has_recipe(recipe: RECIPE) -> Bool => HasRecipe;
    party::recipe_proficiency(character: CHARACTER, recipe: RECIPE) -> I32 => |h, a, m| {
        h.scenario(NativeCall::RecipeProficiency, &[a[0].clone(), a[1].clone(), 0.into()], m)
    };
    party::raise_recipe_proficiency(character: CHARACTER, recipe: RECIPE, ranks: I32) -> I32 => |h, a, m| {
        if a[2].as_scalar()? <= 0 {
            return Err("recipe rank increase must be positive".into());
        }
        h.scenario(NativeCall::RecipeProficiency, a, m)
    };
}
