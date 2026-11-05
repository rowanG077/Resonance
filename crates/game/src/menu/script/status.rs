//! Status and Titles share the selected party member. Resolve choices against
//! the member's current unlocks both when listing them and when committing.
use super::*;
use crate::menu::status::Choice;
use resonance_content::{
    items::DescriptionKey,
    menu_data::{ConditionText, MenuData},
    titles,
};
use resonance_events::party::{Party, StatBuff::*};
use std::collections::BTreeMap;
use symphonia_script::stdlib::TextStore;

const RENAME: Type = variants!(
    "game::status::Rename",
    Locked = 0,
    Opened = 1,
    Unavailable = 2
);
type Choices = (Vec<Choice>, Option<Choice>);

#[derive(Default)]
pub(super) struct Cache {
    choices: BTreeMap<(usize, bool), Choices>,
    effects: BTreeMap<(i32, i32), Vec<DescriptionKey>>,
}

fn choices(h: &mut impl read::Read, costumes: bool) -> Result<&Choices, String> {
    let (menu, cache) = h.cached_service(Service::Status)?;
    let index = member(menu.party(), menu.character)?;
    Ok(cache
        .status
        .choices
        .entry((index, costumes))
        .or_insert_with(|| menu.status_choices_for(&menu.party().members[index], costumes)))
}

fn effects<'a>(h: &'a mut impl read::Read, actor: &[i32]) -> Result<&'a [DescriptionKey], String> {
    let key = (actor[0], actor[1]);
    if !h.cache().status.effects.contains_key(&key) {
        let captions = gameplay::resolve_actor(h, actor)?
            .equipment_captions(h.data()?)
            .script()?
            .into_iter()
            .cloned()
            .collect();
        h.cache().status.effects.insert(key, captions);
    }
    Ok(&h.cache().status.effects[&key])
}

menu_record! {
    TITLE = party::Title;
    fn title(data: &MenuData, key: &titles::Key, texts: &mut TextStore) {
        let text = data.title_text(key).script()?;
        let title = data.titles.get(key).ok_or("unknown title")?;
    } -> {
        name: TEXT = texts.insert(&text.name)?,
        description: TEXT = texts.insert(&text.description)?,
        growth: [I32; 7] = title.growth,
    }
}

fn member(party: &Party, position: usize) -> Result<usize, String> {
    let id = party
        .formation
        .get(position)
        .ok_or("invalid status member")?;
    party.member_index(id)
}

pub(super) fn selected(h: &Host<'_>) -> Result<usize, String> {
    h.require_service(Service::Status)?;
    member(h.live_party()?, h.menu.character)
}

