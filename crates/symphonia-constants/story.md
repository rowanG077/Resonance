## GlobalId (u16)

| Value | Name | Notes |
|---|---|---|
| 0 | Story |  |
| 1 | ColetteWingsRequested | Requests wings when Colette is present. The wings disappear when she leaves or the<br>request clears. The request is independent of angel progress, animation, shadow and<br>collision settings and does not guarantee immediate visibility. |
| 3 | ColetteAngelProgress | Tracks Colette's angel and crystal transformations. The Hima unicorn quest also<br>checks her progress. |
| 4 | WorldMusicBank |  |
| 5 | KatzExpeditionStatusBase | Each Katz expedition starts at 36000. Values above 1 mean the team is away, 1 means<br>it has returned and 0 means it is idle. Collecting the result or cancelling resets<br>the status to 0. |
| 30 | PalmacostaRanchAssaultRoute |  |
| 31 | PalmacostaRanchDorrRoute |  |
| 32 | FireSealProgress |  |
| 33 | WaterSealProgress |  |
| 34 | WindSealProgress |  |
| 35 | LightSealProgress |  |
| 36 | BoltzmansBookRouteA | Sophia's invitation and the search for Piccaring and the Tower of Mana key. |
| 37 | BoltzmansBookRouteB | Sophia's report of Pietro's death and the later ranch bargain. |
| 38 | AsgardRanchFirstPartRouteA | The first reaction to Luin occurs before PalmacostaFirstArrivalComplete. |
| 39 | AsgardRanchFirstPartRouteB | The first reaction to Luin occurs at or after PalmacostaFirstArrivalComplete. |
| 40 | AsgardRanch |  |
| 41 | BookOfRegeneration |  |
| 42 | CelsiusPactRoute | Tracks the gloves, the lake and the pact with Celsius. Earlier in Palmacosta this<br>counts warp-room battles. |
| 43 | GnomePactRoute | Tracks the Gnomelette prerequisites, escort and chasm attempts, Gnome's pact and the<br>later requirement to gather all five Gnomelettes. |
| 44 | ShadowPactRoute | Tracks the Blue Candle and Kate rescue prerequisite, the five fragments and the pact<br>with Shadow. Kate's rescue and individual fragments also have their own progress<br>markers. |
| 46 | LuinRebuilding |  |
| 47 | LuinDonationProgress |  |
| 48 | SeveredManaLinkCount | The link between Undine and Volt starts the count at 1. Severing the link between<br>Sylph and Gnome or between Efreet and Celsius adds one. This count determines<br>earthquake scenes and dialogue. The Linkite Tree quest also checks for a count of 3<br>and the pact with Shadow. |
| 49 | TowerOfManaLightPuzzle0X | The Tower of Mana saves four pairs of coordinates to place mirrors, aim beams and<br>check the solution. The debug menu reuses the first five values to save the return<br>location and heading. |
| 50 | TowerOfManaLightPuzzle0Y |  |
| 51 | TowerOfManaLightPuzzle1X |  |
| 52 | TowerOfManaLightPuzzle1Y |  |
| 53 | TowerOfManaLightPuzzle2X |  |
| 54 | TowerOfManaLightPuzzle2Y |  |
| 55 | TowerOfManaLightPuzzle3X |  |
| 56 | TowerOfManaLightPuzzle3Y |  |
| 57 | FlanoirCompanion | Heimdall uses the companion chosen in Flanoir. |
| 58 | KateRescueRoute | Tracks Kate's rescue through the Coliseum, prison and Ozette. Earlier gossip about<br>Seles can also set this to 2000. |
| 59 | ManaLeafHerbRoute | Tracks the Ymir fruit, entry to Heimdall and the search for the Mana Leaf Herb in<br>Latheon Gorge. Earlier in Palmacosta this selects the warp-room layout. |
| 60 | LinkiteTree |  |
| 62 | PalmacostaOrienteeringCheckpointMask | Marks each selected checkpoint to prevent repeats. The checkpoint count and current<br>checkpoint are tracked separately. |
| 63 | SideEvent | Selects side events and Coliseum modes and counts conversations and search contacts.<br>Clearing the selection leaves ongoing tasks and saved flags intact. |
| 71 | SavedCostume0 | The Altamira beach and Meltokio banquet scenes save costumes for all eight formation<br>slots. Other scenes use the first slot to save Raine's, Sheena's or Colette's<br>costume. A costume query of -1 returns the previous costume. |
| 72 | SavedCostume1 |  |
| 73 | SavedCostume2 |  |
| 74 | SavedCostume3 |  |
| 75 | SavedCostume4 |  |
| 76 | SavedCostume5 |  |
| 77 | SavedCostume6 |  |
| 78 | SavedCostume7 |  |
| 79 | SavedLloydEquippedTitle | Lloyd's title to restore after changing costumes at Altamira beach or the Meltokio<br>banquet. |
| 82 | SeaKatzHighestClearedLevel | Highest of the three Red Light/Green Light levels cleared. |
| 83 | SeaKatzBestTimeBase | Best time in ticks for each Red Light/Green Light level. A successful round replaces<br>a zero or slower time. |
| 87 | TestSkitLloydNeutralHandle | The test skit waits for Lloyd's neutral portrait to load using this handle. |
| 88 | UncleGameBestClearedStage | Clearing five stages in Triet unlocks high-speed mode, which adds five to the stage<br>count. The test skit also uses this value for a Lloyd portrait. |
| 89 | UncleGameCorrectSelections | The Uncle Game displays the total correct selections and uses it to award Midlife<br>Crisis independently of the best stage. |
| 90 | EmotionalBalloonBestRoundsBase | Highest round reached in each Emotional Balloon mode in Izoold. Subtract four from<br>the mode number to select Non-stop (4) or Endless (5). The test skit also sets the<br>first record to 1. |
| 92 | PalmacostaCafeteriaBestGaldReward | Highest Gald payout at the Palmacosta cafeteria. A zero record accepts the first<br>result. |
| 93 | PalmacostaOrienteeringBestTimeTicks | Fastest completed orienteering time in field ticks. A zero record accepts the first<br>finish. |
| 94 | CasinoChips | Altamira's cashier, prize counter and both games share the same chip balance. |
| 95 | CasinoMachine | Machines 1, 2 and 3 take stakes of 1, 10 and 100 chips respectively. |
| 178 | BattleCameraEyeX | The battle camera starts at (0, 1000, 4000) before pitch and heading are applied. |
| 179 | BattleCameraEyeY |  |
| 180 | BattleCameraEyeZ |  |

## PalmacostaGlobalId (u16)

Palmacosta's warp rooms share these values with the later Celsius and Mana Leaf Herb<br>quests.

| Value | Name | Notes |
|---|---|---|
| 42 | WarpBattleCount | Counts returns from warp-room battles regardless of the outcome. At 20 battles a<br>hint can appear if both ranch routes are still in their early stages. |
| 59 | WarpRoomState | Portals select layouts 0 through 8. Entering through a card door selects layout 7. |

## ByteOffset (u16)

Locations of signed 8-bit story values.

| Value | Name | Notes |
|---|---|---|
| 0xa4 | KatzExpeditionResultBase | Each Katz expedition has a result separate from its status. The high bit is a flag. |
| 0x150 | SavedFormation0 | The eight saved party members can be restored independently of their costumes. |
| 0x151 | SavedFormation1 |  |
| 0x152 | SavedFormation2 |  |
| 0x153 | SavedFormation3 |  |
| 0x154 | SavedFormation4 | The debug menu also saves a truncated return heading here. Travel uses the full<br>heading saved separately. |
| 0x155 | SavedFormation5 |  |
| 0x156 | SavedFormation6 |  |
| 0x157 | SavedFormation7 |  |
| 0x158 | SavedFieldLeader | Field leader saved alongside the formation. |
| 0x180 | SecondarySavedFormationBase | Hima and Meltokio use a second formation backup. Hima clears it after restoring the<br>party. |

## HalfwordOffset (u16)

Locations of signed 16-bit story values.

| Value | Name | Notes |
|---|---|---|
| 0x134 | PalmacostaOrienteeringCheckpointCount | Checkpoint selection stops once the count reaches four. |
| 0x136 | PalmacostaOrienteeringCurrentCheckpoint | Stopping at checkpoint 5 sets the current checkpoint to 14. Reaching the<br>four-checkpoint limit sets it to 15. |
| 0x146 | HeimdallCompanionActor | Heimdall uses the companion chosen in Flanoir to find the corresponding party<br>member's position. |

## KateRescueStage (u32)

Kate's rescue progresses separately from the Blue Candle prerequisite and individual<br>rescue and affinity flags.

| Value | Name | Notes |
|---|---|---|
| 0 | ExecutionReportNotHeardInput | Sebastian can report the planned execution when this value is zero. |
| 1000 | KateExecutionReportHeard | Sebastian suggests the Coliseum passage and asks the party to visit the laboratory<br>first. Meltokio's test menu can also select this stage. |
| 2000 | ColiseumRescueRegistrationInput | The laboratory conversation prepares the party to register for the rescue bout.<br>Earlier gossip about Seles and the new Chosen or the Coliseum test menu can also<br>select this stage. |
| 3000 | ColiseumRescueRegistrationAccepted | All eight entrants reach this stage after registering and before entering the<br>waiting room. |
| 4000 | ColiseumRescueBoutReady | The entrant confirms readiness before entering the arena. |
| 5000 | ColiseumRescueBoutCleared | Any result except defeat restores 10% of HP and TP and returns the entrant to the<br>waiting room's prison exit. |
| 6000 | KatePrisonEscapeComplete | Kate leaves her cell and the party regroups before returning to Zelos's house. |
| 7000 | KateOzetteEscortAgreed | Lloyd agrees to escort Kate to the ruins of Ozette, her birthplace. |
| 10000 | RetainedKate10000Preset | A Tower of Mana test preset for Kate's rescue. |
| 11000 | KateOzetteFamilyDiscussionComplete | Kate discusses the Pope and her half-elf heritage in Ozette. This also advances the<br>Shadow quest. |

## SideEventState (u32)

Side events include Coliseum options and counters for conversations and search contacts.

| Value | Name | Notes |
|---|---|---|
| 0 | Idle | No event is selected. Ongoing tasks and saved quest flags persist. |
| 2000 | MizuhoExitSceneLowerBound | The Mizuho exit scene accepts values of at least 2000, well before the duel request<br>at 20000. |
| 10100 | NoblePartyInvitationsAccepted | At Zelos's house the party accepts the invitations and saves its formation before<br>changing into formal attire. |
| 10101 | NoblePartyHallEntry | The party enters the banquet hall after the castle audience. |
| 10102 | NoblePartyConversationBase | The terrace invitation starts the count. Each conversation with a companion adds<br>one. |
| 10103 | NoblePartyOneConversation |  |
| 10104 | NoblePartyTwoConversations |  |
| 10105 | NoblePartyThreeConversations |  |
| 10106 | NoblePartyConversationTarget | Four conversations reach this value. Leaving the hall or terrace for Zelos's house<br>also sets it. |
| 20000 | KuchinawaDuelReported | The party learns of Kuchinawa's request in Mizuho. Permission to observe, the duel<br>outcome and Corrine's bell are separate. |
| 20001 | KuchinawaObserverPermissionGranted | Lloyd receives permission to observe the duel. The party must tell Orochi when<br>ready. |
| 20003 | KuchinawaDuelDeparture | Telling Orochi the party is ready starts the trip to the isle. |
| 80000 | ColiseumDispatchLowerBound | The waiting room treats any value of at least 80000 as a Coliseum visit. |
| 80101 | ColiseumSingleBeginner | Solo entry costs 5,000, 10,000 or 30,000 Gald for Beginner, Intermediate or Advanced<br>respectively. |
| 80102 | ColiseumSingleIntermediate |  |
| 80103 | ColiseumSingleAdvanced |  |
| 80111 | ColiseumTeamBeginner | Teams of three can enter Beginner for 15,000 Gald or Advanced for 40,000 Gald. |
| 80112 | ColiseumTeamAdvanced |  |
| 120200 | PreseaExsphereVoicesVisit | Presea and Tabatha visit the Toize Valley Mine. |
| 130000 | SybakLostChildSearchBase | Accepting the search in Sybak starts a contact count. Each person's information is<br>tracked separately. |
| 130001 | SybakLostChildCounterOne | One contact's first denial resets the count to one even after earlier inquiries.<br>Other contacts increment the count. |
| 130003 | SybakLostChildCounterTarget | The reunion requires a count of exactly three, the right story and party conditions,<br>and no previous reunion. |
| 140100 | PalmacostaAcademyStudySession | Genis prepares for the Palmacosta Academy exam. The selection clears after the study<br>session. |
| 140101 | PalmacostaStudyOnePreparationPoint | Each helpful answer earns one preparation point. |
| 140102 | PalmacostaStudyTwoPreparationPoints |  |
| 140103 | PalmacostaStudyThreePreparationPoints |  |
| 140200 | PalmacostaExamZeroPreparationPoints | Adding 100 carries the preparation points into the exam results. With zero points<br>Mighty beats Genis 400 to 398. One or two points give a tie at 398. With three<br>points Genis wins 400 to 398. |
| 140201 | PalmacostaExamOnePreparationPoint |  |
| 140202 | PalmacostaExamTwoPreparationPoints |  |
| 140203 | PalmacostaExamThreePreparationPoints |  |
| 160100 | KratosPalmacostaSwordLesson |  |
| 160200 | KratosAsgardSwordLesson |  |
| 160300 | KratosLuinSwordLesson |  |
| 160400 | KratosHimaFinalSwordLesson |  |
| 220100 | PreseaMascotDebut | George and Presea prepare for her mascot debut in Altamira. |
| 230000 | RegalCookingChallengeReturn | Return from Regal's cooking challenge. Separate flags record how the dish turned<br>out. |
| 240000 | ColetteMaidSubstitution | Colette fills in as a maid at the castle before returning to the entrance. |
| 240001 | ColetteMaidJobReturn |  |
| 270100 | ColetteSoloTempleExitBlockedInput | Colette says she must do her best alone and turns back inside Martel Temple. |
| 390100 | PreseaJanetRepeatVisit | Janet's repeat response before the conversation with Horace. |
| 390101 | PreseaJanetFirstVisit | Presea has spoken to Janet once. The follow-up depends on meeting Horace. |
| 390102 | PreseaJanetHoraceFollowupPending | After meeting Horace, leaving starts Janet's follow-up and marks the second visit. |
| 390103 | PreseaJanetSecondVisitReturn |  |
| 470100 | AltamiraLostDaughtersSearch | The party agrees to help a mother in Altamira find Mary, Jo, Beth and Diana. |
| 470101 | AltamiraLostDaughtersHotelReward | All four daughters have returned. The reward awaits at the hotel. |
| 520000 | TrietKratosWarDiscussion | A stay at the Triet inn leads to a discussion with Kratos about the war. |

## CelsiusPactStage (u32)

Tracks the Celsius pact separately from the gloves, Celsius Tear, frozen lake and pact<br>flags. Palmacosta uses the same counter for warp room battles.

| Value | Name | Notes |
|---|---|---|
| 100 | TempleEntryHandled | Entering the Temple of Ice advances progress from zero without dialogue. |
| 1000 | PenguinistGlovesRequirementExplained | In Flanoir, bringing one or two Penguinist Quills prompts a request for three.<br>Discussing the unfrozen lake, Celsius Tear and the gloves at the temple also<br>reaches this stage. The party may still lack the gloves. |
| 2000 | LakeFrozen | All three ways to freeze the lake reach this stage. |
| 3000 | RetainedSealTest3000 | Only available when testing the seal. |
| 40000 | InitialBattleInputLimit | The first Celsius encounter requires progress below this value. |
| 41000 | CelsiusBattleRetryAvailable | After defeat, the party revives with 10% HP and TP and can challenge Celsius again. |
| 50000 | CelsiusPactRewardsComplete | The party has received the Sapphire and summon techniques, formed the pact and<br>finished the departure conversation. |
| 51000 | ExitEarthquakeHandled | The party has discussed the earthquake on leaving the temple after the pact. The<br>return fade follows. |

## GnomePactStage (u32)

Tracks the Gnome pact separately from the individual Gnomelettes, potions, Curry, escort<br>retries and exit earthquake.

| Value | Name | Notes |
|---|---|---|
| 0 | InitialTempleEntryInput | Before entering the Temple of Earth, the Gnomelette in Toize Valley Mine responds<br>differently. |
| 100 | TempleEntryHandled | The first temple visit advances progress from zero without dialogue. |
| 1000 | MissingGnomeletteSearchRequested | The fifth Gnomelette blocks the gate until Big Brother returns and directs the party<br>to the mine. |
| 2000 | GnomeletteGatePassageGranted | The gate opens once Big Brother returns. The mine potion and his return have<br>separate flags. |
| 11000 | SpicyFoodRequested | The request comes before the checks for the Curry recipe and ingredients. The request<br>itself grants no recipe. |
| 12000 | GnomeletteCurryServed | The meal ends and the prompt disappears before the ingredients leave the inventory. |
| 22000 | GnomeletteChasmHelpAgreed | The third Gnomelette offers help at the chasm and asks the party to meet at the<br>secret passage. |
| 23000 | GnomeletteEscortReady | Big Brother introduces the shortcut. Returning to the area during the escort resets<br>progress from 23100 to this stage. |
| 23100 | GnomeletteEscortActive | The escort starts or resumes after a potion break. |
| 23200 | EscortStoppedAfterEnemyContact | After contact with an enemy, the third Gnomelette stops in distress and the party<br>can talk to him again. |
| 23300 | EscortPotionChoiceAvailable | The party can choose a Palma, Flanoir or Mizuho Potion before consuming one. |
| 23400 | EscortPotionUnavailable | The party has none of the three suitable potions. |
| 23500 | GnomeletteEscortDestinationReached | The Gnomelette reaches the final waypoint and leaves the area. |
| 23600 | JointEarthquakeAttemptFailed | The chasm remains open. The party can try the joint earthquake again or leave. |
| 24000 | ChasmPathDropped | The path drops and the party lands. The Gnomelette leaves and the earthquake retry<br>flag clears. |
| 40000 | InitialBattleInputLimit | The first Gnome encounter requires progress below this value. |
| 41000 | GnomeBattleRetryAvailable | Defeat allows another challenge and marks the arena for reloading before the field<br>view returns. |
| 50000 | GnomePactRewardsComplete | The party has formed the pact, received the Ruby and summon techniques and finished<br>the departure conversation. |
| 55000 | ExitEarthquakeHandled | The party has discussed the earthquake on leaving the temple after the pact. The<br>camera resets before the return fade. |
| 60000 | AllGnomelettesPassageOpened | Reuniting all five Gnomelettes clears the passage. |

## ShadowPactStage (u32)

Tracks the Shadow pact route separately from the pact and individual fragment flags.

| Value | Name | Notes |
|---|---|---|
| 0 | InitialTempleVisitInput | At zero, entering the temple introduces the darkness blocking the party's path. |
| 1000 | LaboratoryHelpForDarknessProposed | Sheena suggests consulting the Elemental Research Laboratory about the darkness. |
| 2000 | FirstLaboratoryVisitPlanned | In Meltokio, Lloyd proposes visiting the laboratory and Raine warns that the party<br>is wanted. |
| 3000 | LaboratoryRevisitDispatchInput | Leaving Zelos's house at this stage prompts a discussion about revisiting the<br>laboratory only at the point when Regal requests a trip to Altamira. |
| 4000 | LaboratoryRevisitPlanned | Lloyd and Sheena hope the laboratory expedition has returned. The door may still be<br>locked. |
| 10000 | BlueCandleKateRescuePlanAgreed | Laboratory staff explain the Blue Candle and Kate's execution. The party agrees to<br>rescue her through the Coliseum. |
| 20000 | KateOzetteDiscussionComplete | After the prison rescue, Kate explains her relationship to the Pope in Ozette. The<br>party discusses half-elves before returning for the candle. |
| 30000 | BlueCandleObtained | The laboratory staff thank the party and give them the Blue Candle. |
| 31000 | BlueCandleUsedAtEntrance | The candle lights the entrance. The party senses instability in the Summon Spirit's<br>mana. |
| 32000 | ShadowFragmentsExplained | The party learns that the five fragments avoid light and must return to the seal. |
| 32100 | SoloPassageEntryAgreed | The controlled character agrees to inspect the passage alone before crossing it. |
| 32200 | DarknessRingFirstTrialComplete | The first trial of the changed ring ends with Lloyd asking if anything changed. |
| 32300 | FirstLinkedBlockShiftComplete | The first linked block has reached (-400, 105, -133) and the camera has reset. |
| 32400 | SecondLinkedBlockMoveStarted | The second block sequence begins before the linked block moves toward Y = -1715. |
| 32500 | FiveShadowsGatheredOnUpperFloor | After gathering all five fragments, the party discusses taking them to the<br>bottom-level seal. |
| 33000 | FiveShadowsReadyForLowerFloor | All five fragments must be below Z = -1900 and above Y = -1100 to begin the descent. |
| 33001 | LowerFloorAlternateEntryInput | The lower floor accepts this value and 33000 when restoring the fragments. |
| 34000 | FiveShadowsReachedFinalSealLevel | Once all five fragments are below Z = -8000, the transition ends and the final seal<br>scenes begin. |
| 41000 | ShadowBattleRetryAvailable | After defeat, Shadow tells the party to leave. They revive and can try again. |
| 50000 | ShadowPactRewardsComplete | The party has formed the pact, received the Amethyst and summon techniques and<br>finished the departure conversation. |

## ManaLeafHerbStage (u32)

Tracks the Mana Leaf Herb quest through Ymir, Heimdall and Latheon independently of main<br>story progress and inventory. Palmacosta uses this counter to select warp rooms.

| Value | Name | Notes |
|---|---|---|
| 1000 | YmirApproachToHeimdallConfirmed | Raine identifies Heimdall ahead and Genis recalls his birthplace. |
| 1010 | YmirBlueObjectNoticed | The selected character notices a round blue object before picking up the seed. |
| 1100 | YmirBlueSeedObtained | The party receives the Blue Seed and discusses planting it. |
| 1101 | YmirOneSeedSpaceDialogueLowerBound | From 1101 through 1399, inspecting the flowers reveals room for one more seed. |
| 1200 | YmirBlueSeedPlanted | Blue flowers grow after the party plants the seed. |
| 1300 | YmirWhiteSeedChestRecovered | A small fish brings the chest to (-3126, -462, -64). The party must still collect<br>the White Seed. |
| 1400 | YmirWhiteSeedObtained | The chest awards the White Seed only while progress is below 1400. |
| 1401 | YmirNoSeedSpaceDialogueLowerBound | From 1401 through 2999, inspecting the flowers reveals no more room to plant. |
| 1500 | YmirWhiteSeedPlanted | White flowers grow after the party plants the seed. |
| 1600 | YmirFruitRouteReady | The fruit delivery puzzle begins here. Failed fish routes and returning to the area<br>can reset this stage without losing seed progress. |
| 1700 | YmirFruitKnockedDown | The boar knocks down the fruit, leaving it at (1042, -208, 112). |
| 1710 | YmirFirstBoarFruitShiftComplete | From 1700, the boar moves the fruit to (2027, 6, -50). |
| 1720 | YmirFishFruitTransferComplete | From 1710, the fish moves the fruit to (-818, 614, 112). |
| 1725 | YmirFruitFirstTransferRouteReady | One route from 1720 replaces the fruit with its carrier at (-2500, 541, -70). |
| 1730 | YmirSecondBoarFruitShiftComplete | The other route from 1720 has the boar move the fruit again. |
| 1800 | YmirFruitSecondTransferRouteReady | From 1730, the carrier replaces the fruit at (-2532, -53, -70). |
| 1810 | YmirFinalFishRouteStarted | The final route begins before the carrier and small fish move to (2000, -83, -70)<br>and (2080, -83, -82), respectively. |
| 1900 | YmirFruitCarriedPastBoulder | Passing the boulder from 1810 requires both hits. Failure resets progress to 1600. |
| 1910 | YmirFruitReturnRouteStarted | The carrier and fish begin their return before the party can pick up the fruit. |
| 1920 | YmirFruitPickupAvailable | From 1910, the fish leaves the fruit at (-429, 576, -70) for collection. |
| 2000 | YmirFruitObtained | The party picks up the Ymir Fruit. |
| 3000 | YmirFruitGivenToBoy | The boy accepts the fruit even if the party cannot carry the Metal Sphere reward. |
| 4000 | HeimdallHalfElvesDeniedEntry | After speaking with Kratos and the guard, Raine and Genis wait outside Heimdall<br>because of the ban on half-elves. |
| 5000 | ElfEldersStaffReceived | After discussing Colette's illness, the elder gives directions to Latheon and lends<br>his staff to show the watchman. |
| 6000 | LatheonAirFlowersExplained | The party learns how to feed the flowers that blow air. |
| 8000 | StorytellerFirstAudienceUpperBound | The first audience with the Storyteller is available from 0 through 8000 inclusive. |
| 9000 | StorytellerHerbGuidanceAgreed | The Storyteller accepts the elder's proof and agrees to guide the party to the herb. |
| 10000 | StorytellerHerbCaveDirectionsHeard | The Storyteller points to the cave ahead. |
| 11000 | LatheonWaterfallApproachAlternateInput | The cave approach and the Storyteller accept this value as well as 10000. |
| 12000 | LatheonWaterfallCaveApproachDiscussed | All three conversations about the waterfall and cave reach this stage, even when the<br>party is still looking for a way across. |
| 13000 | ManaLeafHerbObtained | Defeating the guardian yields the Mana Leaf Herb. |
| 14000 | StorytellerMithosHistoryHeard | On returning with the herb, the party hears about Mithos, his companions and the<br>divided worlds. Several side events use this threshold before Colette's cure. |
| 999999 | YmirFruitAftermathDialogueUpperBound | From 3000 through 999999, inspecting the flowers prompts a remark about the fruit<br>search. |

## ColetteAngelStage (u32)

The Fire Seal sets Colette's progress to 1. Remiel uses this for his second-seal<br>dialogue. Each seal night after the first adds 100. The first camp has a separate main<br>story milestone.

| Value | Name | Notes |
|---|---|---|
| 0 | BeforeFirstSeal |  |
| 1 | FirstSealReleased |  |
| 101 | SecondSealNightComplete | After the second seal, Colette cannot sleep. Remiel uses the resulting 101 for his<br>third-seal dialogue. |
| 201 | ThirdSealNightComplete | After the third seal, Colette cannot feel her bleeding hand. The private coffee<br>scene also sets progress to 201. The usual camp checks for 201 before marking Luin<br>as ruined. Remiel's next blessing opens the route to the Tower of Salvation. |
| 301 | FourthSealNightComplete | After the fourth seal, Colette loses her voice and Sheena explains Tethe'alla.<br>Colette loses her soul later at the Tower. |
| 300 | VoicelessEligibilityLowerBound | From 300 through SoulLost inclusive, Colette is silent when naming dogs, greeting<br>villagers and taking part in the academy and false Chosen scenes. An Undine pact<br>response requires progress below 300 even after her soul returns. |
| 1000 | SoulLost |  |
| 2000 | SoulRestored |  |
| 3000 | CrystalDiseaseRevealed |  |
| 10000 | CrystalDiseaseCured |  |
| 20000 | IseliaEntryAppealLowerBound | Lloyd and Colette's appeal on entering Iselia requires progress both below 301 and<br>at least 20000, so the scene cannot play at a single progress value. |

## FireSealStage (u32)

Tracks the Fire Seal and Efreet's trial separately from the night at camp.

| Value | Name | Notes |
|---|---|---|
| 21000 | GuardianBattleAftermath | The guardian falls before Colette's altar prayer, Remiel's blessing and the main<br>story milestone for releasing the Fire Seal. |
| 41000 | EfreetTrialIntroduced | Efreet agrees to test Sheena before the party regroups for battle. The story<br>sets the battle formation and dialogue. A failed trial leaves this stage unchanged. |
| 50000 | EfreetVictoryAftermathStarted | Victory starts this stage before the vow, Garnet, summon techniques and pact flag.<br>It lasts through the ceremony and synopsis update. |
| 51000 | ExitEarthquakeDiscussionComplete | The earthquake discussion outside the ruins reaches this stage only with two severed<br>mana links. The Gnome and Sylph pacts affect the dialogue. A separate flag tracks<br>the pending earthquake. |

## WaterSealStage (u32)

Tracks the Water Seal, the night at camp and the Undine pact.

| Value | Name | Notes |
|---|---|---|
| 0 | BeforeWashtubIntroduction | The first washtub trip introduces Raine's fear of water. Departures from 1000 onward<br>skip the introduction. |
| 1000 | FirstWashtubDepartureMarked | The party regroups before the departure flag clears and the travel scene begins. |
| 10000 | FirstThodaArrivalConversationComplete | Raine expresses relief on arrival. Sheena may also discuss Altamira. |
| 11000 | GeyserLookoutSignNoticed | After discussing the geyser, Colette recognizes a familiar sign on the lookout<br>platform. |
| 12000 | OracleStoneEntryMarked | The party identifies the oracle stone. The entrance scene varies with the Book of<br>Regeneration, statue retrieval and the presence of Sheena, Corrine and Noishe. |
| 13000 | InitialTempleEntryHandled | The first temple entry can include Kratos's warning about an assassin, Sheena asking<br>for Colette's consent to a pact, or no dialogue. |
| 20000 | GuardianBattleAftermath | The guardian falls before the defeat flag, altar prayer and Remiel's blessing.<br>Colette's angel progress determines whether this is the second, third or fourth<br>seal. |
| 21000 | SealReleaseConversationComplete | Remiel's blessing and the party discussion end before the optional first Undine<br>trial. |
| 22000 | UndineTrialFailedBeforeAngelNight | Before camp, a failed trial advances progress from 21000 to 22000 when Undine finds<br>the party unworthy. Later failures use 41000. |
| 23000 | UndinePactCompleteBeforeAngelNight | Winning from 21000 or 22000 grants the Aquamarine and water summon techniques and<br>establishes the pact before camp. |
| 30000 | AngelNightCampPending | The party discusses Colette's illness and agrees to rest before traveling to camp. |
| 31000 | PostSealAngelNightComplete | The night at camp advances Colette's angel progress and returns the party to Thoda,<br>whether or not they formed the pact. |
| 40000 | UndineRevisitEntryHandled | Returning at 31000 can prompt Sheena's pact discussion or advance silently,<br>depending on the story, party, consent and pact status. |
| 41000 | UndineTrialFailedAfterAngelNight | A failed trial from 31000 or 40000 allows another attempt after camp. |
| 50000 | UndinePactCompleteAfterAngelNight | Winning from 31000, 40000 or 41000 grants the Aquamarine and summon techniques and<br>establishes the pact after camp. |

