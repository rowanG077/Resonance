//! Active encounter participants and their resource dependencies.
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct WeightedFormation<F = u16> {
    pub formation: F,
    pub weight: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    pub play_music: bool,
    pub celebrate: bool,
    #[serde(
        default = "crate::defaults::enabled",
        skip_serializing_if = "crate::defaults::is_enabled"
    )]
    pub victory_performance: bool,
    pub entry_voice: bool,
    pub escape_restricted: bool,
}

pub fn select<F: Clone>(entries: &[WeightedFormation<F>], random: u32) -> Result<F> {
    let total = entries.iter().try_fold(0u32, |total, entry| {
        total
            .checked_add(u32::from(entry.weight))
            .context("encounter weights overflow")
    })?;
    ensure!(total > 0, "empty encounter pool");
    let mut choice = random % total;
    for entry in entries {
        if choice < u32::from(entry.weight) {
            return Ok(entry.formation.clone());
        }
        choice -= u32::from(entry.weight);
    }
    unreachable!("choice is bounded by the total weight")
}

#[cfg(test)]
mod tests {
    use super::WeightedFormation;
    use crate::battle_rules::{FormationKey, FormationPool, PoolKey};

    #[test]
    fn capacity_counts_distinct_enemy_and_hidden_name_pairs() -> anyhow::Result<()> {
        use crate::{
            battle_enemy::document::Key,
            battle_rules::{Formation, FormationReserve},
            resources::Resource,
        };
        let mut formation: Formation = serde_json::from_str(r#"{"actors":[]}"#)?;
        for i in 0..256 {
            formation.reserves.push(FormationReserve {
                enemy: Key::new(format!("battle/enemies/enemy-{i}"))?,
                hidden_name: false,
            });
        }
        formation.reserves.push(formation.reserves[0].clone());
        assert_eq!(formation.slots()?.resources.len(), 256);
        formation.reserves.last_mut().unwrap().hidden_name = true;
        assert!(
            formation
                .validate()
                .unwrap_err()
                .to_string()
                .contains("too many formation resource slots")
        );
        Ok(())
    }

    #[test]
    fn weighted_encounters_use_the_actual_total_and_reject_empty_pools() -> anyhow::Result<()> {
        let seven = FormationKey::new("battle/formations/seven")?;
        let nine = FormationKey::new("battle/formations/nine")?;
        let weighted = PoolKey::new("battle/encounter-pools/weighted")?;
        let empty = PoolKey::new("battle/encounter-pools/empty")?;
        let pools = crate::resources::Catalogue::new([(
            weighted.clone(),
            FormationPool {
                hunting: Default::default(),
                choices: vec![
                    WeightedFormation {
                        formation: seven.clone(),
                        weight: 60,
                    },
                    WeightedFormation {
                        formation: nine.clone(),
                        weight: 50,
                    },
                ],
            },
        )])?;
        for (draw, formation) in [
            (0, &seven),
            (59, &seven),
            (60, &nine),
            (109, &nine),
            (110, &seven),
        ] {
            assert_eq!(&pools.get(&weighted)?.select(draw)?, formation);
        }
        let empty_pool = FormationPool {
            hunting: Default::default(),
            choices: vec![],
        };
        assert!(empty_pool.select(0).is_err());
        assert!(crate::resources::Catalogue::new([(empty, empty_pool)]).is_err());
        let missing = PoolKey::new("battle/encounter-pools/missing")?;
        assert!(pools.get(&missing).and_then(|pool| pool.select(0)).is_err());
        Ok(())
    }
}
