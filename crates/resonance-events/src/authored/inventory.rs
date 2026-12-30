//! Party inventory and learning. Asset keys carry their full identity, including a title's owner.
use super::*;
use crate::party::EquipmentInventoryFull;
use resonance_content::{items, session::NARIKIRI_SLOT};
use symphonia_constants::{EquipmentSlot, TitleLookup};

const ARTE: Type = Type::Asset("game::artes::Arte");
const TITLE: Type = Type::Asset("game::titles::Title");
const RECIPE: Type = Type::Asset("game::recipes::Recipe");
const SLOT: Type = Type::Enum {
    name: "game::party::EquipmentSlot",
    variants: &[
        variant("Weapon", EquipmentSlot::Weapon as i32, &[]),
        variant("Body", EquipmentSlot::Body as i32, &[]),
        variant("Head", EquipmentSlot::Head as i32, &[]),
        variant("Accessory1", EquipmentSlot::Accessory1 as i32, &[]),
        variant("Accessory2", EquipmentSlot::Accessory2 as i32, &[]),
        variant("Arm", EquipmentSlot::Arm as i32, &[]),
        variant("Narikiri", NARIKIRI_SLOT as i32, &[]),
    ],
};
const EQUIPPED_ITEM: Type = Type::Enum {
    name: "game::party::EquippedItem",
    variants: &[variant("Empty", 0, &[]), variant("Item", 1, &[ITEM])],
};

enum EquipmentChange {
    Equip(items::Key),
    Unequip(usize),
}

// The imported calls discard the transaction result. Authored scripts can branch
// on a refused swap while missing definitions still fail the event.
fn change_equipment(
    host: &mut NativeHost<'_>,
    character: &NativeValue,
    change: EquipmentChange,
) -> Result<NativeResult, String> {
    let data = host
        .resources
        .session_data
        .as_deref()
        .ok_or("item definitions missing")?;
    let character = host.character(character)?;
    let party = host.party_mut()?;
    let member = party.member_index(&character)?;
    let (slot, item) = match &change {
        EquipmentChange::Equip(key) => {
            let Some(kind) = data.items.get(key).ok_or("unknown item")?.equipment_kind else {
                return Ok(NativeResult::Continue(Some(0)));
            };
            let slot = party.members[member].preferred_equipment_slot(kind);
            (slot, Some(key))
        }
        EquipmentChange::Unequip(slot) => (*slot, None),
    };
    let changed = match party.equip_slot(data, member, slot, item) {
        Ok(changed) => changed,
        Err(error) if error.is::<EquipmentInventoryFull>() => false,
        Err(error) => return Err(error.to_string()),
    };
    Ok(NativeResult::Continue(Some(changed.into())))
}

fn title_args(host: &NativeHost<'_>, title: &NativeValue) -> Result<[NativeValue; 2], String> {
    let key = host.key::<resonance_content::titles::Entry>(title)?;
    let owner = &host.resources.entry(&key)?.character;
    Ok([ResourceLibrary::asset(owner), title.clone()])
}

fn item_limit(host: &NativeHost<'_>, key: &items::Key) -> Result<u8, String> {
    let data = host
        .resources
        .session_data
        .as_deref()
        .ok_or("item definitions missing")?;
    Ok(host
        .active_party()?
        .item_limit(data.items.get(key).ok_or("unknown item")?))
}

// The scenario primitive clamps. A typed transaction must move the entire quantity.
fn transfer_item(
    host: &mut NativeHost<'_>,
    args: &[NativeValue],
    memory: &mut Memory,
    give: bool,
) -> Result<NativeResult, String> {
    let count = args[1].as_scalar()?;
    if count <= 0 {
        return Err("item count must be positive".into());
    }
    let item = host.resources.item(&args[0])?;
    let stock = host.active_party()?.items.get(&item).copied().unwrap_or(0);
    let available = if give {
        item_limit(host, &item)?.saturating_sub(stock)
    } else {
        stock
    };
    if count > i32::from(available) {
        return Ok(NativeResult::Continue(Some(0)));
    }
    let delta = if give { count } else { -count };
    host.scenario(
        NativeCall::ChangeItemCount,
        &[args[0].clone(), delta.into()],
        memory,
    )
}

field_api! {
    party::item_count(item: ITEM) -> I32 => GetItemCount;
    party::item_stack_limit(item: ITEM) -> I32 => |h, a, _| {
        let limit = item_limit(h, &h.resources.item(&a[0])?)?;
        Ok(NativeResult::Continue(Some(limit.into())))
    };
    party::give_item(item: ITEM, count: I32) -> Bool => |h, a, m| transfer_item(h, a, m, true);
    party::take_item(item: ITEM, count: I32) -> Bool => |h, a, m| transfer_item(h, a, m, false);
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

    party::equip_item(character: CHARACTER, item: ITEM) -> Bool => |h, a, _| {
        let item = h.resources.item(&a[1])?;
        change_equipment(h, &a[0], EquipmentChange::Equip(item))
    };
    party::unequip_item(character: CHARACTER, slot: SLOT) -> Bool => |h, a, _| {
        change_equipment(h, &a[0], EquipmentChange::Unequip(a[1].as_scalar()? as usize))
    };
    party::equipped_item(character: CHARACTER, slot: SLOT) -> EQUIPPED_ITEM => |h, a, _| {
        let slot = a[1].as_scalar()? as usize;
        Ok(NativeResult::TypedValues(match h.member(&a[0])?.equipped(slot) {
            None => vec![0.into(), 0.into()],
            Some(item) => vec![1.into(), ResourceLibrary::asset(item)],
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