## WindSealStage (u32)

An early visit to Balacruf adds 500 to cumulative Wind Seal progress through the Asgard<br>scenes.

| Value | Name | Notes |
|---|---|---|
| 0 | BeforeAsgardRuinHistory | At zero, discussing Balacruf adds 500. The Asgard ruin history conversation is<br>available below 1000. |
| 1000 | RuinHistoryConversationComplete | The ruin history conversation adds 1000, bringing progress to 1500 if the party<br>visited Balacruf first. |
| 2000 | RuinBombIncidentComplete | Either introduction to Harley and Linar adds 1000 after the bomb incident. The<br>follow-up requires exactly 2000 or 2500. |
| 2500 | RuinBombIncidentCompleteAfterBalacrufVisit | An earlier visit to Balacruf puts the party at 2500 for the same follow-up. |
| 3000 | BombIncidentFollowupComplete | Discussing the attempted destruction adds 1000 and starts The Sacrificial Altar<br>synopsis. Aisha explains her situation at 3000 through 3999, including 3500 after<br>visiting Balacruf. |
| 4000 | AishaSacrificeExplanationComplete | Aisha explains her sacrifice, Linar opening the seal and the Balacruf writing. This<br>adds 1000, bringing progress to 4000 or 4500. The synopsis covers 4000 through 4999. |
| 4500 | AishaSacrificeExplanationCompleteAfterBalacrufVisit | Raine can offer to dance from 4000 through 4500 inclusive. The upper endpoint<br>includes the earlier Balacruf visit. A separate flag records refused permission. |
| 5000 | RaineDancerAgreementComplete | The mayor accepts Raine's offer, adding 1000 before the ritual. Progress stays<br>between 5000 and 5999 through the guardian battle and its aftermath until the inn<br>visit. |
| 6000 | RaineResearchReturnPending | At the inn, the party heals while Raine stays to research with Linar. This adds<br>1000. From 6000 through 6999, the party can return for the deciphered map. |
| 7000 | BalacrufMapReceived | Raine rejoins the party and explains the deciphered Map of Balacruf. Receiving the<br>map adds 1000. |
| 7500 | BalacrufMapReceivedAfterEarlierVisit | Balacruf accepts both 7000 and 7500 for the altar discussion. An earlier visit<br>accounts for the extra 500. |
| 8000 | BalacrufMapSynopsisUpperBound | The Sacrificial Altar synopsis reaches status 3 when the party holds the Map of<br>Balacruf and progress is at least 7000 but below 8000. |
| 10000 | BalacrufAltarPlanAgreed | Colette plans to present the map at the altar above the central stairs. |
| 11000 | OracleStoneEntranceOpened | The map responds and Colette touches the oracle stone, opening the entrance before<br>the party goes inside. |
| 11400 | FirstInteriorConversationComplete | Lloyd is eager to explore, Kratos responds and Colette hears the wind. |
| 11500 | InitialInteriorExitMarked | Leaving the first interior area advances progress from 11400 before checking for the<br>Tower of Mana encounter with Sheena. That encounter skips the outside scene and<br>advances directly to 12000. |
| 12000 | ExteriorSheenaCutawayHandled | Outside, Noishe growls and Sheena calls Corrine. Skipping this scene also reaches<br>this stage. |
| 20000 | GuardianEntryUpperBound | The initial guardian encounter requires progress at or below 20000. |
| 21000 | SealReleaseConversationComplete | After the guardian battle, Remiel's blessing and dialogue precede the guardian<br>defeat flag. Angel progress of 1, 101 or 201 selects the second, third or fourth<br>seal, respectively. |
| 22000 | SheenaBattleConversationComplete | The Tower Key and main story affect the introduction. After battle, the party<br>discusses Sheena's other world and she escapes before the encounter flag is set. |
| 30000 | AngelNightCampPending | Colette's symptoms depend on her angel progress. The party agrees to rest before<br>leaving for camp. |
| 31000 | PostSealAngelNightComplete | The night at camp advances Colette's angel progress and returns the party to<br>Balacruf. The Sylph pact follows separately. |
| 41000 | SylphTrialFailed | After defeat, Sylph responds and the party can try again. |
| 50000 | SylphPactComplete | This stage follows the vow, Opal, wind summon techniques, pact flag and any<br>Elemental Summoner title award. Separate flags track the mana link earthquakes. |
| 60000 | ExitEarthquakeDiscussionComplete | Lloyd, Raine and Sheena discuss the earthquake outside Balacruf. The Gnome pact<br>affects the dialogue. |
| 999999 | RuinHistoryCorrectAnswerSelector | At exactly this value, Lloyd answers the ruin history question correctly and credits<br>a guide. Otherwise Genis answers. |

## LightSealStage (u32)

Tracks the Tower of Mana team split and puzzles, Light Seal guardian and night at camp.<br>The Light pact has separate progress.

| Value | Name | Notes |
|---|---|---|
| 0 | BeforeTowerIntroduction | On the first visit, the main story determines the tower introduction. Hima dialogue<br>also varies before the introduction, independently of Tower Key possession. |
| 1 | LuinLostTowerKeyHintSelector | Luin's lost Tower Key hint accepts this exact value or the Desian Orb. Book and key<br>possession and synopsis progress also affect the hint. |
| 1000 | TowerIntroductionHandled | The party discusses the locked tower and its key. They may still need to obtain the<br>key and open the door. |
| 1001 | PostIntroductionSynopsisLowerBound | With BoltzmansBookRouteA at 40000, Key to the Tower reaches synopsis status 3 from<br>1001 onward, excluding the introduction at 1000. |
| 10000 | LibraryTeamSplitPlanAgreed | The party identifies the oracle stone and three circles in the library. Some members<br>must stay behind while a team of two or three advances. |
| 11000 | SplitPartyDepartureStarted | Departure starts before the synopsis update, door opening and team movement. |
| 11500 | ExteriorSheenaCutawayPending | A cutaway to Sheena outside the tower is pending. It depends on the Balacruf<br>encounter, Sheena's presence and, on one route, team size. The party returns to the<br>same room afterward. |
| 12000 | ExteriorSheenaCutawayComplete | Sheena silently approaches the tower. The scene fades before the party returns<br>inside. The battle occurs later. |
| 12100 | Room0365LightSourceActivated | At 12000 or below, activating the light source removes the target and starts<br>the beam. Reflecting the beam activates the path separately. |
| 12200 | Room0365LightPathActivationStarted | The reflected beam starts the path sequence before the camera moves, the light<br>effects play and collision returns. |
| 12250 | Room0366MirrorPositionsInitialized | On entry at 12200 or below, the puzzle saves four pairs of mirror coordinates before<br>the teams speak. |
| 12300 | FirstRemoteTeamConversationStarted | Below 13000, the first projector conversation begins. Raine's team affects the<br>dialogue. The agreement and optional change of control follow. |
| 13000 | RemoteTeamAdvanceAgreed | The teams discuss the open door and agree to advance and regroup before the player<br>can switch teams. |
| 13050 | LibraryTeamReentryMarked | The library restores the team from 13000 through 13499. Only entry at exactly 13000<br>with a member in the first slot advances to 13050. |
| 13100 | Room0363LightSourceActivated | Below 13100, activating the light source removes the target and starts the beam. The<br>reflected path follows separately. |
| 13200 | Room0363LightPathActivationStarted | Progress must be exactly 13100 to start the path sequence. The camera movement and<br>collision changes follow. |
| 13300 | Room0366LightSourceActivated | Below 13300, activating the light source starts a countdown of 360 and removes the<br>target. Three targets still need illumination. |
| 13400 | Room0366LightPuzzleComplete | Lighting all three targets completes the puzzle after the path and platform<br>sequence, before control returns. An expired countdown affects only the sound. |
| 13500 | RegroupCallComplete | The other team reaches the inner area and asks Lloyd to regroup. The party is still<br>split. |
| 13600 | PartyReunited | The pedestal and door sequence restores the saved party. From 13600 onward, the<br>party enters together. |
| 20000 | GuardianEntryUpperBound | The guardian encounter requires progress at or below 20000 and the guardian defeat<br>flag clear. |
| 21000 | SealReleaseConversationComplete | The battle, altar prayer, Luna's request for Aska and Remiel's blessing precede the<br>guardian defeat flag. Colette's angel progress determines the dialogue. The Luna and<br>Aska pact comes later. |
| 22000 | SheenaBattleConversationComplete | After the library battle, the party discusses Sheena's other world and she escapes<br>before the encounter flag is set. The Boltzman book route affects the introduction. |
| 30000 | AngelNightCampPending | The party discusses Colette's illness and agrees to rest before leaving for camp.<br>The seal order and Sheena's presence affect the conversation. |
| 31000 | PostSealAngelNightComplete | The night at camp advances Colette's angel progress and returns the party to the<br>Tower of Mana. |
| 99999 | LibraryReunitedSetupUpperBound | From reunion through 99999 inclusive, the library restores the reunited party's<br>surroundings and locks team selection. |
| 999999 | GuardianRoomAccessUpperBound | The guardian room is accessible from reunion through 999999 inclusive, beyond the<br>library's limit of 99999. Outside this range the way is blocked. |

## BoltzmanTowerKeyStage (u32)

Sophia's invitation and the search for the Tower Key. Book ownership and Pietro's cure<br>are tracked separately.

| Value | Name | Notes |
|---|---|---|
| 0 | BeforeSophiaInvitation | Sheena and Sophia meet in Hima if the party arrives before completing its first<br>visit to Palmacosta. |
| 1000 | SophiaPrivateDiscussionInvited | Both friendship choices lead to Sophia's invitation to speak privately. |
| 2000 | SophiaInnWelcomeComplete | Sophia welcomes the party to the inn before explaining Pietro's curse. |
| 3000 | TowerSearchPlannedBeforeFirstVisit | Sophia explains Pietro's curse and directs the party to the Tower of Mana and Luin<br>if the tower is still unfamiliar. Agreeing to help is optional. |
| 10000 | TowerKeyInquiryPhase | The inquiry begins on reaching the tower, before checking the lock or the key. If<br>the party has visited the tower, Sophia's explanation leads straight here. |
| 20000 | PiccaringPilgrimageLearned | The party learns at Luin's church that Pastor Piccaring has the key and is on<br>pilgrimage. |
| 30000 | PiccaringBalacrufDestinationLearned | In Asgard the party learns that Piccaring went to Balacruf Mausoleum. |
| 40000 | TowerKeyReceivedFromPiccaring | Piccaring gives the party the Tower Key at Balacruf. The synopsis also requires<br>Light Seal progress of at least 1001. |

## PietroInfiltrationStage (u32)

Sophia's account of Pietro's fate and the bargain to enter the ranch.

| Value | Name | Notes |
|---|---|---|
| 11000 | SophiaReportedPietroDead | Sophia claims Pietro died and gives directions to his grave, where the party later<br>finds him alive. |
| 12000 | RanchInfiltrationDealAgreed | Sophia offers help infiltrating the ranch in exchange for curing Pietro. She<br>explains the blocked escape route and gives the party the Desian Orb. |

## AsgardRanchEarlyRouteStage (u32)

First Asgard ranch infiltration when the party sees Luin's ruins before completing its<br>first visit to Palmacosta.

| Value | Name | Notes |
|---|---|---|
| 1000 | LuinDestructionWitnessed | The party sees Luin in ruins. Rebuilding progress is tracked separately. |
| 2000 | LuinAftermathIntroductionComplete | The party discusses the attack with Sheena. Her decision to join is separate. |
| 11000 | DesianDisguiseAmbushPlanAgreed | The party plans to hide behind the trees, ambush the patrol and steal Desian<br>uniforms. |
| 12000 | PatrolAmbushBattleAftermath | After the patrol battle, the party discusses returning to Luin before anyone<br>notices. |
| 21000 | RaineDisguisePreparationComplete | At camp, Raine takes the one usable uniform. The others will pose as prisoners. |
| 31000 | WantedPrisonerGateBluffComplete | Disguised as a Desian, Raine gains entry by presenting Lloyd as a wanted criminal. |
| 31500 | InnerRanchArrivalCutawayComplete | A silent cutaway shows the ranch interior before the party meets Botta. |
| 32000 | VoicesBeforeBottaEncounterHeard | Colette warns the party about voices just before Botta appears. |
| 33000 | BottaKvarRoomEscapeComplete | Botta retreats at the sight of Kratos. Kvar reveals the Angelus Project and Colette<br>helps the party escape the room. |
| 34000 | ExsphereOriginsAndSheenaEscapeComplete | Kvar explains Exsphere cultivation, Anna's fate and the danger of losing a Key<br>Crest. Sheena uses her final Guardian to get everyone out, even if she hasn't<br>joined. |
| 35000 | ReturnToLuinAfterEscapeAgreed | The party thanks Sheena and agrees to return to Luin. |
| 40000 | KratosPrivateExsphereDiscussionComplete | Rejecting the use of Exspheres leads to a private talk with Kratos about ending the<br>cycle. Agreeing lets the party return to Luin at 35000. |
| 41000 | PostEscapeNpcDialogueBoundary | Dialogue changes at 41000 in Luin, Hima and the House of Salvation. This route<br>normally skips from 35000 or 40000 to 50000. |
| 50000 | LuinEscapeAftermathComplete | On return at 35000 or 40000, the party discusses Exspheres and Sheena may join. The<br>later decision to visit Hima leaves this stage unchanged. |

## AsgardRanchLaterRouteStage (u32)

First Asgard ranch infiltration when the party sees Luin's ruins after completing its<br>first visit to Palmacosta.

| Value | Name | Notes |
|---|---|---|
| 1000 | LuinDestructionWitnessed | The party sees Luin in ruins. Rebuilding progress is tracked separately. |
| 2000 | LuinAftermathIntroductionComplete | The party discusses the attack with Sheena. Her decision to join is separate. |
| 11000 | DesianDisguiseAmbushPlanAgreed | The party plans to hide behind the trees, ambush the patrol and steal Desian<br>uniforms. |
| 12000 | PatrolAmbushBattleAftermath | After the patrol battle, the party discusses returning to Luin before anyone<br>notices. |
| 21000 | RaineDisguisePreparationComplete | At camp, Raine takes the one usable uniform. The others will pose as prisoners. |
| 31000 | WantedPrisonerGateBluffComplete | Disguised as a Desian, Raine gains entry by presenting Lloyd as a wanted criminal. |
| 31500 | InnerRanchArrivalCutawayComplete | A silent cutaway shows the ranch interior before the party meets Botta. |
| 32000 | VoicesBeforeBottaEncounterHeard | Colette warns the party about voices just before Botta appears. |
| 33000 | BottaKvarRoomEscapeComplete | Botta retreats at the sight of Kratos. Kvar reveals the Angelus Project and Colette<br>helps the party escape the room. |
| 34000 | ExsphereOriginsAndSheenaEscapeComplete | Kvar explains Exsphere cultivation, Anna's fate and the danger of losing a Key<br>Crest. Sheena uses her final Guardian to get everyone out, even if she hasn't<br>joined. |
| 35000 | ReturnToLuinAfterEscapeAgreed | The party thanks Sheena and agrees to return to Luin. |
| 40000 | KratosPrivateExsphereDiscussionComplete | Rejecting the use of Exspheres leads to a private talk with Kratos about ending the<br>cycle. Agreeing lets the party return to Luin at 35000. |
| 41000 | LuinEscapeAftermathComplete | On return at 35000 or 40000, the party discusses Exspheres and Sheena may join. The<br>early route reaches 50000 at this point. |
| 50000 | HimaPietroVisitAgreed | On leaving Luin the party discusses tighter ranch security. Sheena identifies Pietro<br>in Hima and the party agrees to visit him. |

## PalmacostaRanchAssaultStage (u32)

Palmacosta crisis when the party attacks the ranch first.

| Value | Name | Notes |
|---|---|---|
| 1000 | AssaultChosen | The party chooses to attack despite Neil's warning about a trap. |
| 1100 | NeilAssaultEscortAgreed | Neil asks to accompany the assault. Lloyd agrees and the party discusses<br>preparations before entering. |
| 1200 | RanchEntranceOpened | Opening either entrance door advances the assault. |
| 2000 | NeilCaptiveRescuePlanAgreed | Neil and the army will free the captives while the party rescues Chocolat. Any Blue<br>Card award comes first. |
| 3000 | ChocolatRescuedAndGuiding | After the battle, Chocolat thanks the party and offers to guide them to the control<br>room. |
| 4000 | ControlRoomAmbushStarted | The ambush begins before Magnius reveals the guards surrounding the party. |
| 4100 | CaptiveTrapProjectionSeen | The projector shows Neil and the captives trapped. Chocolat's abduction follows. |
| 5000 | ChocolatAbductionGuardBattleAftermath | The party fights the guards after Magnius takes Chocolat. The Pass award here<br>depends on the Dorr route. |
| 6000 | MagniusConfrontationStarted | The confrontation begins before Magnius challenges the party to battle. |
| 6100 | MagniusBattleAftermath | Magnius has lost the battle. The cutaway showing Chocolat's removal follows. |
| 6200 | ChocolatRemovalCutawayComplete | The cutaway ends after the guards escort Chocolat away. |
| 7000 | SelfDestructEscapeActive | The escape route opens and the ten-minute countdown starts. This stage follows<br>Rodyle's scene with Magnius. |
| 8000 | NeilCaptiveEvacuationConfirmed | Neil confirms that all captives have reached Palmacosta. The party warns him about<br>the explosion. |
| 9000 | NeilDorrVisitJoinAgreed | After escaping, Neil agrees to contact Dirk about Exsphere removal and asks to join<br>the party to confront Dorr. |
| 10000 | DorrVisitAfterRanchReady | The journey to Dorr begins immediately after Neil's request. The world map now shows<br>the destroyed ranch. |
| 14000 | DorrKiliaConfrontationComplete | Dorr explains Clara's fate and the party battles Kilia and receives the Pass.<br>Helping Clara remains optional. |
| 15000 | CrisisAftermathComplete | Neil discusses reorganizing the government and the party vows to find Chocolat<br>before saying farewell. |

## PalmacostaRanchDorrStage (u32)

Palmacosta crisis when the party investigates Dorr first.

| Value | Name | Notes |
|---|---|---|
| 1000 | DorrInvestigationChosen | The party returns to Palmacosta to investigate Dorr while Neil watches the ranch. |
| 4000 | NeilWaitBeforeCardKeyUpperBound | From 1000 through 4000, Neil promises to wait for the party. At 5000 he discusses<br>the Card Key. |
| 5000 | DorrConfrontationCardKeyReceived | After the Kilia battle, Dorr supplies the Card Key and passcode 3341. The party<br>resolves to rescue Chocolat. Helping Clara remains optional. |
| 6000 | NeilCardKeyInfiltrationAgreed | Neil agrees to honor Dorr's last wish and Raine suggests using the Card Key. |
| 7000 | NeilCaptiveRescuePlanAgreed | Neil and the army will free the captives while the party rescues Chocolat. Any Blue<br>Card award comes first. |
| 8000 | ChocolatRescuedAndGuiding | After the battle, Chocolat thanks the party and offers to guide them to the control<br>room. |
| 9000 | ControlRoomAmbushStarted | The ambush begins before Magnius reveals the guards surrounding the party. |
| 9100 | CaptiveTrapProjectionSeen | The projector shows Neil and the captives trapped. Chocolat's abduction follows. |
| 10000 | ChocolatAbductionGuardBattleAftermath | The party fights the guards after Magnius takes Chocolat. Reaching the battle at<br>9100 enables the Pass award. |
| 11000 | MagniusConfrontationStarted | The confrontation begins before Magnius challenges the party to battle. |
| 11100 | MagniusBattleAftermath | Magnius has lost the battle. The cutaway showing Chocolat's removal follows. |
| 11200 | ChocolatRemovalCutawayComplete | The cutaway ends after the guards escort Chocolat away. |
| 12000 | SelfDestructEscapeActive | The escape route opens and the ten-minute countdown starts. This stage follows<br>Rodyle's scene with Magnius. |
| 13000 | NeilCaptiveEvacuationConfirmed | Neil confirms that all captives have reached Palmacosta. The party warns him about<br>the explosion. |
| 14000 | RanchEscapeAftermathMarked | After escaping, Neil hears the request for Dirk's help with Exsphere removal and<br>promises to welcome the party in Palmacosta. |
| 15000 | CrisisAftermathComplete | The crisis ends immediately after Neil's promise because the party already<br>confronted Dorr. |

## AsgardRanchStage (u32)

Second Asgard ranch infiltration using the Desian Orb.

| Value | Name | Notes |
|---|---|---|
| 0 | BeforeOrbEntry | The party has yet to enter the ranch with the orb. |
| 1000 | OrbEntryMarked | Entry begins with or without the discussion of Pietro's mechanism and the Desian<br>Orb. |
| 2000 | RanchMapBriefingStarted | After the guard battle, the party studies the ranch map, guards and conveyors before<br>choosing teams. |
| 3000 | TeamsAssigned | Both teams have been chosen and the optional refresher is over. |
| 3010 | MonsterProductionShutdownRequested | Choosing shutdown advances the quest before the announcement about the system that<br>turns captives into monsters. |
| 3020 | ConveyorTargetsCleared | All six long-range fire targets are clear. The two guard switches are tracked<br>separately. |
| 3100 | SupportTeamArrivalPending | Control switches to the support team before their arrival scene. |
| 3110 | SupportTeamActivated | The support team agrees to get started before encountering the guards. |
| 3200 | SupportTeamGuardBattleAftermath | Either support team guard encounter leads here. |
| 4000 | CaptiveEvacuationStarted | After the battle, the support leader tells the captives to follow. Asking about<br>Chocolat and Iselia depends on the Dorr route. |
| 4100 | TransporterGuardSystemDenied | The guard system blocks the transporter after evacuation begins. |
| 4200 | TransporterReturnPending | The party returns to the transporter after being denied access or switching back to<br>the attack team. |
| 5000 | KvarTransporterActivated | Lloyd notices the transporter move and calls out to Kvar before the confrontation. |
| 6000 | AsgardRestDepartureAgreed | The party chooses Asgard over ruined Luin so Colette can rest. The ranch is now<br>blocked. |
| 11000 | ColetteHumanityDiscussionComplete | At the inn the party discusses Colette's lost sensations and resolve to regenerate<br>the world. The Unicorn Horn may come up. Sophia's invitation clears. |
| 999999 | ClearedConveyorSceneryUpperBound | The cleared conveyor scenery applies from 3020 through this value. |

## BookOfRegenerationStage (u32)

The Palma Potion dispute and the search for the Book of Regeneration.

| Value | Name | Notes |
|---|---|---|
| 0 | PrePursuitDialogueLowerBound | From 0 through 9999, Koton discusses the passage fee and reacts to the party<br>touching his collection. |
| 1000 | PalmaPotionReplacementAgreed | Colette agrees to replace the imposters' potion in Palmacosta. |
| 2000 | CacaoShopDesianThreatSeen | Desians threaten Chocolat and Cacao over gel prices during the potion dispute. |
| 3000 | PalmaPotionDelivered | After delivery, information about Dorr and the pastor can lead directly to the<br>pursuit plan. |
| 10000 | HakonesiaImposterPursuitAgreed | The party identifies the false Chosen and agrees to pursue them to Hakonesia Peak<br>for the book. |
| 10001 | StatueDemandReminderLowerBound | Koton repeats his demand for money and the Spiritua Statue from 10001 through 39999.<br>At 10000 he gives a different response. |
| 20000 | KotonStatueExchangeRequested | Koton says he bought the book from the Chosen and wants the House of Salvation's<br>Spiritua Statue before he will show it. |
| 30000 | ThodaStatueRecoveryPlanAgreed | The displayed statue is a fake. The party plans to freeze Thoda's geyser to recover<br>the real one, even if Genis still lacks Icicle. |
| 40000 | ThodaStatueRetrievalPhase | This phase starts after Genis mentions Icicle, before the timed retrieval, and lasts<br>until the exchange with Koton. |
| 50000 | BookConsulted | Before the Rheaird departure, Koton accepts the statue and lets Colette or Raine<br>read the seal passages. He keeps the book. |
| 50001 | ConsultationSynopsisUpperBound | The book and statue synopsis entries update from 10000 up to but excluding 50001,<br>including the consultation at 50000. |

## LinkiteTreeStage (u32)

The search for Aska and the revival of the Linkite Tree.

| Value | Name | Notes |
|---|---|---|
| 0 | BeforeCaravanProgress | At the Tower of Mana, the party recalls that Nova was absent when they met his<br>family. A separate reminder tracks the search for Nova. |
| 500 | EarlyHospitalityReceived | Nova's family offers hospitality before departure for the first seal. The tower<br>discussion now identifies Nova as a zoologist. |
| 10000 | FamilyInquiryStarted | After Ossa, Nova describes the glowing bird and asks Lloyd to question his family.<br>Each first interview adds to the total. |
| 11000 | SarahClueCollected | Sarah says the bird must live somewhere inaccessible on foot. Her clue adds 1000. |
| 13000 | MayNutReceived | May gives the party a Linkite Nut and describes its sound. Her interview adds 3000. |
| 14000 | SarahClueAndMayNutCollected | Sarah and May have both answered, adding 4000 to the starting total. |
| 16000 | AlduinClueCollected | Alduin recalls the wind on Ossa peak, the melody of the nuts and the vanished tree.<br>His clue adds 6000. |
| 17000 | SarahAndAlduinCluesCollected | Sarah and Alduin have both answered. May's nut is still missing. |
| 19000 | AlduinClueAndMayNutCollected | Alduin and May have both answered. Sarah's clue is still missing. |
| 20000 | FamilyCluesCollected | All three interviews bring the total to exactly 20000 and trigger the summary. |
| 22000 | InitialAskaRequirementsRecorded | Without the Wing Pack, Raine summarizes the inaccessible tree, melody, wind and<br>revival problem. Obtaining Rheairds alone leaves this stage unchanged. |
| 22500 | DeadTreeReconfirmationRequested | After finding the dead tree, Raine and Lloyd decide to check their information with<br>Nova. |
| 25000 | RevivalPlanRecorded | The party discusses using the nut, an Exsphere, the Unicorn Horn and summon spirits.<br>They may still lack the tree's location, the shard or Sylph's pact. |
| 30000 | FluteConstructionPlanAgreed | After discussing Mithos's flute in Palmacosta, Lloyd proposes making a similar flute<br>with Presea's help. The party may still lack revival supplies. |
| 40000 | LinkiteOcarinaReceived | The party receives the Linkite Ocarina after reviving the tree. The world map now<br>shows the restored tree. The Light pact is separate. |

## LuinRebuildingStage (u32)

Luin's rebuilding stages. Credited Gald accumulates separately. Leaving town applies one<br>pending funding goal at a time.

| Value | Name | Notes |
|---|---|---|
| 0 | Undamaged | The world map shows undamaged Luin below 1000. |
| 1000 | Ruined | Luin falls into ruin when Colette's angel progress reaches 201. The ruins remain<br>through stage 3000. |
| 1500 | PietroRebuildingPledgeHeard | After recovering in Hima, Pietro vows to rebuild Luin. The party can now find him in<br>Luin. |
| 1600 | ReconstructionFundActive | Pietro starts explaining the fund before asking for the first donation. |
| 2000 | FundingGoal5000Applied | The fund has reached 5,000 Gald. The next goal is 17,000. |
| 3000 | FundingGoal17000Applied | The next goal is 38,500 Gald, which starts visible reconstruction. |
| 10000 | EarlyReconstructionStarted | At 38,500 Gald, early reconstruction begins. The next goal is 53,500. Pietro<br>describes gradual progress through stage 99999. |
| 11000 | FundingGoal53500Applied | At 53,500 Gald, the town remains in early reconstruction. The next goal is 73,500. |
| 12000 | FundingGoal73500Applied | The fund has reached 73,500 Gald. The next goal is 98,500. |
| 13000 | FundingGoal98500Applied | The fund has reached 98,500 Gald. Work can begin throughout the city at 133,500. |
| 40000 | WorldModelRestoredBoundary | The world map switches from rebuilding to restored Luin at this threshold between<br>funding stages. |
| 100000 | AllDistrictsRebuilding | At 133,500 Gald, Pietro announces work in all districts. Further progress requires<br>the debrief after returning through the Sylvarant Gate. |
| 200000 | BasicFunctionsRestored | The 173,500 Gald goal requires the Sylvarant Gate debrief. Basic services resume. |
| 300000 | CityFunctionsNearlyRestored | At 218,500 Gald, Pietro reports that city services are nearly back to normal. |
| 400000 | CityRebuilt | At 268,500 Gald, Pietro announces that Luin has been rebuilt. He explains expansion<br>separately. |
| 500000 | ExpansionInProgress | At 343,500 Gald, expansion is underway. The next goal is 443,500. |
| 600000 | ExpandedCityStatuePhase | At 443,500 Gald, the city is ready for statues. Totals of 448,500, 453,500 and<br>458,500 add Sheena, Lloyd and Raine respectively without advancing this stage.<br>Pietro gives his final thanks once Raine's statue is in place. |
| 699999 | ExpandedLayoutTransferUpperBound | The expanded layouts apply from 500000 through 699999. |

## StoryFlagBase (u16)

Starting flags for groups of related story events.

