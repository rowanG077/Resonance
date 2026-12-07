//! Knowledge acquired about an encountered enemy; catalogue data stays in content.
scene_state! {
    #[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    pub struct MonsterKnowledge {
        pub seen: bool = true,
        pub scanned: bool,
        pub weakness_known: bool,
        pub resistance_known: bool,
        pub drops: [bool; 2],
        pub steal: bool,
        pub location: bool,
        /// Highest encountered repeat-battle variant, zero for the base statistics.
        pub variant: u8,
    }
}

// Script bit order differs from serialized field order. The very same
// projection forms both the byte's source and its assignment targets.
macro_rules! script_order {
    ($entry:ident) => {
        [
            $entry.seen,
            $entry.scanned,
            $entry.drops[0],
            $entry.drops[1],
            $entry.steal,
            $entry.location,
            $entry.weakness_known,
            $entry.resistance_known,
        ]
    };
}

impl MonsterKnowledge {
    /// Script bits describe discovery, scan, drops, steal, location and elemental knowledge.
    pub fn script_flags(&self) -> u8 {
        script_order!(self)
            .into_iter()
            .enumerate()
            .fold(0, |flags, (bit, known)| flags | u8::from(known) << bit)
    }
    pub(crate) fn set_script_flags(&mut self, flags: u8) {
        script_order!(self) = std::array::from_fn(|bit| flags & (1 << bit) != 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elemental_knowledge_round_trips_script_flags() {
        let mut knowledge = MonsterKnowledge::default();
        assert!(!knowledge.weakness_known && !knowledge.resistance_known);
        for flags in [0, 1, 0x40, 0x80, 0xc0, 0xff] {
            knowledge.set_script_flags(flags);
            assert_eq!(knowledge.script_flags(), flags);
            let decoded: MonsterKnowledge =
                serde_json::from_slice(&serde_json::to_vec(&knowledge).unwrap()).unwrap();
            assert_eq!(decoded.script_flags(), flags);
        }
    }
}
