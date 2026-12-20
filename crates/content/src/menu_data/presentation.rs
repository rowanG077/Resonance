//! Optional menu presentation sections, separate from numeric gameplay records.
use super::*;
use crate::Required;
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
        let [prompt, count] =
            ["item_group_prompt", "item_bottle_count"].map(|key| take(&mut value, key));
        let Some(mut text) = diagnostics.decode::<Self>("menu items captions", value)? else {
            return Ok(None);
        };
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
    pub effects: [String; MealEffect::ALL.len()],
    pub labels: BTreeMap<String, String>,
}
impl CookingText {
    pub fn effect(&self, effect: MealEffect) -> &str {
        &self.effects[effect as usize]
    }
    pub fn label(&self, key: &str) -> Result<&str> {
        required_label(&self.labels, key)
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StatusText {
    pub conditions: Option<ConditionText>,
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

macro_rules! condition_text {
    ($($field:ident),+ $(,)?) => {
        #[derive(Debug, Clone, Serialize, Deserialize)]
        pub struct ConditionText { $(pub $field: String,)+ }
        impl ConditionText {
            fn labels(&self) -> impl Iterator<Item = &str> {
                [$(self.$field.as_str()),+].into_iter()
            }
        }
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
    pub activation_labels: BTreeMap<ExActivation, String>,
    pub labels: BTreeMap<String, String>,
}

// Keep each optional section together with its checked accessor. The field
// remains optional so an unavailable section need not prevent opening other menus.
macro_rules! caption_sections {
    ($($field:ident: $section:ty => $vis:vis fn $read:ident, $message:literal;)+) => {
        #[derive(Debug, Clone, Default)]
        #[cfg_attr(test, derive(Serialize))]
        pub struct MenuPresentation {
            pub labels: BTreeMap<String, String>,
            $(pub $field: Option<$section>,)+
        }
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
    ex_skills: ExSkillText
        => pub fn ex_skill_text, "EX captions are unavailable";
    monsters: Arc<crate::monster::Labels>
        => pub fn monster_labels, "monster directory is unavailable";
}

impl MenuPresentation {
    pub(super) fn prepare(
        source: &document::Presentation,
        world_names: &serde_json::Value,
        monsters: Result<Arc<crate::monster::Labels>>,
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
            monsters: diagnostics.attempt("monster directory", monsters)?,
            ..Self::default()
        })
    }
}

impl MenuData {
    /// Only visible strings belong in font checks. Visit each available
    /// section in display order, borrowing the resource's caption in place.
    pub(super) fn caption_texts(&self) -> Vec<&str> {
        let ui = &self.presentation;
        let mut texts: Vec<&str> = ui.labels.values().map(String::as_str).collect();
        if let Some(items) = &ui.items {
            for row in self.items.captions() {
                texts.push(&row.name);
                texts.extend(row.description.texts());
                texts.extend(row.details.texts());
            }
            texts.extend(items.item_categories.iter().map(String::as_str));
            texts.extend(items.inventory_categories.iter().map(String::as_str));
            for line in [&items.item_group_prompt, &items.item_bottle_count]
                .into_iter()
                .flatten()
            {
                texts.extend(line.texts());
            }
        }
        for row in self.titles.captions().chain(self.techniques.captions()) {
            texts.extend([row.name.as_str(), &row.description]);
        }
        if let Some(names) = &ui.names {
            texts.extend(names.values().map(String::as_str));
        }
        if let Some(strategy) = &ui.strategy {
            for row in strategy.groups.iter().flatten().flatten() {
                texts.push(&row.name);
                texts.extend(row.description.iter().map(String::as_str));
            }
            texts.extend(strategy.presets.iter().flatten().map(String::as_str));
            texts.extend(strategy.keys.iter().flatten().map(String::as_str));
            texts.extend(strategy.labels.iter().flatten().map(String::as_str));
            texts.extend(strategy.keyboard.as_deref());
        }
        if let Some(cooking) = &ui.cooking {
            for row in self.cooking.recipes.captions() {
                texts.extend([row.name.as_str(), &row.description]);
            }
            texts.extend(
                self.cooking
                    .groups
                    .values()
                    .filter_map(|group| group.name.as_str()),
            );
            texts.extend(cooking.effects.iter().map(String::as_str));
            texts.extend(cooking.labels.values().map(String::as_str));
        }
        if let Some(status) = &ui.status {
            texts.extend(status.conditions.iter().flat_map(ConditionText::labels));
            texts.extend(
                self.status
                    .values()
                    .filter_map(|effect| effect.text().as_str()),
            );
            texts.extend([status.technical_type.as_str(), &status.strike_type]);
        }
        if let Some(map) = &ui.world_map {
            texts.extend(map.names.iter().map(String::as_str));
        }
        if let Some(ex) = &ui.ex_skills {
            for row in self.ex_skills.skills.captions() {
                texts.push(&row.name);
                texts.extend(row.description.texts());
            }
            texts.extend(ex.labels.values().map(String::as_str));
            texts.extend(ex.activation_labels.values().map(String::as_str));
        }
        if let Some(book) = &ui.monsters {
            texts.extend(book.texts(&self.monsters));
        }
        texts
    }
}

pub(super) fn required_label<'a>(
    labels: &'a BTreeMap<String, String>,
    key: &str,
) -> Result<&'a str> {
    let text = labels
        .get(key)
        .with_context(|| format!("missing menu label {key}"))?;
    (!text.is_empty()
        && text.len() <= 4096
        && (text.chars().all(|c| !c.is_control() || c == '\n')))
    .require_with(|| format!("invalid menu label {key}"))?;
    Ok(text)
}

impl MenuData {
    /// Check each group once for a complete catalogue. A live session checks
    /// optional groups as their screens open.
    pub(super) fn validate_presentation(&self) -> Result<()> {
        let text = self.items_text()?;
        (self.items.unavailable().next().is_none()
            && text.item_categories.len() == 48
            && text.inventory_categories.len() == 9)
            .require("invalid item caption bindings")?;
        self.item_group_prompt()?;
        self.item_bottle_count()?;

        self.techniques
            .unavailable()
            .next()
            .is_none()
            .require("invalid technique caption bindings")?;
        self.titles
            .unavailable()
            .next()
            .is_none()
            .require("invalid title caption bindings")?;
        let text = self.full_names()?;
        (text.len() == self.initial_names.len())
            .require("invalid character name caption bindings")?;
        self.status.validate(&self.items)?;
        let text = self.status_text()?;
        text.conditions
            .is_some()
            .require("missing Status conditions")?;
        self.status
            .values()
            .all(|effect| effect.text().is_string())
            .require("invalid Status caption bindings")?;

        let text = self.cooking_text()?;
        (self.cooking.recipes.unavailable().next().is_none()
            && self
                .cooking
                .groups
                .values()
                .all(|group| group.name.is_string()))
        .require("invalid Cooking caption bindings")?;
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
            text.activation_labels
                .get(&skill.activation)
                .is_some_and(|text| !text.is_empty())
                .require("missing EX activation caption")?;
            let caption = skill.text.as_ref().context("invalid EX caption bindings")?;
            caption.description.validate()?;
            (!caption.name.is_empty()).require("missing EX skill name")?;
        }