| Value | Name | Notes |
|---|---|---|
| 150 | WorldResetSceneBank150 | Entering the world clears this group of temporary flags shared by unrelated scenes. |
| 623 | TempleOfDarknessGatheredShadows | Tracks the five shadows gathered in the Temple of Darkness. |
| 900 | LongRangeSylvarantBank | The mapping service unlocks all eleven Sylvarant map flags. Travel destinations are<br>tracked separately. |
| 911 | LongRangeTetheallaBank | The mapping service unlocks the first ten Tethe'alla map flags, leaving the last two<br>unchanged. |
| 1214 | DogNamingBank | Naming all thirty dogs earns Colette the Dog Lover title if she doesn't already have<br>it. |
| 1700 | WorldResetSceneBank1700 |  |
| 1800 | WorldResetSceneBank1800 |  |

## StoryStage (u32)

| Value | Name | Notes |
|---|---|---|
| 0 | NewGameStart | After the GRADE Shop, the story resets just before entering Iselia. This leaves other<br>flags and globals unchanged. |
| 1 | GameClearData | The completion notice appears before the save menu opens. Loading clear data leads to<br>the GRADE Shop and new game setup. |
| 1000 | DayOfProphecyClassInterrupted | The oracle's light interrupts Raine's Day of Prophecy lesson. She leaves to check the<br>chapel and tells the pupils to stay in class. |
| 2000 | ColetteFirstTempleEscortStarted | After the dying pastor warns of the temple attack, either reply sends Lloyd and Genis<br>with Colette. They join the party and learn about skits before leaving class. |
| 2500 | FrankTempleAttackWarningHeard | Frank says the Desians passed through Iselia on their way to the temple, where Phaidra<br>is preparing the ritual. He agrees that Lloyd and Genis may go with Colette. |
| 3000 | IseliaFirstCombatTutorialsComplete | The two outdoor combat tutorials cover Lloyd's Exsphere, magical and physical enemies,<br>and target selection. The party receives the Training Manual later. |
| 101000 | MartelTempleApproachComplete | The party reaches Martel Temple amid the light and commotion, before confronting Botta. |
| 103000 | KratosHiredForOracleTrial | After Botta retreats, Phaidra hires Kratos to guard Colette during the oracle trial.<br>Either reply lets Lloyd and Genis accompany them. |
| 104000 | TrainingManualReceived | Kratos criticizes Lloyd's self-taught swordplay. The party learns the basic topics and<br>receives the Training Manual before facing the golem. |
| 105000 | MartelTempleGolemPuzzleStarted | The first golem battle and the explanation of falling blocks introduce the puzzle. A<br>golem need not be present at this stage. |
| 106000 | MartelTempleRequiredFloorBlocksPlaced | Both required blocks must be in place to advance from the start of the puzzle. They stay<br>in place on later visits. The other three floor blocks are independent. |
| 107000 | SorcerersRingReceived | Both sealed-door conversations introduce the Church's Sorcerer's Ring. The party<br>receives the ring and sees the X Button instructions. |
| 108000 | MartelTempleFirstRingDoorOpened | The two halves of the door slide apart and the barrier disappears. Lloyd wonders if that<br>is all the ring does. |
| 109000 | ColetteOracleReceived | Remiel names Colette the seventh Chosen, grants her the Cruxis Crystal, reveals the<br>Tower of Salvation and directs her south to the Fire Seal. |
| 110000 | ColetteTempleDepartureComplete | As Colette leaves the altar with Kratos, she invites Lloyd and Genis to her house. The<br>boys discuss her claim that her father is an angel. |
| 111000 | RaineTempleReprimandComplete | Raine scolds the boys for leaving class and sends them home. She has permission to stay<br>and study the temple. |
| 112000 | RaineTempleLaughHeard | As they leave, Lloyd asks about Raine's laugh. Genis says he is better off not knowing. |
| 201000 | IseliaJourneyEscortCouncilComplete | At Colette's house, the mayor approves Kratos and Raine as her escorts. Phaidra gives<br>the party the Collector's Book and the boys must stay home. |
| 202000 | ColetteBirthdayNecklacePromised | Genis gives Colette birthday cookies and Lloyd promises to finish her necklace by<br>tomorrow. Genis asks Lloyd to visit a friend on their way home. |
| 202500 | IseliaRanchWarningHeard | Lloyd retrieves Noishe. The gatekeeper relays the mayor's warning to avoid the human<br>ranch, and the boys deny going there. |
| 301000 | NoisheFledIseliaForest | Noishe flees the monsters in Iselia Forest. This also marks the forest as visited. |
| 301500 | GenisRanchVisitAgreed | Genis wants to tell his friend at the ranch about the oracle. Lloyd agrees to go despite<br>the treaty. |
| 302000 | FirstIseliaRanchArrivalComplete | The boys arrive at Iselia Human Ranch for the first time, before they meet Marble. |
| 303000 | MarbleTakenAwayByDesians | After the discussion about Marble's Key Crest, guards take her away for punishment.<br>Lloyd suggests finding higher ground. |
| 304000 | IseliaRanchClimbTutorialShown | Lloyd spots a way up and the Action Button instructions appear. The rescue begins at<br>this stage, with Genis attacking from above and Lloyd acting as a decoy. |
| 305000 | MarbleRescueGuardBattleComplete | Lloyd's battle with the guards has ended. The escape sequence still has to finish. |
| 306000 | MarbleRescueForestAftermathPending | The boys escape from the ranch. Returning to Iselia Forest starts the scene where Genis<br>apologizes. |
| 307000 | GenisSentHomeAfterMarbleRescue | Lloyd reassures Genis about being seen at the ranch, asks him to do his homework and<br>sends him back to the village. |
| 307500 | LloydGateSurveillanceInvestigationOrdered | The Desians order a review of the gate surveillance to find out how a human could make<br>that jump. |
| 308000 | GenisEquipmentReturnedAfterRanchVisit | Back in the forest after the surveillance scene, Lloyd receives Genis's equipment. |
| 501000 | AnnaGraveGreetingComplete | Lloyd greets his mother at her grave outside Dirk's house. Control returns before the<br>argument with Dirk. |
| 502000 | DirkExsphereKeepsakeExplanationHeard | Lloyd asks Dirk for a Key Crest for Marble and admits visiting the ranch. Dirk explains<br>that Lloyd's Exsphere belonged to his murdered mother. |
| 503000 | ColetteBirthdayTerraceTalkPending | Colette invites Lloyd onto the terrace. Accepting starts the conversation immediately.<br>Asking for a moment leaves her waiting on the bench. |
| 504000 | ColetteBirthdayTerraceTalkComplete | On the terrace, Colette talks about her birthday, her angel father and her plans to<br>leave at noon. Lloyd decides to finish her present. |
| 505000 | ColetteBirthdayNecklaceFinished | Lloyd finishes the necklace in the morning and decides to speak to Dirk. |
| 506000 | DirkKeyCrestAndTravelSuppliesReceived | Dirk gives Lloyd the Key Crest, two Apple Gels, a Life Bottle, 500 Gald and the<br>Sylvarant Map. Genis reports that Colette has already left and they head to the village. |
| 801000 | PhaidraDepartureSummonsHeard | At Iselia's gate, Lloyd learns that Phaidra wants to see him. |
| 802000 | ColetteFarewellLetterRead | Frank delivers Colette's letter explaining her early departure. A rumble interrupts him<br>as he begins to explain the Chosen's journey. |
| 803000 | IseliaDesianRaidPanComplete | Lloyd and Genis watch in shock as the camera pans over the Desian raid, just before<br>Forcystus appears. |
| 804000 | ForcystusIseliaEntranceComplete | Forcystus and his escort advance through the burning village. The camera returns to the<br>boys before exploration resumes. |
| 901000 | BurningIseliaExplorationActive | The player can explore burning Iselia. Approaching Forcystus leads to the confrontation<br>with Marble. |
| 902000 | IseliaBanishmentDeclared | After the confrontation, the mayor banishes Lloyd and Genis. Phaidra asks them to<br>protect Colette and Genis accepts Marble's Exsphere before they depart. |
| 903000 | IseliaExile |  |
| 1000000 | FirstCampComplete |  |
| 1001000 | TrietWantedPostersSeen |  |
| 1001500 | TrietWantedPosterExamined | Examining Lloyd's wanted poster adds 500 to the story stage and marks the poster as<br>examined. Discussing the crater only sets its own flag. Both conversations use the stage<br>at the start of the interaction, with this value as the inclusive upper bound for<br>dialogue and the exact stage for the ellipsis response. |
| 1002000 | TrietWantedCaptureTrigger | At this exact stage the guards recognize Lloyd and the fight leading to his capture<br>begins. Triet's exit reminders stop here. |
| 1003000 | LloydCapturedInTriet | After the fight, Lloyd makes a complacent remark and is seized. Genis begs the guards to<br>spare him. |
| 1101000 | SylvarantBaseLloydImprisoned | Genis tricks the guards into releasing him and meets Noishe. Lloyd remains in his cell.<br>Recapture also returns Lloyd to this stage and closes the cell. |
| 1102000 | SylvarantBaseCellEscapePlanReady | Lloyd wakes in the cell, hears the execution threat and finds his equipment missing. He<br>decides to hit the guard with the Sorcerer's Ring. |
| 1103000 | SylvarantBaseCellGuardDrivenOff | The injured guard flees before the cell door opens. The door counts as open only after<br>its 100-tick animation finishes. |
| 1104000 | SylvarantBaseLloydEquipmentRecovered | Lloyd recovers his gear before fighting the prison guards. |
| 1105000 | SylvarantBaseFirstEscapeBattleComplete | A guard raises the alarm and Lloyd finishes the first battle of the escape. |
| 1105100 | SylvarantBaseOrbMechanismDemonstrated | While hiding, Lloyd watches the guards use electricity and the floor panels to open the<br>door. He has yet to use the passage himself. |
| 1105200 | SylvarantBaseFirstOrbPassageTraversed | Crossing the enabled passage in either direction, including back toward the cells,<br>clears the temporary passage flag. |
| 1105300 | SylvarantBaseRotatingDoorRoomEntered | Lloyd enters the rotating-door room just before remarking that these doors are locked<br>too. |
| 1105400 | SylvarantBaseFirstDoorRotationComplete | The first rotation finishes just before Lloyd comments on the spinning center and the<br>lit button. |
| 1105500 | SylvarantBaseRotationAngleHintStarted | On a later rotation, Lloyd suggests that the angle marked on the floor determines how<br>far the center turns. This hint cannot begin during the first rotation. |
| 1106000 | SylvarantBase0274SouthExitThreshold | The blocker disappears and the southern exits open at this stage or later. |
| 1107000 | SylvarantBaseGuardsSpotLloyd | A guard spots Lloyd just before the confrontation with Yuan and Botta. |
| 1108000 | SylvarantBaseBottaBattleComplete | Lloyd meets Yuan and reunites with the Chosen's group. After the battle, Botta flees and<br>Raine opens an escape route. |
| 1109000 | ReturningToTrietAfterBaseEscape | Outside the base, the party reunites with Noishe, notices the Exsphere on the recovered<br>weapon and agrees to discuss it in Triet. |
| 1201000 | TrietExitInputReleaseMarker | Leaving Triet at this exact stage restores player control. This is also the upper bound<br>for the second skit. |
| 1202000 | TrietPostEscapeInnRestRequested | Genis asks to rest and Lloyd suggests talking at the inn. |
| 1203000 | RaineKeyCrestRepairAgreed | Raine finds a worn Key Crest among her research materials. Lloyd agrees to repair it<br>before starting work. |
| 1204000 | RaineKeyCrestDelivered | Lloyd delivers the repaired Key Crest and Raine accepts the Exsphere. |
| 1205000 | RaineTrietNightFarewellComplete | As Lloyd and Raine say good night at the door, Raine expresses her delight at receiving<br>the Exsphere. |
| 1206000 | TrietKratosNightDepartureChoiceResolved | Lloyd can follow Kratos outside or leave him alone. Both choices reach this stage, but<br>only the latter immediately marks Kratos's departure as seen. |
| 1207000 | TrietFirstInnMorning | Morning arrives whether Lloyd heard Kratos's sword advice or went to sleep. |
| 1208000 | TrietFirstSealDepartureReady | The party receives the Monster List and agrees to visit the Fire Seal southwest of<br>Triet. One version of the departure also shows Raine joining and records that she<br>received the Exsphere. |
| 1301000 | GuardTechniqueTutorialComplete |  |
| 1302000 | TrietRuinsEntranceOpened | Raine identifies the oracle stone and Colette retracts the entrance slab. The party is<br>ready to enter after the Archaeological Mania title award. |
| 1302100 | TrietRuinsTorchIntroductionStarted | Each of the three torch approaches can start the conversation. This stage prevents it<br>from repeating while Raine suggests lighting a torch. |
| 1302200 | TrietRuinsFireSwitchUseMarked | This stage can mark an interaction with one of five fire switches before the game<br>checks whether that switch is active. The number of lit torches remains independent. |
| 1303000 | FireSealReleased | The party defeats the Fire Seal guardian. Remiel grants Colette her first angel power<br>and directs her east to the next seal. The Efreet pact comes later. |
| 1304000 | FirstAngelNightCampPending | Colette falls ill after receiving her wings. Kratos recommends rest and Lloyd suggests<br>camping. |
| 1305000 | FirstAngelNightCampDepartureReady | Colette takes a walk, Lloyd and Genis talk, and Colette coughs in private. The party<br>regroups and heals before returning to the world map. Later camp nights add 100 to<br>Colette's separate angel progress. |
| 1402000 | OssaAssassinFirstEncounterComplete | The assassin challenges the Chosen at Ossa and falls through a hidden maintenance<br>passage. The party discusses helping her. Their first encounter ends without a fight. |
| 1402500 | OssaAssassinBattleComplete | The assassin catches up and threatens to return after the battle. The party resumes its<br>search for a ship before the Unison Attack tutorial. |
| 1403000 | UnisonAttackTutorialComplete |  |
| 1501000 | IzooldFirstArrivalMarked | After the Unison Attack tutorial, the party arrives in Izoold seeking a ship. |
| 1502000 | AifreadDepartureRumorHeard | A traveler explains that passenger ships have stopped running. Aifread gave the traveler<br>a ride and has since returned to his hometown. |
| 1503000 | LylaToldAifreadReturnedHome | Genis and Lloyd tell Lyla that Aifread went home. She sees her chance to reach him. |
| 1504000 | MaxSeaPassageSecured | Accepting Lyla's request gives the party her letter. If they decline, Raine and Kratos<br>pressure Max into taking them anyway. Either way, Max agrees to provide passage. |
| 1505000 | IzooldSeaVoyageStarted | Max agrees to set sail. Genis is excited about the small boat as the party sets out for<br>Palmacosta. |
| 1601000 | PalmacostaFirstArrivalComplete | Max drops off the party in Palmacosta and plans to seek a warship escort. Lloyd thanks<br>him and the party sets out to find the next seal. A scene at Dirk's house shares this<br>value. |
| 1602000 | PalmaPotionReplacementAgreed | Colette bumps into the potion carriers and agrees to replace the potion. The Book of<br>Regeneration quest advances to 1000. A separate Key Crest repair scene at Dirk's house<br>shares this story stage. |
| 1604000 | PalmaPotionDelivered | The party hands over the Palma Potion. The carriers plan to sell Dorr's treasure to a<br>collector in Hakonesia. The Book of Regeneration quest then advances to 3000. |
| 1701000 | MagniusPalmacostaApproachWarningHeard | A traveler warns that Magnius and the Desians are heading to Palmacosta and recommends<br>waiting at Hakonesia Peak. |
| 1802000 | PalmacostaCacaoRescueBattleComplete | The party intervenes in Cacao's execution. Magnius leaves his soldiers behind to fight<br>and the party defeats them. |
| 1803000 | CacaoFamilyPostRescueThanksComplete | Cacao and Chocolat thank the party and discuss their family, Chocolat's work as a<br>pilgrimage guide and her faith in Martel. Both versions of the conversation end here. |
| 1804000 | NeilDorrAudienceInvitationAccepted | Neil recognizes the real Chosen and invites the party to meet Dorr. Colette accepts and<br>Neil offers to wait outside the government building. |
| 1805000 | NeilGovernmentBuildingEscortStarted | Neil asks the party to follow him into the government building for the audience with<br>Dorr. |
| 1806000 | DorrRegenerationBookDiscussionHandled | Dorr explains the loss of the Book of Regeneration. If the party has already heard this<br>explanation, the story can skip here directly after Cacao and Chocolat give thanks. |
| 1901000 | PalmacostaRanchApproachWarningUpperBound | From the interrupted Day of Prophecy lesson through this stage, Lloyd warns the party to<br>keep away from the ranch. Once the party accepts the rescue request, the entrance scene<br>plays instead. |
| 1902000 | ChocolatRanchRescueRequestAccepted | At Hakonesia Peak or the House of Salvation, the party receives Dorr's request to rescue<br>Chocolat during the militia attack. Both replies lead to an agreement to help. |
| 2001000 | PalmacostaRanchEntrancePanComplete | The camera pans over the Desian patrols in the courtyard before returning to the ranch<br>entrance. |
| 2002000 | PalmacostaRanchTrapResponseChosen | Neil reveals Dorr's trap. The party chooses to attack immediately or return to question<br>Dorr. Separate quest stages track the chosen route. |
| 2100000 | PalmacostaCrisisAftermath | Both routes reach this stage after Neil's farewell in town or his return from the ranch.<br>Chocolat is still missing and the party promises to find her. |
| 2101000 | HakonesiaNorthernRouteActive | The guards accept the road pass and open the northern route. The party can reach this<br>stage before resolving the crisis in Palmacosta. |
| 2201000 | HimaPreTowerNightStarted | With the last seal ahead, Raine asks the party to split up for the night and Kratos<br>announces a morning departure. The individual conversations follow. |
| 2202000 | HimaColettePrivateTalkChosen | Choosing to stay with Colette grants an affinity bonus before their private conversation<br>begins. |
| 2203000 | HimaColettePreTowerTalkComplete | On the hilltop, Lloyd and Colette discuss her transformation into an angel, his<br>unfinished gift and whether she regrets her choice. |
| 2204000 | AngelNightInnUpperBound | Inns in Asgard, Luin, Palmacosta and Triet can start angel nights from<br>TrietFirstSealDepartureReady up to but excluding this stage. Colette must also be below<br>FourthSealNightComplete. |
| 2205000 | HimaMorningAssassinEncounterComplete | Lloyd interrupts the attack on Kratos. After the assassin flees, Kratos warns Lloyd to<br>stay alive. The party finds the Assassin's Ring and regroups before boarding the<br>dragons. |
| 2206000 | HimaDragonPassengersChosen | Kratos rides with Colette. Lloyd chooses Genis, Raine or Sheena as his passenger.<br>Separate flags record that choice before takeoff. |
| 2301000 | PreTowerCompanionSkitsUpperBound | WhyIsColette and KratosAndNoishe remain eligible through this stage, subject to their<br>angel progress, party, Hima and affinity requirements. |
| 2302000 | FirstTowerDragonArrivalComplete | Lloyd arrives with his chosen companion. Raine explains that Colette and the others have<br>already entered the Tower of Salvation. |
| 2303000 | IsabelleSteamshipIntroductionUpperBound | Isabelle's steamship introduction in Palmacosta requires an earlier stage. It also<br>depends on her flag, Colette's angel progress and both Asgard ranch routes. |
| 2306000 | FirstTowerEscapeBaseReturnPending | After the first Tower visit, Kratos's equipment is removed. Colette's angel progress<br>then advances to SoulLost before Lloyd wakes at the Renegade base. |
| 2401000 | RenegadeBaseAwakeningBriefingComplete | Lloyd wakes and hears about the Renegades, Kratos and Cruxis. An attendant invites him<br>to meet the leader. |
| 2402000 | RenegadeLeaderConfrontationEscapeComplete | Yuan explains the Renegades' aims and tries to seize Lloyd, but his Hima wound stops<br>him. Sheena helps the party escape. Colette rejoins and the block position is saved. |
| 2403000 | RenegadeBaseSecondEscapeStarted | The party regroups just before healing and resuming exploration. The second escape<br>continues with the block and Sorcerer's Ring puzzles. |
| 2403100 | SylvarantBase0279Block303Lowered | The block reaches (525, 450) and drops to Z -145. The switch moves and the camera<br>returns to the party. |
| 2403200 | SylvarantBase0280Block303Lowered | At (75, 1650), the second block drops to Z -445 and the scenery moves. The ring door<br>opens separately. |
| 2403300 | SylvarantBase0280RingDoorReleaseMarked | The Sylvarant Electric Orb releases the door after the lead character reacts, before the<br>passage opens. The nearby timed charges work independently. |
| 2404000 | TetheAllaRheairdPlanAgreed | To save Colette, the party decides to seek Exsphere and Cruxis Crystal research in<br>Tethe'alla. Sheena explains how Rheairds can cross the dimensional distortion. |
| 2405000 | RheairdsFirstDepartureStarted | The party finds the Rheairds and Lloyd announces their departure for Tethe'alla. The<br>craft become available and the music changes afterward. |
| 10000000 | TetheAllaPhaseBoundary | The Tower blocks departure below this threshold. The ranch route in Luin includes the<br>threshold itself. |
| 10001000 | FoojiRheairdLandingDiscussionComplete | After the emergency landing on Fooji, the party discusses Volt as fuel and the two<br>worlds' shared history. They leave the empty Rheairds behind before losing access to<br>them. |
| 10101000 | SheenasLetterReceivedInMeltokio | Sheena gives the party a letter asking the King to help Colette before leaving to report<br>to Mizuho's chief. |
| 10101500 | MeltokioColetteDogEncounterComplete | Genis spots a dog. Colette reacts violently and Lloyd recalls how much she loved dogs.<br>Zelos watches before his introduction. |
| 10102000 | MeltokioFirstZelosEncounterComplete | Colette startles Zelos with her strength and Raine notices his Exsphere. His identity as<br>Tethe'alla's Chosen comes out later. |
| 10103000 | MeltokioRoyalAudienceDenied | The castle guards refuse an audience because the King is ill. Hearing of the prayer<br>ritual, the party decides to ask at the church. |
| 10104000 | SacredWoodCastleEntryPlanChosen | A priest directs Presea's sacred wood to the royal chambers. Lloyd proposes posing as a<br>porter to get inside. |
| 10105000 | PreseaSacredWoodDeliveryAgreed | Presea agrees to let the party carry the wood. Lloyd struggles with its weight and the<br>party follows her to the gate. |
| 10106000 | MeltokioCastleEntryAuthorized | Presea confirms Raine's story and the guards let the party through. Presea joins inside<br>the castle. |
| 10200000 | PreseaJoinedInMeltokioCastle | Presea joins the party inside the castle with her initial equipment and EX Gems. Her<br>awakening comes much later. |
| 10201000 | RoyalChamberGuardConsultsPope | Raine claims the Pope requested help with prayer preparations. The guard leaves to check<br>before the party reaches the King. |
| 10202000 | SheenasLetterDeliveredToTetheAllaKing | Zelos reveals himself as Tethe'alla's Chosen. Lloyd hands Sheena's letter to the King,<br>who sends the party to the Crimson Chamber. The letter stays in inventory. |
| 10203000 | TetheAllaTravelUnderZelosApproved | After the Pope's failed attack, either of Lloyd's replies secures permission to travel<br>under Zelos's supervision. The party will meet him at the cathedral. |
| 10204000 | ZelosSybakJourneyAgreed | Zelos explains the Academy's permission. The party agrees to travel to Sybak via the<br>Grand Tethe'alla Bridge and drop Presea off along the way. Zelos joins afterward. |
| 10301000 | GrandBridgeExsphereDiscussionComplete | Zelos describes the bridge's 3,000 Exspheres and the party explains their human origin. |
| 10401000 | SybakPreseaHomeRequestHeard | Presea asks to hurry home to Ozette. Genis apologizes and Zelos and Lloyd promise to<br>finish quickly. |
| 10402000 | SybakAcademyReceptionComplete | An Academy attendant recognizes Zelos and invites the party inside before Colette's<br>diagnosis. |
| 10403000 | ColetteCruxisCrystalDiagnosisExplained | The Academy explains Colette's parasitic Cruxis Crystal and proposes a Key Crest. Only<br>one version of the scene awards Ill-Fated Girl. |
| 10404000 | SybakJunkKeyCrestSecured | Zelos reveals his identity and persuades the junk collector to waive the 10,000 Gald<br>price. The exchange leaves inventory and funds unchanged. |
| 10405000 | SybakKeyCrestLabPlanAgreed | Lloyd thanks Zelos and proposes borrowing an Academy lab to repair the Key Crest. |
| 10406000 | SybakKeyCrestLabAuthorized | The Academy attendant authorizes the party to use the previous room. One version<br>proceeds directly to the necklace and arrest scene. |
| 10406500 | SybakKeyCrestRepairStarted | Lloyd asks the others to wait at the entrance. The repair begins during the fade, before<br>he announces completion. |
| 10407000 | SybakPapalArrestOrdered | The necklace fails to restore Colette immediately. The Papal Knights declare the party<br>traitors and order Raine and Genis detained as half-elves. |
| 10408000 | KateSybakEscapePassageOffered | Sheena returns and the party learns of Presea's experiment. Kate offers a secret escape<br>route in exchange for a promise to return with the rescued half-elves. |
| 10409000 | SybakRescuePursuitReady | Sheena rejoins after the escape. The party heads to the bridge to rescue Raine and<br>Genis. Only one version grants the Tethe'alla Map. |
| 10502000 | GrandBridgeHalfElfRescueComplete | After the drawbridge jump, Undine's rescue and the battle, the party welcomes Genis and<br>Raine back and discusses recovering the Rheairds. |
| 10601000 | ColetteRestoredPronymaBattlePending | Colette refuses to give up Lloyd's Key Crest, speaks again and frees the party. Pronyma<br>threatens them just before the battle. |
| 10602000 | FoojiColetteRecoveryAftermathComplete | After the battle and the departure of Kratos and Yuan, Colette confirms her senses have<br>returned. Lloyd welcomes her back and the party decides to seek help in Meltokio. |
| 10700000 | MeltokioSewerEntranceReminderUpperBound | Through this stage, Lloyd says there is nothing to do at the sewer entrance. |
| 10701000 | MeltokioSecretEntrancePlanOffered | A guard refuses passage to the wanted party. Zelos offers to show them a secret<br>entrance. |
| 10801000 | MeltokioSewerInfiltrationStarted | Zelos explains the sewer entrance. Presea senses enemies and the party decides to<br>proceed carefully. |
| 10801008 | Sewer0466FirstRingChangeHandled | The first switch between Fire and Shrink after entering the sewer enables the tutorial.<br>Either mode can be active afterward. |
| 10801024 | Sewer0466SpiderWebTutorialStarted | The tutorial begins before Lloyd demonstrates how a shrunken character can walk on<br>spider webs. |
| 10801040 | Sewer0466LockedDoorDiscussionStarted | The party begins discussing the locked door. Presea suspects the city lockdown and Lloyd<br>suggests looking for a way to open it. |
| 10801120 | Sewer0466TrashCompactorExplanationStarted | The trash compactor explanation begins. Each block placement adds to this stage value. |
| 10801127 | Sewer0466AllBlocksSumThreshold | Before the lever moves, the three blocks add 1, 2 and 4 to 10801120. Later lever stages<br>also satisfy this threshold, even if a block is missing. |
| 10801200 | Sewer0466FirstLeverThreshold | At or above this threshold, the first gate and two blocks return, the lower exit opens<br>and the lever disappears. The lever adds 74, so 10801126 reaches the threshold exactly<br>and 10801127 exceeds it by one. |
| 10801280 | Sewer0466UpperPassageOpened | A normal-sized character can open the upper passage. The exit at Z 775 becomes available<br>once the mechanism stops moving. |
| 10801300 | Sewer0467Block3003Placed | The falling block settles at (1145, 1900, -540) and stays fixed on return visits. |
| 10801400 | Sewer0467Barrier3105Removed | A normal-sized character can remove the barrier. The mechanism turns and the party waits<br>60 ticks before advancing. |
| 10801401 | Sewer0467FirstSpiderWebHintStarted | Entering above Z 700 just after removing the barrier prompts Lloyd to point out a new<br>spider web. |
| 10801500 | Sewer0467Block3004FirstPlacementComplete | The block falls below Z 0 and settles at (245, 2950, -20) before its later relocation. |
| 10801600 | Sewer0467Block3004RelocationStarted | Relocation begins before the block descends to (-355, 2950, -40) and the barrier moves. |
| 10801601 | Sewer0467SecondSpiderWebHintStarted | Entering above Z 700 during the relocation phase prompts Lloyd to point out another<br>spider web. |
| 10801700 | Sewer0467Block3005PlacementAComplete | Once the block reaches Z 370 or lower, it settles at (-505, 4150, 350). The alternate<br>landing has a separate stage. |
| 10801701 | Sewer0467Block3005PlacementBComplete | The alternate landing is at (-655, 4300, 350). Returning after either landing restores a<br>movable block at (-505, 4150, 350). |
| 10801800 | Sewer0467Block3006Placed | The block falls past Z -520 and settles at (245, 3700, -540), enabling the exit<br>mechanism. |
| 10801900 | Sewer0467ExitPassageOpened | A normal-sized character can operate the mechanism. The passage opens once the camera<br>sequence ends. |
| 10801901 | Sewer0467PostExitSetupLowerBound | The sewer restores the post-exit scenery and blocks from one stage after the passage<br>opens through EndingClearDataPending, inclusive. |
| 10802000 | Sewer0468AmbushWatcherUpperBound | Entering through this stage enables the ambush when the party reaches the target area. |
| 10803000 | MeltokioSewerAmbushStarted | The ambush starts before the party returns to normal size, fights the prisoners and<br>encounters Regal in the hostage scene. |
| 10803100 | MeltokioElementalLaboratoryVisitPlanned | After reaching Meltokio, Sheena explains Corrine's connection to the Elemental Research<br>Laboratory. Lloyd agrees to meet her contacts there. |
| 10901000 | KuchinawaMetAtElementalLaboratory | Sheena introduces Kuchinawa and asks the laboratory staff for help crossing the bridge. |
| 10902000 | ModifiedElementalCargoCommissioned | The laboratory agrees to prepare an Undine-powered Elemental Cargo in a day. The party<br>decides to rest at Zelos's mansion. |
| 10903000 | ZelosMansionFirstEveningStarted | Sebastian welcomes Zelos and Sir Bud and agrees to keep their return secret. The party's<br>formation is saved for the evening. |
| 10904000 | ZelosMansionFirstMorningComplete | Lloyd proposes returning to the laboratory and notices Colette's stiff shoulder. The<br>party regroups before leaving. |
| 10905000 | WingPackReceivedAtElementalLaboratory | The staff say Kuchinawa took the Elemental Cargo to the bridge beach. Corrine says<br>goodbye and the party receives the Wing Pack. |
| 11001000 | GrandBridgeEcPickupApproachActive | Either Sheena's directions to the right staircase or Lloyd unlocking the door can start<br>the approach to the Elemental Cargo. |
| 11002000 | GrandBridgeElementalCargoDepartureStarted | Kuchinawa delivers the Elemental Cargo and gives Sheena his charm. Lloyd tries the Wing<br>Pack and the party learns the controls before the craft becomes available. |
| 11101000 | SybakKratosKeyCrestWarningHeard | Kratos overpowers Lloyd and warns Colette to remove her Key Crest. She refuses and the<br>party decides to visit Kate again. |
| 11102000 | KateAltessaReferralReceived | The party returns with the rescued half-elves. Kate explains Presea's experimental Key<br>Crest and directs them to Altessa beyond Gaoracchia. |
| 11201000 | GaoracchiaFirstArrivalDiscussionComplete | Lloyd and Colette remark on the dark forest and Zelos comments on Colette's<br>cheerfulness. |
| 11203000 | GaoracchiaPapalKnightsBattleComplete | After fighting the Papal Knights, the party hurries toward Altessa before reinforcements<br>can arrive. |
| 11205000 | GaoracchiaMizuhoRetreatAgreed | After the fight with Regal, Corrine warns of approaching soldiers. Sheena chooses Mizuho<br>as a refuge and Colette carries Regal there as a captive. |
| 11301000 | MizuhoFirstArrivalReceptionComplete | Orochi sends Sheena to the Vice-Chief and asks the party to wait at the Chief's house.<br>Regal wakes before the audience. |
| 11303000 | MizuhoAllianceAgreed | Lloyd and Tiga agree to seek prosperity for both worlds. Tiga offers Mizuho's<br>intelligence network and appoints Sheena as its representative. Lloyd receives Gentle<br>Idealist afterward. |
| 11304000 | RegalJoinedInMizuho | Regal identifies himself and promises loyalty. He joins with his equipment and any<br>applicable EX Gems. |
| 11305000 | MizuhoOzetteDepartureAgreed | Orochi reports that the pursuers have left. Raine agrees to visit Ozette at Presea's<br>request before going to Altessa. |
| 11501000 | OzetteFollowPreseaStarted | Genis urges Lloyd to follow Presea. In one version she has already left the party. |
| 11502000 | OzettePreseaWoodDeliveryEncounterComplete | Presea introduces the party as porters and returns to work despite Genis's request.<br>After the wood broker leaves, Regal suggests talking to her. |
| 11503000 | PreseaHomeWaitAgreed | Raine attributes Presea's unawareness of the person in her bed to her Exsphere. The<br>party decides to leave her home while consulting Altessa. |
| 11504000 | OzetteColetteStumbleDiscussionComplete | Lloyd checks on Colette after she stumbles in Ozette. She insists she is unharmed. |
| 11701000 | AltessaFirstVisitStarted | The party reaches Altessa's house after Colette stumbles. The meeting with Altessa and<br>Tabatha takes place inside. |
| 11702000 | TabathaInhibitorOreAdviceReceived | Altessa refuses to help Presea. Tabatha recommends finding inhibitor ore and promises to<br>persuade him. |
| 11704000 | InhibitorOreMineJourneyAgreed | Regal offers to guide the party to a southern Exsphere mine where inhibitor ore lies<br>near the surface. |
| 11801000 | ToizeMineFirstGuardBattleComplete | On the first visit to Toize, the party destroys the malfunctioning guard system and<br>discusses searching for inhibitor ore. |
| 11803000 | ToizeMine0412BombBarrierRemoved | A bomb blast within 400 horizontal units breaks the barrier. The cart switch operates<br>independently. |
| 11804000 | ToizeInhibitorOreSearchStarted | Regal suggests searching wooden boxes for inhibitor ore. Lloyd and Zelos decide to blow<br>them up. |
| 11805000 | ToizeInhibitorOreReceived | The party receives one Inhibitor Ore before confronting Vharley on the way back. |
| 11806000 | ToizeVharleyRegalConfrontationComplete | Regal confronts Vharley over the Pope's broken promise. Vharley escapes and Lloyd and<br>Colette support Regal after he admits his murder conviction. |
| 11901000 | OzettePapalKnightsBattleComplete | The Papal Knights demand Colette alive. The battle ends before her fever and abduction. |
| 11902000 | RodyleColetteAbductionAftermath | Colette falls ill and Rodyle takes her despite Presea's intervention. Colette leaves the<br>party before side events are suspended. |
| 11903000 | PreseaAwakened | Presea asks where her father is. Her awakening began before Lloyd helped her. |
| 11904000 | PreseaPostAwakeningRescueJourneyAgreed | After the burial, Presea explains Vharley's experiment. Either reply welcomes her and<br>Regal on the rescue mission. Kratos points them toward the Rheairds and they choose<br>Mizuho. |
| 12001000 | MizuhoVoltTrialAssigned | Tiga requires a pact with Volt before revealing the Rheairds' location. He recounts the<br>Chief's coma after Sheena's earlier failure, and she refuses the trial. |
| 12002000 | SheenaVoltRetryAgreed | Corrine and Lloyd reassure Sheena. She agrees to try again after Lloyd promises to stop<br>Volt if necessary. |
| 12003000 | MizuhoLightningTempleDepartureBriefed | Tiga sends the party north to the Temple of Lightning, where Orochi will bring the<br>Rheairds' location. |
| 12101000 | LightningTempleFirstArrivalDiscussionComplete | Lloyd notices the missing oracle stone. Raine explains that temples in a flourishing<br>world no longer function as seals. |
| 12104000 | VoltPactAftermathComplete | After Corrine's sacrifice and Sheena's vow, the party learns that opposing pacts sever<br>the mana link. The Volt pact, Corrine's Bell, Sardonyx, lightning techniques and<br>Sheena's Summoner title precede this stage. |
| 12105000 | RheairdUnderseaBaseLocationReceived | Orochi locates the guardian signal beneath an icy fjord southeast of the temple. The<br>party agrees to retrieve the Rheairds and rescue Colette. |
| 12201000 | TetheAllaBaseInfiltrationAuthorized | Orochi identifies a Mizuho infiltrator and the guard admits the party to the base. |
| 12202000 | TetheAllaBaseZelosReconnaissanceReturnComplete | Zelos returns claiming to have checked for traps. Orochi invites the party to hear the<br>infiltration plan. |
| 12203000 | TetheAllaBasePassCodeSearchBriefed | Orochi explains the hangar's three pass codes and the base energy charge required for<br>interworld flight. |
| 12203100 | TetheAllaBase0254OrbTarget43Activated | The first Tethe'alla Electric Orb target activates from X greater than -1325 and Z at<br>least 150. The animation begins before the 30-tick wait. |
| 12203200 | TetheAllaBase0254OrbTarget44Activated | The second Electric Orb target begins its animation. A separate flag tracks the third<br>target. |
| 12204000 | RheairdsRecovered |  |
| 12301000 | FlyingDragonColetteRescueEscapeStarted | After the battle, Presea interrupts the magic-circle trap. Colette agrees to live as the<br>platform collapses. She rejoins after landing. |
| 12400000 | FlyingDragonWorldVisibilityUpperBound | The blocked Flying Dragon marker appears from RheairdsRecovered through this value,<br>inclusive. |
| 12401000 | ColetteRejoinedAfterFlyingDragonRescue | After landing, the party discusses Rodyle's Mana Cannon and decides to seek Gnome.<br>Colette rejoins before the return to the world map. |
| 12601000 | OzetteAttack |  |
| 12701000 | MithosOzetteSurvivorEscortAgreed | The party finds Mithos in ruined Ozette and agrees to escort him while following<br>Altessa. Mithos travels as a guest. |
| 12801000 | AltessaOzetteExperimentConfessionHeard | Altessa explains Rodyle's coercion, the experiment on Presea and his guilt over Ozette.<br>Presea agrees to listen to his account of Cruxis despite being unable to forgive him. |
| 12802000 | RainesAltessaDepartureDiscovered | Colette wakes Lloyd to report Raine's disappearance. The party discusses the note and<br>the Rheaird sighting outside. |
| 12803000 | RaineSearchWithMithosAgreed | Raine leaves the party for Altamira. Either reply allows Mithos to join the search on<br>Genis's Rheaird. Altessa offers Presea a better Key Crest. |
| 12901000 | RegalAltamiraWaitStarted | Regal waits outside Altamira. His departure advances the story only during the search<br>for Raine at 12803000. |
| 12902000 | AliciaGraveEmployeeIdReceived | George mistakes Presea for Alicia, reports Alicia's death and gives the party an<br>Employee ID to visit her grave on the Sky Terrace. |
| 12902500 | LezarenoSkyTerraceEntryAuthorized | Lezareno reception accepts George's identification and permits access to the Sky<br>Terrace. |
| 12903000 | AliciaBryantSearchRequestAccepted | Alicia speaks through the Exsphere at her grave and asks Presea to find Master Bryant.<br>Lloyd and Genis agree to help. |
| 12904000 | OtherworldlyGateSearch |  |
| 13001000 | KuchinawaGateEscapeToSylvarantStarted | Raine explains where she and Genis were abandoned. After the battle with Kuchinawa,<br>Zelos stops Sheena from surrendering and the party flees through the gate. |
| 13100099 | PalmacostaAcademyCrisisDialogueUpperBound | From PalmacostaCrisisAftermath through this value, the instructor encourages study.<br>Later visits prompt a warning against interrupting class. |
| 13101000 | SylvarantGateReturnDebriefComplete | Back in Sylvarant, the party discusses Kuchinawa's ties to the Pope and rejects Sheena's<br>self-sacrifice. They plan to investigate the Desians and leave Mithos with Neil. |
| 13201000 | MithosPanpipeReceived |  |
| 13301000 | RenegadeAllianceAudienceStarted | The meeting with Yuan and Botta begins at Palmacosta Ranch before Yuan explains the<br>Great Seed. |
| 13302000 | RenegadeGreatSeedAllianceAgreed | Yuan explains the Great Seed, Martel and the Renegades. Lloyd agrees to cooperate<br>against Rodyle and the Mana Cannon despite temporarily losing dimensional travel. Botta<br>awaits confirmation. |
| 13303000 | BottaIslandRanchDepartureStarted | Only confirming readiness to Botta starts the journey. The Rheairds become unavailable<br>afterward. |
| 13400999 | IslandRanchBriefingPredecessor | The ranch restores its later scenery and access only above this value, beginning with<br>the reactor briefing at 13401000. |
| 13401000 | IslandRanchManaReactorBriefingComplete | Botta warns the party to keep the mana reactor intact. They decide to seek the top-floor<br>control room. |
| 13401100 | IslandRanchFloodProjectionStarted | Rodyle introduces his underwater projection in the control room before the scene cuts to<br>the flooding. |
| 13401200 | IslandRanchFloodingSequenceActive | The flooding scene and the escape share this stage. Returning to the control room starts<br>the battle and Botta's sacrifice, and the stage remains active afterward. |
| 13401300 | MithosIslandRanchRheairdRescueStarted | The flute and a mysterious attack scatter the dragons. The party agrees to board the<br>Rheairds at Mithos's invitation before the craft become available. |
| 13406000 | MithosRheairdRescueDebriefComplete | Mithos describes the borrowed Rheaird and the golden bird. After discussing Aska and the<br>flute, the party decides to return to Neil in Palmacosta. |
| 13501000 | PalmacostaMithosFluteDebriefComplete | Neil welcomes the survivors. Genis discovers the broken flute and Mithos explains its<br>origin. Both versions of the Nova conversation lead to reporting Botta's fate to Yuan<br>and taking Mithos home. |
| 13502000 | MithosWaitsOutsideSylvarantBase | Mithos promises to wait outside the Sylvarant base while the party returns the borrowed<br>Rheaird and reports to Yuan. |
| 13503000 | RheairdsDimensionalTravelUnlocked |  |
| 13504000 | MithosAltessaReturnAgreed | Mithos greets the returning party and Lloyd agrees to take him to Altessa. |
| 13600000 | Meltokio0394LockedDoorUpperBound | Through this stage, Shadow pact progress of 2000, 3000 or 4000 prompts Lloyd and Sheena<br>to discuss the locked laboratory door and a possible expedition. |
| 13601000 | RegalAltamiraVisitRequested | The party leaves Mithos with Altessa. After hearing about Alicia, Regal asks to visit<br>Altamira. |
| 20000000 | LightPactEraBoundary | The Ozette synopsis ends just before this point. The Rheaird and pact entries include<br>it, as does the next range. Earlier dialogue and figurines at Dirk's house also depend<br>on Asgard, the book and the figurine introduction. |
| 20001000 | LightPactTowerApproachActive | The final Tower of Mana approach requires all seven prior pacts, Linkite Tree stage<br>40000, Regal's full name, story progress in the range 13601000..20001000 and arrival<br>stage 11000. The Light pact battle follows later. |
| 20002000 | YuanHoldsOffKratosForLightPact | Kratos warns against removing the Great Seed's last protection. Yuan holds him off and<br>sends Lloyd to form the Light pact. Both the Light and Aska sequences advance before the<br>battle. |
| 20003000 | LightPactRewardsReceived | After the battle, Sheena vows to Luna and Aska. The party receives Topaz and the Light<br>techniques. Yuan and Kratos react before the Great Seed movie. |
| 20101000 | KratosJoinedForIseliaManaReactorOperation | Kratos explains the runaway Great Seed and joins the party to stop Iselia's mana reactor<br>while Sheena prepares the Mana Cannon. He receives the Traitor title twice before this<br>stage, along with his equipment and EX Gems. |
| 20201000 | AltessaMithosTabathaQuakeCutawayComplete | At Altessa's house, Mithos thinks he hears Genis. He and Tabatha react to the quake<br>before the scene returns to Iselia Ranch. |
| 20301000 | IseliaRanchRuneHelmSpawnBoundary | The Rune Helm chest appears at Iselia Ranch only above this value. A separate flag<br>tracks whether the party has opened it. |
| 20302000 | IseliaRanchKratosGateEntryComplete | Lloyd explains why he keeps Kratos nearby. Kratos offers to fly over the closed gate,<br>and the party gets inside before choosing teams. |
| 20303000 | IseliaRanchReactorTeamChosen | Lloyd chooses three companions for the reactor team. The rescue leader asks everyone to<br>stay together until they reach Chocolat. |
| 20304000 | IseliaRanchCaptiveGuardBattleComplete | Defeating the guards frees Chocolat and the other captives. The survivors report that<br>the others escaped, and the two teams are still together. |
| 20305000 | IseliaRanchRescueTeamDeparted | The rescue leader leads the captives away. Lloyd tells Chocolat she can credit the<br>Chosen with her rescue, then takes his chosen team to the reactor. |
| 20306000 | IseliaRanchForcystusBattleComplete | Affinity determines who debates Forcystus. After the battle, Lloyd says the team can now<br>stop the reactor. |
| 20307000 | IseliaRanchManaReactorStopped | The companions shut down the reactor by operating or breaking the machinery. Forcystus<br>attacks again outside. |
| 20308000 | ColetteCrystalDiseaseRevealedAtIseliaRanch | The teams reunite, Forcystus attacks and Colette hides her altered body. Kratos urges<br>Lloyd to send the message. Colette's angel progress records the disease separately. |
| 20401000 | ManaCannonFired |  |
| 20501000 | YuanPostManaCannonSilentCutawayComplete | At the Sylvarant base, Yuan reacts silently to the Mana Cannon firing. The scene then<br>shifts to Altessa's house. |
| 20601000 | MithosAltessaBedsideCutawayComplete | Mithos stirs in bed with Altessa and Tabatha nearby. Altessa tells him to stay in bed<br>before the scene returns to Iselia Ranch. |
| 20602000 | YuanPostManaCannonReactionComplete | After the bedside scene, Yuan says the news may be good for the others but bad for him.<br>The scene returns to Iselia Ranch. |
| 20701000 | IseliaRanchRescueComplete |  |
| 20800000 | IseliaEntryRefusalUpperBound | Iselia can refuse entry from ReturningToTrietAfterBaseEscape through this value. One<br>entrance shows Colette's appeal. At the others, the exception requires angel progress<br>both below 301 and at least 20000, so the prohibition always applies. |
| 20801000 | PhaidraTowerDisappearanceBriefingComplete | Phaidra learns the truth about Cruxis and reports that the Tower of Salvation and giant<br>tree disappeared after the quake. The party discusses the blame falling on Colette and<br>investigates the village while Kratos stays behind. |
| 20802000 | IseliaWelcomesPartyAndCaptives | Chocolat and the children challenge the Mayor. The villagers welcome the party and the<br>captives, and Chocolat thanks Lloyd for helping Marble. |
| 20803000 | IseliaRaineMayorAftermathComplete | Raine sees hope for Iselia and dismisses the idea of lecturing the Mayor. |
| 20804000 | ColetteDirkConsultationAgreed | Colette feels better, Kratos reports Phaidra and Frank's escort request, and Lloyd<br>agrees to ask Dirk about Cruxis Crystals. |
| 20901000 | DirkCruxisCrystalConsultationComplete | Dirk recommends asking a dwarf in Tethe'alla about Cruxis Crystals. He offers the party<br>a night's rest, which Kratos declines. |
| 20902000 | DirkPostTreeNightStarted | Lloyd questions Kratos before he leaves, and Sheena returns. Kratos or Sheena may have<br>extra dialogue if they have the highest affinity. Other companions' night scenes follow. |
| 20903000 | DirkPostTreeMorningPending | An extended talk with Colette, Genis, Raine, Zelos, Presea or Regal leads to morning.<br>Going straight to bed or taking the alternate affinity scene also leads to morning. |
| 20904000 | AltessaReturnForColetteAgreed | Despite doubts about Kratos, the party decides to return to Tethe'alla and seek<br>Altessa's help for Colette. |
| 21001000 | AltessaCrystalDiseaseDiagnosisHeard | The party learns how Mithos protected Tabatha during the quake. Altessa diagnoses<br>Colette's crystal rejection and recommends Ancient War records. Mithos agrees to visit<br>Sybak's archive with the party. |
| 21101000 | SybakRoyalWarRecordsReferralReceived | Sybak's unicorn record offers a clue, but Raine's healing arts alone cannot cure<br>Colette. Both answers about trusting Kratos lead to Meltokio's royal Kharlan War<br>records. Mithos offers to return alone. |
| 21201000 | RegalEternalSinnerConversationLowerBound | From this point, Regal can earn Eternal Sinner by talking with George in Altamira about<br>Vharley, Alicia and revenge. Regal must be present and lack the title. The archive and<br>title conditions change during the Rune Crest search. |
| 21202000 | VharleyPopePoisonPlotConfrontationComplete | In Meltokio's sewers, the party overhears Vharley's poison deal and confronts him about<br>the Pope, Rodyle and the Exsphere experiments. Lloyd decides to pursue the Pope. The<br>conspiracy flag follows separately. |
| 21301000 | MeltokioPrisonerRuseEntryAuthorized | The castle guards recognize the sacred-wood intruders but accept Lloyd and Regal's claim<br>that they are delivering the Chosen and wanted travelers to the Pope. |
| 21302000 | PopeAntidoteConfrontationComplete | The Pope reveals the antidote's location under threat. Colette finds it without adding<br>it to inventory. The party confronts the Pope about Kate and half-elves, then Presea<br>offers to face the guards as he escapes. |
| 21303000 | SpirituaRuseWantedRevocationOrdered | Zelos presents Colette as Spiritua. The guards agree to capture the Pope and his<br>soldiers and revoke the party's wanted status. Colette receives Spiritua Reborn before<br>the King receives treatment. |
| 21304000 | TetheAllaRoyalArchiveAccessGranted | Raine administers the antidote. The King wakes and grants access to the second-floor war<br>archive. |
| 21305000 | RuneCrestMaterialsSearchActive | The party finds the Rune Crest recipe and decides to seek materials in Heimdall or<br>Altamira. Receiving the King's Letter from Hilda also sets this stage, so the search can<br>begin before the party holds the letter. |
| 21306000 | RuneCrestMaterialsSynopsisBoundary | The material search begins below this synopsis boundary. From here on, seeking Zelos's<br>Cruxis Crystal with both Zircon and Mana Leaf Herb sets synopsis record 149 to status 1. |
| 21400000 | SeekingZelosCruxisCrystal |  |
| 21400500 | SelesCruxisCrystalReturnAgreed | At the abbey, Seles agrees to return Zelos's Cruxis Crystal. Their awkward farewell<br>precedes the actual handover. |
| 21401000 | ZelosCruxisCrystalRecovered |  |
| 21402000 | TetheAllaTowerStairwayCreated | Eighteen steps appear as Zelos approaches Tethe'alla's Tower of Salvation. The party<br>discusses entering afterward. |
| 21502000 | ZelosCureJourneyTowerEntryPrepared | The party recalls the regeneration journey. Raine urges Zelos to open the way, and<br>Presea notices his unusual behavior before the encounter with Kratos. |
| 21503000 | RosaJoshuaQuestUpperBound | Rosa's money delivery, the forced engagement and Joshua's reply are available only below<br>this value. Each also depends on its own start point, quest flags, side-event<br>restrictions and party members. |
| 21505000 | SecondTowerKratosPrisonTransferPending | After either outcome of the tower battle, Kratos warns the party against resistance. The<br>music changes to late Tethe'alla before the transfer to Welgaia prison. |
| 21601000 | WelgaiaPrisonAwakeningDiscussionComplete | Lloyd, Zelos and Regal discuss why their captors are keeping them alive while preparing<br>Colette's treatment. The cell door is still closed. |
| 21601100 | RegalWelgaiaCellDoorBroken | After Lloyd, Sheena, Colette and Presea fail to open the cell, Regal breaks the barrier<br>with his hands and explains his vow. Lloyd calls for an escape. |
| 21601200 | ColetteWelgaiaTransporterScoutingStarted | When the transporter fails, Raine suspects the destination is blocked. Colette offers to<br>fly over and investigate, and Raine agrees after Lloyd cautions her. |
| 21601300 | ColetteWelgaiaTransporterBoxLocated | Colette flies to the destination and spots a box blocking the transporter. |
| 21601400 | ColetteWelgaiaTransporterObstructionCleared | Colette clears the obstruction and walks back. The party checks the transporter<br>afterward. |
| 21602000 | WelgaiaTransporterRestored | Lloyd remarks on Colette's quick return. Raine and Colette agree the transporter works<br>again, and Lloyd urges everyone onward. |
| 21603000 | WelgaiaColettePrisonerDisguiseAgreed | Lloyd spots angels in Welgaia. Since Colette is an angel, Raine suggests posing as her<br>prisoners, and Lloyd agrees. |
| 21604000 | WelgaiaManaFragmentReceived | The party poses as research assistants and then as Kratos's couriers after his call. The<br>attendant gives them one Mana Fragment. The identification dialogue has its own flag. |
| 21605000 | WelgaiaEmergencyExitEscapeStarted | Angels discover the party at the emergency exit, and Lloyd urges everyone to flee. The<br>pursuers report the escape before the giant transporter hint resets. |
| 21701000 | AFineChosenSkitUpperBound | SkitId::AFineChosen is available from PopeAntidoteConfrontationComplete through this<br>value if Lloyd and Zelos are present and the skit is still unseen. |
| 21702000 | TowerWeightlessnessTutorialComplete | Lloyd starts floating, and Raine and Genis explain Gnome and gravity. Raine warns that<br>contact is the only way to stop. Zelos demonstrates the danger, and Lloyd agrees to be<br>careful. |
| 21703000 | TowerRedGateUnlockMarked | Until this point, the Red Gate console can unlock the gate. The console disappears after<br>the gate opens. |
| 21704000 | TowerBlueGateUnlockMarked | The Blue Gate console opens its gate and disappears at this later threshold, separately<br>from the Red Gate. |
| 21705000 | TowerElevatorKeyReceived | The party receives one Elevator Key. Using it at the elevator advances the story again. |
| 21710000 | TowerElevatorKeyUsed | Once the party has the Elevator Key, using it opens the passage without consuming the<br>key. |
| 21802000 | YggdrasillEternalSwordEncounterAftermath | Yggdrasill explains his plan and battles the party at the Eternal Sword. Pronyma<br>interrupts and he leaves. The party resolves to hurry Colette's treatment. |
| 21901000 | ColetteRuneCrestTreatmentComplete | Raine explains the Rune Crest process. Altessa and Tabatha finish treating Colette and<br>expect her to recover when she wakes. After Lloyd goes to bed, Colette's angel progress<br>records the cure separately. |
| 21902000 | YuanLloydFatherMeetingTransferPending | Lloyd cannot move. Yuan asks whether he wants to meet his father, and Lloyd demands to<br>know what happened to Dirk. The revelation follows outside. |
| 21903000 | ThirdSwordDancerEncounterBoundary | The second Sword Dancer encounter in Gaoracchia is available through this value. The<br>third in Iselia Forest requires a higher value. Both also depend on earlier victories<br>and party members. |
| 21904000 | MithosIdentityAltessaAttackAftermath | Yuan reveals that Kratos is Lloyd's father. Kratos protects Lloyd, and Colette restores<br>his resolve. Mithos reveals himself as Yggdrasill and attacks Altessa and Tabatha.<br>Zelos's part in the scene depends on affinity. |
| 21904100 | AltessaAttackAftermathConversationsComplete | The party must complete the three conversations with Yuan, Altessa and Tabatha in any<br>order. Yuan explains Origin's seal and the Eternal Sword restriction. The other<br>conversations concern the injured victims. |
| 21904200 | AltessaRaineBedsideCutawayComplete | Raine stands silently beside the injured Altessa in bed. The discussion about finding a<br>doctor follows. |
| 21905000 | FlanoirDoctorSearchAgreed | Raine has given first aid but needs a doctor. Sheena recalls the physician in Flanoir,<br>and the party agrees to fetch him. |
| 22001000 | ZelosMissingAtFlanoirDoctorVisit | In Flanoir, Lloyd and Sheena notice Zelos has wandered off and decide to see the doctor<br>first. |
| 22002000 | FlanoirDoctorEscortArranged | The doctor agrees to treat Altessa for payment upon success plus travel costs. Affinity<br>determines the three escorts, whose individual flags can differ. Lloyd agrees to wait in<br>Flanoir. |
| 22003000 | FlanoirNightCompanionSelected | Accepting an invitation or falling back to the fourth-ranked companion selects Lloyd's<br>companion for the night. Declining leads to the next invitation. FlanoirCompanion<br>records the choice before the private conversation. |
| 22004000 | FlanoirNightConversationComplete | All eight private conversations end here before the return to the inn. Only Colette<br>gives Lloyd the Snow Hare. Kratos's conversation selects his route at the start. |
| 22005000 | FlanoirCruxisAssaultPlanAgreed | The returning escorts report that Altessa is safe. Lloyd proposes attacking Cruxis and<br>releasing Origin, and the party agrees to bring Colette. |
| 22006000 | FlanoirCruxisAssaultDepartureReady | Lloyd and Zelos finish discussing trust before leaving Flanoir. The wording depends on<br>Lloyd's chosen companion. |
| 22082000 | MaxwellSkitLowerBound | SkitId::Maxwell is available from here through LateJourneySkitsUpperBound if Sheena<br>and Presea are present and the skit is unseen. The Maxwell pact is separate. |
| 22101000 | FinalTowerAssaultArrival | The party reaches the tower after preparing to leave Flanoir for the assault. The<br>blocked route and pursuit follow. |
| 22102000 | YuanTowerEscapeRouteOffered | Lloyd finds the way blocked. Raine warns about their escape route, and Sheena spots more<br>pursuers. Yuan offers another way out, and Colette urges Lloyd to follow. |
| 22103000 | YuanTowerRescueThanksComplete | Yuan explains that Yggdrasill has discovered his involvement, forcing him to work with<br>the party. Lloyd thanks him before continuing into the tower. |
| 22104000 | ZelosBetrayalEncounterAftermath | On the Kratos route, the party battles Zelos. Otherwise, Mizuho intervenes. Both<br>outcomes immediately lead to the final descent. |
| 22105000 | FinalTowerDescentPending | Just before the descent, synopsis record 161 takes status 0 on the Kratos route or 2<br>otherwise. |
| 22201000 | Tower0168FinalDescentStarted | The party begins the final descent through the tower. The companion rescues follow<br>later. |
| 22212000 | Tower0183OneWayWarningHeard | During the descent, Lloyd warns that the road ahead is one-way. The trap crossing<br>follows. |
| 22213000 | Tower0183TrapCrossingComplete | Lloyd crosses the trap. The animation and dialogue depend on his companion, with<br>variations for the Snow Hare, Zelos's crystal and Kratos's pendant. |
| 22214000 | Tower0183FinalDoorSequenceComplete | The final door opens after the trap crossing. Who approaches Lloyd depends on whether he<br>took the Kratos route. |
| 22301000 | GreatSeedHallRescueAlliesReunited | Lloyd reunites with Zelos or Kratos before Martel's farewell and the battle with Mithos.<br>Kratos changes equipment after the reunion. This stage lasts through the aftermath. |
| 22302000 | HeimdallOriginSealJourneyAgreed | The party may question Zelos about the Eternal Ring. Lloyd decides to go to Heimdall<br>despite his doubts about fighting Kratos. |
| 22401000 | HeimdallEarlySeparationUpperBound | From NewGameStart through this value, Raine and Genis can separate from or rejoin the<br>party in Heimdall. HeimdallHalfElvesWaitingApart determines the welcome-back dialogue.<br>The pre-duel rest and later returns have separate scenes. |
| 22402000 | HeimdallPreDuelRestAgreed | The Elder temporarily admits Raine and Genis. The party persuades Lloyd to rest before<br>facing Kratos. |
| 22402200 | HeimdallPreDuelCompanionNightStarted | The night begins before the chosen companion walks over. On the Kratos route, the party<br>goes straight to the morning transition. |
| 22402500 | HeimdallStarTalkInvitationAccepted | The chosen companion invites the sleepless Lloyd outside, and he accepts. Colette stands<br>in for Kratos if he was the selected companion. |
| 22403000 | HeimdallPreDuelMorningPending | The conversation under the stars leads to morning. The Kratos route skips the outdoor<br>conversation and goes straight to rest. |
| 22404000 | HeimdallPreDuelVillageExitMarked | Leaving Heimdall after the night marks this stage on either the Ymir or Torent route.<br>Taking the Torent exit again keeps the same stage. |
| 22501000 | KratosDuelOriginSealReleased | After the duel, Lloyd forgives Kratos. Kratos releases Origin's seal, and Yuan supplies<br>mana to keep him alive. Yuan urges Sheena to make the pact with Origin. |
| 22601000 | Heimdall0292DestructionCutawayComplete | Five elves react to Heimdall's destruction after Kratos releases the seal. The damaged<br>village remains in place for the rescues. |
| 22602000 | Heimdall0291CollapseCutawayComplete | The next scene shows Heimdall collapsing. The three elf rescues have separate<br>conditions. |
| 22605000 | DirkEternalRingJourneyAgreed | After all three elf rescues, Yuan, Kratos and Tabatha explain Derris-Kharlan's movement,<br>the missing companion and the need for the Ring of the Pact. Lloyd chooses Dirk and<br>agrees to let Kratos come along. |
| 22701000 | DirkEternalRingForged | Kratos supplies the materials, and Dirk forges the Ring of the Pact. The route<br>determines Kratos's return and Judgment. The Eternal Ring and any Judgment title come<br>afterward. |
| 22701999 | SalvationWordGameLateDialogueBoundary | The word game with a repeated reply runs through this value. The Aisha and Izoold<br>dialogue and later word chains start here. Both ranges include the boundary, with<br>the word game taking priority. |
| 22702000 | DirkFinalJourneyDepartureReady | Outside Dirk's house, Lloyd gathers the available party and urges everyone onward. The<br>Eternal Sword comes later. |
| 22704000 | LateJourneySkitsUpperBound | Skits ColetteDressedUp, MySister, ImAPirate and Maxwell are available through this<br>value. Each has its own start point, party, costume, viewing and quest requirements. |
| 22801000 | EternalSwordDerrisKharlanDepartureStarted | Lloyd obtains the Eternal Sword and the Eternal Swordsman title. He asks the sword to<br>carry the party to Mithos and their captured friend. The late Tethe'alla music returns<br>before departure. |
| 22802000 | DerrisKharlanCompanionTrapTriggered | A trap on Derris-Kharlan separates Lloyd from his companions. The sword assures him they<br>are still somewhere in the city, and Lloyd resolves to find them. |
| 22901000 | AbandonedWelgaiaArrivalDiscussionComplete | Lloyd and his rescued companion see the abandoned city and discuss Mithos's rejection of<br>his people. The dialogue depends on whom Lloyd rescued. He refuses to abandon his<br>friends. |
| 22902000 | WelgaiaCompanionTrapTriggered | In the alternate Welgaia trap scene, Lloyd's companions disappear. He learns they are<br>elsewhere in the city and sets out to find them. |
| 22903000 | WelgaiaCompanionSearchSetupUpperBound | From AbandonedWelgaiaArrivalDiscussionComplete through this value, Welgaia offers<br>searches for the Chipped Dagger, Spider Figurine and Mirror Shard. Separate item flags<br>determine which searches remain. |
| 22904000 | WelgaiaCompanionMemoryReturnPhase | Each of the three item rescues adds 1000 once to the usual arrival value of 22901000. At<br>this total, MithosMemoryReturnPending allows one of eight memory scenes for the missing<br>companion. The alternate trap has a separate stage. |
| 22905000 | DerrisEmblemReceived | The Derris Emblem opens the way to Mithos and disarms the trap. The explanation varies<br>between Zelos and Kratos. Side events resume after the party receives the emblem. |
| 22907000 | FigurineSeasonNineLowerBound | From this point, Dirk uses the season 9 common and rare figurine pools when turning<br>pellets into figurines. |
| 23001000 | FinalMithosBattleApproachReady | On Derris-Kharlan, the party resolves to recover the Great Seed, reunite the worlds and<br>reject sacrifice before the final battles. |
| 24002000 | ClaraIzooldRestorationUpperBound | Clara can appear as a monster and regain human form in Izoold from<br>RegalAltamiraVisitRequested through this value. The current side event, side-event<br>restrictions and Clara's restoration flag also affect availability. |
| 25001000 | FinalMithosDefeatedWorldRestorationRequested | After both final battles and Mithos's farewell, Lloyd destroys Mithos's crystal and asks<br>the Eternal Sword to restore the two worlds. Side events then stop, and the attempt to<br>link the worlds begins. |
| 30000000 | EternalSwordDerrisKharlanLinkAttemptStarted | The worlds have regained their true form but still need a link. The sword warns that<br>retrieving Derris-Kharlan may destroy Lloyd's body. Lloyd insists, and the sword agrees. |
| 30000100 | GreatSeedFirstEndingCameraSequenceComplete | The first Great Seed ending sequence finishes before the closing sounds and the return<br>to the tower. The seed has yet to awaken. |
| 30000200 | GreatSeedAwakeningFailureMarked | When the mana deflects, Colette believes the Great Seed has died. Lloyd pleads for it<br>to wake. Their final wish comes later. |
| 30001000 | GreatSeedFinalAwakeningWishComplete | When the Eternal Sword returns, Lloyd and Colette make their final wish to awaken the<br>seed and raise the Giant Kharlan Tree. The epilogue begins in Iselia. |
| 30002000 | EpilogueAltessaVisitPending | Colette returns home to Phaidra and Frank in Iselia. Raine and Genis's visit to Altessa<br>follows. |
| 30003000 | EpilogueMizuhoVisitPending | At Altessa's house, Raine and Genis discuss their new journey and how Iselia will always<br>be home. Sheena's homecoming in Mizuho follows. |
| 30004000 | EpilogueMeltokioVisitPending | After Sheena's homecoming, the epilogue continues to Meltokio only if Zelos survived.<br>Otherwise it goes straight to Altamira. |
| 30005000 | EpilogueAltamiraVisitPending | Altamira follows Zelos's discussion of his role as a royal peace emissary. If Zelos<br>died, the epilogue skips Meltokio and comes here from Mizuho. |
| 30006000 | EpilogueKratosFarewellPending | At Alicia's grave, Presea and Regal discuss the mine closure and rebuilding plans. Lloyd<br>and Kratos's farewell at the tower follows. |
| 30007000 | EpilogueKratosFinalWordsPending | At the tower, Kratos accepts responsibility for Cruxis and Lloyd calls him Dad. Kratos<br>still has a final wish to share. |
| 30008000 | EpilogueKratosFinalWordsComplete | Kratos asks Lloyd to outlive him. The farewell fades out before the next scene. |
| 31000000 | AltamiraEndingMusicUpperBound | Altamira plays ThankForAll from EternalSwordDerrisKharlanLinkAttemptStarted through this<br>value and at RegalAltamiraVisitRequested. Otherwise it plays DanceInTheSunshine. |
| 99999999 | EndingClearDataPending | The farewell at Anna's grave leads to the completion save. The game marks the clear data<br>before opening the save menu. |
| 999999999 | OssaEntryDispatchUpperBound | Ossa's scenery animates from OssaAssassinBattleComplete through this value. Another Ossa<br>entrance shares the upper limit but has a different lower bound and no special effect.<br>This limit applies only to Ossa. |

