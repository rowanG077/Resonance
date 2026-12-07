use super::*;
use crate::{library::Mappings, overworld::World};

pub const SYNOPSIS_COUNT: usize = 200;
pub const SYNOPSIS_LIST_ROWS: usize = 12;
pub const SYNOPSIS_TEXT_ROWS: usize = 13;

pub const SYNOPSIS_MONTHS: [&str; 12] = [
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
];

#[symphonia_script::asset(strict)]
pub struct SynopsisData {
    pub mappings: Mappings,
    pub entries: BTreeMap<String, SynopsisEntry>,
    pub months: BTreeMap<String, String>,
}
#[symphonia_script::asset(sparse(text, updates), omit_none, strict, PartialEq, Eq)]
pub struct SynopsisEntry {
    pub heading: String,
    pub title: String,
    pub location: Option<SynopsisLocation>,
    pub text: Vec<SynopsisLine>,
    pub updates: BTreeMap<u8, Vec<SynopsisLine>>,
}
#[symphonia_script::asset(omit_none, PartialEq, Eq)]
pub struct SynopsisLocation {
    pub world: World,
    pub point: Option<[i16; 2]>,
}
/// A journal row uses the same styled text as menus, without controller
/// glyphs or embedded line breaks. Blank rows still occupy vertical space.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[asset_schema(as = "MenuText")]
#[serde(try_from = "MenuText")]
pub struct SynopsisLine(MenuText);

impl TryFrom<MenuText> for SynopsisLine {
    type Error = anyhow::Error;
    fn try_from(text: MenuText) -> Result<Self> {
        let [line] = text.lines.as_slice() else {
            anyhow::bail!("a synopsis line cannot contain a line break");
        };
        anyhow::ensure!(
            line.iter()
                .all(|span| matches!(span, MenuSpan::Text { .. })),
            "synopsis lines do not display button glyphs"
        );
        Ok(Self(text))
    }
}
impl SynopsisLine {
    pub fn text(&self) -> &MenuText {
        &self.0
    }
}

impl SynopsisData {
    pub fn record(&self, id: u8) -> Result<&SynopsisEntry> {
        let key = self.mappings.target(u32::from(id))?;
        self.entries
            .get(key)
            .with_context(|| format!("missing synopsis entry {key}"))
    }

    pub fn validate(&self) -> Result<()> {
        requirements!("synopsis needs all 200 saved event IDs" =>
            self.mappings.iter().count() == SYNOPSIS_COUNT
        );
        for id in 0..SYNOPSIS_COUNT {
            self.record(id as u8)?;
        }
        requirements!("synopsis needs exactly the twelve calendar months" =>
            self.months.len() == SYNOPSIS_MONTHS.len(),
            SYNOPSIS_MONTHS
                .iter()
                .all(|&month| self.months.contains_key(month))
        );
        for entry in self.entries.values() {
            requirements!("invalid synopsis entry" =>
                entry.updates.keys().all(|state| (2..=3).contains(state)),
                std::iter::once(&entry.text)
                    .chain(entry.updates.values())
                    .all(|lines| lines.len() <= 512
                        && lines.iter().all(|line| line.text().validate().is_ok()))
            );
        }
        Ok(())
    }
    pub fn texts(&self) -> impl Iterator<Item = &str> {
        self.mappings
            .iter()
            .filter_map(|(_, key)| self.entries.get(key))
            .flat_map(|entry| {
                [entry.heading.as_str(), entry.title.as_str()]
                    .into_iter()
                    .chain(
                        std::iter::once(&entry.text)
                            .chain(entry.updates.values())
                            .flatten()
                            .flat_map(|line| line.text().texts()),
                    )
            })
            .chain(
                SYNOPSIS_MONTHS
                    .iter()
                    .filter_map(|&key| self.months.get(key).map(String::as_str)),
            )
    }
}
impl SynopsisEntry {
    pub fn lines(&self, state: u8) -> &[SynopsisLine] {
        self.updates.get(&state).unwrap_or(&self.text)
    }
}
