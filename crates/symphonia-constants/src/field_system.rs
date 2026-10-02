//! Named field-system selectors. 0x100 is Resonance’s combined-battle extension.
ids! {
    /// Book completion setters (9, 10 and 11) store the low bit of the argument.
    /// Resonance returns the previous flag for each. The original executable
    /// leaves the result unspecified for all three setters.
    pub enum FieldSystemCommand: u16 {
        PlayTime = 1,
        UndiscoveredMonsters = 2,
        CheckCollectorsBook = 3,
        CheckMonsterBook = 4,
        CheckFigurineBook = 5,
        CollectorsBookComplete = 6,
        MonsterBookComplete = 7,
        FigurineBookComplete = 8,
        SetCollectorsBookComplete = 9,
        SetMonsterBookComplete = 10,
        SetFigurineBookComplete = 11,
        LastBattleDuration = 12,
        /// Resonance extension used for combined battles.
        LastBattleFormationCount = 0x100,
        FieldLeader = 13,
        /// Selects a playable character (1..9) and returns the previous field leader.
        SetFieldLeader = 14,
        SuppressTransitionFade = 15,
        SelectExitDoor = 16,
        /// Zero requests the party total. IDs 1..9 request a character's count.
        BattleCount = 17,
        FrameFeedback = 18,
        SetDoorInteractionRadius = 19,
        SetSkitPrompts = 21,
    }
}
