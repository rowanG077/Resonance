//! Group conditions retain their order and gameplay IDs; participants use the
//! ordinary character mapping. Random gates name the required sample bits.
use super::*;

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct NamedGroup {
    pub id: u8,
    pub character: crate::characters::Key,
    pub voice: Option<crate::sound::Key>,
    pub participants: Vec<crate::characters::Key>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required_leader: Option<crate::characters::Key>,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub requirements: Requirements,
    pub selection: NamedSelection,
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum NamedSelection<F = crate::battle_rules::FormationKey> {
    Encounter { priority: u8, formations: Vec<F> },
    Ordinary { priority: u8, gate: RandomBits },
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct RandomBits {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub set: Vec<u8>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub clear: Vec<u8>,
}
impl From<RandomGate> for RandomBits {
    fn from(gate: RandomGate) -> Self {
        let bits = |set| {
            (0..16)
                .filter(|&bit| {
                    gate.mask & (1 << bit) != 0 && (gate.accepted & (1 << bit) != 0) == set
                })
                .collect()
        };
        Self {
            set: bits(true),
            clear: bits(false),
        }
    }
}
impl RandomBits {
    pub fn prepare(&self) -> Result<RandomGate> {
        let mut gate = RandomGate {
            mask: 0,
            accepted: 0,
        };
        for (&bit, set) in self
            .set
            .iter()
            .map(|bit| (bit, true))
            .chain(self.clear.iter().map(|bit| (bit, false)))
        {
            ensure!(
                bit < 16 && gate.mask & (1 << bit) == 0,
                "duplicate or invalid random sample bit"
            );
            gate.mask |= 1 << bit;
            if set {
                gate.accepted |= 1 << bit;
            }
        }
        ensure!(gate.mask != 0, "empty victory random gate");
        Ok(gate)
    }
}
impl NamedGroup {
    pub fn prepare(self) -> Result<Group> {
        let group = Group {
            id: self.id,
            character: self.character,
            voice: self.voice,
            participants: self.participants,
            required_leader: self.required_leader,
            requirements: self.requirements,
            selection: match self.selection {
                NamedSelection::Encounter {
                    priority,
                    formations,
                } => SelectionRule::Encounter {
                    priority,
                    formations,
                },
                NamedSelection::Ordinary { priority, gate } => SelectionRule::Ordinary {
                    priority,
                    gate: gate.prepare()?,
                },
            },
        };
        group.validate()?;
        Ok(group)
    }
}