## StoryFlag (u16)

| Value | Name | Notes |
|---|---|---|
| 1 | EfreetPactFormed | Forming each pact awards the matching summon technique and gem. The earlier seal<br>battles have separate flags. |
| 2 | UndinePactFormed |  |
| 3 | SylphPactFormed |  |
| 4 | GnomePactFormed |  |
| 5 | VoltPactFormed |  |
| 6 | CelsiusPactFormed |  |
| 7 | ShadowPactFormed |  |
| 8 | AskaQuestCompletionMarked | The Tower of Mana marks Aska's quest complete both before and after the fight with<br>Luna and Aska. |
| 9 | LightPactSequenceMarked | The Light pact flag is set when Yuan sends the party onward before the battle, then<br>again after the Topaz and summon technique rewards, before the Great Seed movie. |
| 10 | OriginPactFormed | The party forms pacts with Origin in Heimdall and Maxwell in Exire. |
| 11 | MaxwellPactFormed |  |
| 12 | VeriusReawakened |  |
| 13 | EternalSwordObtained |  |
| 17 | PreseaAwakeningStarted | Presea's awakening begins in Ozette before Lloyd is asked to help. Her awakening is<br>complete after the dialogue. |
| 18 | RaineExsphereReceived | Affects Raine's appearance. |
| 19 | ColetteAlternateCrystalAppearance | Colette's crystal changes appearance during the vessel scene at the Tower of<br>Salvation and reverts after the necklace scene in Sybak. Whether the crystal is<br>active is unclear. |
| 21 | NiflheimExtraSoulfireDrainEnabled | Drains an additional ten Soulfire in Niflheim. The condition that enables this drain<br>is unknown. |
| 22 | RheairdsAvailable | The party gains the Rheairds at Sylvarant Base and loses access on landing at Fooji.<br>Access returns at Tethe'alla Base, then lapses again from Palmacosta Ranch until<br>Mithos's rescue at Island Ranch. |
| 23 | ElementalCargoAvailable | The Elemental Cargo becomes available after the controls are explained at Tethe'alla<br>Bridge and remains available until the party regains the Rheairds at Tethe'alla Base. |
| 24 | ColetteCruxisCrystalReceived |  |
| 25 | GenisExsphereReceived |  |
| 26 | FlanoirKratosRouteSelected | Starting Kratos's private conversation in Flanoir selects his route. At the tower<br>betrayal, the party fights Zelos and he dies. The other routes lead to the Mizuho<br>intervention. |
| 27 | RegalFullNameRevealed |  |
| 28 | PreseaDefaultCostumeEnabled | Presea's default costume returns as her awakening begins in Ozette. |
| 29 | LloydExsphereUncovered |  |
| 30 | DirksHouseVisited | First visits control the location captions. Some locations track visits to individual<br>rooms separately. |
| 31 | IseliaVisited |  |
| 32 | TrietVisited |  |
| 33 | IzooldVisited |  |
| 34 | PalmacostaVisited |  |
| 35 | AsgardVisited |  |
| 36 | LuinVisited |  |
| 37 | HimaVisited |  |
| 38 | MeltokioVisited |  |
| 39 | SybakVisited |  |
| 40 | MizuhoVisited |  |
| 41 | OzetteVisited |  |
| 42 | AltessasHouseVisited |  |
| 43 | HeimdallVisited |  |
| 44 | FlanoirVisited |  |
| 45 | AltamiraVisited |  |
| 46 | ExireVisited |  |
| 47 | KatzVillageVisited |  |
| 48 | IslandRanch0079Visited |  |
| 49 | OtherworldlyGateVisited |  |
| 50 | IseliaForestVisited |  |
| 51 | Iselia0193OrPalmacosta0201VisitRecorded | The map uses a shared visit flag for the early visit to Iselia Ranch and entry into<br>Palmacosta Ranch. |
| 52 | MartelTempleVisited |  |
| 53 | SylvarantBaseVisited |  |
| 54 | TrietRuinsVisited |  |
| 55 | OssaTrailVisited |  |
| 56 | PalmacostaRanchVisited |  |
| 57 | ThodaGeyserVisited |  |
| 58 | BalacrufMausoleumVisited |  |
| 59 | AsgardRanchVisited |  |
| 60 | TowerOfManaVisited |  |
| 61 | TowerOfSalvation0147Visited |  |
| 62 | TowerOfSalvation0148Visited |  |
| 63 | FoojiMountainsVisited |  |
| 64 | TetheAllaBridgeVisited |  |
| 65 | Meltokio0466Visited |  |
| 66 | GaoracchiaForestVisited |  |
| 67 | TetheAllaBaseVisited |  |
| 68 | ToizeValleyMineVisited |  |
| 69 | TempleOfLightningVisited |  |
| 70 | TempleOfIceVisited |  |
| 71 | TempleOfEarthVisited |  |
| 72 | TempleOfDarknessVisited |  |
| 73 | IslandRanch0222Visited |  |
| 74 | YmirForestVisited |  |
| 75 | TowerOfSalvation0501Visited |  |
| 76 | TowerOfSalvation0153Visited |  |
| 77 | LatheonGorgeVisited |  |
| 78 | TowerOfSalvation0168Visited |  |
| 79 | TowerOfSalvation0184Visited |  |
| 80 | Heimdall0479Visited |  |
| 81 | TowerOfSalvation0152Visited |  |
| 82 | DerrisKharlanVisited |  |
| 85 | HakonesiaPeakVisited |  |
| 86 | LakeUmacyVisited |  |
| 87 | LinkiteTreeVisited |  |
| 88 | HouseOfSalvation0081Visited |  |
| 89 | ThodaDockVisited |  |
| 90 | HouseOfSalvation0083Visited |  |
| 91 | HouseOfSalvation0084Visited |  |
| 92 | VirginiasHouseVisited |  |
| 96 | HotSpringVisited |  |
| 98 | HouseOfGuidance0091Visited |  |
| 99 | SEAbbeyVisited |  |
| 100 | HouseOfGuidance0093Visited |  |
| 102 | LuinRuinedCaptionHandled | Showing either Luin caption suppresses future displays of the ruined-city caption. |
| 104 | ManualMovementLearned |  |
| 105 | ManualBasicAttacksLearned |  |
| 106 | ManualDefenseLearned |  |
| 107 | ManualOtherActionsLearned |  |
| 108 | ManualTargetingLearned |  |
| 109 | ManualEXSkillSettingsLearned |  |
| 110 | ManualSpecialFeaturesLearned |  |
| 111 | ManualCompoundEXSkillsLearned |  |
| 112 | ManualCombosLearned |  |
| 113 | ManualSpecialAttackCombosLearned |  |
| 114 | ManualStatusEffectsLearned |  |
| 115 | ManualCuringTableLearned |  |
| 116 | ManualStrategySettingsLearned |  |
| 117 | ManualSettingOrdersLearned |  |
| 118 | ManualIssuingOrdersLearned |  |
| 119 | ManualSpAttackShortcutsLearned |  |
| 120 | ManualUnisonAttackSettingsLearned |  |
| 121 | ManualUsingUnisonAttacksLearned |  |
| 122 | ManualLinkingSpecialAttacksLearned |  |
| 123 | ManualEffectOfAttributesLearned |  |
| 124 | ManualElementalBasicsLearned |  |
| 125 | ManualOverLimitsLearned |  |
| 126 | ManualGuardBreakLearned |  |
| 127 | ManualGradeLearned |  |
| 128 | ManualTechnicalSmashLearned |  |
| 129 | ManualAdvancedUAttacksLearned |  |
| 130 | ManualSummoningSpiritsLearned |  |
| 131 | ManualSpecialAttackChangesLearned |  |
| 132 | ManualBattleAdviceLearned |  |
| 133 | ManualReversingRanksLearned |  |
| 134 | TrietCustomizerPromptDismissed | The prompt counts as dismissed even if Lloyd declines the customizer's invitation. |
| 135 | TrietBeastHideCustomizationRequested | The Triet customizer requests a Beast Hide, then offers Soft Leather and a<br>customization lesson. |
| 136 | TrietHardLeatherCustomizationComplete | The customization lesson ends when the party leaves the menu with Hard Leather in its<br>inventory. The customizer explains that the armor is free. |
| 137 | ColiseumSoloBeginnerCleared | Each Coliseum division awards a prize on the first clear. |
| 138 | ColiseumSoloIntermediateCleared |  |
| 139 | ColiseumSoloAdvancedCleared |  |
| 140 | ColiseumTeamNormalCleared |  |
| 141 | ColiseumTeamManiaCleared |  |
| 142 | LuinRecoveryCaptionShown | Luin's recovery caption requires a rebuilding stage of at least 10000 or 300000,<br>depending on the part of town. It also counts as a visit and suppresses the<br>ruined-city caption. |
| 143 | PalmacostaWaitressJobSuggested | If funds are low on the first shop visit, Colette hears about a waitress job at the<br>academy cafeteria. |
| 144 | MarbleItemShopVisited | Opening the shop counts as a visit whether or not Colette hears about the job. |
| 145 | PalmacostaOrienteeringInProgress | Checkpoints across Palmacosta stay active from the start of the race until completion. |
| 146 | FirstSwordDancerDefeated | Defeating the first Sword Dancer on Ossa Trail normally awards the Yata Mirror. |
| 147 | SecondSwordDancerDefeated | The second victory awards the Yasakani Jewel, reveals the tail in the preview and<br>unlocks the third encounter in Iselia Forest. The alternate Palmacosta Ranch encounter<br>shares this flag with the one in Gaoracchia. |
| 148 | ThirdSwordDancerDefeated | The final victory in Iselia Forest awards the Kusanagi Blade, reveals the wings in the<br>preview and prevents another encounter. |
| 200 | FireSealGuardianDefeated | Each seal guardian's defeat is recorded before the corresponding angel scene. |
| 201 | WaterSealGuardianDefeated |  |
| 202 | WindSealGuardianDefeated |  |
| 203 | LightSealGuardianDefeated |  |
| 204 | IseliaGenisTempleConversationSeen | Genis and Colette can discuss the temple in Iselia. |
| 205 | DirksHouseReturnedFrom0375 | The round trip at Dirk's House clears this flag on departure and sets it on return.<br>The next scene checks it at story stage 1602000. |
| 206 | MartelTempleSealedDoorExamined | The sealed door requires the temple's Sorcerer's Ring. |
| 207 | MartelTempleGolemPuzzleStarted | Starting the golem puzzle advances the story to stage 105000, reveals the first floor<br>block and makes golems respawn. |
| 208 | MartelTemple0308FloorBlock5002Placed | Where the dropped block lands determines which floor block appears. Placed blocks<br>remain visible and solid on return. |
| 209 | MartelTemple0308FloorBlock5003Placed |  |
| 210 | MartelTemple0308FloorBlock5004Placed |  |
| 211 | MartelTemple0308FloorBlock5005Placed |  |
| 212 | MartelTemple0308FloorBlock5006Placed |  |
| 213 | IseliaSchoolDesianThreatSeen | As the Desians threaten a school defender in burning Iselia, Genis asks Lloyd to save<br>him. |
| 214 | IseliaSchoolDefenderRescued | The rescued defender gives two Apple Gels and one Orange Gel and points out the<br>remaining villagers. |
| 215 | TrietWantedPosterExamined | Lloyd and Genis examine Lloyd's wanted poster. |
| 216 | TrietOracleRevealedRuinsLocation | The oracle points to the oasis destroyed by Efreet. |
| 217 | TrietDesianDamageConversationSeen | Genis reacts to the damage and bloodstains the Desians left behind. |
| 218 | TrietChosenCraterConversationSeen | The party mistakes the imprint left by the Chosen for Desian damage. |
| 219 | TrietColetteNightConversationSeen | Lloyd's nighttime conversation ends with Colette's promise. |
| 220 | TrietRaineExileConversationSeen | Raine discusses Lloyd's exile and changing the world. |
| 221 | TrietGenisSleepConversationSeen | Lloyd and Raine hear Genis talking in his sleep. |
| 222 | TrietKratosNightDepartureSeen | Lloyd notices Kratos leaving and chooses whether to follow. |
| 223 | TrietKratosSwordAdviceSeen | Kratos warns Lloyd about weaknesses in his swordsmanship. |
| 224 | TrietNightRestChosen | Lloyd chooses to go to sleep at the inn. |
| 225 | LylasLetterReceived | The party receives Lyla's letter in Izoold. |
| 226 | IzooldMaxBoatRumorHeard | Max's fishing boat is the only ship still operating. |
| 227 | PalmacostaRanchPurpleCardObtained |  |
| 228 | PalmacostaRanchRedCardObtained | Colette investigates a sparkle and finds the Red Card. |
| 229 | PalmacostaRanchBlueCardObtained | Both sources of the Blue Card share this flag. |
| 230 | TrietRuins0220Block5001AtSocketXMinus1275 | At Z = -150, the stone block's X coordinate determines which of two sockets it<br>occupies. This socket restores the block at X = -1275 and Y = 75. |
| 231 | TrietRuins0220Block5002Placed | The second block settles at Z = -150 and returns to its fixed socket on reentry. |
| 232 | TrietRuins0220FireSwitch5020Activated | Each switch lights and raises its platform when struck by fire. Lit switches stay lit<br>on return, though entering the temple early can reset the puzzle. |
| 233 | TrietRuins0220FireSwitch5031Activated |  |
| 234 | TrietRuins0220FireSwitch5022Activated |  |
| 235 | TrietRuins0220FireSwitch5023Activated |  |
| 236 | TrietRuins0220FireSwitch5024Activated |  |
| 237 | PiccaringPilgrimageLearned | In Luin, the party learns that Piccaring has the Tower of Mana key and is on a<br>pilgrimage. |
| 238 | LuinSheenaLateRouteConversationSeen | After story stage 1601000, the conversation precedes the affinity check that<br>determines whether Sheena joins. |
| 239 | SheenaEncounterBoltzmanBookVariantSelected | Selects the dialogue in which Sheena treats Boltzman's Book as already obtained,<br>independently of the party's inventory. |
| 240 | TowerOfManaSheenaEncounterSeen | At the Tower of Mana, Kratos refuses to explain how he recognizes Sheena. |
| 241 | TowerOfManaLockedDoorExamined | The party finds the Tower of Mana entrance locked. |
| 242 | SophiaPrivateDiscussionInvited | Either answer to Sophia's question about Sheena leads to an invitation to speak<br>privately at her house. |
| 243 | PietroHealingRequestAccepted | Lloyd agrees to seek Boltzman's healing technique. |
| 245 | ClaraAtNeilFollowupEnabled | Clara appears alongside Neil in Palmacosta and can give three responses during the<br>follow-up conversation. |
| 246 | TowerOfManaDebugKeyAcquisitionMarked | Marks acquisition of the Tower of Mana key in the debug menu. |
| 248 | ChocolatTakenByMagnius | Magnius orders Chocolat taken away at Palmacosta Ranch. |
| 249 | UnicornRumorHeard | At the House of Salvation, the party hears that a unicorn may appear on the surface of<br>Lake Umacy. |
| 250 | LakeUmacyUnicornSighted | The unicorn appears, but the party cannot reach it. |
| 251 | UnicornRequiresUndineLearned | The party learns it needs the water spirit and heads for Thoda Geyser. |
| 252 | UnicornHornObtained | The party obtains the horn to heal Pietro. |
| 255 | PastorMarcheRegenerationBookDiscussed | Pastor Marche discusses the impostors and explains that the church lacks a copy of the<br>Book of Regeneration. |
| 256 | DorrRegenerationBookLossDiscussed | Either the initial audience or the one after the ranch reveals that Dorr gave the Book<br>of Regeneration to impostors. |
| 258 | KotonPassageFeeLearned | At Hakonesia Peak, Koton recommends the paid tour of the Asgard ruins. |
| 259 | SpirituaStatueLocationLearned | The Grand Priest identifies where the Spiritua Statue is on display. |
| 260 | SheenaChurchPrayerConversationSeen | At the House of Salvation, Colette talks with Sheena about her prayer to kill the<br>Chosen. |
| 261 | SheenaGoddessPrayerConversationSeen | The prayer conversation at the House of the Goddess has a separate flag. |
| 262 | SheenaLuinChildrenEncounterSeen | Sheena plays hide-and-seek with the children in Luin before speaking with Lloyd. |
| 263 | BalacrufSheenaEncounterSeen | At Balacruf, Kratos refuses to explain how he recognizes Sheena. |
| 264 | SorcerersRingObtained | The party receives the Sorcerer's Ring in Martel Temple and learns how to use it. |
| 265 | IsabelleSteamshipIntroduced | The party learns about the steamship Isabelle and its supposedly ancient technology<br>whether Sheena is an ally or an enemy. |
| 266 | ThodaBoatFareExplained | Candy explains the sightseeing boat's 200 Gald fare. |
| 267 | ThodaBoatChosenRecognized | Candy recognizes the Chosen and waives the fare. |
| 268 | PalmacostaPastorBookFollowupHandled | After speaking with Pastor Marche, the party follows up on Dorr and the impostors<br>according to its progress in the search for the Book of Regeneration. The book may<br>still be missing. |
| 269 | OssaInnAttackReferenceEnabled | After Sheena falls through the Ossa trapdoor, Lloyd can suggest that she attacked the<br>party at the inn. |
| 270 | ChocolatDiscountTourOffered | Chocolat offers a discount on a future pilgrimage tour. |
| 271 | TrietRuinsEntranceObstructionCleared | The way into Triet Ruins is clear once the opening animation finishes. |
| 272 | ThodaRetractingStairsExamined | The party examines the missing stairs and Kratos explains how they respond to the<br>Chosen. |
| 273 | TrietDepartureWarningSeen | Genis reminds Lloyd to find the party and examine Lloyd's wanted poster. |
| 274 | TrietFortuneTellerFeeOfferSeen | The offer counts even if Lloyd declines or cannot afford the 100 Gald fee and misses<br>the fortune-teller's clue. |
| 275 | CookingTutorialSuppliesReceived | After the cooking lesson, Genis gives three each of Bread, Lettuce and Beef. |
| 277 | LuinSheenaStatueBuilt | At rebuilding stage 600000, donations fund statues of Sheena, Lloyd and Raine in that<br>order. Each statue and its interactions persist once built. Examining a statue has a<br>separate flag. |
| 278 | LuinLloydStatueBuilt |  |
| 279 | LuinRaineStatueBuilt |  |
| 280 | ToizeGnomelettePotionRequestIntroduced | Both versions of the first conversation at Toize explain the Gnomelette's search for a<br>potion and let the party offer or refuse it. His return to the temple is tracked<br>separately. |
| 281 | GnomeletteOneReturnedToTemple | The first Gnomelette finishes the potion and leaves for the Temple of Earth. |
| 282 | GnomeletteTwoReturnedToTemple | At Altessa's house, the second Gnomelette agrees to go home after Lloyd explains the<br>party is looking for him. |
| 289 | ToizeMineEntryConversationSeen | The party discusses the mine and helping Presea. |
| 290 | ToizeValley0412SceneryNode8Retained | Keeps part of the mine scenery in its default state on entry. Otherwise it is hidden. |
| 291 | ToizeBombRingExplained | Regal explains the delay before the Sorcerer's Ring bomb explodes. |
| 292 | ToizeMineCartSwitchDiscovered | Both discussing how to reach the lever and activating it count as discovering the<br>switch. |
| 293 | ToizeMine0413BombTarget111Destroyed | A bomb blast within 400 units breaks the target. Once it fades, it no longer blocks<br>movement and stays gone on return. |
| 294 | ToizeMine0413BombTarget112Destroyed |  |
| 295 | ToizeMine0413BombTarget113Destroyed |  |
| 296 | ToizeMine0413BombTarget114Destroyed |  |
| 297 | ToizeMine0413BombTarget115Destroyed |  |
| 298 | ToizeMine0413BombTarget116Destroyed |  |
| 299 | ToizeMine0413BombTarget117Destroyed |  |
| 300 | ToizeMine0413BombTarget118Destroyed |  |
| 301 | ToizeMineRollingBoulderActive | A second boulder run cannot start until the current run finishes or a collision stops<br>it. Reentering the mine also resets the run. |
| 302 | LezarenoMiningArchivesUnlocked | George unlocks the mining records room in Altamira. Sheena trades Corrine's bell for<br>the zircon shipment document. |
| 303 | KuchinawaDuelPromised |  |
| 304 | SybakZirconStorageUnlocked | The zircon is in the newly unlocked room next door. |
| 305 | Heimdall0292ElfRescued | The rescued elf thanks the party. |
| 306 | Heimdall0291ElfRescued | The rescued elf thanks the party and Kratos checks whether all villagers are safe. |
| 307 | HeimdallSiblingsOrElderRescued | The siblings' escape, the elder's evacuation and a room transition in Heimdall share<br>this flag. |
| 308 | MirrorShardObtained | Either version of the reunion awards the Mirror Shard. |
| 309 | SpiderFigurineObtained |  |
| 310 | ChippedDaggerObtained | Either version of the reunion awards the Chipped Dagger. |
| 311 | TheNeglectedDefeated | The Neglected, the Fugitive and the Judged each have a separate victory flag. |
| 312 | TheFugitiveDefeated |  |
| 313 | TheJudgedDefeated |  |
| 314 | KratosSybakConfrontationSeen | In Sybak, Kratos confronts Lloyd, warns Colette about the Key Crest and leaves the<br>party to seek Kate. |
| 315 | PreseaWelcomedAfterAwakening | Both versions of the Ozette welcome scene advance the story to stage 11904000 after<br>Presea awakens. |
| 316 | KratosSacredWoodWarningSeen | Kratos's warnings in Meltokio and Altamira share this flag. |
| 318 | RegalInformedOfAliciasGrave |  |
| 319 | LezarenoVharleyConfrontationStarted | A wounded guard reports Vharley's intrusion and the party enters. An alternate scene<br>marks the confrontation at a later reveal. |
| 320 | Meltokio0468ExitScenePending | Both sewer exits queue a scene before restoring the party to normal size. Arrival in<br>Meltokio clears the flag and plays the scene for the current story stage. |
| 321 | ToizeMine0414BombTarget111Destroyed | Bomb targets stay gone on return and no longer block movement. |
| 322 | ToizeMine0414BombTarget112Destroyed | A blast hitting any of the next three targets destroys all three. |
| 323 | ToizeMine0414BombTarget113Destroyed |  |
| 324 | ToizeMine0414BombTarget114Destroyed |  |
| 325 | ToizeMine0414BombTarget115Destroyed | Of the last four targets, the first, third and fourth break together. Hitting the<br>second destroys the whole group. |
| 326 | ToizeMine0414BombTarget116Destroyed |  |
| 327 | ToizeMine0414BombTarget117Destroyed |  |
| 328 | ToizeMine0414BombTarget118Destroyed |  |
| 329 | TowerOfSalvation0165LowerLevelSelected | Choosing to go down selects the lower level. Going up clears the selection. The<br>platform and its collision surface return to the selected level on entry. |
| 330 | LuinAttackAftermathIntroduced | Wounded in the attack on Luin, Sheena explains the Desian raid and the villagers'<br>abduction. |
| 331 | LuinWorldEntrance44Selected | Entering the world map clears this selection. Approaching Luin from this entrance sets<br>it before the route changes according to rebuilding progress. |
| 332 | FinalSwordDaisDescriptionSuppressed | Skips Presea's or Regal's comment on the dais and Lloyd's identification of the<br>Eternal Sword. The final battle readiness prompt still appears. |
| 333 | BalacrufMausoleum0509SealRoomDoorOpened | Turning the pinwheels in order 1, 4, 2, 3, 5 opens the seal room door. The door stays<br>open on return. |
| 334 | YmirRingAbilityExamined | The party discusses why the new ring ability works only in certain places. |
| 335 | YmirAnimalCallingExplained | The party connects the ring's animal call with flowers and tree stumps. |
| 336 | YmirFruitObtained |  |
| 337 | WelgaiaIdentificationRequirementLearned | Without identification, the party plans to take the emergency route. |
| 338 | WelgaiaEmergencyRouteExamined | The party examines the terminal and discusses the Mana Fragment needed for the<br>emergency route. |
| 339 | BalacrufMausoleum0509TrapDoor201Opened | The pinwheel order 5, 1, 4, 3, 2 opens the door and triggers an encounter. The trap<br>cannot trigger again, even without a victory. |
| 340 | BalacrufMausoleum0509TrapDoor202Opened | The pinwheel order 1, 2, 4, 3, 5 opens the door and triggers an encounter. The trap<br>cannot trigger again, even without a victory. |
| 341 | SophiaBoltzmanBookQuestExplained | On both Hima routes, Sophia explains Pietro's curse, Boltzman's healing technique and<br>the Tower of Mana. Lloyd's promise to help is tracked separately. |
| 342 | PietroHealed | After his recovery in Hima, Pietro explains the Angelus Project. |
| 343 | TowerOfManaKeyObtained | In Hima, the party receives Clara's key and learns that it opens the Tower of Mana. |
| 344 | PietroHealingTechniqueNotMasteredExplained | Raine tells Sophia she found the healing technique but cannot use it yet. |
| 345 | HimaDragonToursIntroduced | At the Hima lookout, the merchant describes his plans for Dragon Tours. Booking a ride<br>is a separate conversation. |
| 346 | HimaDragonRidePlanMade | Lloyd proposes riding the tour operator's dragons to the Tower of Salvation. |
| 347 | HimaTowerViewSuggested | Raine suggests viewing the tower from the mountain behind Hima. |
| 348 | HimaDragonTransportArranged | The merchant arranges three free dragons for the Chosen the next morning, even if the<br>party never heard his plans for Dragon Tours. |
| 349 | LatheonWaterfallRockDropped | The party drops the rock to split the waterfall in Latheon Gorge. |
| 350 | HimaGenisNightConversationSeen | Lloyd reassures Genis during the nighttime farewells in Hima. |
| 351 | HimaRaineNightConversationSeen | Raine discusses Colette's transformation into an angel and sends Lloyd to her. |
| 352 | HimaSheenaNightConversationSeen | Lloyd and Sheena discuss the two worlds and their two Chosen. |
| 353 | HimaKratosNightConversationSeen | Kratos warns Lloyd against doing anything he might regret. |
| 354 | LuinDestructionWitnessed | Lloyd and Colette react to the destruction of Luin as they enter town. |
| 355 | TetheAllaBridgeManaConversationSeen | On the bridge, Genis compares Tethe'alla's supposedly thin mana with Sylvarant's. |
| 356 | TetheAllaMonsterAppearanceDiscussed | On the bridge or at Fooji, the party wonders whether declining mana or Cruxis caused the<br>sudden appearance of monsters. |
| 357 | Sybak0443Door6002Suppressed | Passing through the Sybak doorway or reuniting with Sheena hides the door. Leaving by<br>the other exit restores it. |
| 358 | HeimdallHalfElvesWaitingApart | Genis and Raine wait apart because Heimdall bars half-elves from village facilities. The<br>party saves its formation before they leave. Rejoining or leaving the village clears<br>this flag. |
| 359 | Meltokio0466Switch1100FirstUseSequenceSeen | After the first use, the switch skips the camera sequence and animates faster. Its<br>current position is tracked separately. |
| 360 | PalmacostaRanchPasswordAccepted | The correct password disengages the lock at Palmacosta Ranch. |
| 361 | MeltokioColetteDogEncounterSeen | The mysterious man watches Colette interact with the dog in Meltokio. |
| 362 | VirginiasHouseLocated | In Exire, Raine realizes the strange elf woman's house may be her mother's. |
| 363 | VirginiaReunionSeen | Virginia fails to recognize Raine and Genis during their reunion in Exire. |
| 364 | VirginiasHistoryHeard | Exire's elder explains Virginia and Kloitz's history and offers Virginia's diary. |
| 365 | VirginiasDiaryObtained | The party receives Virginia's diary in Exire. |
| 366 | IseliaLloydEntryRefusalSeen | Colette refuses to re-enter Iselia while the villagers exclude Lloyd. |
| 367 | IseliaDesianAttackEncounterSeen | Lloyd confronts the Desians attacking Iselia's surviving villagers. |
| 369 | IseliaGenisLostHomeConversationSeen | Before fighting the Desians in Iselia, Genis laments losing another possible home. |
| 370 | YmirMissingChildRescueRequested | The party agrees to follow Ymir Forest's butterflies to find the missing child. |
| 371 | YmirSolarGuardChestUncovered | The animals uncover the Solar Guard chest in Ymir Forest. It stays visible on return. A<br>separate flag tracks whether the party opened it. |
| 372 | GnomeletteTwoDepartedAltessasHouse | Once the first Gnomelette returns, the second agrees to leave Altessa's house. His<br>arrival at the Temple of Earth is tracked separately. |
| 373 | IseliaColetteHouseReminderSeen | Genis reminds Lloyd about the Chosen's test and Colette's house. |
| 374 | IseliaGenisHouseReminderSeen | Lloyd gets a reminder to visit Genis's house before Colette's. |
| 375 | TetheAllaBridgeClosureLearned | The blocked bridge forces the party to return to Sybak. |
| 376 | PopeExsphereConspiracyLearned | In Meltokio, the party connects the Pope and Vharley to Rodyle's experiments. |
| 377 | AionisOriginLearned | In Heimdall, an elf explains how the elves brought Aionis with them from Derris-Kharlan. |
| 378 | ThodaSealReleaseConsentDiscussed | At Thoda, Lloyd asks whether Colette still agrees to release the seal. |
| 379 | RegalAliciaExsphereFlashbackSeen | In the Altamira flashback, Vharley demands the mine and reveals that Alicia was the<br>victim of a failed Exsphere experiment. Regal's story continues after the flashback. |
| 380 | GaoracchiaForest0513Barrier710Cleared | Cleared barriers in Gaoracchia Forest leave the path open on subsequent visits. |
| 381 | GaoracchiaForest0513Barrier713Cleared | For this barrier only, returning to the forest applies the cleared state to a different<br>barrier. |
| 382 | GaoracchiaForest0513Barrier714Cleared |  |
| 383 | GaoracchiaForest0513Barrier715Cleared |  |
| 384 | GaoracchiaForest0512Barrier710Cleared |  |
| 385 | GaoracchiaForest0514Barrier720Cleared |  |
| 386 | GaoracchiaForest0515Barrier710Cleared |  |
| 387 | GaoracchiaForest0515Barrier712Cleared |  |
| 388 | GaoracchiaForest0515Barrier713Cleared |  |
| 389 | GaoracchiaForest0513Barrier711Cleared |  |
| 390 | GaoracchiaForest0513Barrier712Cleared |  |
| 391 | GaoracchiaForest0515Barrier711Cleared |  |
| 392 | GaoracchiaForest0514Barrier721Cleared |  |
| 393 | LatheonFlowerFeedingIntroduced | The party learns how to feed Kirima to the flowers in Latheon Gorge. This unlocks the<br>feeding menu before any fruit is used. |
| 394 | LatheonGorge0492LowerFlightLayoutActive | Entering from below selects the lower flower arrangement and its flight path. Entering<br>from above clears this flag. |
| 395 | LatheonGorge0492UpperEntrySelected | Returning from the upper route selects the upper flower and flight layout. The lower and<br>middle exits clear this selection. |
| 396 | NovaCaravanEarlyHospitalityReceived | Lloyd and Genis call their journey a pilgrimage and accept the caravan's hospitality.<br>The residents remember them on later visits. |
| 397 | ToizeMinePapalKnightsEncounterSeen | The Papal Knights complain about Bryant's traps. Zelos recognizes them and Lloyd urges<br>the party to run. Later visits give only a short warning. |
| 398 | IseliaRanch0194ManaTarget730Activated | The ring's Mana mode removes each target it hits and leaves a persistent mana effect. |
| 399 | IseliaRanch0194ManaTarget731Activated |  |
| 400 | IseliaRanch0194ManaTarget732And733Activated | The two targets disappear together when hit in Mana mode. |
| 401 | IseliaRanch0194LiftAtUpperLevel | The lift starts at the party's arrival level. Rising to Z 300 sets this flag and<br>descending to Z -600 clears it. |
| 402 | IseliaRanch0196ManaTarget730Activated | Each of the eight targets here responds independently to the ring's Mana mode. |
| 403 | IseliaRanch0196ManaTarget731Activated |  |
| 404 | IseliaRanch0196ManaTarget732Activated |  |
| 405 | IseliaRanch0196ManaTarget733Activated |  |
| 406 | IseliaRanch0196ManaTarget734Activated |  |
| 407 | IseliaRanch0196ManaTarget735Activated |  |
| 408 | IseliaRanch0196ManaTarget736Activated |  |
| 409 | IseliaRanch0196ManaTarget737Activated |  |
| 410 | LatheonGorge0492Record4025Suppressed | Suppresses the first trigger on entry to Latheon Gorge, allowing the second to appear<br>unless it too is suppressed. |
| 411 | LatheonGorge0492Record4026Suppressed | Suppresses the second trigger on entry to Latheon Gorge. It can appear only when the<br>first is suppressed. |
| 412 | LatheonKirimaPlantIntroduced | The party identifies Kirima and suggests collecting some before picking any fruit. |
| 413 | LatheonAmangoPlantIntroduced | The party identifies Amango and considers its uses despite the flowers' preference for<br>Kirima. Picking the fruit is a separate action. |
| 414 | ExsphereShardObtained | The party can receive an Exsphere Shard at either Dirk's or Altessa's house. |
| 415 | ChocolatsIseliaRanchLocationLearned | At Hakonesia, a freed captive reports seeing someone like Chocolat sent to Iselia Human<br>Ranch. The party decides to wait for a chance to rescue her. |
| 416 | TrietInnIntruderIncidentSeen | After the first intrusion at the Triet inn, Lloyd describes the stranger and Raine warns<br>the group. Sheena denies involvement if present. Later incidents get a shorter reaction. |
| 417 | TrietInnIntruderScenePending | At the Triet inn, this flag marks an upcoming intrusion. The first is guaranteed and<br>later ones are random. The incident clears the flag. |
| 418 | ColetteInnIntruderScenePending | At either the Asgard or Palmacosta inn, Colette screams and says she struck a stranger<br>who approached her. The flag clears before the party returns to reception. |
| 419 | LuinKratosIntruderScenePending | During a random night incident in Luin, Kratos says their visitor was hardly a threat.<br>The flag clears before the party returns to reception. |
| 420 | NeilActingGovernorConversationSeen | Neil discusses the freed captives and asks the party to keep Dorr's betrayal quiet.<br>Whatever their answer, they wish the Acting Governor-General luck. |
| 421 | DirksHouseFirstEveningAffinityBonusClaimed | Only the first of these evening conversations at Dirk's house grants affinity. Accepting<br>Colette's good-night offer gives +120. Talking to Genis or Raine gives +60, and talking<br>to Kratos gives +180. Conversations can still repeat. |
| 422 | LuinExpansionPlanExplained | At rebuilding stages 400000 through 499999, Pietro thanks the party for rebuilding Luin<br>and proposes expanding it as a sign of resistance. His final thanks are separate. |
| 423 | BalacrufMausoleum0508Block5000Placed | The blue block locks into the socket at (-2475, 525, -10) and stays there on return. |
| 424 | BalacrufMausoleum0508Block5001Placed | The blue block locks into the socket at (1275, 3525, -10) and stays there on return. |
| 425 | ToizeMineBoulderTrapDisabled | Pressing the wall switch stops the boulders. Toggling it again restarts the trap. |
| 427 | ToizeMineBoulderTrapIntroduced | During the first chase, Lloyd dodges the boulder, Zelos complains and Regal explains the<br>wall switch. Later chases skip the introduction. |
| 429 | ToizeMineBacuraDestroyed | The boulder crushes Bacura, leaving wreckage and exposing the Evil Eye. The wreckage<br>persists on return. A separate flag tracks the pickup. |
| 430 | LatheonGorge0492Flower3000Blowing | Kirima makes each Latheon flower blow air. Feeding it Amango stops the wind, except<br>where the flower refuses the fruit. |
| 431 | LatheonGorge0492Flower3001Blowing |  |
| 432 | LatheonGorge0492Flower3002Blowing |  |
| 433 | LatheonGorge0492Flower3003Blowing | This flower refuses Amango. |
| 434 | LatheonGorge0492Flower3004Blowing |  |
| 435 | LatheonGorge0492Flower3005Blowing |  |
| 436 | LatheonGorge0492Flower3006Blowing |  |
| 437 | LatheonGorge0492Flower3007Blowing |  |
| 438 | LatheonGorge0492Flower3008Blowing | This flower refuses Amango. |
| 439 | LatheonGorge0492Flower3009Blowing |  |
| 440 | LatheonGorge0492Flower3010Blowing | This flower refuses Amango. |
| 441 | LatheonGorge0492Flower3011Blowing |  |
| 442 | LatheonGorge0492BubbleFlightSegment12Active | Each bubble flight flag stays active only during its stretch of the flight. |
| 443 | LatheonGorge0492BubbleFlightSegment13Active |  |
| 444 | LatheonGorge0492BubbleFlightSegment14Active |  |
| 445 | LatheonGorge0493Flower3000Blowing |  |
| 446 | LatheonGorge0493Flower3001Blowing |  |
| 447 | LatheonGorge0493Flower3002Blowing |  |
| 448 | LatheonGorge0493BubbleFlightSegment3Active |  |
| 449 | LatheonGorge0494Flower3000Blowing | This flower refuses Amango. |
| 450 | LatheonGorge0494Flower3001Blowing |  |
| 451 | LatheonGorge0494Flower3002Blowing |  |
| 452 | LatheonGorge0494Flower3003Blowing | This flower refuses Amango. |
| 453 | LatheonGorge0494Flower3004Blowing |  |
| 454 | LatheonGorge0494Flower3005Blowing |  |
| 455 | LatheonGorge0494Flower3006Blowing |  |
| 456 | LatheonGorge0494Flower3007Blowing | This flower refuses Amango. |
| 457 | LatheonGorge0494BubbleFlightSegment8Active |  |
| 458 | LatheonGorge0494BubbleFlightSegment9Active |  |
| 459 | LatheonGorge0494BubbleFlightSegment10Active |  |
| 460 | LatheonGorge0498Flower3000Blowing | These two flowers refuse Amango. |
| 461 | LatheonGorge0498Flower3001Blowing |  |
| 462 | LatheonGorge0498Flower3002Blowing |  |
| 463 | LatheonGorge0498Flower3003Blowing | This flower refuses Amango. |
| 464 | LatheonGorge0495Flower3000Blowing | The first four flowers here refuse Amango. |
| 465 | LatheonGorge0495Flower3001Blowing | A flower in another room shares this state. |
| 466 | LatheonGorge0495Flower3002Blowing |  |
| 467 | LatheonGorge0495Flower3003Blowing |  |
| 468 | LatheonGorge0495Flower3004Blowing |  |
| 469 | LatheonGorge0495Flower3005Blowing | This flower refuses Amango. |
| 470 | LatheonGorge0495Flower3006Blowing |  |
| 471 | LatheonGorge0495Flower3007Blowing |  |
| 472 | LatheonGorge0495Flower3008Blowing | These two flowers refuse Amango. |
| 473 | LatheonGorge0495Flower3009Blowing |  |
| 474 | LatheonGorge0495Flower3010Blowing |  |
| 475 | LatheonGorge0495Flower3011Blowing | These three flowers refuse Amango. |
| 476 | LatheonGorge0495Flower3012Blowing |  |
| 477 | LatheonGorge0495Flower3013Blowing |  |
| 478 | LatheonGorge0495BubbleFlightSegment14Active | This stretch of the bubble flight depends on a flower in another room. The flag clears<br>when the flight leaves this stretch. |
| 479 | LatheonGorge0495BubbleFlightSegment15Active |  |
| 480 | LatheonGorge0495BubbleFlightSegment16Active |  |
| 481 | LatheonGorge0497Flower3000Blowing | This flower refuses Amango. |
| 482 | LatheonGorge0497Flower3001Blowing |  |
| 483 | LatheonGorge0497Flower3002Blowing |  |
| 484 | LatheonGorge0497Flower3003Blowing | This flower refuses Amango. |
| 485 | LatheonGorge0497BubbleFlightSegment4Active |  |
| 486 | LatheonGorge0497BubbleFlightSegment5Active |  |
| 487 | LatheonGorge0497BubbleFlightSegment6Active |  |
| 488 | LatheonGorge0497BubbleFlightSegment7Active |  |
| 489 | LatheonGorge0497BubbleFlightSegment8Active |  |
| 490 | IslandRanch0226TileGrid500Solved | Activating all 13 tiles opens the route. The grid stays solved and inactive on return. |
| 491 | IslandRanch0226TileGrid400Solved | Activating all 28 tiles opens the route. The grid stays solved and inactive on return. |
| 492 | PalmacostaOrienteeringVoucherHeld | The attendant at checkpoint 14 gives a voucher that takes no inventory slot. The Wonder<br>Chef collects it before the quiz. Restarting the route also clears it. |
| 493 | CelsiusTearMerchantIntroductionSeen | The Flanoir merchant explains Celsius' Tear or asks for it if the party already has it.<br>Either answer unlocks guidance about Penguinist Gloves elsewhere. |
| 494 | TempleOfIceLakeFrozen | Using Celsius' Tear freezes the lake, opens the crossing and advances the pact quest to<br>stage 2000. The lake stays frozen on return. |
| 495 | IslandRanch0230Lock1Disengaged | The main door opens once all three locks are disengaged. |
| 496 | IslandRanch0230Lock2Disengaged |  |
| 497 | IslandRanch0230Lock3Disengaged |  |
| 498 | TempleOfEarth0235Obstacle1300Collapsed | The earthquake topples the obstacle. The path stays clear on return. |
| 499 | TempleOfEarth0235Passage1306Cleared | The earthquake opens this passage. It remains clear on return. |
| 500 | TempleOfEarth0235Obstacle1301Collapsed | The earthquake collapses the obstacle. It remains in its fallen position on return. |
| 502 | TempleOfLightningBlueElectricityExplanationSeen | After the first ring change, Lloyd and Raine discuss what blue electricity can destroy. |
| 503 | TempleOfLightningLightningRodExplanationSeen | After the switch shocks Lloyd, Raine explains that lightning strikes higher ground. This<br>requires Raine and Sheena at story stage 12101000. |
| 504 | TempleOfLightningElectrifiedWaterExplanationSeen | After a shock from the water or a press of the rod switch, Raine and Presea explain the<br>higher lightning rod. |
| 505 | TempleOfLightningDarkPathExplanationSeen | The lead character comments on the dark walkway before the game explains how to hang on<br>with the A Button. |
| 507 | PalmacostaEscortArrivalPending | An escort from Palmacosta to Hakonesia Peak or the House of Salvation sets this flag<br>until the arrival scene. |
| 508 | LuinHimaEscortArrivalPending | The food peddler's escort sets this flag in either direction between Luin and Hima. The<br>arrival scene clears it. |
| 510 | BalacrufEarthquakeConversationPending | On the return to Balacruf during Sylph's pact quest, the party discusses the earthquake<br>and the flow of mana. The conversation clears this flag. |
| 513 | Meltokio0401TerraceInvitationReceived | The receptionist invites Lloyd to meet a companion on the rear terrace. Once he chooses<br>whom he expects, both exits lead to the meeting. |
| 514 | LuinATrapAnimationPlayed | During Luin rebuilding stages 1000 through 2999, this flag is set 100 ticks after the<br>animation begins. Returning restores the final pose. |
| 515 | LuinBTrapAnimationStarted | During Luin rebuilding stages 1000 through 2999, this flag is set before the dust<br>appears and the animation begins. Returning restores the final pose. |
| 516 | IceRingIntroductionSeen | The Temple of Ice introduces the ring's freezing ability before switching to ice mode. |
| 517 | WaterRingIntroductionSeen | At Thoda, the party learns how to shoot water over long distances with the ring. |
| 518 | WindRingIntroductionSeen | Lloyd and Genis discuss wind mode the first time they activate it at Balacruf. |
| 519 | SunlightRingIntroductionSeen | The first use of sunlight mode in Gaoracchia Forest introduces the ring's new ability. |
| 520 | SavePointTutorialSeen |  |
| 521 | MemoryGemTutorialPromptDismissed | At Sylvarant Base, either answer dismisses the Memory Gem tutorial prompt. |
| 522 | HeimdallMissingSisterRequestHeard | A frightened boy in Heimdall tells Lloyd he refuses to evacuate without his sister. |
| 523 | HeimdallMissingBrotherRequestHeard | The girl says she cannot find her brother. This changes her later dialogue. The escort<br>begins only after the party finds him. |
| 524 | HeimdallSisterFollowing | Once the party finds her brother, the girl asks Lloyd to lead her out. She follows him<br>until they reunite. |
| 525 | HeimdallColetteGoodNightAccepted | Before the Kratos duel, Lloyd tells Colette he is ready for bed. |
| 526 | HeimdallColetteReassuranceConversationSeen | When Lloyd declines to go to bed before the duel, Colette reassures him with her good<br>luck and optimism. |
| 527 | HeimdallGenisMithosCrystalConversationSeen | At story stage 22402000, Genis shows Lloyd Mithos's Cruxis Crystal and warns him against<br>doing anything he might regret. |
| 528 | HeimdallRaineLeaveVillageReminderSeen | When Lloyd asks to leave Heimdall, Raine reminds him that Kratos is waiting. Their<br>conversation about his decision is separate. |
| 529 | HeimdallRaineKratosDecisionConversationSeen | Raine discusses releasing Origin and preparing to kill Kratos. Lloyd says he will decide<br>that night. |
| 530 | HeimdallSheenaKratosDuelConversationSeen | Sheena tries to cheer Lloyd up about a father and son fighting to the death. Lloyd<br>promises to think carefully. |
| 531 | HeimdallZelosMagicWordsConversationSeen | Zelos criticizes Kratos and teaches Lloyd a saying about accepting uncertainty. |
| 532 | HeimdallPreseaChooseYourPathConversationSeen | Presea wonders whether saving the world defies nature and encourages Lloyd to follow his<br>beliefs. |
| 533 | HeimdallRegalDesireOrDutyConversationSeen | Regal discusses the choice between what Lloyd wants and what he must do. |
| 534 | HimaInnCommotionNoticed | While seeking the Tower Key, Lloyd notices a commotion outside Hima's inn. This enables<br>the next scene. The key comes later. |
| 535 | MeltokioGenisPreseaComplimentSeen | At Zelos's house, Genis stammers that Presea is pretty and she returns the compliment.<br>Later conversations are brief and embarrassed. |
| 536 | DerrisKharlanCompanionRescued | The chosen companion rejoins the party in Derris-Kharlan. All eight companions share<br>this flag. |
| 537 | TowerOfSalvationCompanionRescued | At the Tower of Salvation, the rescued companion describes how the crystal lost its hold<br>on them. All eight companions share this flag. |
| 539 | ColiseumCameoTeamDefeated | After the party defeats the otherworldly warriors, the Monster List records Garr, Farah<br>and Meredy. |
| 540 | AltamiraNightOutReturnPending | After paying for a room and choosing a night out in Altamira, the party gets a special<br>greeting on its next hotel visit. The greeting clears this flag. |
| 542 | TetheAllaBase0253LiftRaised | Raising the lift sets this flag and lowering it clears it. At the upper control, the<br>party notices a burnt smell. |
| 543 | TetheAllaBase0253Block330Placed | The block stays at (75, 1275, 900) once placed, even after the party leaves and returns. |
| 544 | TetheAllaBase0254OrbTarget45Activated | The ring's electric orb activates this target, changing its animation and the lift<br>controls. |
| 545 | DerrisKharlanPastStoneChestRevealed | Winning the encounter reveals the Past Stone chest. The party must open it to receive<br>the stone. |
| 546 | DerrisKharlanFutureStoneChestRevealed | Winning the encounter reveals the Future Stone chest. The party must open it to receive<br>the stone. |
| 547 | TrietEfreetHistoryHeard | The party learns how Efreet's hellfire destroyed old Triet. |
| 548 | DerrisKharlanPastDoorInscriptionRead | At the Past Stone door, the party reads the inscription about anger, fire and lightning. |
| 549 | DerrisKharlanFutureDoorInscriptionRead | At the Future Stone door, the party reads the inscription about earth, wind, water and<br>light. |
| 550 | NovaSearchSuggested | At the Tower of Mana, the party hears a suggestion to look for Professor Nova near his<br>hometown of Asgard. |
| 551 | MizuhoMissingZirconAffinityPenaltyApplied | Returning to Mizuho for the Kuchinawa duel without Zircon earns a rebuke from Sheena.<br>Only the first such visit costs 180 affinity. |
| 552 | DerrisKharlanVinheimDoorUnlocked | Using the Vinheim Key opens the double door. It stays unlocked on return. |
| 553 | BoltzmansBookObtainedDuringAngelCrisis | Receiving Boltzman's Book at the Tower of Mana sets this flag only at angel stage 301,<br>during Colette's crisis after the fourth seal. |
| 554 | UnicornHornObtainedDuringAngelCrisis | At Lake Umacy, acquiring the Unicorn Horn also sets this flag if Colette is at angel<br>stage 301 after the fourth seal. |
| 555 | DirkCustomizationIntroduced | Dirk introduces his customization service and asks what to customize. |
| 556 | SheenaJoinedOnEarlyLuinRoute | On the early Luin route, this flag is set just before Sheena joins the party. The later<br>route tracks her conversation separately. |
| 557 | MithosMemoryReturnPending | At story stage 22802000 or 22904000, the chosen companion guides Lloyd through Mithos's<br>memory. Returning to Derris-Kharlan or the Tower of Salvation starts the aftermath<br>dialogue and clears this flag. |
| 558 | AltessaCustomizationIntroduced | Altessa offers customization as repayment. |
| 559 | IseliaLongRangeModeIntroduced | The House of Salvation unlocks long-range mode around Iselia even if the party declines<br>the optional explanations. |
| 560 | ToizeMineBlockingBoulderNoticed | When Lloyd notices the boulder, the party discusses the mine's special item on the early<br>route or recalls blowing up the previous boulder on the later route. |
| 561 | TetheAllaBridge0076Entered | Outside story stage 10409000, both crossing scenes check whether the party has entered<br>the bridge. The location caption tracks visits separately. |
| 562 | DerrisKharlanCompanionRescueConversationSeen | At story stage 22802000, the reunion with any Flanoir companion after Mithos's memory<br>prevents the memory scene from repeating on re-entry. |
| 563 | MithosMemoryDerrisKharlanReturnSelected | Entering Mithos's memory from Derris-Kharlan sets the return destination there for any<br>of the eight companions. The default destination is the Tower of Salvation. |
| 565 | TetheAllaRaisedBridgeCommentSeen | Lloyd remarks once that the raised bridge cannot be crossed. |
| 566 | YmirFruitFishHelpHintSeen | After the rescue request, the party spots the unreachable Ymir Fruit and dangerous fish.<br>They consider asking the little fish for help. |
| 567 | YmirTerritorialFishNoticed | On first seeing the fish, Lloyd wonders whether it is guarding its territory. |
| 568 | BalacrufMausoleum0508WindTarget3006Active | The wind ring toggles each target and its light. Both must be active to open the<br>entrance gate. Active targets light up again on re-entry. |
| 569 | BalacrufMausoleum0508WindTarget3007Active |  |
| 570 | HeimdallElderAionisConversationSeen | Before the party enters Torent Forest, Heimdall's elder explains Kratos's search for<br>Aionis and reminds Lloyd of his ninth companion. |
| 571 | TowerOfSalvationTiltingFloorIntroduced | The first time the floor tilts, the party learns it needs a counterweight. Later tilts<br>skip this explanation. |
| 572 | FoojiMeltokioDirectionsHeard | When Lloyd admits he is lost, Sheena explains that Meltokio, the Imperial City, lies<br>north of Fooji. |
| 573 | TempleOfLightning0475Rod4111Raised | The positions of the three rods determine where lightning strikes and persist on return. |
| 574 | TempleOfLightning0475Rod4112Raised |  |
| 575 | TempleOfLightning0475Rod4113Raised |  |
| 576 | TempleOfLightning0475Obstacle4220Destroyed | Lightning from the raised rod launches and destroys the obstacle, permanently clearing<br>the path. |
| 577 | TempleOfLightning0475StackBlock305Destroyed | Matching ring electricity destroys each block and lowers the rest of the stack. The new<br>positions persist on return. |
| 578 | TempleOfLightning0475StackBlock315Destroyed |  |
| 579 | TempleOfLightning0475StackBlock323Destroyed |  |
| 580 | TempleOfLightning0475VoltApproachEnabled | Destroying the last block lowers the rod and opens the approach to Volt. The approach<br>remains available on return until the pact is complete. |
| 581 | TempleOfLightning0476Rod102Raised | At height 0, this rod intercepts lightning before it reaches the other two. Lowering<br>the rod to -230 clears this flag. |
| 582 | TempleOfLightningMachineryPowered | Lightning through the rod that drops from its support powers the apparatus. The<br>connected machine starts running and can be heard in the next room. |
| 583 | TempleOfLightning0476Rod106Raised | After landing, the rod can be raised to 0 or lowered to -230. Raising it can power the<br>apparatus if the higher-priority rod is down. |
| 584 | TempleOfLightning0477Obstacle700Removed | The machine strikes and destroys the obstacle, leaving the passage clear on later<br>visits. |
| 585 | TempleOfLightningPoweredMachineConversationSeen | Lloyd, Raine and Genis discuss the newly powered machine once. Later visits go<br>straight to its controls. |
| 586 | TempleOfLightning0476Rod101Raised | Its switch raises the rod to 0 or lowers it to -230. With both other rods down,<br>lightning can electrify the water. |
| 587 | TempleOfLightning0476Rod106Landed | Matching electricity destroys the support. The rod lands at (1981, 2188, 450) and its<br>switch becomes usable. |
| 588 | TrietRuins0220Block5000AtSocketXMinus1275 | Each socket records its block separately. At Z = -150 the block stays in the socket at<br>(-1275, 75) on later visits. |
| 589 | TrietRuins0220Block5000AtSocketXMinus1125 | Either block stays in the socket at (-1125, 75) after settling at Z = -150. |
| 590 | TrietRuins0220Block5001AtSocketXMinus1125 |  |
| 591 | NovaAskaRequirementsRecorded | Nova records the requirements for meeting Aska. |
| 592 | WelgaiaManaManagementConversationHeard | Either speaker in Welgaia can start this one-time discussion of reversing mana flow,<br>sustaining the Great Seed and Yggdrasill's planned Age of Half-elves. |
| 593 | WelgaiaWorldProlongationDataRead | The World Prolongation Project entry describes how the world was split to limit<br>prosperity. Reading only the Derris-Kharlan entry leaves this flag clear. |
| 594 | WelgaiaEternalSwordDataRead | The Eternal Sword entry describes its pact with Origin and its power over time and<br>space. The terminal tracks each required entry separately. |
| 595 | WelgaiaDataBankConclusionSeen | After reading both entries, Lloyd calls the information mind-numbing and Raine urges<br>the party to leave. The emergency route shares this conclusion. |
| 596 | TowerOfSalvationEnteredVia0147 | The camera angle inside the Tower of Salvation depends on which entrance the party<br>used. Using this entrance clears the other entrance flag. |
| 597 | TowerOfSalvationEnteredVia0148 | The route back from the tower interior depends on which entrance the party used. Using<br>this entrance clears the other entrance flag. |
| 598 | LuinTowerKeyMonsterHintRecorded | Luin's pastor says a monster has the Tower Key. The Light Seal and Desian Orb routes<br>can start the Clara and the Key synopsis here. The hint determines which synopsis<br>entry Hima updates. |
| 599 | BalacrufMausoleum0508GateOpeningChimePlayed | The gate chimes only the first time it opens. The two wind targets determine whether<br>it stays open. |
| 600 | MizuhoGuardRejectionPending | At story stage 11301000, entering Mizuho through the front prompts the guard to drive<br>the party out. This clears the flag and prompts Orochi's hint. |
| 601 | MizuhoOrochiHiddenDoorHintPending | After the guard refuses entry, Orochi points out the hidden door in the wall to his<br>right. Giving the hint clears this flag. |
| 602 | TempleOfLightning0476RingChanger400Used | Both ring changers unlock more types of electricity based on which stations the party<br>has used. Changing modes preserves this history. |
| 603 | TempleOfLightning0476RingChanger410Used | Using this station also helps unlock more types of electricity at both ring changers. |
| 604 | PietrosHimaLocationLearned | In Luin, the party learns that Pietro escaped from the ranch to Hima. Either the party<br>discussion or a resident's directions unlock the peddler escort. |
| 605 | MeltokioWantedPartyGateWarningSeen | After monsters appear in Tethe'alla, the captain denies the wanted party entry to<br>Meltokio, apologizes to Zelos and Presea and urges them to hide. |
| 606 | LatheonAscentEncouragementConversationSeen | During the Latheon ascent, Zelos complains about the climb, Presea criticizes him and<br>Colette encourages everyone to keep going. |
| 607 | LatheonHiddenCaveDiscussionSeen | Discussing the hidden cave while the waterfall still flows changes the conversation<br>after the party splits the waterfall. |
| 608 | CelsiusTearMerchantRewardReceived | Accepting the merchant's request earns 5,000 Gald. The merchant leaves and the party<br>keeps Celsius' Tear. |
| 609 | ToizeMineBacuraExplained | Regal explains that ordinary attacks cannot harm the spinning Naploosa Bacura and<br>suggests a powerful impact. |
| 610 | DorrMansionBasementVoicesHeard | In Dorr's empty room, Colette hears voices below and Kratos directs the party to the<br>basement. This conversation happens only once. |
| 611 | KiliaAngelWingsRequestSeen | Kilia starts to name the person she reports to, then asks to see the Chosen's wings<br>again. The first request counts even if Dorr interrupts. |
| 612 | ToizeMineBoulderHitPlayerThisRun | If the boulder hits the player, it cannot hit the Bacura on the same attempt.<br>Returning by ladder or starting another attempt clears the flag. |
| 613 | TempleOfEarthExitEarthquakeRequested | After the discussion about separating the worlds, Gnome pact stage 50000 enables the<br>earthquake conversation at the temple exit. The conversation advances the quest and<br>leaves this flag set. |
| 614 | TempleOfEarthArenaReloadPending | After either victory or defeat against Gnome, returning to the arena hides the arena<br>scenery and clears this flag. Pact completion is tracked separately. |
| 615 | LuinRebuildingCompletionThanksHeard | At rebuilding stage 600000, Pietro thanks the party, credits Luin's residents and sets<br>out to help other Desian victims. |
| 616 | TempleOfDarkness0126Block3001Removed | Moving the linked block to Y = -1245 clears the obstruction permanently. |
| 617 | TempleOfDarknessShadow2304ReleasedFromBlock | When the block reaches (-975, -1475), the small Shadow moves past it and the block<br>returns to its place. The Shadow stays free on later visits. |
| 618 | TempleOfDarknessShadow2302MoveSequenceSeen | When the small Shadow reaches Y >= -789, it moves to Y = -496 and resumes following.<br>Later visits restore its new position. |
| 619 | TempleOfDarkness0127FiveShadowsDescended | Once all five small Shadows pass Z = -3765, they appear near Z = -4942 on later<br>visits. Reaching the final seal is a later milestone. |
| 620 | TempleOfDarknessLinkedBlocksFullyShiftedOnce | Fully shifting both linked blocks disables their earlier interactions permanently.<br>Their current positions are tracked separately. |
| 621 | TempleOfDarkness0126LowerBlockTrigger5004Crossed | Crossing the lower passage disables both of its block interactions on later visits. |
| 623 | TempleOfDarknessShadow2301Gathered | Each small Shadow moves to the gathering point at X <= -684 and Z <= -1800. Later<br>visits restore the Shadows gathered so far. Gathering all five advances the quest to<br>stage 32500. |
| 624 | TempleOfDarknessShadow2302Gathered |  |
| 625 | TempleOfDarknessShadow2303Gathered |  |
| 626 | TempleOfDarknessShadow2304Gathered |  |
| 627 | TempleOfDarknessShadow2305Gathered |  |
| 628 | DirkKratosFatherhoodConversationSeen | Kratos thanks Dirk for raising Lloyd and changing his way of life. Dirk replies that<br>he is Lloyd's father too. Either interaction can start this conversation. |
| 629 | SylvarantBaseVendingMachineIntroduced | Lloyd tries the vending machine at the Sylvarant Base and realizes it sells items.<br>This introduction plays once. |
| 630 | TrietInnMorningAudioFadeApplied | At story stage 1207000, the morning audio fade at the Triet inn plays only once. |
| 631 | LuinSheenaRescueFarewellSeen | After the Luin rescue, Sheena promises to repay her debt and leaves despite Colette's<br>concern. This also skips her later solitary prayer if she has yet to join. |
| 632 | AltessaRecoveryPartyPrepared | After the attack on Altessa at story stage 21904000, Raine leaves to treat the<br>wounded. The eight formation slots and leader are saved only on the first visit. |
| 633 | LuinDonationGoalReached | Donations have reached the current goal for rebuilding Luin. |
| 634 | KotonLateBookConversationHandled | Lloyd can tell Koton the Book of Regeneration is no longer needed, or Raine can read<br>the seal locations after all seals are released. Either conversation counts. |
| 635 | AsgardRuinsResearchPermissionRefused | Asgard's mayor refuses Raine permission to study the ruins, blames a local scholar for<br>hurting tourism and directs her to Linar. |
| 636 | LuinEarlyAftermathIntroductionSeen | On the early ranch route, the introduction to Luin's destruction plays only once,<br>before the wounded Sheena explains what happened. |
| 637 | SylvarantBaseMachineControlConversationSeen | Raine or Genis tells Lloyd that the machine controls the apparatus. Lloyd reacts and<br>the others ask whether he said something. |
| 638 | DerrisKharlan0135Block3000Placed | Each of the first six blocks sinks to Z = -150 in its slot. Placed blocks stay in<br>their slots and disappear from the room where they could be moved. |
| 639 | DerrisKharlan0135Block3001Placed |  |
| 640 | DerrisKharlan0135Block3002Placed |  |
| 641 | DerrisKharlan0135Block3003Placed |  |
| 642 | DerrisKharlan0135Block3004Placed |  |
| 643 | DerrisKharlan0135Block3005Placed |  |
| 644 | DerrisKharlan0135Block3006Placed | The last two blocks sink to Z = -32 and also stay in place. Both must be in their<br>slots to open the passage. |
| 645 | DerrisKharlan0135Block3007Placed |  |
| 646 | DorrRanchRescueThanksIntroduced | Dorr greets the Chosen and thanks her for saving people from the Desians. Kilia's<br>dialogue changes depending on whether Dorr joins in. |
| 647 | DorrPublicReputationIntroduced | After Dorr reassures a child, Palmacosta residents describe his resistance to the<br>Desians and how he raised Kilia alone. Lloyd and Colette praise the city. |
| 648 | JanetChildhoodSongHeard | Janet sings the childhood song Presea taught her and explains its significance.<br>Leaving immediately skips this conversation. |
| 650 | TowerKeyReceivedFromBalacrufPastor | The Balacruf pastor hands over the Tower Key and advances the Boltzman quest. Later<br>visits use his farewell. |
| 651 | BalacrufEarthquakeReactionsPending | After the Sylph pact, people outside Balacruf react to the earthquake until the party<br>leaves. |
| 653 | YmirBlueSeedPlanted | Planting the Blue Seed consumes it and starts growth at quest stage 1200. The fish's<br>route depends on whether the seed has been planted. |
| 654 | YmirWhiteSeedPlanted | Planting the White Seed consumes it and starts growth at quest stage 1500. |
| 655 | HimaDragonCompanionGenisChosen | Lloyd chooses Genis, Raine or Sheena to ride with him from Hima. The chosen<br>companion joins him on arrival at the Tower of Salvation. |
| 656 | HimaDragonCompanionRaineChosen |  |
| 657 | HimaDragonCompanionSheenaChosen |  |
| 658 | HimaTowerDepartureConfirmed | Lloyd tells Raine he is ready for the Tower of Salvation and proceeds to the dragon<br>departure area. |
| 659 | TowerOfSalvationFailedChosenCoffinsExplained | At story stage 2302000, Lloyd notices the bodies and Raine suggests the coffins<br>contain Chosen who failed regeneration. |
| 660 | SalvationWordChainRewardReceived | Reaching Wonder Chef in the word chain awards a Spirit Bottle only once. |
| 661 | EarthquakeRingIntroduced | The first quake startles the party and Raine explains that the ring could reshape the<br>dungeon. |
| 662 | ManaRingIntroduced | At Iselia Ranch, Lloyd notices the ring's warm light. Kratos explains that releasing<br>too much of one's mana causes exhaustion. |
| 663 | ExireVirginiaSearchRequested | After a resident discourages a reunion with Virginia, Raine asks Lloyd to find her.<br>This opens the search with Exire's elder. |
| 664 | ExireVirginiaDepartureAfterDiarySeen | After acquiring Virginia's diary, Raine learns Virginia has fled. Lloyd and Genis<br>reassure her that they will meet again. |
| 665 | ExireVirginiaDepartureBeforeReunionSeen | If the search is underway but the party has yet to find Virginia's house late in the<br>story, Raine learns that Virginia fled and says she abandoned them again. |
| 667 | TempleOfLightning0475Block303Destroyed | Matching ring electricity destroys each of these blocks permanently, leaving the way<br>clear on later visits. |
| 668 | TempleOfLightning0475Block313Destroyed |  |
| 669 | TempleOfLightning0475Block314Destroyed |  |
| 670 | PastorMarcheLateGreetingSeen | Pastor Marche asks Colette about regeneration and wishes her luck. After her hesitant<br>reply he skips this greeting on later visits. |
| 671 | ZelosDied | Zelos dies at the Tower of Salvation after asking the party to destroy his Cruxis<br>Crystal. His death enables Seles's revenge challenge. |
| 672 | RefresherHealingMachineExplained | Raine explains once, at either ranch, that a refresher is a magitechnology healing<br>machine. Only the Palmacosta scene includes immediate use. |
| 673 | MeltokioSelesMatchArrivalSeen | After the advanced solo Coliseum match, Seles and Tokunaga hurry in, spot Zelos and<br>leave. This enables Seles's later challenge. |
| 674 | CelsiusTearMerchantInitialOfferDeclined | Declining the Flanoir merchant's initial request still leaves the option to accept by<br>speaking to the merchant again. |
| 675 | Altamira0012LiftLowered | The lift remembers its last landing. Boarding the casino or theater transport also<br>leaves the lift at the lower landing. |
| 676 | FlanoirZelosAionisSoliloquySeen | In Flanoir, Lloyd interrupts Zelos as he wonders about the Aionis he ingested and the<br>ring of the pact. |
| 677 | HimaPietroRecoveryAftermathActive | Pietro's recovery scene in Hima persists until he appears in Luin. |
| 678 | TempleOfIceOzetteAttackFollowupRequested | After leaving the Temple of Ice during the Ozette attack, the party reacts on return<br>to lightning in Ozette's direction. |
| 679 | TempleOfLightning0475Rod4112SwitchUsed | Raising or lowering the rod counts as using the switch. The rod's current height is<br>tracked separately. |
| 680 | TrietCompanionSearchReminderSeen | Trying to leave Triet before consulting the oracle prompts Genis to remind Lloyd to<br>search for Raine and the others. |
| 681 | TrietWantedPosterReminderSeen | Trying to leave Triet can also prompt a separate reminder from Genis to inspect<br>Lloyd's wanted poster. |
| 682 | LuinLloydStatueExamined | Examining Lloyd Irving's statue can show the inscription or start the optional<br>conversation with Kratos about Anna's birthplace. |
| 683 | LuinRaineStatueExamined | Raine Sage's inscription describes how she supported the hearts of Luin's people. |
| 684 | LuinSheenaStatueExamined | Sheena Fujibayashi's inscription describes how she saved people from the Desians. |
| 685 | LuinReturnToHimaDecisionSeen | After the infiltration, Raine expects Kvar to increase security and suggests returning<br>to Hima to consult Pietro. |
| 686 | NiflheimPersianBootsReceived | Defeating Living Armor in Niflheim awards the Persian Boots only once. |
| 687 | TrietRuinsExitEarthquakePending | If the party already has the Celsius pact, forming the Efreet pact prompts the<br>discussion of the earthquake and mana flow on leaving Triet Ruins. The discussion<br>clears this flag and advances the Fire Seal quest. |
| 688 | TempleOfIceExitEarthquakePending | If the party already has the Efreet pact, forming the Celsius pact prompts the<br>discussion of the earthquake and mana flow on leaving the Temple of Ice. The<br>discussion clears this flag. |
| 689 | DeadLinkiteTreeExamined | Lloyd examines the Linkite Tree and declares it dead. Nova's caravan dialogue changes<br>once the party has seen the tree. |
| 710 | TempleOfLightning0476EXGemLv2ChestLoweringStarted | Destroying the support starts the Lv. 2 EX Gem chest's fall. The chest stays<br>accessible below on later visits, with its contents tracked separately. |
| 711 | TempleOfLightning0476ThunderScepterChestLoweringStarted | Destroying the support starts the Thunder Scepter chest's fall. The chest stays<br>accessible below on later visits, with its contents tracked separately. |
| 712 | TempleOfLightningDuelHelmOrBattleCloakChestLoweringStarted | Either the Duel Helm or Battle Cloak chest starting to fall sets this flag. Only the<br>Duel Helm chest uses it to restore its position. |
| 713 | TempleOfLightning0476EXGemLv3ChestLoweringStarted | Destroying the support starts the Lv. 3 EX Gem chest's fall. The chest stays<br>accessible below on later visits, with its contents tracked separately. |
| 714 | TempleOfLightning0477BattleCloakChestLanded | The Battle Cloak chest has landed and can be opened. It stays at the lower position on<br>later visits. |
| 800 | TrietRuins0220MemoryGemObtained | Each enemy's Memory Gem can be claimed once. Only receiving the gem counts, so a full<br>inventory leaves the reward available. |
| 801 | ThodaGeyser0008MemoryGemObtained |  |
| 802 | BalacrufMausoleum0508MemoryGemObtained |  |
| 803 | TowerOfMana0364MemoryGemObtained |  |
| 804 | SylvarantBase0269MemoryGemObtained |  |
| 805 | PalmacostaRanch0203MemoryGemObtained |  |
| 806 | AsgardRanch0213MemoryGemObtained |  |
| 807 | Meltokio0466MemoryGemObtained |  |
| 808 | GaoracchiaForest0515MemoryGemObtained |  |
| 809 | TetheAllaBase0253MemoryGemObtained |  |
| 810 | ToizeValleyMine0412MemoryGemObtained |  |
| 811 | TempleOfLightning0477MemoryGemObtained |  |
| 813 | TempleOfDarkness0126MemoryGemObtained |  |
| 816 | LatheonGorge0496MemoryGemObtained |  |
| 819 | Heimdall0481MemoryGemObtained |  |
| 822 | IseliaHumanRanch0194MemoryGemObtained |  |
| 850 | TrietRuins0220MemoryCircleUnlocked | Each Memory Circle records separately whether its save point is unsealed. |
| 851 | ThodaGeyser0009MemoryCircleUnlocked |  |
| 852 | BalacrufMausoleum0508MemoryCircleUnlocked |  |
| 853 | TowerOfMana0366MemoryCircleUnlocked |  |
| 854 | SylvarantBase0270MemoryCircleUnlocked |  |
| 855 | PalmacostaRanch0206MemoryCircleUnlocked |  |
| 856 | AsgardRanch0214MemoryCircleUnlocked |  |
| 857 | Meltokio0467MemoryCircleUnlocked |  |
| 858 | GaoracchiaForest0516MemoryCircleUnlocked |  |
| 859 | TetheallaBase0254MemoryCircleUnlocked |  |
| 860 | ToizeValleyMine0413MemoryCircleUnlocked |  |
| 861 | TempleOfLightning0476MemoryCircleUnlocked |  |
| 863 | TempleOfDarkness0127MemoryCircleUnlocked |  |
| 866 | LatheonGorge0495MemoryCircleUnlocked |  |
| 869 | Heimdall0482MemoryCircleUnlocked |  |
| 871 | IslandRanch0230MemoryCircleUnlocked |  |
| 872 | IseliaHumanRanch0196MemoryCircleUnlocked |  |
| 900 | LongRangeIseliaRegionUnlocked | Long-range Mode in the Iselia region unlocks at the House of Salvation or when the<br>Katz map service fills in the Iselia and Triet area. |
| 901 | LongRangeTrietDesertFlag1 |  |
| 902 | LongRangeOssaMountainsAndIzooldFlag1 |  |
| 903 | LongRangeNEPalmacostaAndHakonesiaPeakFlag1 |  |
| 904 | LongRangeEPalmacostaAndThodaFlag1 |  |
| 905 | LongRangeEPalmacostaAndThodaFlag2 |  |
| 906 | LongRangeELuinAndAsgardFlag1 |  |
| 907 | LongRangeELuinAndAsgardFlag2 |  |
| 908 | LongRangeWLuinAndHimaFlag1 |  |
| 909 | LongRangeKatzIslandFlag1 |  |
| 910 | LongRangeSylvarantRegion10Unlocked | This unnamed region covers 38 map cells in Sylvarant and has no associated discovery<br>stone. The Katz map service unlocks it independently of Katz Island, either through<br>a regional map or the full Sylvarant map. |
| 911 | LongRangeMeltokioRegionFlag1 |  |
| 912 | LongRangeMeltokioRegionFlag2 |  |
| 913 | LongRangeSybakAndNEArchipelagoFlag1 |  |
| 914 | LongRangeSybakAndNEArchipelagoFlag2 |  |
| 915 | LongRangeGaoracchiaAndFlanoirFlag1 |  |
| 916 | LongRangeAltamiraAndYmirFlag1 |  |
| 917 | LongRangeGaoracchiaAndFlanoirFlag2 |  |
| 918 | LongRangeAltamiraAndYmirFlag2 |  |
| 919 | LongRangeAltamiraAndYmirFlag3 |  |
| 920 | LongRangeTheMiningMountainRangeFlag1 |  |
| 921 | LongRangeTheMiningMountainRangeFlag2 |  |
| 922 | LongRangeSybakAndNEArchipelagoFlag3 |  |
| 1000 | SideEventsSuppressed | Optional events pause while story scenes make party members unavailable and resume<br>when normal exploration returns. |
| 1001 | NoblePartyInvitationsReceived | Sebastian delivers royal outfits and invitations in Meltokio. Lloyd must collect his<br>missing outfit. |
| 1002 | NoblePartyAftermathSeen | Lloyd and Zelos discuss the previous evening's party. |
| 1003 | KuchinawaDuelReported | Orochi discusses Kuchinawa's duel challenge in Mizuho, and Sheena reports the details<br>to Tiga. |
| 1005 | KuchinawaDuelComplete | Sheena finishes the duel and gets Corrine's Bell back whether she wins or loses. |
| 1006 | RaineOzetteColdEventStarted | Raine collapses with a fever at Altessa's house and the party splits up to find<br>doctors. |
| 1007 | GenisMithosFlowerTripStarted | Genis and Mithos leave for Fooji to find Fandalia nectar. Lloyd can follow or stay<br>behind. |
| 1008 | GenisMithosFoojiBattleSeen | Lloyd secretly watches Genis and Mithos fight a monster on Fooji during their search<br>for the flower. |
| 1009 | FandaliaFlowerFound | Genis and Mithos find the flower and discuss their friendship before returning to cure<br>Raine. |
| 1010 | RaineOzetteColdCured | The nectar cures Raine's fever whether Lloyd followed Genis and Mithos or stayed<br>behind. |
| 1011 | CorrinePresenceSensedAtMartelTemple | Sheena senses Corrine at Martel Temple and asks to go farther inside. |
| 1012 | MartelTempleCorrineApparitionEnabled | Corrine can appear in the light at Martel Temple once Sheena has sensed Corrine's<br>presence and the bell and party requirements are met. The Verius scene comes later. |
| 1013 | DevilsArmsQuestStarted | Abyssion gives the party Nebilim and Nebilim's Key after they accept his request. |
| 1014 | DevilsArmsPreseaSymptomsDiscussed | Abyssion discusses how the Devil's Arms cause Presea's symptoms. |
| 1015 | DisasterKendamaSellerMet | The party meets the bankrupt kendama seller before deciding whether to buy. |
| 1016 | DevilsArmsVoicesDiscussed | The party discusses how the Devil's Arms choose a person and whisper to them. |
| 1017 | DevilsArmsKotonSearchSuggested | The party learns that Koton may own the last Devil's Arm. |
| 1018 | DevilsArmsPreseaPossessionSceneSeen | Presea recovers from possession and the Necronomicon breaks apart. |
| 1019 | ColiseumReceptionistIntroductionSeen | The receptionist introduces the current party member to the Coliseum before the<br>optional rules explanation and registration. |
| 1020 | TokunagaColiseumInquirySeen | In Meltokio, Tokunaga asks Zelos about someone defeating him at the Coliseum. |
| 1021 | SelesSpottedInMeltokio | Zelos spots Seles in Meltokio while Tokunaga insists she could not be there. |
| 1022 | SelesTravelChallengeStarted | Seles issues her first challenge. The waiting-room conversation later explains that<br>she wants to travel with Zelos. |
| 1023 | SelesTravelChallengeWon | Seles concedes defeat after her first challenge, unlocking the waiting-room<br>conversation. |
| 1024 | ZelosSelesColiseumReunionSeen | In the waiting room, Seles explains her wish to travel with Zelos and he expresses<br>concern for her. |
| 1025 | SelesRevengeChallengeStarted | Seles declares she will avenge her brother and starts the fight. |
| 1026 | SelesRevengeChallengeWon | Seles concedes defeat and Tokunaga explains her grief over her brother's death. |
| 1027 | PrincessRescueSummonsReceived | The king urgently summons the party because Princess Hilda's life is in danger. |
| 1028 | PrincessHostageExchangePlanAgreed | The king explains the plan to exchange Zelos for the princess. The party agrees to the<br>operation at the bridge. |
| 1029 | KateRescuedAtBridge | At Tethe'alla Bridge the party discovers the poisoned hostage is Kate. Raine takes her<br>to Meltokio for treatment. |
| 1030 | ZelosHalfElfPrejudiceDiscussionSeen | Zelos recognizes Kate and his mother's killer as victims of the Pope and says he will<br>stop hating half-elves. |
| 1031 | ZelosPrincessGuardTitleReceived | Zelos earns the Princess Guard title in Gaoracchia before the party returns to report<br>to the king. |
| 1032 | PrincessRescueRoyalAudienceRequested | The party learns Kate is resting and the king requests a visit to the castle. |
| 1033 | PrincessRescueRoyalAudienceComplete | At the royal audience the king confirms the Pope's dismissal, discusses the laws<br>concerning half-elves and announces a celebration. |
| 1034 | PrincessRescueDismissalBeforeBriefingSeen | If Zelos dies before the rescue briefing, the king dismisses the party and Hilda<br>blames them for losing Zelos. |
| 1035 | PrincessRescueMissedExchangeReprimandSeen | If Zelos dies between the briefing and the bridge encounter, the king reproaches the<br>party for missing the exchange. |
| 1036 | PrincessRescueAbandonmentReprimandSeen | If Zelos dies after the bridge encounter but before the rescue, the king reproaches<br>the party for abandoning Hilda. |
| 1037 | PrincessRescueRoyalAudienceAfterZelosDeathSeen | If Hilda is rescued and Zelos dies before the audience, the king thanks the party and<br>agrees to help protect the people. |
| 1038 | AifreadBoatOfferDeclined | Lloyd declines the boat offer in Luin and the seller invites him to reconsider. |
| 1039 | AifreadBoatLeaseSigned | The party pays 3,000 Gald for what turns out to be a boat lease. |
| 1040 | AifreadErrandInitiallyRefused | Lloyd initially refuses Aifread's errand and learns he will owe monthly rent if he<br>declines. |
| 1041 | LloydArrghMeHeartiesTitleReceived | Lloyd earns the Arrgh, Me Hearties title during Aifread's scene in Luin. |
| 1042 | AugusteSearchHouseOfSalvation0081Visited | Each House of Salvation records its own conversation about Auguste. The order of<br>visits determines which of the three clues each house provides. |
| 1043 | AugusteSearchHouseOfSalvation0083Visited |  |
| 1044 | AugusteSearchHouseOfSalvation0084Visited |  |
| 1045 | SpirituasRingPilgrimClueHeard | The first clue concerns Spiritua's ring and the pilgrim descended from the Seven<br>Saints. |
| 1046 | AugusteOfferingPilgrimageClueHeard | The second clue identifies High Priest Auguste and his plan to offer Spiritua's<br>treasure at the end of his pilgrimage. |
| 1047 | AugusteAtThodaDockReported | The last clue places Auguste near Thoda Dock, at the House of Salvation where<br>Aifread asked him to go. |
| 1048 | SpirituasRingReceived | The party receives Spiritua's Ring during Auguste's conversation about Aifread at<br>Thoda Dock. |
| 1049 | AifreadsLetterReceived | The party receives Aifread's Letter in Hima and directions to Izoold. |
| 1050 | AifreadDebtFundraisingStarted | In Izoold, Lyla sends Max with the party to Hakonesia Peak to raise money for the debt<br>by selling to Koton. |
| 1051 | AifreadDebtMoneyRaised | At Hakonesia Peak, Koton pays Max the agreed 100,000,000 Gald and the party returns to<br>Lyla. |
| 1052 | AifreadDebtRepaid | Max pays Lyla in Izoold and she confirms the debt is settled. |
| 1053 | AifreadsHatReceived | In an unused ending to Max's story in Izoold, the party receives Aifread's Hat. |
| 1054 | IgaguriMoaningReported | Orochi reports moaning from the unconscious chief's house in Mizuho. |
| 1055 | IgaguriTempleInvestigationStarted | The party hears Igaguri counting missing guardians and decides to investigate the<br>Temple of Lightning. |
| 1056 | IgaguriVoiceHeardAtLightningTemple | Sheena recognizes Igaguri's counting voice at the Temple of Lightning and Lloyd<br>suggests going farther inside. |
| 1057 | IgaguriSpiritReturnedToMizuho | Igaguri's spirit goes ahead to Mizuho and the party follows. |
| 1058 | SheenaIgaguriReunionSeen | Sheena reunites with the awakened Igaguri and the party leaves them alone together. |
| 1059 | SheenaSuccessionRitualStarted | Sheena stays in Mizuho overnight on the chief's orders. The Successor title comes at<br>the subsequent ceremony. |
| 1060 | SheenaSuccessorTitleReceived | Sheena earns the Successor title after Igaguri entrusts her to the party. |
| 1061 | IgaguriGuardiansExplained | The party learns about the twelve guardians, the three given to Sheena and why<br>Igaguri's spirit was searching for the missing ones. |
| 1062 | TabathaMineExcursionStarted | The party chooses who stays at Altessa's house so Tabatha can ride a Rheaird to Toize<br>Valley Mine. |
| 1063 | TabathaExsphereVoicesSceneSeen | In the mine, Tabatha explains the living Exspheres' loneliness and Presea resolves to<br>understand them. |
| 1064 | TabathaMineExcursionComplete | Back at Altessa's house, Presea reflects on the futility of hatred. The companion<br>who stayed behind rejoins the party. |
| 1065 | SybakLostChildSearchStarted | The party agrees to find a lost child's mother in Sybak. |
| 1066 | SybakLostChildReunited | Soldiers find the child's mother in Sybak and Zelos offers her work at his house. |
| 1067 | PalmacostaAcademyChallengeOffered | Genis hears the academy challenge in Palmacosta. Both accepting and declining it count. |
| 1068 | PalmacostaAcademyStudySessionRequested | Accepting the challenge or trying again leads to intensive training with Raine. |
| 1069 | GenisHonorRollTitleReceived | Genis earns the Honor Roll title at the end of the Palmacosta academy exam. |
| 1070 | AsgardFakeChosenExposed | Both choices about showing mercy lead to the same outcome in Asgard. The party exposes<br>the impostors, returns the donations and agrees to stay overnight. |
| 1071 | BalacrufFakeChosenEncounterSeen | The impostors leave Balacruf for another city, and the party debates whether they are<br>bad people. |
| 1072 | LuinFakeChosenMercySceneSeen | In Luin, Colette releases Christopher and asks him to stop his brother's fraud. |
| 1073 | FakeChosenDefendedColette | In Asgard, the impostors defend Colette from blame for the failed regeneration and thank<br>her for saving Christopher. |
| 1074 | KratosPalmacostaSwordLessonBlocked | Blocks Kratos's first Palmacosta sword lesson independently of lesson completion, story<br>progress, party membership and orienteering. |
| 1075 | KratosPalmacostaSwordLessonComplete | Kratos points out a weakness in Lloyd's two-sword style before they return to<br>Palmacosta. |
| 1076 | KratosAsgardSwordLessonStarted | A stay at the Asgard inn starts Kratos's next lesson. Completion is tracked separately. |
| 1077 | KratosAsgardSwordLessonComplete | Lloyd compares Kratos to a big brother before they return to Asgard. |
| 1078 | KratosLuinSwordLessonStarted | Lloyd accepts Kratos's offer to practice in Luin. |
| 1079 | KratosLuinSwordLessonComplete | Kratos teaches Lloyd to pause and breathe when frustrated before they return to Luin. |
| 1080 | KratosHimaSwordLessonStarted | Lloyd accepts Kratos's offer of a lesson in Hima. |
| 1081 | KratosHimaSwordLessonComplete | Lloyd thanks Kratos as his master after their final lesson and returns to Hima. |
| 1082 | KratosSybakVisitsReported | A Sybak resident reports seeing Kratos enter the academy. Lloyd can then investigate. |
| 1083 | KratosSybakInvestigationChosen | Lloyd chooses to investigate Kratos's visits through the academy's rear entrance. |
| 1084 | KratosAdamantiteRefiningReported | In Sybak, Kate says Kratos repaired an Ancient War machine and made adamantite. |
| 1085 | KratosAionisFirewoodSearchReported | In Ozette, the party hears that Kratos seeks wood that burns hot enough to melt Aionis.<br>Lloyd's response comes afterward. |
| 1086 | KratosCastleExitSeen | Lloyd sees Kratos leave Meltokio Castle before deciding whether to follow him. |
| 1087 | KratosCastlePursuitChosen | Lloyd chooses to follow Kratos from the castle. |
| 1088 | KratosSacredWoodConfrontationSeen | In Meltokio, Lloyd confronts Kratos about sacred wood and Aionis. Kratos urges him to<br>cure Colette quickly. |
| 1089 | AltessaRecoveryVisitStarted | The guard asks the party to avoid tiring Altessa and leads them inside his house. |
| 1090 | AltessaAionisRecoveryAdviceHeard | While recovering, Altessa explains how Aionis converts mana and suggests asking Kratos<br>or Pronyma where to find it. |
| 1091 | ZelosKratosSecretConversationSeen | At Altessa's house, Zelos speaks privately with Kratos and denies it when Lloyd arrives. |
| 1092 | KratosManaLeafAppealRevealed | Heimdall's elder reveals that Kratos begged the elves to give the party Mana Leaf Herb. |
| 1102 | YuanSearchInHimaSeen | In Hima, Yuan says he is searching for something important but refuses to explain. |
| 1103 | YuansEngagementRingFound | At Fooji, Raine reads ancient elven letters on the engagement ring. Sheena recognizes it<br>as the object Yuan was seeking. |
| 1104 | YuansEngagementRingReturned | At Palmacosta Ranch, Yuan thanks Lloyd for returning his ring. The party discusses Yuan<br>and Martel. |
| 1105 | ZelosMaskedSwordsmanTitleReceived | Zelos receives the Masked Swordsman title in Meltokio. |
| 1106 | AltamiraMascotDebutStarted | Both the Klonoa mascot substitution and the presentation in Altamira count. The Dream<br>Traveler title is tracked separately. |
| 1107 | PreseaDreamTravelerTitleReceived | Presea receives and equips the Dream Traveler title during the Altamira costume scene. |
| 1108 | RegalCookingChallengeStarted | In Meltokio, Regal accepts the cooking challenge and learns the stew recipe before going<br>to the contest. |
| 1109 | RegalCookingChallengeGoodDishEnding | Regal's dish wins praise in Meltokio. His rival admits he overestimated his skill. |
| 1110 | RegalCookingChallengeBadDishEnding | Regal serves a dish with a demonic flavor. His rival flees and Raine laughs. |
| 1111 | RegalGodOfTheKitchenTitleReceived | Regal earns the God of the Kitchen title at the end of the Meltokio cooking contest. |
| 1112 | ColetteMaidJobStarted | Colette agrees to stand in for the maid before starting work at Meltokio Castle. |
| 1113 | ColetteMaidJobComplete | Colette reports praise for her work, a raise and new clothes. She equips the Maid title. |
| 1131 | GenisCrowleyLessonComplete | Crowley teaches Genis Meteor Storm in Heimdall. Genis earns the Mana Master title. |
| 1146 | LevinLocationReported | A prisoner in Meltokio explains Levin's influence on Regal's fighting style and points<br>the party to the hot spring before Lloyd decides whether to visit. |
| 1147 | LevinVisitAgreed | Lloyd agrees to visit Levin to help Regal overcome his hesitation. |
| 1148 | RegalLevinReunionSeen | At the hot spring, Levin and Lloyd reassure Regal about his vow to avoid fighting with<br>his hands. |
| 1149 | PreseaRalphReunionSeen | In Ozette, Ralph offers to tell Presea about Sieg and encourages her to trust her<br>companions. |
| 1150 | SandWormSightingHeard |  |
| 1151 | CursedSwordRumorHeard |  |
| 1152 | CaravanRoaming |  |
| 1153 | RaineMonsterCollectorTitleReceived | Raine earns the Monster Collector title from Nova's caravan. |
| 1155 | TigaMaxwellClueHeard | In Mizuho, Tiga connects Maxwell with the floating city and its Stone of Power. The<br>party agrees to search for it. |
| 1156 | MaxwellStoneInscriptionRead | The party first reads the inscription asking for proof of the elements in Exire, with or<br>without prior knowledge of the stone. |
| 1157 | MaxwellSummonedAtExire | Maxwell appears in Exire when all four elemental jewels are equipped. Continuing<br>requires a pact with Origin. |
| 1158 | MaxwellChallengeStarted | The challenge starts before the party must put Sheena in the active formation to battle<br>Maxwell. The pact is tracked separately. |
| 1159 | KotonCollectorsBookConversationSeen | At Hakonesia Peak, Koton notices Genis's book and introduces the collector challenge.<br>Completing the collection is tracked separately. |
| 1160 | GenisItemCollectorTitleReceived | Genis earns the Item Collector title for completing the collection at Hakonesia Peak. |
| 1161 | GenisBrotherlyLoveTitleReceived | Genis earns the Brotherly Love title in Iselia. |
| 1162 | RaineClassroomFarewellDiscussed | Raine says she came to say goodbye to her classroom in Iselia. She explains this only<br>the first time the subject comes up. |
| 1163 | FirstIseliaClassroomDepartureSeen | Leaving the Iselia classroom at story stages 202000 through 301000 prompts the early<br>farewell. Brotherly Love comes later. |
| 1165 | NoisheProtozoanNatureExplained | In Heimdall, Elan identifies Noishe as an ancient protozoan and asks Lloyd to bring him<br>back. |
| 1170 | GenisFigurineCollectorTitleReceived | Genis earns the Figurine Collector title in Asgard. |
| 1171 | DirkFigurineCraftingIntroduced | Dirk explains how to project thoughts onto pellets for the Figurine Book before the<br>first optional crafting attempt. |
| 1172 | PreseaJanetFirstConversationSeen | In Meltokio, Presea encourages Janet to keep practicing music. Her wording depends on<br>whether the party knows Horace. |
| 1173 | PreseaJanetFirstVisitAftermathSeen | Lloyd can ask Presea about Janet's resemblance or leave without asking. Either choice<br>ends the first visit. |
| 1174 | PreseaJanetSecondVisitComplete | The second visit to Janet ends whether the party discusses the song or leaves<br>immediately. |
| 1175 | PreseaJanetReunionAftermathSeen | Lloyd and Presea discuss the joy and pain of Janet remembering her. |
| 1176 | PreseaHoraceConversationSeen | In Sybak, Presea recognizes Horace and his sister Janet but keeps her own identity<br>secret. |
| 1177 | PreseaHoraceVisitAftermathSeen | The visit ends whether Lloyd asks why Presea hides the truth from Horace or simply<br>leaves. |
| 1178 | RaineSisterlyLoveTitleReceived | Raine earns the Sisterly Love title in Triet after discussing her care for Genis. |
| 1185 | PreseaOstracismInOzetteSeen | Wells calls Presea a monster and wants the party to remove her from Ozette.<br>Either response counts. |
| 1186 | PreseaMatureKidTitleReceived | In Altamira, Wells apologizes for driving Presea away, and she earns the Mature Kid<br>title. |
| 1187 | PuninjaNotebookRequestKnown | Both the request for Puninja's lost account book at the Mizuho shop and its return at<br>the well set this flag. The reward is tracked separately. |
| 1188 | PuninjaSecretNotebookReceived | Returning the lost account book in Mizuho always earns the Secret Notebook. |
| 1189 | PinkPearlRingReceived | Joshua gives the party the Pink Pearl Ring in Sybak. |
| 1190 | AltamiraLostDaughtersRequestHeard | The mother in Altamira explains that her daughters are missing before Lloyd decides<br>whether to help. |
| 1191 | AltamiraLostDaughtersSearchAccepted | Lloyd agrees to search Altamira for the missing daughters. |
| 1192 | AltamiraBethFirstReturnRequestHeard | Beth promises to return to her mother. She needs another reminder before she goes. |
| 1193 | AltamiraBethReturnedToMother | Beth returns to her mother after another request. |
| 1194 | AltamiraBethRepeatRequestHintHeard | The mother explains that Beth may need several reminders to come back. |
| 1195 | AltamiraDianaReturnedToMother | Diana agrees to return to her mother when a charming man is present. |
| 1197 | AltamiraMaryReturnedToMother | Mary agrees to go home once everyone else has returned. |
| 1198 | AltamiraJoReturnedToMother | Jo agrees to return to her mother. |
| 1199 | AltamiraLostDaughtersReunited | The mother confirms that all her daughters have returned and arranges a reward at the<br>hotel. The party picks up the swimsuits separately. |
| 1200 | LloydBeachBoyTitleReceived | Lloyd earns the Beach Boy title in Altamira before choosing his companions. |
| 1201 | AltamiraBeachOutingComplete | After the third companion interaction, the party restores its roster, costumes, leader<br>and Lloyd's title before returning to the hotel. |
| 1202 | TrietKratosWarDiscussionSeen | During the night in Triet, Kratos and Lloyd discuss whether human conflict can end and<br>Lloyd's resolve to work toward that goal. |
| 1203 | RosaMoneyDeliveryRequested | In Altamira, Rosa asks the party to take money to Joshua before Lloyd decides whether to<br>accept. |
| 1204 | RosaMoneyDeliveryAccepted | Lloyd accepts 5,000 Gald from Rosa in Altamira and agrees to report back to her in<br>Meltokio. |
| 1205 | JoshuaRefusedRosasMoney | In Sybak, Joshua refuses Rosa's money as charity. Lloyd agrees to return it. |
| 1206 | RosasForcedEngagementRevealed | In Meltokio, the party returns the 5,000 Gald and learns Rosa was forced to marry<br>Cromwell to repay her parents' debt. |
| 1207 | JoshuaToldOfRosasEngagement | Lloyd tells Joshua about Rosa's sacrifice in Sybak. Joshua leaves for Cromwell's house. |
| 1208 | JoshuaMoneyReturnOnlyEndingChosen | Lloyd tells Joshua only that he returned the money. Joshua stays in Sybak to focus on<br>his studies. |
| 1209 | JoshuaRosaReunited | After reuniting in Meltokio, Joshua and Rosa thank the party and discuss Joshua resuming<br>his studies. |
| 1210 | JoshuaPinkPearlRingReturned | In Sybak, Sheena gives Joshua the Pink Pearl Ring as a keepsake of Rosa, removing it<br>from the party's inventory. |
| 1211 | RaineAsgardMayorAudienceRequested | Aisha asks Raine to visit Asgard's mayor, and the party goes to his house. |
| 1212 | RaineAsgardDanceAgreed | Raine agrees to perform the ceremonial dance again in Asgard, and the party goes to the<br>dais. |
| 1213 | RaineMaidenTitleReceived | Raine earns the Maiden title after the dance in Asgard. |
| 1214 | DogBobNamed | Each of the thirty dogs counts once Colette names it while leading the party. |
| 1215 | DogLuluNamed |  |
| 1216 | DogHalNamed |  |
| 1217 | DogMurryNamed |  |
| 1218 | DogTeddyNamed |  |
| 1219 | DogPepeNamed |  |
| 1220 | DogKennyNamed |  |
| 1221 | DogKittyNamed |  |
| 1222 | DogBinkyNamed |  |
| 1223 | DogCaramelNamed |  |
| 1224 | DogMonmonNamed |  |
| 1225 | DogSimonNamed |  |
| 1226 | DogCocoNamed |  |
| 1227 | DogCookieNamed |  |
| 1228 | DogBooNamed |  |
| 1229 | DogRockieNamed |  |
| 1230 | DogPoochiNamed |  |
| 1231 | DogPennyNamed |  |
| 1232 | DogTiggyNamed |  |
| 1233 | DogBunzNamed |  |
| 1234 | DogPookieNamed |  |
| 1235 | DogChibiNamed |  |
| 1236 | DogPuddingNamed |  |
| 1237 | DogSammyNamed |  |
| 1238 | DogKalcyNamed |  |
| 1239 | DogChappyNamed |  |
| 1240 | DogTurbieNamed |  |
| 1241 | DogLuckyNamed |  |
| 1242 | DogChuchuNamed |  |
| 1243 | DogCammyNamed |  |
| 1244 | NiflheimCursedBookRumorHeard | On first inspecting the sealed book in Sybak, the party hears it leads to Niflheim.<br>Origin's warning comes later. |
| 1245 | OriginNiflheimEntryWarningHeard | Origin warns the party it may become trapped in the book before the choice to enter or<br>ask for help. |
| 1246 | NiflheimEntered | Set just before the party enters Niflheim from Sybak, including on direct reentry. |
| 1247 | NiflheimDestructionAftermathSeen | After the book is destroyed, Origin confirms it can no longer harm anyone. The party<br>reflects on human evil. |
| 1248 | NiflheimSoulfireRulesExplained | Origin explains how to strengthen Soulfire and burn the book in Niflheim. He warns of<br>the danger if the flame dies. |
| 1249 | NiflheimWorldRulesConfrontationSeen | An unseen speaker demands that outsiders obey Niflheim's rules, and Presea remarks on<br>the danger of the book. |
| 1250 | NiflheimSoulfireProtectionDiscussed | Lloyd's companion reassures him that Soulfire protects the party from monsters. |
| 1251 | NiflheimMultipleSealedMonstersRevealed | Another enemy opposes burning the book, revealing that it holds more than one monster. |
| 1252 | NiflheimHellKnightDefeated | The party defeats the Hell Knight in Niflheim. Losing this battle ends the game. |
| 1253 | NiflheimLivingArmorDefeated | The party defeats Living Armor before deciding whether to burn Soulfire. |
| 1254 | NiflheimFinaleAftermathPending | Victory over Living Armor leaves the finale pending until the aftermath of the book's<br>destruction in Sybak. The victory flag persists. |
| 1255 | NiflheimBookBurned | The party chooses to burn Soulfire after defeating Living Armor. |
| 1256 | ClaraRestoredToHuman | Raine restores Clara's human form in Izoold, and Clara confirms she is back to normal. |
| 1257 | LloydStayedDuringFlowerTrip | Lloyd stays at Altessa's house and lets Genis and Mithos go alone to find Fandalia<br>flowers. |
| 1258 | HotSpringReceptionIntroduced | The first reception visit counts even when the hot spring is closed for maintenance. No<br>bath is required. |
| 1259 | HotSpringFirstMensBathSeen | The first men's bath ends with a suggestion that the women bathe next. |
| 1260 | HotSpringRepeatMensBathSeen | During a later men's bath, the group jokes about what Zelos is thinking. The peeping<br>incident is tracked separately. |
| 1261 | HotSpringPeepingIncidentSeen | Colette and Sheena receive titles during the peeping incident. Lloyd earns Peeping Tom<br>at the end. |
| 1262 | AnnasLuinBirthplaceRevealed | Kratos thanks Lloyd for rebuilding Luin, Anna's birthplace. They vow to protect it. |
| 1263 | ColetteStayedBehindForTabathaMineTrip | The chosen companion stays at Altessa's house to lend Tabatha a Rheaird and rejoins<br>the party after the mine trip. |
| 1264 | GenisStayedBehindForTabathaMineTrip |  |
| 1265 | RaineStayedBehindForTabathaMineTrip |  |
| 1266 | SheenaStayedBehindForTabathaMineTrip |  |
| 1267 | ZelosStayedBehindForTabathaMineTrip |  |
| 1268 | RegalStayedBehindForTabathaMineTrip |  |
| 1269 | KotonDevilsArmExchangeComplete | At Hakonesia Peak, Koton gives the party Heart of Chaos. They prepare to return to the<br>Temple of Darkness. |
| 1270 | AbyssionFinalMeetingStarted | Abyssion asks for the collected Devil's Arms at the Temple of Darkness before the final<br>battle. |
| 1271 | SandWormSoulEaterRewardReceived | The party receives Soul Eater after the Sand Worm battle. This reward flag is set before<br>the Devil's Arm acquisition flag. |
| 1272 | NiflheimBookDestructionComplete | After Origin's finale in Sybak, the pending aftermath clears and the book's destruction<br>is marked complete just before the library scene resumes. |
| 1273 | GenisKatzCostumeSearchStarted | In Meltokio, Genis asks the party to bring a Katz to Vice, starting the costume search. |
| 1274 | KatzElderVisitSuggested | The Katz in Meltokio refuse to help Noah's friend and direct Genis to the elder without<br>revealing the village's location. |
| 1275 | KatzDisguiseReceived | The Katz Village elder gives Genis the suit Noah wore to hunt Katz so Genis can fool<br>him. The title comes later. |
| 1276 | GenisKatzKatzKatzTitleReceived | Genis earns the Katz Katz Katz title in Meltokio. |
| 1277 | CacaoChocolatRescuePromiseSeen | In Palmacosta, Lloyd promises Cacao that the party will rescue Chocolat. |
| 1278 | CacaoMarbleDeathReported | The party tells Cacao about Marble's fate and Chocolat's transfer to another ranch.<br>Lloyd renews his promise to rescue Chocolat. |
| 1279 | MithosLinkiteTreeConversationSeen | At Altessa's house, Mithos discusses the extinct Linkite Tree with the party and offers<br>to help. |
| 1280 | TrietRuins0219SpiritBottlePickupTaken | Collecting the Spirit Bottle in Triet Ruins prevents a second pickup. |
| 1281 | Meltokio0468ElixirPickupTaken | Collecting the Elixir in Meltokio prevents a second pickup. |
| 1283 | LatheonGorge0496ElixirPickupTaken | Collecting the Elixir in Latheon Gorge prevents a second pickup. |
| 1284 | CandyAtThodaDockMet | Both encounters with Candy at Thoda Dock count. After Regal's identity is revealed, the<br>conversation can cover Lezareno's annual turnover. |
| 1285 | NiflheimBookDestructionRequested | In Heimdall, an elf explains the cursed book and the Sacred Stone and asks Lloyd to burn<br>the book before the evils inside escape. |
| 1286 | EvilEyeDevilsArmObtained | The party receives Evil Eye. Several Devil's Arms may be awarded in succession. |
| 1287 | SoulEaterDevilsArmObtained | Soul Eater counts as one Devil's Arm in Flanoir. Without Evil Eye or Disaster, the<br>dialogue names Soul Eater alone. The Sand Worm reward is recorded first. |
| 1288 | NebilimDevilsArmObtained | The party receives Nebilim and Nebilim's Key in Flanoir. The start of the quest is<br>tracked separately. |
| 1289 | DisasterDevilsArmObtained | The party buys Disaster from the kendama seller. Meeting the seller is tracked<br>separately. |
| 1290 | FafnirDevilsArmObtained | Each Devil's Arm counts toward the collection once the party receives it. |
| 1291 | GatesOfHellDevilsArmObtained |  |
| 1292 | DiablosDevilsArmObtained |  |
| 1293 | ApocalypseDevilsArmObtained |  |
| 1294 | HeartOfChaosDevilsArmObtained | Receiving Heart of Chaos at Hakonesia Peak also completes Koton's exchange. |
| 1731 | TrietExitReminderSuppressed | Either exit reminder from Genis in Triet suppresses further reminders until the oracle<br>reveals the location of the ruins. |
| 1800 | ZelosFlirtSlot00Used | Zelos's Personal skill uses shared slots across towns. Each records whether he has<br>already used the corresponding flirt or gift interaction. |
| 1801 | ZelosFlirtSlot01Used |  |
| 1802 | ZelosFlirtSlot02Used |  |
| 1803 | ZelosFlirtSlot03Used |  |
| 1804 | ZelosFlirtSlot04Used |  |
| 1805 | ZelosFlirtSlot05Used |  |
| 1806 | ZelosFlirtSlot06Used |  |
| 1807 | ZelosFlirtSlot07Used |  |
| 1808 | ZelosFlirtSlot08Used |  |
| 1809 | ZelosFlirtSlot09Used |  |
| 1810 | ZelosFlirtSlot10Used |  |
| 1811 | ZelosFlirtSlot11Used |  |
| 1812 | ZelosFlirtSlot12Used |  |
| 1813 | ZelosFlirtSlot13Used |  |
| 1814 | ZelosFlirtSlot14Used |  |
| 1815 | ZelosFlirtSlot15Used |  |
| 1816 | ZelosFlirtSlot16Used |  |
| 1817 | ZelosFlirtSlot17Used |  |
| 1818 | ZelosFlirtSlot18Used |  |
| 1819 | ZelosFlirtSlot19Used |  |
| 1820 | ZelosFlirtSlot20Used |  |
| 1821 | ZelosFlirtSlot21Used |  |
| 1822 | ZelosFlirtSlot22Used |  |
| 1823 | ZelosFlirtSlot23Used |  |
| 1824 | ZelosFlirtSlot24Used |  |
| 1825 | ZelosFlirtSlot25Used |  |
| 1826 | ZelosFlirtSlot26Used |  |
| 1827 | ZelosFlirtSlot27Used |  |
| 1828 | ZelosFlirtSlot28Used |  |
| 1829 | ZelosFlirtSlot29Used |  |
| 1830 | ZelosFlirtSlot30Used |  |
| 1831 | ZelosFlirtSlot31Used |  |
| 1832 | ZelosFlirtSlot32Used |  |
| 1833 | ZelosFlirtSlot33Used |  |
| 1834 | ZelosFlirtSlot34Used |  |
| 1835 | ZelosFlirtSlot35Used |  |
| 1836 | ZelosFlirtSlot36Used |  |
| 1850 | ZelosFlirtAllComplete | Leaving a town updates its completion from Zelos's interactions. Towns count toward<br>completion in Sylvarant and Tethe'alla, and both worlds count toward overall completion. |
| 1851 | ZelosFlirtSylvarantComplete |  |
| 1852 | ZelosFlirtTetheAllaComplete |  |
| 1853 | ZelosFlirtIseliaComplete |  |
| 1854 | ZelosFlirtTrietComplete |  |
| 1855 | ZelosFlirtIzooldComplete |  |
| 1856 | ZelosFlirtPalmacostaComplete |  |
| 1857 | ZelosFlirtAsgardComplete |  |
| 1858 | ZelosFlirtLuin0447Complete |  |
| 1859 | ZelosFlirtLuin0449Complete |  |
| 1860 | ZelosFlirtLuin0452Complete |  |
| 1861 | ZelosFlirtLuin0455Complete |  |
| 1862 | ZelosFlirtHimaComplete |  |
| 1863 | ZelosFlirtMeltokioComplete |  |
| 1864 | ZelosFlirtSybakComplete |  |
| 1865 | ZelosFlirtOzetteComplete |  |
| 1866 | ZelosFlirtAltamiraComplete |  |
| 1867 | ZelosFlirtFlanoirComplete |  |
| 1868 | ZelosFlirtHeimdallComplete |  |
| 1869 | ZelosFlirtExireComplete |  |
| 1870 | ZelosFlirtHouseOfSalvation0081Complete |  |
| 1871 | ZelosFlirtThodaDockComplete |  |
| 1873 | ZelosFlirtHouseOfSalvation0084Complete |  |
| 1874 | ZelosFlirtHotSpringComplete |  |
| 1875 | ZelosFlirtHouseOfGuidance0091Complete |  |
| 1876 | ZelosFlirtSEAbbeyComplete |  |
| 1877 | ZelosFlirtHouseOfGuidance0093Complete |  |
| 1878 | ZelosFlirtThodaGeyserComplete |  |
| 1879 | ZelosFlirtBalacrufMausoleumComplete |  |
| 1880 | ZelosFlirtMizuhoComplete |  |

