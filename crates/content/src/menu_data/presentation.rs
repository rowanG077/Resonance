//! Optional menu presentation sections, separate from numeric gameplay records.
use super::*;
use crate::strategy::Caption as StrategyCaption;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NamedText {
    pub name: String,
    pub description: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemText {
    pub name: String,
    #[serde(default, skip_serializing_if = "MenuText::is_empty")]
    pub description: MenuText,
    #[serde(default, skip_serializing_if = "MenuText::is_empty")]
    pub details: MenuText,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ItemCaptions {
    #[serde(default)]
    pub items: BTreeMap<crate::items::Key, Option<ItemText>>,
    pub item_categories: Vec<String>,
    pub inventory_categories: Vec<String>,
    pub item_group_prompt: Option<MenuText>,
    pub item_bottle_count: Option<MenuText>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StrategyText {
    #[serde(default)]
    pub groups: [Vec<Option<StrategyCaption>>; 3],
    pub presets: Option<[String; 3]>,
    pub keyboard: Option<String>,
    pub keys: Option<[String; 9]>,
    pub labels: Option<[String; 3]>,
}
fn take(value: &mut serde_json::Value, key: &str) -> serde_json::Value {
    value
        .as_object_mut()
        .and_then(|object| object.remove(key))
        .unwrap_or_default()
}
impl ItemCaptions {
    fn decode(
        mut value: serde_json::Value,
        diagnostics: &crate::diagnostics::Diagnostics,
    ) -> Result<Option<Self>> {
        let entries: BTreeMap<crate::items::Key, serde_json::Value> =
            diagnostics.section("item captions", take(&mut value, "items"))?;
        let mut items = BTreeMap::new();
        for (key, row) in entries {
            let caption =
                diagnostics.section::<Option<ItemText>>(&format!("item caption {key}"), row)?;
            items.insert(key, caption);
        }
        let [prompt, count] =
            ["item_group_prompt", "item_bottle_count"].map(|key| take(&mut value, key));
        let Some(mut text) = diagnostics.decode::<Self>("menu items captions", value)? else {
            return Ok(None);
        };
        text.items = items;
        text.item_group_prompt = diagnostics.decode("item group prompt", prompt)?;
        text.item_bottle_count = diagnostics.decode("item bottle count", count)?;
        Ok(Some(text))
    }
}
impl StrategyText {
    pub fn keyboard(&self) -> Result<&str> {
        self.keyboard
            .as_deref()
            .context("Strategy keyboard was not prepared")
    }
    pub fn keys(&self) -> Result<&[String; 9]> {
        self.keys
            .as_ref()
            .context("Strategy keyboard labels were not prepared")
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CookingText {
    #[serde(default)]
    pub recipes: BTreeMap<crate::cooking::Key, Option<NamedText>>,
    pub groups: BTreeMap<crate::cooking::GroupKey, String>,
    pub effects: Option<[String; MealEffect::ALL.len()]>,
    pub labels: BTreeMap<String, String>,
}
impl CookingText {
    pub fn recipe(&self, id: &crate::cooking::Key) -> Result<&NamedText> {
        self.recipes
            .get(id)
            .and_then(Option::as_ref)
            .context("recipe caption was not prepared")
    }
    pub fn effect(&self, effect: MealEffect) -> Result<&str> {
        self.effects
            .as_ref()
            .map(|effects| effects[effect as usize].as_str())
            .context("cooking effect caption was not prepared")
    }
    pub fn label(&self, key: &str) -> Result<&str> {
        required_label(&self.labels, key)
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StatusText {
    pub conditions: Option<ConditionText>,
    #[serde(default)]
    pub equipment_effects: BTreeMap<crate::items::DescriptionKey, String>,
    pub technical_type: String,
    pub strike_type: String,
}
impl StatusText {
    fn decode(
        mut value: serde_json::Value,
        diagnostics: &crate::diagnostics::Diagnostics,
    ) -> Result<Option<Self>> {
        let conditions = take(&mut value, "conditions");
        let Some(mut text) = diagnostics.decode::<Self>("Status captions", value)? else {
            return Ok(None);
        };
        text.conditions = diagnostics.decode("Status condition captions", conditions)?;
        Ok(Some(text))
    }
}
/// Font coverage concerns visible strings only. Map keys, button names and
/// numeric choices are not drawn. Traverse nested caption data in UI order.
trait Captions {
    fn append_to<'a>(&'a self, texts: &mut Vec<&'a str>);
}

impl Captions for String {
    fn append_to<'a>(&'a self, texts: &mut Vec<&'a str>) {
        texts.push(self);
    }
}

impl<T: Captions> Captions for Option<T> {
    fn append_to<'a>(&'a self, texts: &mut Vec<&'a str>) {
        if let Some(value) = self {
            value.append_to(texts);
        }
    }
}

impl<T: Captions> Captions for Vec<T> {
    fn append_to<'a>(&'a self, texts: &mut Vec<&'a str>) {
        for row in self {
            row.append_to(texts);
        }
    }
}

impl<T: Captions, const N: usize> Captions for [T; N] {
    fn append_to<'a>(&'a self, texts: &mut Vec<&'a str>) {
        for row in self {
            row.append_to(texts);
        }
    }
}

impl<K, T: Captions> Captions for BTreeMap<K, T> {
    fn append_to<'a>(&'a self, texts: &mut Vec<&'a str>) {
        for row in self.values() {
            row.append_to(texts);
        }
    }
}

impl Captions for MenuText {
    fn append_to<'a>(&'a self, texts: &mut Vec<&'a str>) {
        texts.extend(self.texts());
    }
}

impl Captions for crate::monster::MonsterBook {
    fn append_to<'a>(&'a self, texts: &mut Vec<&'a str>) {
        texts.extend(self.texts());
    }
}

