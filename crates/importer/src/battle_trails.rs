//! Named trail materials and the original attachments that intentionally share them.
use crate::{battle_enemy_media, battle_equipment, enemy_package::EnemyPackages, output};
use anyhow::{Result, ensure};
use resonance_content::battle_model::document::{TrailDefinition, TrailStyle};
use serde::Deserialize;
use std::{collections::BTreeMap, path::Path, sync::LazyLock};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Family {
    Equipment,
    Enemy,
    Scene,
    Skill,
}

pub(crate) type Owner = (Family, u16);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(deny_unknown_fields)]
struct Attachment {
    family: Family,
    id: u16,
    part: u8,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Style {
    source: Attachment,
    #[serde(default)]
    shared: BTreeMap<Family, BTreeMap<u8, Vec<u16>>>,
}

struct Catalog {
    sources: BTreeMap<String, Attachment>,
    members: BTreeMap<Attachment, String>,
}

fn catalog() -> Result<&'static Catalog> {
    static CATALOG: LazyLock<Result<Catalog>> = LazyLock::new(|| {
        let styles: BTreeMap<String, Style> =
            serde_json::from_str(include_str!("battle-trail-sources.json"))?;
        ensure!(styles.len() == 44, "incomplete battle trail palette");
        let mut sources = BTreeMap::new();
        let mut members = BTreeMap::new();
        for (name, style) in styles {
            let mut add = |attachment| -> Result<()> {
                if let Some(previous) = members.insert(attachment, name.clone()) {
                    anyhow::bail!(
                        "duplicate trail membership for {attachment:?} in {previous} and {name}"
                    );
                }
                Ok(())
            };
            add(style.source)?;
            for (family, parts) in style.shared {
                for (part, packages) in parts {
                    for id in packages {
                        add(Attachment { family, id, part })?;
                    }
                }
            }
            sources.insert(name, style.source);
        }
        Ok(Catalog { sources, members })
    });
    CATALOG
        .as_ref()
        .map_err(|error| anyhow::anyhow!("{error:#}"))
}

/// An unlisted attachment keeps its own material even if another owner's
/// ribbon happens to have identical native settings.
pub(crate) fn assign(
    (family, id): Owner,
    part: u8,
    mut trail: Option<TrailDefinition>,
) -> Result<Option<TrailDefinition>> {
    if let Some(trail) = &mut trail
        && let Some(name) = catalog()?.members.get(&Attachment { family, id, part })
    {
        trail.material = TrailStyle::Named(name.clone());
    }
    Ok(trail)
}

pub fn cook(root: &Path, library: &Path) -> Result<()> {
    let enemies = EnemyPackages::open(&root.join("disc1"))?;
    let mut materials = BTreeMap::new();
    for (name, &Attachment { family, id, part }) in &catalog()?.sources {
        let package;
        let metadata = match family {
            Family::Equipment => {
                package = battle_equipment::native_package(root, id)?;
                battle_equipment::material_metadata(&package, part)?
            }
            Family::Enemy => {
                package = enemies.read(u8::try_from(id)?)?;
                battle_enemy_media::attachment_metadata(&package, part)?
            }
            _ => anyhow::bail!("trail {name} has no equipment or enemy representative"),
        };
        materials.insert(name, battle_equipment::material(metadata)?);
    }
    output::json(&library.join("battle/trails.jsonc"), &materials)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equal_material_on_an_independent_attachment_stays_inline() -> Result<()> {
        let ribbon: TrailDefinition = serde_json::from_value(serde_json::json!({
            "joints": ["ki00", "ki01"],
            "material": {"texture": {"source": "common"}, "color": [0.5, 0.25, 0.25],
                         "rectangle": [160, 192, 32, 32]}
        }))?;
        let material = |id| -> Result<TrailStyle> {
            Ok(assign((Family::Equipment, id), 1, Some(ribbon.clone()))?
                .unwrap()
                .material)
        };
        assert_eq!(material(254)?, TrailStyle::Named("brown-sparks".into()));
        assert_eq!(material(356)?, ribbon.material);
        Ok(())
    }
}