## Field0006StoryStage (u32)

Thoda's dog-naming debug menu.

| Value | Name | Notes |
|---|---|---|
| 1208001 | DogFlagsDebugMenu | Only this story value opens the menu before the usual dog count and title check. The<br>option to mark every dog as named sets all thirty flags. |

## Field0221StoryStage (u32)

A pact preset in the Fire Temple debug menu at Triet Ruins.

| Value | Name | Notes |
|---|---|---|
| 10002000 | CelsiusPactDebugPreset | The Celsius preset sets this stage and marks the pact with Celsius as complete. |

## Field0351StoryStage (u32)

Bottle test presets on the Ossa Trail.

| Value | Name | Notes |
|---|---|---|
| 100 | DarkBottleTestPreset | The Dark Bottle test is the third option. The fourth option restores the normal<br>value of zero. |
| 200 | HolyBottleTestPreset | The Holy Bottle test is the second option. |

## Field0370StoryStage (u32)

Local stages for the alternate sequence at Dirk's house. These share values with the<br>Palmacosta story.

| Value | Name | Notes |
|---|---|---|
| 1601000 | DirkFoundAlive | Lloyd mistakes Dirk for dead until Dirk scolds him. The main story uses this value<br>for arriving at the Palmacosta docks. |
| 1602000 | GenisKeyCrestRepairNightAgreed | The party returns after agreeing to make Genis's Key Crest that night. |
| 1603000 | GenisKeyCrestFittedAndDepartureComplete | Dirk fits Genis's Key Crest and explains that it strengthens his spells. They<br>exchange a Dwarven Vow in farewell. |

## Field0371StoryStage (u32)

Local stages for the overnight repairs at Dirk's house.

| Value | Name | Notes |
|---|---|---|
| 1601000 | DirkFoundAlive | Finding Dirk alive leads to the discussion of the overnight repairs. |
| 1602000 | GenisKeyCrestRepairNightAgreed | After discussing the Desians' damage and why Lloyd wants to follow Colette, Dirk<br>agrees to stay up making Genis's Key Crest with Lloyd's help. The main story uses<br>this value for the Palmacosta potion dispute. |
| 1603000 | GenisKeyCrestFittedAndDepartureComplete | The fitting and farewell at Dirk's house complete this sequence. |