macro_rules! caption_fields {
    ($($record:ty => $($field:ident),+;)+) => {$(
        impl Captions for $record {
            fn append_to<'a>(&'a self, texts: &mut Vec<&'a str>) {
                $(self.$field.append_to(texts);)+
            }
        }
    )+};
}

caption_fields! {
    NamedText => name, description;
    ItemText => name, description, details;
    ItemCaptions => items, item_categories, inventory_categories, item_group_prompt, item_bottle_count;
    StrategyCaption => name, description;
    StrategyText => groups, presets, keys, labels, keyboard;
    CookingText => recipes, groups, effects, labels;
    StatusText => conditions, equipment_effects, technical_type, strike_type;
    WorldMapText => names;
    ExCaption => name, description;
    ExSkillText => skills, labels, activation_labels;
}

macro_rules! condition_text {
    ($($field:ident),+ $(,)?) => {
        #[derive(Debug, Clone, Serialize, Deserialize)]
        pub struct ConditionText { $(pub $field: String,)+ }
        caption_fields! { ConditionText => $($field),+; }
    };
}

condition_text! {
    poison, severe_poison, paralysis, petrified, curse,
    attack_up, attack_down, defense_up, defense_down, accuracy_up, accuracy_down,
    magic_attack_up, magic_attack_down, magic_defense_up, knockout,
}
#[symphonia_script::asset(strict)]
pub struct WorldMapText {
    pub names: [String; 2],
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExCaption {
    pub name: String,
    pub description: MenuText,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExSkillText {
    pub skills: BTreeMap<crate::ex_skills::Key, ExCaption>,
    pub activation_labels: BTreeMap<ExActivation, String>,
    pub labels: BTreeMap<String, String>,
}

// Keep each optional section together with its checked accessor. The field
// remains optional so an unavailable section need not prevent opening other menus.
macro_rules! caption_sections {
    ($($field:ident: $section:ty => $vis:vis fn $read:ident, $message:literal;)+) => {
        #[derive(Debug, Clone, Default, Serialize, Deserialize)]
        pub struct MenuPresentation {
            pub labels: BTreeMap<String, String>,
            $(pub $field: Option<$section>,)+
        }
        caption_fields! { MenuPresentation => labels, $($field),+; }
        impl MenuData {
            $(
                $vis fn $read(&self) -> Result<&$section> {
                    self.presentation.$field.as_ref().context($message)
                }
            )+
        }
    };
}

caption_sections! {
    items: ItemCaptions
        => pub fn items_text, "item captions are unavailable";
    titles: BTreeMap<crate::titles::Key, Option<NamedText>>
        => pub fn title_texts, "title captions are unavailable";
    techniques: BTreeMap<crate::arte::document::Key, Option<NamedText>>
        => pub fn technique_texts, "technique captions are unavailable";
    names: BTreeMap<crate::characters::Key, String>
        => pub fn full_names, "character name captions are unavailable";
    strategy: StrategyText
        => pub fn strategy_text, "Strategy captions are unavailable";
    cooking: CookingText
        => pub fn cooking_text, "Cooking captions are unavailable";
    status: StatusText
        => pub fn status_text, "Status captions are unavailable";
    world_map: WorldMapText
        => pub fn world_map_text, "world map captions are unavailable";
    shops: BTreeMap<crate::menu_data::world_map::ShopKey, String>
        => fn shop_texts, "shop captions are unavailable";
    ex_skills: ExSkillText
        => pub fn ex_skill_text, "EX captions are unavailable";
    monsters: crate::monster::MonsterBook
        => pub fn monsters, "monster directory is unavailable";
}

impl MenuPresentation {
    pub(super) fn prepare(
        source: &document::Presentation,
        world_names: &serde_json::Value,
        shops: Option<BTreeMap<world_map::ShopKey, String>>,
        monsters: Result<crate::monster::MonsterBook>,
        diagnostics: &crate::diagnostics::Diagnostics,
    ) -> Result<Self> {
        let labels = crate::menu::decode_labels(source.labels.clone(), diagnostics, "menu label")?;
        Ok(Self {
            labels: crate::menu::prepare_labels(
                labels,
                &crate::menu::engine().presentation,
                diagnostics,
            )?,
            items: ItemCaptions::decode(source.items.clone(), diagnostics)?,
            status: StatusText::decode(source.status.clone(), diagnostics)?,
            world_map: diagnostics
                .decode("world map captions", world_names.clone())?
                .map(|names| WorldMapText { names }),
            shops,
            monsters: diagnostics.attempt("monster directory", monsters)?,
            ..Self::default()
        })
    }

    pub(super) fn texts(&self) -> impl Iterator<Item = &str> {
        let mut texts = Vec::new();
        self.append_to(&mut texts);
        texts.into_iter()
    }
}
pub(super) fn required_label<'a>(
    labels: &'a BTreeMap<String, String>,
    key: &str,
) -> Result<&'a str> {
    let text = labels
        .get(key)
        .with_context(|| format!("missing menu label {key}"))?;
    requirements!("invalid menu label {key}" =>
        !text.is_empty(), text.len() <= 4096, text.chars().all(|c| !c.is_control() || c == '\n')
    );
    Ok(text)
}

