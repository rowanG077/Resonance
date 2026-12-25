//! Field-service sound cue IDs. Battle-bank-local cues are a different domain.
ids! {
    pub enum EffectId: u16 {
        SilentPlaceholder0000 = 0 => "silent-placeholder-0000",
        Navigate = 1 => "navigate",
        Confirm = 2 => "confirm",
        Cancel = 3 => "cancel",
        Error = 4 => "error",
        SilentPlaceholder0005 = 5 => "silent-placeholder-0005",
        /// Plays for both item and gald rewards, including scripted gifts.
        /// The script grants the reward separately.
        TreasureReward = 6 => "treasure-reward",
        SilentPlaceholder0008 = 8 => "silent-placeholder-0008",
        SilentPlaceholder0009 = 9 => "silent-placeholder-0009",
        SilentPlaceholder0010 = 10 => "silent-placeholder-0010",
        /// Plays when a treasure chest opens and when it closes again
        /// if the party cannot carry the reward.
        TreasureChest = 28 => "treasure-open",
        /// Plays after a treasure bag opens and when it closes again
        /// if the party cannot carry the reward.
        TreasureBag = 29 => "treasure-bag",
        Door = 30 => "door",
        RingPrepare = 31 => "ring-prepare",
        RingFire = 32 => "ring-fire",
        MenuOpen = 33 => "menu-open",
        // Plays for item and technique awards, exchanges and Lloyd's Eternal Swordsman title.
        AcquisitionFanfare = 36 => "cue-0036",
        // Cue 37 accompanies title awards, recipes and pass-code notices.
        LearningFanfare = 37 => "cue-0037",
        Page = 38 => "page",
        RingElectric = 41 => "ring-electric",
        RingLightning = 42 => "ring-lightning",
        RingIce = 43 => "ring-ice",
        SilentPlaceholder0052 = 52 => "silent-placeholder-0052",
        SilentPlaceholder0053 = 53 => "silent-placeholder-0053",
        SilentPlaceholder0067 = 67 => "silent-placeholder-0067",
        SilentPlaceholder0068 = 68 => "silent-placeholder-0068",
        SilentPlaceholder0070 = 70 => "silent-placeholder-0070",
        /// Body impacts in falls, collisions, comic reprimands and combat scenes.
        /// Movement and damage are controlled separately.
        BodyImpact = 71 => "cue-0071",
        SilentPlaceholder0074 = 74 => "silent-placeholder-0074",
        SilentPlaceholder0075 = 75 => "silent-placeholder-0075",
        SilentPlaceholder0078 = 78 => "silent-placeholder-0078",
        SilentPlaceholder0079 = 79 => "silent-placeholder-0079",
        /// Fanfare for party joins, rewards and recipe notices. Also plays
        /// when clearing plants in Gaoracchia.
        SuccessFanfare = 80 => "cue-0080",
        SilentPlaceholder0083 = 83 => "silent-placeholder-0083",
        SilentPlaceholder0086 = 86 => "silent-placeholder-0086",
        RingWind = 87 => "ring-wind",
        SilentPlaceholder0094 = 94 => "silent-placeholder-0094",
        SilentPlaceholder0098 = 98 => "silent-placeholder-0098",
        SilentPlaceholder0100 = 100 => "silent-placeholder-0100",
        SilentPlaceholder0102 = 102 => "silent-placeholder-0102",
        SilentPlaceholder0103 = 103 => "silent-placeholder-0103",
        Recovery = 104 => "recovery",
        RingBombPlace = 107 => "ring-bomb-place",
        RingWater = 110 => "ring-water",
        RingShatterVariant0118 = 118 => "ring-shatter-variant-0118",
        SilentPlaceholder0121 = 121 => "silent-placeholder-0121",
        SilentPlaceholder0125 = 125 => "silent-placeholder-0125",
        RingSound = 129 => "ring-sound",
        BattleEntry = 130 => "battle-entry",
        Remedy = 132 => "remedy",
        RecoveryVariant0145 = 145 => "recovery-variant-0145",
        SilentPlaceholder0146 = 146 => "silent-placeholder-0146",
        SilentPlaceholder0147 = 147 => "silent-placeholder-0147",
        SilentPlaceholder0148 = 148 => "silent-placeholder-0148",
        SilentPlaceholder0149 = 149 => "silent-placeholder-0149",
        SilentPlaceholder0150 = 150 => "silent-placeholder-0150",
        SilentPlaceholder0151 = 151 => "silent-placeholder-0151",
        /// Door knocks in Flanoir's visitor scenes and Heimdall's
        /// overnight conversations.
        DoorKnock = 156 => "cue-0156",
        SilentPlaceholder0159 = 159 => "silent-placeholder-0159",
        SilentPlaceholder0161 = 161 => "silent-placeholder-0161",
        SilentPlaceholder0162 = 162 => "silent-placeholder-0162",
        SilentPlaceholder0163 = 163 => "silent-placeholder-0163",
        /// Follows the small fish along its route in Ymir Forest.
        YmirFishMovement = 175 => "cue-0175",
        /// Low rumble for tremors, moving scenery, mechanisms and statues.
        /// Camera shake and controller vibration are separate effects.
        LowRumble = 181 => "cue-0181",
        RingLightningVariant0186 = 186 => "ring-lightning-variant-0186",
        /// Electrical discharge during rod activation, the shock scene
        /// and alternating flashes in the Lightning Temple.
        ElectricalDischarge = 187 => "cue-0187",
        // Machines and consoles use a variation of the radar ring sound.
        ElectronicBeep = 189 => "cue-0189",
        RingShatter = 191 => "ring-shatter",
        RingBombBlastPart1Variant0193 = 193 => "ring-bomb-blast-part-1-variant-0193",
        RingBombBlast = 194 => "ring-bomb-blast",
        /// Weapon draw or ready sound. Also plays during attacks and
        /// Vidarr's rescue scene. Equipment changes happen separately.
        WeaponReady = 195 => "cue-0195",
        /// Accompanies the earthquake and floor collapse in the Earth Temple,
        /// including Gnomelette 3's fall.
        StoneFloorCollapse = 210 => "cue-0210",
        SilentPlaceholder0225 = 225 => "silent-placeholder-0225",
        RingDarkness = 236 => "ring-darkness",
        MechanicalSlide = 239 => "cue-0239",
        /// Signal for switches, mechanisms and puzzle reactions. It also
        /// plays in cutscenes independently of puzzle progress.
        MechanismSignal = 246 => "cue-0246",
        /// Higher-pitched machinery sound used for arriving lifts, other
        /// transport and the Tower of Salvation cutscene.
        MachineryMotionVariant0248 = 248 => "cue-0248",
        /// Accompanies moving lifts, platforms, conveyors and other mechanisms.
        MachineryMotion = 251 => "cue-0251",
        /// Separately configurable variant of the machinery sound used for
        /// Altamira transport and pushing blocks in the Tethe'alla Base.
        MachineryMotionVariant0252 = 252 => "cue-0252",
        SilentPlaceholder0260 = 260 => "silent-placeholder-0260",
        RingManaVariant0262 = 262 => "ring-mana-variant-0262",
        RingRadar = 263 => "ring-radar",
        RingMana = 270 => "ring-mana",
        RingManaVariant0271 = 271 => "ring-mana-variant-0271",
        RingEarthquake = 272 => "ring-earthquake",
        RingEarthquakePart4Variant0273 = 273 => "ring-earthquake-part-4-variant-0273",
        /// Plays during magical appearances and disappearances. Scripts
        /// control visibility and movement separately.
        MagicalFade = 275 => "cue-0275",
        /// Jump and launch sound. Also plays when Colette stumbles in Ozette.
        JumpTakeoff = 282 => "cue-0282",
        /// Landing impact, also used for impacts in cutscenes.
        LandingImpact = 283 => "cue-0283",
        RingShrink = 287 => "ring-shrink",
        RingBubble = 289 => "ring-bubble",
        /// Alarm for ranch and base warnings, lock notices and gate controls
        /// at the Tower of Salvation.
        AlarmSignal = 299 => "cue-0299",
        // Played three times before Altamira's elevator departure.
        ElevatorDepartureBeep = 306 => "cue-0306",
        // Shared by ring mode changes and returns to normal.
        RingModeChange = 320 => "cue-0320",
        RingElectricTethealla = 330 => "ring-electric-tethealla",
        SilentPlaceholder0340 = 340 => "silent-placeholder-0340",
        SilentPlaceholder0341 = 341 => "silent-placeholder-0341",
        SilentPlaceholder0342 = 342 => "silent-placeholder-0342",
        SilentPlaceholder0343 = 343 => "silent-placeholder-0343",
        SilentPlaceholder0344 = 344 => "silent-placeholder-0344",
        SilentPlaceholder0348 = 348 => "silent-placeholder-0348",
        SilentPlaceholder0349 = 349 => "silent-placeholder-0349",
        SilentPlaceholder0351 = 351 => "silent-placeholder-0351",
        SilentPlaceholder0353 = 353 => "silent-placeholder-0353",
        SilentPlaceholder0356 = 356 => "silent-placeholder-0356",
        SilentPlaceholder0358 = 358 => "silent-placeholder-0358",
        SilentPlaceholder0359 = 359 => "silent-placeholder-0359",
        SilentPlaceholder0360 = 360 => "silent-placeholder-0360",
        SilentPlaceholder0361 = 361 => "silent-placeholder-0361",
        SilentPlaceholder0363 = 363 => "silent-placeholder-0363",
        SilentPlaceholder0364 = 364 => "silent-placeholder-0364",
        /// Plays with rising orbs when approaching a teleport pad, before
        /// the party uses the pad.
        TeleportPadActivation = 366 => "cue-0366",
        /// Teleport departure sound. Also plays when puzzle blocks rise
        /// and shrink away in Derris-Kharlan.
        TeleportDissolve = 367 => "cue-0367",
        RingLightningVariant0368 = 368 => "ring-lightning-variant-0368",
        SilentPlaceholder0369 = 369 => "silent-placeholder-0369",
        SilentPlaceholder0370 = 370 => "silent-placeholder-0370",
        SilentPlaceholder0371 = 371 => "silent-placeholder-0371",
        SilentPlaceholder0372 = 372 => "silent-placeholder-0372",
        /// Plays just before the smoke appears when the Wonder Chef arrives
        /// or departs. Recipe and ingredient rewards are separate.
        WonderChefPoof = 373 => "cue-0373",
        SilentPlaceholder0374 = 374 => "silent-placeholder-0374",
        SilentPlaceholder0375 = 375 => "silent-placeholder-0375",
        SilentPlaceholder0376 = 376 => "silent-placeholder-0376",
        SilentPlaceholder0377 = 377 => "silent-placeholder-0377",
        SilentPlaceholder0378 = 378 => "silent-placeholder-0378",
        SilentPlaceholder0379 = 379 => "silent-placeholder-0379",
        SilentPlaceholder0380 = 380 => "silent-placeholder-0380",
        SilentPlaceholder0381 = 381 => "silent-placeholder-0381",
        SilentPlaceholder0382 = 382 => "silent-placeholder-0382",
        /// Looping fire ambience for Balacruf torches, Thoda, Niflheim,
        /// hearths, burning Iselia and the Tower of Salvation.
        FireAmbience = 384 => "cue-0384",
        /// Surf at the shore and during the Izoold boat departure.
        /// Also used in Kuchinawa's Mizuho scene.
        SurfAmbience = 385 => "cue-0385",
        /// Flowing water beside rivers and streams. The two panned voices
        /// start at different times.
        FlowingWaterAmbience = 386 => "cue-0386",
        /// Sustained waterfall sound with vibrato at Toize and Latheon.
        /// Also used in forests, hot springs, boat scenes and Mizuho.
        WaterfallAmbience = 394 => "cue-0394",
        /// Sustained drive sound for Asgard Ranch machinery, the Toize Mine
        /// lift route and moving mechanisms at the Tower of Salvation.
        MachineryDrive = 405 => "cue-0405",
        RingSplash = 414 => "ring-splash",
        SilentPlaceholder0417 = 417 => "silent-placeholder-0417",
        SilentPlaceholder0418 = 418 => "silent-placeholder-0418",
        SilentPlaceholder0419 = 419 => "silent-placeholder-0419",
        SilentPlaceholder0420 = 420 => "silent-placeholder-0420",
        SilentPlaceholder0421 = 421 => "silent-placeholder-0421",
        SilentPlaceholder0422 = 422 => "silent-placeholder-0422",
        SilentPlaceholder0439 = 439 => "silent-placeholder-0439",
        SilentPlaceholder0444 = 444 => "silent-placeholder-0444",
        SilentPlaceholder0450 = 450 => "silent-placeholder-0450",
        SilentPlaceholder0453 = 453 => "silent-placeholder-0453",
        SilentPlaceholder0454 = 454 => "silent-placeholder-0454",
        /// Pink flower call before the boar appears in Ymir Forest.
        YmirBoarCall = 456 => "cue-0456",
        /// Blue flower call before the small fish moves in Ymir Forest.
        YmirFishCall = 457 => "cue-0457",
        /// Follows the charging boar in Ymir Forest.
        YmirBoarMovement = 458 => "cue-0458",
        /// Plays with the impact sound and camera shake when the boar hits its target.
        YmirBoarImpact = 459 => "cue-0459",
        /// White flower call for bird transport in Ymir Forest.
        YmirBirdCall = 460 => "cue-0460",
        /// Random animal call during the introduction, when no target is
        /// selected, or before the fish or bird is ready.
        YmirDefaultAnimalCall = 461 => "cue-0461",
        SilentPlaceholder0467 = 467 => "silent-placeholder-0467",
        SilentPlaceholder0468 = 468 => "silent-placeholder-0468",
        SilentPlaceholder0476 = 476 => "silent-placeholder-0476",
        SilentPlaceholder0477 = 477 => "silent-placeholder-0477",
        SilentPlaceholder0478 = 478 => "silent-placeholder-0478",
        SilentPlaceholder0480 = 480 => "silent-placeholder-0480",
        SilentPlaceholder0481 = 481 => "silent-placeholder-0481",
        SilentPlaceholder0482 = 482 => "silent-placeholder-0482",
        SilentPlaceholder0483 = 483 => "silent-placeholder-0483",
        SilentPlaceholder0484 = 484 => "silent-placeholder-0484",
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