        let text = self.strategy_text()?;
        text.groups
            .iter()
            .flatten()
            .all(Option::is_some)
            .require("missing Strategy option captions")?;
        let keyboard = text.keyboard()?;
        (text
            .groups
            .iter()
            .zip(STRATEGY_COUNTS)
            .all(|(group, count)| group.len() == count)
            && keyboard.chars().count() == 90
            && !keyboard.chars().any(char::is_control))
        .require("invalid Strategy captions")?;
        text.keys()?;
        text.labels
            .as_ref()
            .context("Strategy group labels were not prepared")?;
        self.strategy_preset_names()?;

        self.world_map.validate(&self.items)?;
        let text = self.world_map_text()?;
        text.names
            .iter()
            .all(|name| !name.is_empty())
            .require("invalid world map names")?;
        self.monster_labels()?.validate()?;

        // Check the fallback labels even when artwork takes precedence.
        for key in include_str!("../menu/required-labels.txt").split_ascii_whitespace() {
            self.label(key)?;
        }
        Ok(())
    }

    pub fn item_text(&self, key: &crate::items::Key) -> Result<&ItemText> {
        self.items_text()?;
        self.items.caption(key)
    }
    pub fn item_ui_text(&self, handle: u16) -> Result<&ItemText> {
        self.item_text(self.item_ui_key(handle).context("unknown item UI handle")?)
    }
    pub fn technique_text(&self, key: &crate::arte::document::Key) -> Result<&NamedText> {
        self.techniques.caption(key)
    }
    pub fn arte_ui_text(&self, handle: u16) -> Result<&NamedText> {
        self.technique_text(self.arte_ui_key(handle).context("unknown arte UI handle")?)
    }
    pub fn title_text(&self, title: &crate::titles::Key) -> Result<&NamedText> {
        self.titles.caption(title)
    }
    pub fn recipe_text(&self, key: &crate::cooking::Key) -> Result<&NamedText> {
        self.cooking_text()?;
        self.cooking.recipes.caption(key)
    }
    pub fn ex_caption(&self, key: &crate::ex_skills::Key) -> Result<&ExCaption> {
        self.ex_skill_text()?;
        self.ex_skills.skills.caption(key)
    }
    pub fn effect_text(&self, key: &crate::items::DescriptionKey) -> Result<&str> {
        self.status_text()?;
        self.status
            .get(key)?
            .text()
            .as_str()
            .context("equipment effect caption was not prepared")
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
        spans
            .iter()
            .all(|span| matches!(span, MenuSpan::Text { .. }))
            .require("button in bottle count")?;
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
        let healthy = serde_json::json!({
            "labels": {"healthy": "text"},
            "items": {"item_categories":[], "inventory_categories":[], "item_group_prompt":"Use on whom?", "item_bottle_count":"Remaining: %d"},
            "status": {"conditions":{
                "poison":"condition", "severe_poison":"condition", "paralysis":"condition", "petrified":"condition", "curse":"condition",
                "attack_up":"condition", "attack_down":"condition", "defense_up":"condition", "defense_down":"condition", "accuracy_up":"condition", "accuracy_down":"condition",
                "magic_attack_up":"condition", "magic_attack_down":"condition", "magic_defense_up":"condition", "knockout":"condition"
            }, "technical_type":"T", "strike_type":"S"},
            "world_map": {"names":["one","two"]},
            "monsters": {"labels":{}}
        });
        // Item and shop text belongs to the individual resource catalogues.
        let decode = |mut value: serde_json::Value, diagnostics: &Diagnostics| {
            let source = document::Presentation {
                labels: value["labels"].take(),
                items: value["items"].take(),
                status: value["status"].take(),
            };
            let monsters = crate::monster::Labels::deserialize(&value["monsters"])
                .map(Arc::new)
                .map_err(anyhow::Error::from);
            MenuPresentation::prepare(&source, &value["world_map"]["names"], monsters, diagnostics)
        };
        let mut expected_healthy = healthy.clone();
        for (key, text) in &crate::menu::engine().presentation {
            expected_healthy["labels"][key] = text.clone().into();
        }
        for key in ["names", "strategy", "cooking", "ex_skills"] {
            expected_healthy[key] = serde_json::Value::Null;
        }
        assert_eq!(
            serde_json::to_value(decode(healthy.clone(), &Diagnostics::new(true))?)?,
            expected_healthy
        );
        for (section, pointer) in [
            ("/status/conditions", "/status/conditions/poison"),
            ("/world_map", "/world_map/names"),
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
