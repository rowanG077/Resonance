//! Field-service sound cue IDs. Battle-bank-local cues are a different domain.
asset_schema_derive::catalogue! {
    pub enum EffectId: u16 named {
        0: SilentPlaceholder*;
        1..=4: Navigate, Confirm, Cancel, Error;
        5: SilentPlaceholder*;
        /// Plays for both item and gald rewards, including scripted gifts.
        /// The script grants the reward separately.
        6: TreasureReward;
        8..=10: SilentPlaceholder*;
        /// Plays when a treasure chest opens and when it closes again
        /// if the party cannot carry the reward.
        28: TreasureChest = "treasure-open";
        /// Plays after a treasure bag opens and when it closes again
        /// if the party cannot carry the reward.
        29..=33: TreasureBag, Door, RingPrepare, RingFire, MenuOpen;
        // Plays for item and technique awards, exchanges and Lloyd's Eternal Swordsman title.
        36: AcquisitionFanfare = "cue-0036";
        // Cue 37 accompanies title awards, recipes and pass-code notices.
        37..=38: LearningFanfare = "cue-0037", Page;
        41..=43: RingElectric, RingLightning, RingIce;
        52, 53, 67, 68, 70: SilentPlaceholder*;
        /// Body impacts in falls, collisions, comic reprimands and combat scenes.
        /// Movement and damage are controlled separately.
        71: BodyImpact = "cue-0071";
        74, 75, 78, 79: SilentPlaceholder*;
        /// Fanfare for party joins, rewards and recipe notices. Also plays
        /// when clearing plants in Gaoracchia.
        80: SuccessFanfare = "cue-0080";
        83, 86: SilentPlaceholder*;
        87: RingWind;
        94, 98, 100, 102, 103: SilentPlaceholder*;
        104: Recovery;
        107: RingBombPlace;
        110: RingWater;
        118: RingShatterVariant0118;
        121, 125: SilentPlaceholder*;
        129..=130: RingSound, BattleEntry;
        132: Remedy;
        145: RecoveryVariant0145;
        146..=151: SilentPlaceholder*;
        /// Door knocks in Flanoir's visitor scenes and Heimdall's
        /// overnight conversations.
        156: DoorKnock = "cue-0156";
        159: SilentPlaceholder*;
        161..=163: SilentPlaceholder*;
        /// Follows the small fish along its route in Ymir Forest.
        175: YmirFishMovement = "cue-0175";
        /// Low rumble for tremors, moving scenery, mechanisms and statues.
        /// Camera shake and controller vibration are separate effects.
        181: LowRumble = "cue-0181";
        186: RingLightningVariant0186;
        /// Electrical discharge during rod activation, the shock scene
        /// and alternating flashes in the Lightning Temple.
        187: ElectricalDischarge = "cue-0187";
        // Machines and consoles use a variation of the radar ring sound.
        189: ElectronicBeep = "cue-0189";
        191: RingShatter;
        193..=194: RingBombBlastPart1Variant0193, RingBombBlast;
        /// Weapon draw or ready sound. Also plays during attacks and
        /// Vidarr's rescue scene. Equipment changes happen separately.
        195: WeaponReady = "cue-0195";
        /// Accompanies the earthquake and floor collapse in the Earth Temple,
        /// including Gnomelette 3's fall.
        210: StoneFloorCollapse = "cue-0210";
        225: SilentPlaceholder*;
        236: RingDarkness;
        239: MechanicalSlide = "cue-0239";
        /// Signal for switches, mechanisms and puzzle reactions. It also
        /// plays in cutscenes independently of puzzle progress.
        246: MechanismSignal = "cue-0246";
        /// Higher-pitched machinery sound used for arriving lifts, other
        /// transport and the Tower of Salvation cutscene.
        248: MachineryMotionVariant0248 = "cue-0248";
        /// Accompanies moving lifts, platforms, conveyors and other mechanisms.
        251: MachineryMotion = "cue-0251";
        /// Separately configurable variant of the machinery sound used for
        /// Altamira transport and pushing blocks in the Tethe'alla Base.
        252: MachineryMotionVariant0252 = "cue-0252";
        260: SilentPlaceholder*;
        262..=263: RingManaVariant0262, RingRadar;
        270..=273: RingMana, RingManaVariant0271, RingEarthquake, RingEarthquakePart4Variant0273;
        /// Plays during magical appearances and disappearances. Scripts
        /// control visibility and movement separately.
        275: MagicalFade = "cue-0275";
        /// Jump and launch sound. Also plays when Colette stumbles in Ozette.
        282: JumpTakeoff = "cue-0282";
        /// Landing impact, also used for impacts in cutscenes.
        283: LandingImpact = "cue-0283";
        287: RingShrink;
        289: RingBubble;
        /// Alarm for ranch and base warnings, lock notices and gate controls
        /// at the Tower of Salvation.
        299: AlarmSignal = "cue-0299";
        // Played three times before Altamira's elevator departure.
        306: ElevatorDepartureBeep = "cue-0306";
        // Shared by ring mode changes and returns to normal.
        320: RingModeChange = "cue-0320";
        330: RingElectricTethealla;
        340..=344: SilentPlaceholder*;
        348, 349, 351, 353, 356: SilentPlaceholder*;
        358..=361: SilentPlaceholder*;
        363, 364: SilentPlaceholder*;
        /// Plays with rising orbs when approaching a teleport pad, before
        /// the party uses the pad.
        366: TeleportPadActivation = "cue-0366";
        /// Teleport departure sound. Also plays when puzzle blocks rise
        /// and shrink away in Derris-Kharlan.
        367..=368: TeleportDissolve = "cue-0367", RingLightningVariant0368;
        369..=372: SilentPlaceholder*;
        /// Plays just before the smoke appears when the Wonder Chef arrives
        /// or departs. Recipe and ingredient rewards are separate.
        373: WonderChefPoof = "cue-0373";
        374..=382: SilentPlaceholder*;
        /// Looping fire ambience for Balacruf torches, Thoda, Niflheim,
        /// hearths, burning Iselia and the Tower of Salvation.
        384: FireAmbience = "cue-0384";
        /// Surf at the shore and during the Izoold boat departure.
        /// Also used in Kuchinawa's Mizuho scene.
        385: SurfAmbience = "cue-0385";
        /// Flowing water beside rivers and streams. The two panned voices
        /// start at different times.
        386: FlowingWaterAmbience = "cue-0386";
        /// Sustained waterfall sound with vibrato at Toize and Latheon.
        /// Also used in forests, hot springs, boat scenes and Mizuho.
        394: WaterfallAmbience = "cue-0394";
        /// Sustained drive sound for Asgard Ranch machinery, the Toize Mine
        /// lift route and moving mechanisms at the Tower of Salvation.
        405: MachineryDrive = "cue-0405";
        414: RingSplash;
        417..=422: SilentPlaceholder*;
        439, 444, 450, 453, 454: SilentPlaceholder*;
        /// Pink flower call before the boar appears in Ymir Forest.
        456: YmirBoarCall = "cue-0456";
        /// Blue flower call before the small fish moves in Ymir Forest.
        457: YmirFishCall = "cue-0457";
        /// Follows the charging boar in Ymir Forest.
        458: YmirBoarMovement = "cue-0458";
        /// Plays with the impact sound and camera shake when the boar hits its target.
        459: YmirBoarImpact = "cue-0459";
        /// White flower call for bird transport in Ymir Forest.
        460: YmirBirdCall = "cue-0460";
        /// Random animal call during the introduction, when no target is
        /// selected, or before the fish or bird is ready.
        461: YmirDefaultAnimalCall = "cue-0461";
        467, 468: SilentPlaceholder*;
        476..=478: SilentPlaceholder*;
        480..=484: SilentPlaceholder*;
    }
}

