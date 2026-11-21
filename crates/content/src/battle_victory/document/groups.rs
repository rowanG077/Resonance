//! Group conditions retain their order and gameplay IDs; participants use the
//! ordinary character mapping. Random gates name the required sample bits.
use super::*;

#[symphonia_script::asset(sparse(required_leader, requirements), strict)]
pub struct NamedGroup {
    pub id: u8,
    pub character: crate::characters::Key,
    pub voice: Option<crate::sound::Key>,
    pub participants: Vec<crate::characters::Key>,
    pub required_leader: Option<crate::characters::Key>,
    pub requirements: Requirements,
    pub selection: NamedSelection,
}
#[symphonia_script::asset(kind, strict)]
pub enum NamedSelection<F = crate::battle_rules::FormationKey> {
    Encounter { priority: u8, formations: Vec<F> },
    Ordinary { priority: u8, gate: RandomBits },
}
#[symphonia_script::asset(sparse, strict)]
pub struct RandomBits {
    pub set: Vec<u8>,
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