menu_reads! {
    party::profile(actor: [gameplay::ACTOR]) => |h, t| {
        let m = gameplay::resolve_actor(h, actor)?;
        let data = h.data()?;
        let template = data.full_names().script()?
            .get(&m.character).ok_or("unknown character full name")?;
        // Events can grant outfits without granting the associated title.
        let costume = data.titles.iter()
            .filter(|(_, title)| title.character == m.character && title.costume.as_ref() == Some(&m.costume))
            .min_by_key(|(id, title)| (!m.titles.contains(*id), title.order, *id));
        let name_template = t.insert(template)?;
        let title = title(data, &m.title, t)?;
        let costume = match costume {
            Some((id, _)) => t.insert(&data.title_text(id).script()?.name)?,
            None => -1,
        };
        // A standalone party sample has no story checkpoint.
        let default = match h.menu() {
            Ok(menu) if menu.checkpoint.is_some() => menu.wearing_default_costume(m),
            _ => h.session()?.characters.get(&m.character).is_some_and(|c| c.costume == m.costume),
        };
    } -> Profile {
        name_template: TEXT, title: TITLE, costume: TEXT, default_costume: Bool = default,
    };
    party::conditions(actor: [gameplay::ACTOR]) => |h, t| {
        let count = effects(h, actor)?.len();
        let m = gameplay::resolve_actor(h, actor)?;
        let data = h.data()?;
        let traits = m.equipment_traits(data);
        let text = data.status_text().script()?.conditions.as_ref();
        let mut label = |active, caption: fn(&ConditionText) -> &str| {
            if active {
                t.insert(caption(text.ok_or("missing Status condition captions")?))
            } else {
                Ok(-1)
            }
        };
        let ailments = &m.ailments;
        let buff = |stat| m.queued_buffs.contains(&stat);
    } -> Conditions {
        elements: gameplay::ELEMENTS = gameplay::elements(
            traits.attack_element, traits.resistance.map(i32::from),
        )?,
        effects = count as i32,
        poison: TEXT = label(ailments.poison.has_mild(), |t| &t.poison)?,
        severe_poison: TEXT = label(ailments.poison.has_severe(), |t| &t.severe_poison)?,
        paralysis: TEXT = label(ailments.paralysis, |t| &t.paralysis)?,
        petrified: TEXT = label(ailments.petrified, |t| &t.petrified)?,
        curse: TEXT = label(ailments.curse, |t| &t.curse)?,
        attack_up: TEXT = label(buff(AttackUp), |t| &t.attack_up)?,
        attack_down: TEXT = label(buff(AttackDown), |t| &t.attack_down)?,
        defense_up: TEXT = label(buff(DefenseUp), |t| &t.defense_up)?,
        defense_down: TEXT = label(buff(DefenseDown), |t| &t.defense_down)?,
        accuracy_up: TEXT = label(buff(AccuracyUp), |t| &t.accuracy_up)?,
        accuracy_down: TEXT = label(buff(AccuracyDown), |t| &t.accuracy_down)?,
        magic_attack_up: TEXT = label(buff(MagicAttackUp), |t| &t.magic_attack_up)?,
        magic_attack_down: TEXT = label(buff(MagicAttackDown), |t| &t.magic_attack_down)?,
        magic_defense_up: TEXT = label(buff(MagicDefenseUp), |t| &t.magic_defense_up)?,
        knockout: TEXT = label(m.knocked_out(), |t| &t.knockout)?,
    };
    party::effect(actor: [gameplay::ACTOR], row: usize) -> TEXT => |h, t| {
        let id = effects(h, actor)?.get(row).ok_or("invalid equipment effect")?.clone();
        let caption = h.data()?.status_text().script()?
            .equipment_effects.get(&id).ok_or("equipment effect caption was not prepared")?;
        scalar(t.insert(caption)?)
    };
    status::choices(costumes: Bool) => |h| {
        let (choices, equipped) = choices(h, costumes)?;
        let selected = choices
            .iter()
            .position(|choice| Some(choice) == equipped.as_ref());
    } -> Choices {
        count = choices.len() as i32,
        equipped = selected.map_or(-1, |i| i as i32),
    };
    status::choice(costumes: Bool, row: usize) -> TITLE => |h, t| {
        let (list, _) = choices(h, costumes)?;
        values(match list.get(row).ok_or("invalid status choice")?.clone() {
            Choice::Default => [-1, -1, 0, 0, 0, 0, 0, 0, 0],
            Choice::Title(id) => title(h.data()?, &id, t)?,
        })
    };
}