ids! {
    /// Sound effects available for field and menu feedback in every field.
    pub enum ServiceCue: i16 {
        Navigate = EffectId::Navigate as i16,
        Confirm = EffectId::Confirm as i16,
        Cancel = EffectId::Cancel as i16,
        Error = EffectId::Error as i16,
        TreasureReward = EffectId::TreasureReward as i16,
        TreasureOpen = EffectId::TreasureChest as i16,
        TreasureBag = EffectId::TreasureBag as i16,
        Door = EffectId::Door as i16,
        RingPrepare = EffectId::RingPrepare as i16,
        RingFire = EffectId::RingFire as i16,
        RingElectric = EffectId::RingElectric as i16,
        RingElectricTethealla = EffectId::RingElectricTethealla as i16,
        RingLightning = EffectId::RingLightning as i16,
        RingIce = EffectId::RingIce as i16,
        RingShatter = EffectId::RingShatter as i16,
        RingEarthquake = EffectId::RingEarthquake as i16,
        RingDarkness = EffectId::RingDarkness as i16,
        RingSound = EffectId::RingSound as i16,
        RingBubble = EffectId::RingBubble as i16,
        RingWind = EffectId::RingWind as i16,
        RingWater = EffectId::RingWater as i16,
        RingBombPlace = EffectId::RingBombPlace as i16,
        RingBombBlast = EffectId::RingBombBlast as i16,
        RingShrink = EffectId::RingShrink as i16,
        RingMana = EffectId::RingMana as i16,
        RingRadar = EffectId::RingRadar as i16,
        RingSplash = EffectId::RingSplash as i16,
        MenuOpen = EffectId::MenuOpen as i16,
        Page = EffectId::Page as i16,
        Recovery = EffectId::Recovery as i16,
        Remedy = EffectId::Remedy as i16,
        BattleEntry = EffectId::BattleEntry as i16,
    }
}

ids! {
    /// Casino feedback uses the common menu controls and the cooked C01 sound bank.
    pub enum CasinoCue: i16 {
        Exit = -1,
        Move = ServiceCue::Navigate as i16,
        Confirm = ServiceCue::Confirm as i16,
        Cancel = ServiceCue::Cancel as i16,
        Error = ServiceCue::Error as i16,
        Bet = 0x4400,
        Collect = 0x4401,
        Shuffle = 0x4402,
        Deal = 0x4403,
        Win = 0x4404,
        Lose = 0x4406,
        Draw = 0x4408,
        PlayerBonus = 0x440a,
        DealerBonus = 0x440c,
        SlotBet = 0x440d,
        Refund = 0x440e,
        Spin = 0x440f,
        Roll = 0x4411,
        Reel = 0x4413,
        SlotWin = 0x4415,
        WinMedium = 0x4417,
        WinBig = 0x4419,
        BonusSpin = 0x441b,
        Special = 0x441d,
    }
}