impl MenuData {
    /// Publishing requires complete catalogues. Check each group once, regardless
    /// of how many screens use it. Gameplay rules have already been validated.
    pub(super) fn validate_presentation(&self) -> Result<()> {
        let text = self.items_text()?;
        requirements!("invalid item caption bindings" =>
            text.items.len() == self.items.len(), text.items.values().all(Option::is_some),
            text.item_categories.len() == 48, text.inventory_categories.len() == 9
        );
        self.item_group_prompt()?;
        self.item_bottle_count()?;

        let text = self.technique_texts()?;
        requirements!("invalid technique caption bindings" =>
            text.len() == self.techniques.len(), text.values().all(Option::is_some)
        );

        let text = self.title_texts()?;
        requirements!("invalid title caption bindings" =>
            text.len() == self.titles.len(),
            self
                .titles
                .keys()
                .all(|key| text.get(key).is_some_and(Option::is_some))
        );
        let text = self.full_names()?;
        requirements!("invalid character name caption bindings" =>
            text.len() == self.initial_names.len()
        );
        self.status.validate(&self.items)?;
        let text = self.status_text()?;
        requirements! {
            "missing Status conditions" => text.conditions.is_some();
            "invalid Status caption bindings" =>
                self.status
                    .equipment_effects
                    .keys()
                    .all(|key| text.equipment_effects.contains_key(key));
        }

        let text = self.cooking_text()?;
        requirements!("invalid Cooking caption bindings" =>
            text.recipes.len() == self.cooking.recipes.len(),
            text.recipes.values().all(Option::is_some), text.effects.is_some(),
            text.groups.len() == self.cooking.groups.len()
        );
        for key in [
            "cook",
            "required",
            "additional",
            "success",
            "failure",
            "no_effect",
            "missing",
            "full",
            "unknown",
            "result_join",
            "locked",
        ] {
            required_label(&text.labels, key).context("Cooking captions")?;
        }

        let text = self.ex_skill_text()?;
        requirements!("invalid EX caption bindings" =>
            self.ex_skills
                .skills
                .keys()
                .all(|key| text.skills.contains_key(key))
        );
        for key in [
            "title",
            "set_gem",
            "replace_gem",
            "yes",
            "no",
            "hp",
            "tp",
            "slash",
            "thrust",
            "defense",
            "accuracy",
            "evasion",
            "intelligence",
            "luck",
            "attack",
            "gem_max",
            "gem_level",
            "gem_empty",
        ] {
            required_label(&text.labels, key).context("EX captions")?;
        }
        for skill in self.ex_skills.skills.values() {
            ensure!(
                text.activation_labels
                    .get(&skill.activation)
                    .is_some_and(|text| !text.is_empty()),
                "missing EX activation caption"
            );
        }
        for caption in text.skills.values() {
            caption.description.validate()?;
            ensure!(!caption.name.is_empty(), "missing EX skill name");
        }

        let text = self.strategy_text()?;
        requirements!("missing Strategy option captions" =>
            text.groups.iter().flatten().all(Option::is_some)
        );
        let keyboard = text.keyboard()?;
        requirements!("invalid Strategy captions" =>
            text.groups
                .iter()
                .zip(STRATEGY_COUNTS)
                .all(|(group, count)| group.len() == count),
            keyboard.chars().count() == 90, !keyboard.chars().any(char::is_control)
        );
        text.keys()?;
        text.labels
            .as_ref()
            .context("Strategy group labels were not prepared")?;
        self.strategy_preset_names()?;

        self.world_map.validate(&self.items)?;
        let text = self.world_map_text()?;
        requirements! {
            "invalid world map names" => text.names.iter().all(|name| !name.is_empty());
            "invalid shop caption bindings" =>
                self.shop_texts()?.len() == self.world_map.shops.len();
        }

        self.monsters()?.validate(self.items.len())?;

        // Publication requires these catalogue entries even when artwork takes precedence.
        for key in include_str!("../menu/required-labels.txt").split_ascii_whitespace() {
            self.label(key)?;
        }
        Ok(())
    }