menu_api! {
    status::begin_rename() -> RENAME => |h| {
        h.require_update()?;
        h.require_page(h.menu.page() == Page::Status)?;
        let index = selected(h)?;
        scalar(if !h.menu.can_rename() { 0 } else if h.menu.open_rename(index) { 1 } else { 2 })
    };
    status::apply_choice(costumes: Bool, row: usize) -> Bool => |h| {
        selected(h)?;
        h.stage_service(Service::Status)?;
        let applied = h
            .menu
            .apply_status_choice(costumes, row)
            .is_some();
        scalar(applied)
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu_fixture::fixture;
    use resonance_content::{costumes, titles};
    use resonance_events::input::Button::{Accept, Cancel, Down, Up};

    fn title(i: i32) -> titles::Key {
        titles::Key::new(format!("titles/extra-{i}")).unwrap()
    }

    fn title_menu(scripts: Arc<Catalog>) -> anyhow::Result<Menu> {
        let (session, mut data, mut party) = fixture();
        let member = &mut party.members[0];
        let original = member.title.clone();
        for order in 1..=11 {
            let mut entry = data.titles[&original].clone();
            entry.order = order;
            data.titles.insert(title(order), entry);
            member.titles.insert(title(order));
        }
        member.title = title(11);
        member.costume = costumes::Key::new("costumes/story")?;
        let mut menu = field_menu(Page::Status, (session, data, party), Some(scripts));
        menu.prime_page()?;
        Ok(menu)
    }

    #[test]
    fn invalid_script_choice_never_commits() -> anyhow::Result<()> {
        let scripts = test_controller(
            "titles",
            "status::apply_choice(costumes, row)",
            "status::apply_choice(costumes, options.count)",
        )?;
        let mut menu = title_menu(Arc::new(scripts))?;
        let outfit = menu.member().costume.clone();
        tap(&mut menu, Down, Some(1));
        tap(&mut menu, Accept, Some(2));
        for _ in 0..7 {
            assert_eq!(menu.step(Default::default()), None);
        }
        tap(&mut menu, Up, Some(1));
        tap(&mut menu, Accept, None);
        assert_eq!(menu.page(), Page::Titles);
        assert_eq!(menu.ui.get("menu::status_state::title_closing", 0), 0);
        assert!(!menu.party_changed);
        assert_eq!(menu.member().title, title(11));
        assert_eq!(menu.member().costume, outfit);
        Ok(())
    }

    #[test]
    fn leaving_a_replacement_titles_screen_resumes_status() -> anyhow::Result<()> {
        let scripts = test_controller(
            "titles",
            "navigation::back(Return::ForwardInput)",
            "game::page::leave()",
        )?;
        let mut menu = title_menu(Arc::new(scripts))?;
        let status = menu.script_instance();
        tap(&mut menu, Down, Some(1));
        tap(&mut menu, Accept, Some(2));
        assert_eq!(menu.page(), Page::Titles);
        for _ in 0..20 {
            menu.step(press(Cancel));
            if menu.page() != Page::Titles {
                break;
            }
        }
        assert_eq!(menu.script_instance(), status);
        Ok(())
    }

    #[test]
    fn a_mod_submenu_can_hand_input_back_without_scene_access() -> anyhow::Result<()> {
        let status = include_str!("../../../../../scripts/menu/status.sym")
            .replace("menus/titles", "menus/my-titles");
        let catalog = Catalog::stock_overlay(&[
            ("scripts/menu/status.sym", &status),
            (
                "menus/my-titles/screen.jsonc",
                r#"{"module":"menu::titles","paint":"menu::paint::titles"}"#,
            ),
        ])?;
        let mut menu = title_menu(Arc::new(catalog))?;
        let caller = menu.script_instance();
        tap(&mut menu, Down, Some(1));
        tap(&mut menu, Accept, Some(2));
        assert_eq!(menu.script_key().unwrap().as_str(), "menus/my-titles");
        assert_eq!(menu.page(), Page::Status);
        for (button, cue) in [(Cancel, 3), (Down, 1)] {
            for _ in 0..7 {
                assert_eq!(menu.step(Default::default()), None);
            }
            tap(&mut menu, button, Some(cue));
        }
        assert_eq!(menu.script_instance(), caller);
        assert_eq!(menu.ui.get("menu::status_state::focus", -1), 2);
        Ok(())
    }

    #[test]
    fn submenu_asset_cannot_authorize_saving() -> anyhow::Result<()> {
        let scripts = test_controller("status", "menus/titles", "menus/save")?;
        let mut menu = title_menu(Arc::new(scripts))?;
        tap(&mut menu, Down, Some(1));
        assert_eq!(menu.step(press(Accept)), Some(ServiceCue::Error.raw()));
        assert!(menu.closed && menu.command().is_none());
        assert!(format!("{:#}", menu.take_failure().unwrap()).contains("menus/save"));
        Ok(())
    }
}
