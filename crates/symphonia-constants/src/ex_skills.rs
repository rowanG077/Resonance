//! Named retail ex-skill identities, promoted from the cooker catalogue.
asset_schema_derive::catalogue! {
    pub enum ExSkillId: u16 named {
        1..=9: Strong, Tough, Taunt, SharpEyed, Dodge, Dash, Vitality, LloydPersonal, Eternal;
        10..=16: Spirit, AddCombo, GuardPlus, Immunity, SkyCombo, AbilityPlus, FollowUp;
        18..=19: ColettePersonal, Lucky;
        20..=26: Resurrect, StatBoost, AngelSong, Magical, GenisPersonal, Rhythm, EGuard;
        27..=29: SpeedCast, SpellSave, SpellCharge;
        30..=35: Neutralizer, RainePersonal, ItemPro, Happiness, SheenaPersonal, Prolong;
        40..=46: ZelosPersonal, Slasher, SuperChain, RearGuard, PreseaPersonal, Endure, PCharge;
        47..=49: HeavyHit, Savior, Revive;
        50..=56: RegalPersonal, Guilt, Flash, KratosPersonal, ExAttack, ExDefend, LUnison;
        57..=59: Counter, PhysStatus, OverLimit;
        60..=67: Rebound, TGuard, LifeUp, SpiritUp, TCancel, QuickTurn, BGuard, UnisonForce;
        68..=69: Relax, CriticalUp;
        70..=76: SkyAttack, RunAway, ExpPlus, JumpCombo, AerialGuard, Technical, CCombo;
        77: SelfCure;
        79: Regenerate;
        81..=85: ItemFinder, GaldFinder, SuperGuard, Reflect, Nullify;
        87..=89: LifeThief, SpiritThief, PowHammer;
        90..=96: CCounter, BattleCry, ExpPlusA, AngelsTear, SGuard, Resilience, ItemGetter;
        97..=99: MagicBoost, EBlock, MagStatus;
        100..=104: HardHit, LuckySoul, AirBrake, Reducer, Randomizer;
        106..=109: NimbleMage, Roll, SpellDefense, BloodSpirit;
        110..=111: SpellRevenge, Concentrate;
        113..=114: AutoAid, AntiElem;
        116..=118: LuckyMagic, QuickSpell, ItemMaster;
        120: MGuardian;
        122: SpiritHealer;
        129: EPlus;
        132..=138: LifeDrain, SpiritDrain, SkillBoost, SolidGuard, Reprise, Landing, SuperBlast;
        139: Chivalry;
        140: Healing;
        142..=143: ComboForce, DashGuard;
        145..=149: AerialSpell, OverCharge, PDefense, HotShot, Variable;
        150..=157: GBreaker, Suppress, ExpPlusSt, PowerDash, Glory, Survivor, Armor, HpRecover;
        159: HealerTaunt;
        160: AerialJump;
    }
}