    pub fn item_text(&self, key: &crate::items::Key) -> Result<&ItemText> {
        self.items_text()?
            .items
            .get(key)
            .and_then(Option::as_ref)
            .context("unknown item caption")
    }
    pub fn item_ui_text(&self, handle: u16) -> Result<&ItemText> {
        self.item_text(self.item_ui_key(handle).context("unknown item UI handle")?)
    }
    pub fn technique_text(&self, key: &crate::arte::document::Key) -> Result<&NamedText> {
        self.technique_texts()?
            .get(key)
            .and_then(Option::as_ref)
            .context("unknown arte caption")
    }
    pub fn arte_ui_text(&self, handle: u16) -> Result<&NamedText> {
        self.technique_text(self.arte_ui_key(handle).context("unknown arte UI handle")?)
    }
    pub fn title_text(&self, title: &crate::titles::Key) -> Result<&NamedText> {
        self.title_texts()?
            .get(title)
            .and_then(Option::as_ref)
            .context("unknown title caption")
    }
    pub fn shop_text(&self, id: &crate::menu_data::world_map::ShopKey) -> Result<&str> {
        Ok(&self.world_map.shops.get(id).context("unknown shop")?.name)
    }
    pub fn item_group_prompt(&self) -> Result<&MenuText> {
        let text = self
            .items_text()?
            .item_group_prompt
            .as_ref()
            .context("item group prompt was not prepared")?;
        text.single_line()?;
        Ok(text)
    }
    pub fn item_bottle_count(&self) -> Result<&[MenuSpan]> {
        let spans = self
            .items_text()?
            .item_bottle_count
            .as_ref()
            .context("item bottle count was not prepared")?
            .single_line()?;
        requirements!("button in bottle count" =>
            spans
                .iter()
                .all(|span| matches!(span, MenuSpan::Text { .. }))
        );
        Ok(spans)
    }
    pub fn strategy_option(&self, group: usize, option: usize) -> Result<&StrategyCaption> {
        self.strategy_text()?
            .groups
            .get(group)
            .and_then(|group| group.get(option))
            .and_then(Option::as_ref)
            .context("Strategy option caption was not prepared")
    }
    fn strategy_preset_names(&self) -> Result<&[String; 3]> {
        let names = self
            .strategy_text()?
            .presets
            .as_ref()
            .context("Strategy presets were not prepared")?;
        for (name, members) in names.iter().zip(&self.strategy.presets) {
            StrategyPreset::validate_parts(Some(name), members)?;
        }
        Ok(names)
    }
    pub fn strategy_presets(&self) -> Result<[StrategyPreset; 3]> {
        let names = self.strategy_preset_names()?;
        Ok(std::array::from_fn(|index| StrategyPreset {
            name: names[index].clone(),
            members: self.strategy.presets[index].clone(),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diagnostics::Diagnostics;

    #[test]
    fn malformed_caption_entries_and_controls_are_local_and_paranoid_admission_rejects_them()
    -> Result<()> {
        let row =
            serde_json::json!({"name":"name", "description":"description", "details":"details"});
        let healthy = serde_json::json!({
            "labels": {"healthy": "text"},
            "items": {"items":{"items/first":row,"items/second":row}, "item_categories":[], "inventory_categories":[], "item_group_prompt":"Use on whom?", "item_bottle_count":"Remaining: %d"},
            "status": {"conditions":{
                "poison":"condition", "severe_poison":"condition", "paralysis":"condition", "petrified":"condition", "curse":"condition",
                "attack_up":"condition", "attack_down":"condition", "defense_up":"condition", "defense_down":"condition", "accuracy_up":"condition", "accuracy_down":"condition",
                "magic_attack_up":"condition", "magic_attack_down":"condition", "magic_defense_up":"condition", "knockout":"condition"
            }, "equipment_effects":{}, "technical_type":"T", "strike_type":"S"},
            "world_map": {"names":["one","two"]}, "shops":{"shops/test":"shop"},
            "monsters": {"labels":{}}
        });
        // A failed entry retains its key without discarding the healthy neighboring record.
        let fixture = crate::library::tests::Fixture::new();
        let library = fixture.open(&[])?;
        let decode = |mut value: serde_json::Value, diagnostics: &Diagnostics| {
            let files = crate::prepared::Files::from_snapshot(
                library.snapshot(),
                || false,
                diagnostics.clone(),
            )?;
            let source = document::Presentation {
                labels: value["labels"].take(),
                items: value["items"].take(),
                status: value["status"].take(),
            };
            let shops = diagnostics.attempt(
                "shop captions",
                BTreeMap::deserialize(&value["shops"]).map_err(Into::into),
            )?;
            let monsters = crate::monster::Labels::deserialize(&value["monsters"])
                .map_err(anyhow::Error::from)
                .and_then(|labels| crate::monster::MonsterBook::from_labels(&labels, &files));
            MenuPresentation::prepare(
                &source,
                &value["world_map"]["names"],
                shops,
                monsters,
                diagnostics,
            )
        };
        let mut expected_healthy = healthy.clone();
        for (key, text) in &crate::menu::engine().presentation {
            expected_healthy["labels"][key] = text.clone().into();
        }
        expected_healthy["monsters"]["records"] = serde_json::json!({});
        for key in [
            "titles",
            "techniques",
            "names",
            "strategy",
            "cooking",
            "ex_skills",
        ] {
            expected_healthy[key] = serde_json::Value::Null;
        }
        assert_eq!(
            serde_json::to_value(decode(healthy.clone(), &Diagnostics::new(true))?)?,
            expected_healthy
        );
        for (section, pointer) in [
            (
                "/items/items/items~1first",
                "/items/items/items~1first/description",
            ),
            ("/status/conditions", "/status/conditions/poison"),
            ("/world_map", "/world_map/names"),
            ("/shops", "/shops/shops~1test"),
            ("/monsters", "/monsters/labels"),
        ] {
            let mut malformed = healthy.clone();
            *malformed.pointer_mut(pointer).unwrap() = false.into();
            let diagnostics = Diagnostics::new(false);
            let admitted = serde_json::to_value(decode(malformed.clone(), &diagnostics)?)?;
            let mut expected = expected_healthy.clone();
            *expected.pointer_mut(section).unwrap() = serde_json::Value::Null;
            assert_eq!(admitted, expected, "{section}");
            assert_eq!(diagnostics.entries().len(), 1, "{section}");
            assert!(
                decode(malformed, &Diagnostics::new(true)).is_err(),
                "{section}"
            );
        }
        for pointer in [
            "/items/item_group_prompt",
            "/items/item_bottle_count",
            "/status/conditions",
        ] {
            for malformed in [None, Some(serde_json::Value::Bool(false))] {
                let mut document = healthy.clone();
                let (parent, key) = pointer.rsplit_once('/').unwrap();
                document
                    .pointer_mut(parent)
                    .unwrap()
                    .as_object_mut()
                    .unwrap()
                    .remove(key);
                if let Some(value) = malformed {
                    document.pointer_mut(parent).unwrap()[key] = value;
                }
                let admitted =
                    serde_json::to_value(decode(document.clone(), &Diagnostics::new(false))?)?;
                let mut expected = expected_healthy.clone();
                *expected.pointer_mut(pointer).unwrap() = serde_json::Value::Null;
                assert_eq!(admitted, expected, "{pointer}");
                assert!(
                    decode(document, &Diagnostics::new(true)).is_err(),
                    "{pointer}"
                );
            }
        }
        Ok(())
    }
}
