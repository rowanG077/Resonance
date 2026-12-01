## Fields

| Field | Notes |
|---|---|
| World | Before entering shared field 238, each overworld landmark sets its selector<br>(151..159). Both exit events registered under key 1000 test selectors<br>independently and return to the corresponding landmark. Entry and exit leave<br>the selectors set. The stone tests bits 151..157 before announcing<br>Long-range Mode and setting separate permanent region flags. |
| 0006, 0007, 0008, 0009, 0011, 0013, 0014, 0015 |  |
| 0016 | Altamira 16 records beach participants from either of the two preselected<br>companions or from a direct choice. The selection determines rewards and which<br>beach actors appear in field 14. Participation alone does not establish title<br>ownership. |
| 0033, 0034, 0068, 0071, 0075, 0076, 0077, 0078, 0081, 0082, 0083, 0084, 0089, 0091, 0092, 0093, 0095, 0096, 0097, 0111, 0112, 0115, 0116, 0117, 0118, 0125 |  |
| 0126 | Using Darkness on any light 2101..2105 restores all five and clears bits<br>151..155. It then sets the target bit, changes the scenery and disables ring<br>contact with that light. Nearby baby Shadows stop there only while the bit is<br>clear. Extinguishing the light removes it as their obstacle. Entry restores the<br>current selection.<br>Using Darkness on either linked block resets all four pairs, marks that pair<br>movable (156..159), replaces it with movable scenery and starts its monitor. The<br>monitor records discrete positions and updates the coupled actor. Entry restores<br>the pair's mode and applies its stored displacement only when movable. Each pair<br>uses two consecutive bits with weights 150 and 300 for offsets 0, 150, 300 and<br>450. |
| 0128, 0129 |  |
| 0130 | Passages from the hub, corridor and room 135 set the layout before entering 133.<br>Leaving clears it. Room 133 checks both layouts independently, each with its own<br>scenery, collision, enemies and corridor exits. Chest flags are separate.<br>In Derris, bits 161..163 select landings at Z 0/1004/2010 in rooms 131/132 and<br>corresponding scenery and camera bounds in hub 130. Returning usually clears the<br>other two bits. Some hub and portal entries set only one, so each bit is checked<br>independently. They track the current layout only. |
| 0131, 0132 | Before entering corridor 134, each passage selects a layout for the scenery,<br>collision and return route. Corridor 134 checks each selector independently.<br>Returning clears the bit. Each treasure has a separate opened flag.<br>In Derris, bits 161..163 select landings at Z 0/1004/2010 in rooms 131/132 and<br>corresponding scenery and camera bounds in hub 130. Returning usually clears the<br>other two bits. Some hub and portal entries set only one, so each bit is checked<br>independently. They track the current layout only. |
| 0133 | Before entering corridor 134, each passage selects a layout for the scenery,<br>collision and return route. Corridor 134 checks each selector independently.<br>Returning clears the bit. Each treasure has a separate opened flag.<br>Passages from the hub, corridor and room 135 set the layout before entering 133.<br>Leaving clears it. Room 133 checks both layouts independently, each with its own<br>scenery, collision, enemies and corridor exits. Chest flags are separate.<br>In Derris, bits 161..163 select landings at Z 0/1004/2010 in rooms 131/132 and<br>corresponding scenery and camera bounds in hub 130. Returning usually clears the<br>other two bits. Some hub and portal entries set only one, so each bit is checked<br>independently. They track the current layout only. |
| 0134 | Before entering corridor 134, each passage selects a layout for the scenery,<br>collision and return route. Corridor 134 checks each selector independently.<br>Returning clears the bit. Each treasure has a separate opened flag.<br>Passages from the hub, corridor and room 135 set the layout before entering 133.<br>Leaving clears it. Room 133 checks both layouts independently, each with its own<br>scenery, collision, enemies and corridor exits. Chest flags are separate. |
| 0135 | Passages from the hub, corridor and room 135 set the layout before entering 133.<br>Leaving clears it. Room 133 checks both layouts independently, each with its own<br>scenery, collision, enemies and corridor exits. Chest flags are separate. |
| 0136 |  |
| 0138 | Known uses of shared session bits in Altessa's House 0138.<br>Departing for Ozette Cold clears bit 199. Its meaning when set is unknown. |
| 0139 | Known uses of shared session bits in Altessa's House 0139.<br>The recovery conversation clears bit 198. Its meaning when set is unknown. |
| 0143, 0152, 0155, 0156, 0168, 0169, 0170, 0171, 0193, 0197, 0198, 0200, 0201 |  |
| 0202 | Entry restores paths and locked blocks in room 202. Enabling a path creates<br>its scene actor, removes the blocking collision actors and sets its bit.<br>Reversing the path removes the scene actor, restores collision and clears<br>the bit. Actor 1013 handles the all-paths-off layout separately.<br>Monitor 5100 replaces each block at a socket with its fixed collision actor<br>and sets the corresponding bit. Each block and socket is checked independently.<br>Socket directions refer to the local coordinate cross. |
| 0203, 0205 |  |
| 0206 | Radar in room 206 creates an ambush only if its bit is clear and the local<br>selector matches. Each starts formation 20 in arena 79. The bit alone does not<br>establish victory.<br>Successful pickups set separate radar suppression and permanent treasure<br>flags. A full inventory leaves suppression clear. The radar checks the flag<br>independently of current inventory. |
| 0208, 0210 |  |
| 0211 | Asgard stores each team assignment at 150 + character ID * 3. The first<br>bit selects team A when clear or B when set. The next two bits have<br>weights 2 and 1 for slots 1 through 3. Setup and debug presets assign<br>teams. Room 215 skips IDs 6, 7 and 8 when restoring teams, including<br>Regal's debug assignment. |
| 0213, 0214, 0215 |  |
| 0217 | Asgard stores each team assignment at 150 + character ID * 3. The first<br>bit selects team A when clear or B when set. The next two bits have<br>weights 2 and 1 for slots 1 through 3. Setup and debug presets assign<br>teams. Room 215 skips IDs 6, 7 and 8 when restoring teams, including<br>Regal's debug assignment. |
| 0218, 0220, 0226, 0227, 0228, 0229, 0230, 0232, 0236, 0237 |  |
| 0238 | Before entering shared field 238, each overworld landmark sets its selector<br>(151..159). Both exit events registered under key 1000 test selectors<br>independently and return to the corresponding landmark. Entry and exit leave<br>the selectors set. The stone tests bits 151..157 before announcing<br>Long-range Mode and setting separate permanent region flags. |
| 0239, 0243, 0250, 0252, 0253 |  |
| 0254 | Known uses of shared session bits in Tethe'alla Base 0254.<br>The All flags ON/OFF debug choices include bits 152 and 153. Their gameplay<br>effects are unknown.<br>Each lift saves its landing before moving. Entry restores the<br>corresponding scenery translation and collision 100 below the passenger<br>level. Set selects the upper landing and clear the lower, except on lift<br>151.<br>The three pass-code guards choose their phrases from the groups already<br>acquired, so the password depends on defeat order. Orochi in 252 repeats the<br>phrase recorded in bits 170..178. Terminal 220 in room 254 compares these<br>with separate selection bits 180..188. Acquiring a phrase leaves the door<br>locked.<br>Terminal 220 records each choice and checks the corresponding acquired bit<br>independently. Success, incorrect code and cancellation all clear bits<br>180..188. |
| 0257, 0260, 0261, 0264, 0265, 0267, 0268, 0269, 0270, 0271, 0272, 0273, 0275 |  |
| 0276 | The Yuan/Botta scene in room 276 initializes the shared block-300 position<br>to 101 (164 set,165 clear,166 set) before story 2402000/2403000. Rooms<br>279/280 decode position validity, lower local row and right local column<br>respectively. With the platform raised, the preset maps to (-675,150) in 279<br>or (-680,1655,850) in 280. Platform height has a separate flag. |
| 0278 |  |
| 0279, 0280 | Room 279 snapshots each existing block independently. A missing actor leaves<br>its three bits untouched. For each present actor, room 279 clears the triplet<br>and marks the XY position valid only at (-825,150), (-675,150), (-825,0) or<br>(-675,0). Room 280 restores that position from the same three bits.<br>The second and third bits encode local row and column only. A clear row bit<br>means Y 150 in room 279 and 1655 in 280. Set means 0 and 1505. A clear<br>column bit means X -825 and -830 respectively. Set means -675 and -680. |
| 0282, 0284, 0300, 0309 |  |
| 0317 | Known uses of shared session bits in Flanoir 0317.<br>The debug refresh clears bit 171. Its role in invitations is unknown.<br>Visitors arrive in affinity order, skipping declined companions. Each attempt is<br>marked before the visitor arrives so the next invitation can follow a rejection.<br>A debug reset clears the marks. An attempt alone establishes neither acceptance<br>nor a completed conversation.<br>Each rejection is recorded before advancing. At the end, each declined character<br>loses 3 * 60 affinity and all eight decline bits clear. Acceptance adds 3 * 60<br>affinity and selects FlanoirCompanion. Rank 4 forces selection before the<br>decline prompt. |
| 0322 | The doctor-departure scene stages companions ranked 7,6,5,4 by affinity<br>among IDs 2..8, excluding Kratos. Although the dialogue requests three<br>escorts, all four rank groups appear. After the party snapshot, each staging<br>branch marks the companion and removes them from the party, with the Genis<br>exception below. |
| 0323, 0324, 0326, 0327, 0361 |  |
| 0362 | The tower stores each team assignment at 150 + character ID * 3. The<br>first bit selects team A when clear or B when set. The next two bits<br>have weights 2 and 1 for slots 1 through 3. Lloyd and Colette initially<br>explore with team A while team B holds the three entrance circles.<br>Rooms 361, 362 and 366 skip IDs 6, 7 and 8 when restoring teams because their<br>bits overlap the two saved leaders.<br><br>The tower stores the leaders of teams A and B in bits 168–171 and 172–175<br>respectively, with weights 8, 4, 2 and 1. These bits overlap character IDs 6, 7<br>and 8. When saving team A's leader, room 362 sets bit 172 for an odd ID,<br>affecting team B, or clears bit 170 for an even ID. Room 366 saves the low bit<br>in 171. |
| 0363, 0364 |  |
| 0366 | The tower stores the leaders of teams A and B in bits 168–171 and 172–175<br>respectively, with weights 8, 4, 2 and 1. These bits overlap character IDs 6, 7<br>and 8. When saving team A's leader, room 362 sets bit 172 for an odd ID,<br>affecting team B, or clears bit 170 for an even ID. Room 366 saves the low bit<br>in 171. |
| 0367, 0368, 0380, 0390, 0391, 0392 |  |
| 0399 | Meltokio 401/402 choose a banquet terrace companion explicitly or by highest<br>affinity. Bits 1700..1706 select the terrace scene. Room 402 omits that<br>companion from ordinary hall actors. The eighth selection branch also awards<br>Kratos affinity.<br>The first outfit conversation awards a title and sets its bit (1707..1713)<br>for repeat dialogue. The aftermath in 399 clears both groups independently<br>of permanent title ownership. |
| 0400, 0401, 0402 |  |
| 0411 | Room 411 tests the debut entrant bits from rooms 390/391 independently for<br>Kate's rescue dialogue, with Regal at 176 and Presea at 177. Each set bit<br>temporarily selects that character, then restores the saved party and<br>leader. No branch clears the selection, so multiple bits repeat the staging. |
| 0412, 0413, 0425, 0434, 0436, 0437 |  |
| 0438 | Sybak hall 438 independently tests layout bits 161..163. Entry restores<br>scenery, NPCs and passages without consuming the selection. Outer exits<br>clear it. Transfers between halls 161 and 163 set one bit and clear the<br>other. Stages 10406000/10406500 block transition 6003.<br>Door events set separate selectors before entering rooms 439..441. Each room<br>independently tests its scenery, collision and NPC variants. Exits clear the<br>selector and return to 438. Left, center and right follow local X. |
| 0439, 0440, 0441, 0442, 0445, 0447, 0448, 0449, 0450, 0452, 0453, 0455, 0456, 0466, 0467, 0468, 0469 |  |
| 0475 | Lightning ring changers select one electricity color (150..152) and clear<br>the others. Fire clears all three. Ring targets check the color<br>independently of changer-used milestones. The debug menu can force<br>Yellow/Red.<br>Matching electricity removes the block and its separate collision actor when<br>present. These scratch flags are independent of permanent stacked-block and<br>approach flags.<br>Dark-path transfers set exactly one of bits 196..199 and clear the others to<br>select a passage in shared room 478. Directions name local coordinate<br>groups. Either end admits entry. Ordinary exits clear all selectors. Falls<br>retain one for the return layout and cinematic in room 475. |
| 0476 | Lightning ring changers select one electricity color (150..152) and clear<br>the others. Fire clears all three. Ring targets check the color<br>independently of changer-used milestones. The debug menu can force<br>Yellow/Red.<br>One-time interactions reset the rod bone offset to zero, set the bit and<br>install collision. Entry restores this raised layout. Clear bits start the<br>bone at -230. Rods 101/102/106 have separate permanent flags.<br>Matching electricity removes the block and sets the scratch bit. Entry omits<br>it and restores associated collision state independently of machinery power<br>and the rod-106 landing milestone.<br>Dark-path transfers set exactly one of bits 196..199 and clear the others to<br>select a passage in shared room 478. Directions name local coordinate<br>groups. Either end admits entry. Ordinary exits clear all selectors. Falls<br>retain one for the return layout and cinematic in room 475. |
| 0477, 0478 | Dark-path transfers set exactly one of bits 196..199 and clear the others to<br>select a passage in shared room 478. Directions name local coordinate<br>groups. Either end admits entry. Ordinary exits clear all selectors. Falls<br>retain one for the return layout and cinematic in room 475. |
| 0479, 0481 |  |
| 0482 | Known uses of shared session bits in Heimdall 0482.<br>Cleanup clears bits 191, 192 and 193 with no other known effect. Whether this<br>sequence occurs in normal play is unknown. |
| 0485, 0495, 0497 |  |
| 0502 | Known uses of shared session bits in Tower of Salvation 0502.<br>Both Derris-Kharlan exits clear bit 155. Its meaning here when set is unknown<br>and may differ from other fields. |
| 0503 |  |
| 0505 | Room 505's Choose a floor menu maps bits 150..154 to 1F..5F. Selecting a<br>marked floor fails. Success clears the other four bits, sets the chosen bit<br>and swaps that floor's angels. Entry and menu changes use different<br>story-stage limits for the angels. Each floor is checked independently.<br>Floor 1 removes exit blocker 410 and floors 2..5 restore it. |
| 0506 |  |
| 0508 | Fire-mode contact lights the torch, creates its flame emitter and switches<br>scenery nodes. Wind contact extinguishes it. Entry restores the recorded<br>state. The inscription is readable only while lit. Set means lit and clear<br>means extinguished except for the two inverted flags. |
| 0509 |  |
| 0513 | Passages set their selectors before entering shared room 518. The return event<br>checks each selector independently and clears it before returning. The default<br>destination is room 518 itself. Upper and lower follow local Y.<br>Gaoracchia passages set bits before entering shared room 514. Upper, middle<br>and lower refer to local Y on the approach side. Room 514 independently<br>tests each request, creates its blocker and collision layout, then clears<br>the bit. The layout remains in place independently of permanent<br>light-cleared barriers. |
| 0514 | Gaoracchia passages set bits before entering shared room 514. Upper, middle<br>and lower refer to local Y on the approach side. Room 514 independently<br>tests each request, creates its blocker and collision layout, then clears<br>the bit. The layout remains in place independently of permanent<br>light-cleared barriers. |
| 0515 | Passages set their selectors before entering shared room 518. The return event<br>checks each selector independently and clears it before returning. The default<br>destination is room 518 itself. Upper and lower follow local Y.<br>Gaoracchia passages set bits before entering shared room 514. Upper, middle<br>and lower refer to local Y on the approach side. Room 514 independently<br>tests each request, creates its blocker and collision layout, then clears<br>the bit. The layout remains in place independently of permanent<br>light-cleared barriers. |
| 0518 | Passages set their selectors before entering shared room 518. The return event<br>checks each selector independently and clears it before returning. The default<br>destination is room 518 itself. Upper and lower follow local Y. |
| 0519 | The room checks each enemy's suppression bit before spawning actors 8200..8203.<br>Contact records the actor ID and starts a battle. Only result 2 removes the<br>actor, but every outcome sets the mark to prevent a spawn on next entry.<br>Carrier 3002 sets the transfer request before crossing. Each destination<br>consumes its own request and chooses the controller and camera states for that<br>direction. A separate bit skips approach, attachment, motion and fade while<br>still requesting and completing the transfer. It does not establish a previous<br>ride.<br>Room 521 marks the side in local X before calling an animal. One hit cracks<br>the boulder. Both independent marks shatter blocker 3500 and let the little<br>fish pass. Messages 201/203/205 distinguish blocking/shattered/cracked.<br>Entry in 519/521 restores water-path scenery. Quest step 2000 or later<br>bypasses the obstruction independently. |
| 0520 | The room checks each enemy's suppression bit before spawning actors 8200..8203.<br>Contact records the actor ID and starts a battle. Only result 2 removes the<br>actor, but every outcome sets the mark to prevent a spawn on next entry.<br>Carrier 3002 sets the transfer request before crossing. Each destination<br>consumes its own request and chooses the controller and camera states for that<br>direction. A separate bit skips approach, attachment, motion and fade while<br>still requesting and completing the transfer. It does not establish a previous<br>ride. |
| 0521 | The room checks each enemy's suppression bit before spawning actors 8200..8203.<br>Contact records the actor ID and starts a battle. Only result 2 removes the<br>actor, but every outcome sets the mark to prevent a spawn on next entry.<br>Carrier 3002 sets the transfer request before crossing. Each destination<br>consumes its own request and chooses the controller and camera states for that<br>direction. A separate bit skips approach, attachment, motion and fade while<br>still requesting and completing the transfer. It does not establish a previous<br>ride.<br>Room 521 marks the side in local X before calling an animal. One hit cracks<br>the boulder. Both independent marks shatter blocker 3500 and let the little<br>fish pass. Messages 201/203/205 distinguish blocking/shattered/cracked.<br>Entry in 519/521 restores water-path scenery. Quest step 2000 or later<br>bypasses the obstruction independently. |
| 0522 | After the Igaguri astral-body scene, each of seven companions increments<br>the shared counter once while their conversation bit is clear. Repeat<br>dialogue remains available. The third distinct conversation clears bits<br>1700..1707 and returns to Mizuho 326. |
| 0530 |  |

## Flags

| Field | Bit | Name | Notes |
|---|---|---|---|
| World | 151 | TrietDesertStoneMarkerSelected | Landmark 45, Triet Desert. |
| World | 152 | OssaIzooldStoneMarkerSelected | Landmark 46, Ossa Mountains and Izoold. |
| World | 153 | ThodaPalmacostaEastStoneMarkerSelected | Landmark 47, Thoda and eastern Palmacosta. |
| World | 154 | HakonesiaPalmacostaNortheastStoneMarkerSelected | Landmark 48, Hakonesia Peak and northeastern Palmacosta. |
| World | 155 | LuinAsgardStoneMarkerSelected | Landmark 49, Luin and Asgard. |
| World | 156 | KatzIslandStoneMarkerSelected | Landmark 50, Katz Island. |
| World | 157 | HimaLuinWestStoneMarkerSelected | Landmark 51, Hima and western Luin. |
| World | 158 | Landmark52ReturnSelected | Landmark 52 return only. The stone has no unlock branch for this bit. |
| World | 159 | ExSkillTutorialReturnSelected | Landmark 62 return only. The stone has no unlock branch for this bit. |
| World | 160 | Exploration00Caravan0247TransferMarked | Each exploration event marks its slot just before entering Nova's caravan in<br>room 247. Both exits always return to landmark 54. The marks identify the point<br>of entry and imply nothing about rewards or event completion.<br>World event 306: TetheallaExploration00Item. |
| World | 161 | Exploration01Caravan0247TransferMarked | World event 64: SylvarantExploration01Item1. |
| World | 162 | Exploration02Caravan0247TransferMarked | World event 308: TetheallaExploration02Item. |
| World | 163 | Exploration03Caravan0247TransferMarked | World event 309: TetheallaExploration03Item. |
| World | 165 | Exploration05Caravan0247TransferMarked | World event 68: SylvarantExploration05Item2. |
| World | 167 | Exploration07Caravan0247TransferMarked | World events 70 and 313: exploration slot 07 in the two worlds. |
| World | 171 | Exploration11Caravan0247TransferMarked | World event 74: SylvarantExploration11Item4. |
| World | 172 | Exploration12Caravan0247TransferMarked | World event 75: SylvarantExploration12Item5. |
| World | 173 | Exploration13Caravan0247TransferMarked | World event 76: SylvarantExploration13Item6. |
| World | 175 | Exploration15Caravan0247TransferMarked | World event 78: SylvarantExploration15Item7. |
| World | 177 | Exploration17Caravan0247TransferMarked | World event 323: TetheallaExploration17Item. |
| World | 178 | Exploration18Caravan0247TransferMarked | World event 81: SylvarantExploration18Item8. |
| World | 180 | Exploration20Caravan0247TransferMarked | World event 83: SylvarantExploration20Item9. |
| World | 182 | Exploration22Caravan0247TransferMarked | World event 328: TetheallaExploration22Item. |
| World | 185 | Exploration25Caravan0247TransferMarked | World events 88 and 331: exploration slot 25 in the two worlds. |
| World | 187 | Exploration27Caravan0247TransferMarked | World event 333: TetheallaExploration27Item. |
| World | 188 | Exploration28Caravan0247TransferMarked | World event 91: SylvarantExploration28Item11. |
| World | 189 | Exploration29Caravan0247TransferMarked | World event 335: TetheallaExploration29Item. |
| World | 191 | Exploration31Caravan0247TransferMarked | World events 94 (Sylvarant Sand Worm) and 337 (Tethealla item) both mark slot 31<br>before entering room 247. The mark alone establishes neither victory nor item<br>receipt. |
| World | 192 | NovasCaravan53ReturnSelected | World event 53 sets this before entering Nova's caravan in room 243.<br>Both exits use it to return to landmark 53. |
| World | 193 | TrietCaravan0247TransferMarked | World event 54 marks the Triet caravan stop before entering room 247. Both exits<br>always return to landmark 54 regardless of this bit. |
| World | 194 | HimaCaravanReturnSelected | World event 55 selects the Hima stop before entering Nova's caravan<br>in room 239. Both exits use it to return to landmark 55. |
| World | 196 | LakeUmacyCaravanReturnSelected | World event 57 selects the Lake Umacy stop before entering Nova's<br>caravan in room 239. Both exits use it to return to landmark 57. |
| World | 197 | AsgardCaravanReturnSelected | World event 58 selects the Asgard stop before entering Nova's caravan<br>in room 239. Both exits use it to return to landmark 58. |
| World | 1749 | TrietEntranceArrivalPending | World region event 3 sets bit 1749 immediately before changing to Triet 485. That<br>entry consumes it for the optional early Raine title scene and clears it. This<br>overworld alias does not imply a Derris route or title completion. |
| 0006 | 170 | ReturnTripQuestionSuppressed | Genis asks about returning only while this bit is clear. Taking the boat,<br>staying longer and reading sign 202 for Thoda Geyser all set it. Once set, the<br>return trigger offers the regular trip to dock 82 without the question. |
| 0009 | 150 | Torch102Lit | Inspection explicitly says torch lit/unlit. Ring contact with target 102 outside<br>Water mode creates flame emitter 300 and records this; Water contact removes the<br>flame and clears it. If the upper water jug was tipped, extinguishing either<br>torch also reverses that jug and clears 152. |
| 0009 | 151 | Torch103Lit | Inspection explicitly says torch lit/unlit. Ring contact with target 103 outside<br>Water mode creates flame emitter 301 and records this; Water contact removes the<br>flame and clears it. If the upper water jug was tipped, extinguishing either<br>torch also reverses that jug and clears 152. |
| 0008 | 152 | UpperWaterJugTipped | Tipping and righting the upper jug in room 9 toggles bit 152. When clear, room 8<br>restores the scenery at Z offset 250. When set, the locked block flag (154)<br>determines the scenery and collision layout. Water Seal progress is separate. |
| 0009 | 152 | UpperWaterJugTipped | With both torch flags set, Water-mode contact with upper target 100 animates jug<br>actor 6002 and sets this. Inspection says the water weight causes it to lean. The<br>lower jug requires this bit. Extinguishing either torch reverses actor 6002 and<br>clears it; do not treat it as permanent completion. |
| 0009 | 153 | LowerWaterJugTipped | Water-mode contact with lower target 101 requires the upper jug tipped, animates<br>jug actor 6003 and sets this before raising three scenery nodes by 600.<br>Inspection confirms the water-weight leaning state. The distinct Water Seal<br>guardian flag also restores an accessible layout independently. |
| 0008 | 154 | Block6000LockedAtRightSocket | Room 9 sets this when block 6000 reaches the right socket's X coordinate. If the<br>upper jug is tipped (152), room 8 restores Z offset 200 when this bit is set or<br>Z offset 0 with collision actors 200 and 201 when clear. |
| 0009 | 154 | Block6000LockedAtRightSocket | Monitor 4000 checks only movable actor 6000's X coordinate for 525, then sets<br>this, replaces it with fixed collision actor 6001 at (525,-1925,-605) and stops<br>monitoring. Entry restores the fixed actor and adjusts the upper-jug mechanism<br>layout. |
| 0009 | 155 | BothTorchesReactionSeen | Lighting the second of the two torches while this bit is clear makes the<br>controlled actor react and turn toward upper jug target 100, then sets it. Either<br>lighting order shares the same marker. It gates that reaction, not the lower jug<br>or Water Seal completion. |
| 0007, 0009 | 160 | UpperPassageSoundEnabled | The passage from Thoda room 7 to room 9 sets this; the corresponding return<br>passage clears it. Room 9 entry uses it to play sound 386 on channel 60. Entry<br>does not consume the bit, so this describes an enabled passage sound rather than<br>a one-shot arrival or camera flag. |
| 0008, 0009 | 161 | LowerPassageSoundEnabled | The passage from Thoda room 8 to room 9 sets this; the corresponding return<br>passage clears it. Room 9 entry uses it to play sound 386 on channel 80. Entry<br>does not consume the bit, so this describes an enabled passage sound rather than<br>a one-shot arrival or camera flag. |
| 0011 | 150 | ElevatorLowerLandingSelected | Altamira 11's ELB elevator clears this for its upper landing and sets it while<br>lowering the scenery node by 270 and moving collision actor 300 down. Entry<br>restores the lower offset when set. Leaving for room 24 also selects the lower<br>landing. This bit tracks the landing independently of lift availability. |
| 0013 | 152 | ElevatorUpperLandingSelected | Altamira 13's ELB elevator sets this when raising the platform and clears it<br>when lowering. The debug UP/DOWN menu does the same. Entry restores Z offset 15<br>when set or -299 + 15 when clear, while the raising sequence targets offset 2.<br>Actor 300 and the controlled character have independent positions. |
| 0014 | 1700 | ColetteBeachActorEnabled | These switches enable each companion's beach actor before outing completion; they<br>do not independently prove costume/title ownership. |
| 0014 | 1701 | GenisBeachActorEnabled |  |
| 0014 | 1702 | RaineBeachActorEnabled |  |
| 0014 | 1703 | SheenaBeachActorEnabled |  |
| 0014 | 1704 | ZelosBeachActorEnabled |  |
| 0014 | 1705 | PreseaBeachActorEnabled |  |
| 0014 | 1706 | RegalBeachActorEnabled |  |
| 0014 | 1707 | KratosBeachActorEnabled |  |
| 0014 | 1710 | ColetteBeachConversationSeen | Each first conversation increments one shared counter; its third distinct<br>companion conversation completes the outing. Repeat dialogue still runs. |
| 0014 | 1711 | GenisBeachConversationSeen |  |
| 0014 | 1712 | RaineBeachConversationSeen |  |
| 0014 | 1713 | SheenaBeachConversationSeen |  |
| 0014 | 1714 | ZelosBeachConversationSeen |  |
| 0014 | 1715 | PreseaBeachConversationSeen |  |
| 0014 | 1716 | RegalBeachConversationSeen |  |
| 0014 | 1717 | KratosBeachConversationSeen |  |
| 0015 | 151 | RailwayToEntranceDepartureMarked | The elemental-railway choice explicitly offers Altamira Entrance. Choosing Yes<br>attaches the controlled actor and attendant to railway actor 300, sets this mark<br>before its departure animation, and finally changes to room 11 at<br>(-1968,3009,-60). The mark records departure only. |
| 0016 | 1700 | ColetteBeachParticipantSelected |  |
| 0016 | 1701 | GenisBeachParticipantSelected |  |
| 0016 | 1702 | RaineBeachParticipantSelected |  |
| 0016 | 1703 | SheenaBeachParticipantSelected |  |
| 0016 | 1704 | ZelosBeachParticipantSelected |  |
| 0016 | 1705 | PreseaBeachParticipantSelected |  |
| 0016 | 1706 | RegalBeachParticipantSelected |  |
| 0016 | 1707 | KratosBeachParticipantSelected | Kratos has dialogue but receives no swimwear title. |
| 0033 | 150 | StairTransferPending | Asgard 33/34 set this before their connecting stair transfer; the destination's<br>entry walk clears it after positioning the controlled actor. |
| 0034 | 150 | StairTransferPending |  |
| 0068 | 150 | StairTransferPending | Palmacosta 68/71 share the corresponding stair-transfer/entry-walk latch. |
| 0071 | 150 | StairTransferPending |  |
| 0075 | 150 | Bridge0075SideLayoutSelected | Room 75 selects this layout before entering crossing 77. Entry restores this<br>side's planks and scenery, sets its progress counter to 4 and resets the<br>opposite counter to 0. Both exits clear the two selectors when leaving the<br>crossing and retain them when moving within it. Bridge0076Entered tracks<br>permanent progress separately. Room 78 also selects this side when entering at Y<br>0. Jumping from room 75 to room 76 also clears both bits. |
| 0075 | 151 | Bridge0076SideLayoutSelected | Room 76 selects this layout before entering crossing 77. Entry restores this<br>side's planks and scenery, sets its progress counter to 4 and resets the<br>opposite counter to 0. Both exits clear the two selectors when leaving the<br>crossing and retain them when moving within it. Bridge0076Entered tracks<br>permanent progress separately. Jumping from room 75 to room 76 also clears both<br>bits. |
| 0075 | 181 | UpstairsLeftRoomSelected | Kate's bridge rescue sets the separate KateRescuedAtBridge story flag, then<br>selects the left upstairs room before entering Meltokio 400. Bit 181 controls<br>the scenery, return door and later Kate/Zelos conversation. Returning to<br>Meltokio 399 at (-287,396,425) clears it. |
| 0077, 0078 | 150 | Bridge0075SideLayoutSelected | Room 75 selects this layout before entering crossing 77. Entry restores this<br>side's planks and scenery, sets its progress counter to 4 and resets the<br>opposite counter to 0. Both exits clear the two selectors when leaving the<br>crossing and retain them when moving within it. Bridge0076Entered tracks<br>permanent progress separately. Room 78 also selects this side when entering at Y<br>0. |
| 0076, 0077 | 151 | Bridge0076SideLayoutSelected | Room 76 selects this layout before entering crossing 77. Entry restores this<br>side's planks and scenery, sets its progress counter to 4 and resets the<br>opposite counter to 0. Both exits clear the two selectors when leaving the<br>crossing and retain them when moving within it. Bridge0076Entered tracks<br>permanent progress separately. |
| 0111, 0112 | 150 | EntranceWalkPending | Guidance 111 and 112 set bit 150 before using the connecting passage. On<br>arrival, temporary actor 3000 takes control during the entrance walk. The walk<br>clears this bit, restores the entrance trigger and returns control. Bits 196,<br>197 and 199 select exterior variants separately. |
| 0082, 0097 | 156 | SightseeingBoatDeparturePending | Accepting the boat trip at dock 97 sets this before entering dock 82. The early<br>trip requires and deducts 200 Gald. The trip is free once the Chosen is<br>recognized. Dock 82 clears this on departure before cinematic 514 to Thoda<br>Geyser room 6. The fare, recognition and return flags are separate. |
| 0081, 0082, 0083, 0084, 0089, 0091, 0092, 0093, 0095, 0096 | 192 | ExteriorHouseOfSalvation0081Selected | Selector for HouseOfSalvation0081 in the shared exterior/interior/caravan group;<br>entering another exterior clears it. |
| 0081, 0082, 0083, 0084, 0089, 0091, 0092, 0093 | 193 | ExteriorThodaDock0082Selected | Selector for ThodaDock0082 in the shared exterior/interior/caravan group;<br>entering another exterior clears it. |
| 0081, 0082, 0083, 0084, 0089, 0091, 0092, 0093, 0095, 0096 | 194 | ExteriorHouseOfSalvation0083Selected | Selector for HouseOfSalvation0083 in the shared exterior/interior/caravan group;<br>entering another exterior clears it. |
| 0081, 0082, 0083, 0084, 0089, 0091, 0092, 0093, 0095, 0096 | 195 | ExteriorHouseOfSalvation0084Selected | Selector for HouseOfSalvation0084 in the shared exterior/interior/caravan group;<br>entering another exterior clears it. |
| 0081, 0082, 0083, 0084, 0089, 0091, 0092, 0093, 0111, 0112 | 196 | ExteriorHotSpring0089Selected | Selector for HotSpring0089 in the shared exterior/interior/caravan group;<br>entering another exterior clears it. |
| 0081, 0082, 0083, 0084, 0089, 0091, 0092, 0093, 0111, 0112 | 197 | ExteriorHouseOfGuidance0091Selected | Selector for HouseOfGuidance0091 in the shared exterior/interior/caravan group;<br>entering another exterior clears it. |
| 0081, 0082, 0083, 0084, 0089, 0091, 0092, 0093 | 198 | ExteriorSeAbbey0092Selected | Selector for SeAbbey0092 in the shared exterior/interior/caravan group; entering<br>another exterior clears it. |
| 0081, 0082, 0083, 0084, 0089, 0091, 0092, 0093, 0111, 0112 | 199 | ExteriorHouseOfGuidance0093Selected | Selector for HouseOfGuidance0093 in the shared exterior/interior/caravan group;<br>entering another exterior clears it. |
| 0115 | 150 | EntranceWalkPending | Moving between Abbey 115 and 116 sets this. The entrance walk clears it,<br>restores the entrance touch trigger and returns control from temporary actor<br>3000. |
| 0116 | 150 | EntranceWalkPending |  |
| 0117 | 150 | EntranceWalkPending | Abbey 117/118 use the same entrance-walk protocol in separate resources. |
| 0118 | 150 | EntranceWalkPending |  |
| 0125 | 150 | LloydLeaderSelectionPending | Field 125 sets this before entering 126. Field 126 selects Lloyd as leader and<br>clears it. Saving and removing the party happen separately. |
| 0126 | 150 | LloydLeaderSelectionPending |  |
| 0126 | 151 | Light2101Extinguished |  |
| 0126 | 152 | Light2102Extinguished |  |
| 0126 | 153 | Light2103Extinguished |  |
| 0126 | 154 | Light2104Extinguished |  |
| 0126 | 155 | Light2105Extinguished |  |
| 0126 | 156 | LinkedBlocks3101And3102Movable | Monitor 4000 tracks this pair. The introductory push also sets this before<br>demonstrating the first pair. |
| 0126 | 157 | LinkedBlocks3103And3104Movable | Monitor 4001. |
| 0126 | 158 | LinkedBlocks3105And3106Movable | Monitor 4002. |
| 0126 | 159 | LinkedBlocks3107And3108Movable | Monitor 4003. Activating block 3107 sets this bit twice. |
| 0126 | 160 | LinkedBlocks3101And3102OffsetBit150 | Bits 160/161 restore 3101 at Y -45 + displacement and 3102 at Y -1715 -<br>displacement. The monitor records all four offsets. |
| 0126 | 161 | LinkedBlocks3101And3102OffsetBit300 |  |
| 0126 | 162 | LinkedBlocks3103And3104OffsetBit150 | Bits 162/163 restore 3103 at X -1125 - displacement and 3104 at X 2150 -<br>displacement. The position is saved only when the controlled actor is at Y -925. |
| 0126 | 163 | LinkedBlocks3103And3104OffsetBit300 |  |
| 0126 | 164 | LinkedBlocks3105And3106OffsetBit150 | For bits 164/165, movement checks the controlled actor at X -1520 while actor<br>3105 restores at X -2000. The final Y check uses -1715, but restoration gives<br>-1245 - 450 = -1695. The other side checks actor 3106 at X -875. |
| 0126 | 165 | LinkedBlocks3105And3106OffsetBit300 |  |
| 0126 | 166 | LinkedBlocks3107And3108OffsetBit150 | For bits 166/167, movement checks the controlled actor at X -1670 while actor<br>3107 restores at X -1610. Movement records only 0, 150 and 300. Both bits set<br>still restore a displacement of 450. |
| 0126 | 167 | LinkedBlocks3107And3108OffsetBit300 |  |
| 0126 | 179 | RedEyedRockHintStarted | Region 5003 removes its own trigger and sets this before the controlled character<br>points out the Shadow fragment and suggests moving the rock with red eyes<br>forward. Entry requires it clear before recreating the trigger, along with the<br>separate progression and fully-shifted-once conditions. It records the hint<br>starting, not the block being moved or a Shadow gathered. |
| 0128 | 1749 | DerrisKharlan0530RouteVia0129Selected | Entry in Derris 128 sets this route selector; confirming the teleport back to<br>Salvation 152 clears it. Bit 1749 selects the 0530 corridor connections: set<br>means the north portal leads to Salvation 502 and south to Derris 129; clear<br>means north to Derris 130 and south to Salvation 502. These are alternate routes,<br>not disabled portals. |
| 0129 | 1749 | DerrisKharlan0530RouteVia0129Selected | Entry in Derris 129 sets this route selector. Bit 1749 selects the 0530 corridor<br>connections: set means the north portal leads to Salvation 502 and south to<br>Derris 129; clear means north to Derris 130 and south to Salvation 502. These are<br>alternate routes, not disabled portals. |
| 0131, 0134 | 150 | CorridorTo0131MiddleSelected | Return to room 131's middle landing at (-1418,814,1004). Exposes ShieldRing. |
| 0131, 0134 | 151 | CorridorTo0131UpperSelected | Return to room 131's upper landing at (-1418,814,2010). Exposes DemonSSeal. |
| 0133, 0134 | 152 | CorridorBlueShieldEastSelected | Return to room 133 at (71,67,1005). Restore room 133's BlueShield layout<br>using bit 160. |
| 0133, 0134 | 153 | CorridorBlueShieldWestSelected | Return to room 133 at (-2411,74,3505). Restore room 133's BlueShield layout<br>using bit 160. |
| 0133, 0134 | 154 | CorridorBlueShieldNorthSelected | Return to room 133 at (-1172,1323,2005). Restore room 133's BlueShield<br>layout using bit 160. Exposes Elixir. |
| 0133, 0134 | 155 | CorridorEXGemWestSelected | Return to room 133 at (-2395,68,504). Restore room 133's EXGemLv4 layout<br>using bit 159. |
| 0133, 0134 | 156 | CorridorEXGemNorthSelected | Return to room 133 at (-1170,1298,2005). Restore room 133's EXGemLv4 layout<br>using bit 159. Exposes SpiritBottle and MortalityCloak. |
| 0132, 0134 | 157 | CorridorTo0132LowerSelected | Return to room 132's lower landing at (1344,811,0). Exposes EnergyTablets. |
| 0132, 0134 | 158 | CorridorTo0132MiddleSelected | Return to room 132's middle landing at (1344,811,1004). Exposes PrismGuard. |
| 0130, 0133, 0134, 0135 | 159 | Room0133EXGemLv4LayoutSelected | EXGemLv4 chest at (-1246,1202,5). |
| 0130, 0133, 0134, 0135 | 160 | Room0133BlueShieldLayoutSelected | BlueShield chest at (-1246,1202,5). |
| 0130, 0131, 0132, 0133 | 161 | HubLowerLevelLayoutSelected | The lower layout enables hub event 3000. The Sacred Stone portal from<br>Salvation 152, the applicable Salvation 502/0530 route and the return from<br>136 select it. |
| 0130, 0131, 0132, 0133 | 162 | HubMiddleLevelLayoutSelected |  |
| 0130, 0131, 0132 | 163 | HubUpperLevelLayoutSelected |  |
| 0130, 0135 | 172 | FutureSideBlockTransferSelected | The hub's future door at X 1125 sets this and the past door at X -1125 clears<br>it. Both mark the transferred block by index in 164..171. Room 135 places the<br>block at X 1282 when set or -1282 when clear, then clears the block mark.<br>Placing the first block on the future side also clears bit 172, so later queued<br>blocks appear on the past side. Permanent block placement and stone acquisition<br>are separate. |
| 0130 | 1749 | DerrisKharlan0530RouteVia0129Selected | Accepting the Sacred Stone return-to-destroyed-seal-room prompt clears this route<br>selector, alongside the reused 150..199 bits. Bit 1749 selects the 0530 corridor<br>connections: set means the north portal leads to Salvation 502 and south to<br>Derris 129; clear means north to Derris 130 and south to Salvation 502. These are<br>alternate routes, not disabled portals. |
| 0136 | 161 | HubLowerLevelLayoutSelected | This bit selects the lower level in Derris. Rooms 131 and 132 have landings at Z<br>0/1004/2010, and hub 130 has corresponding scenery and camera bounds. Returning<br>usually clears the other two bits. Some hub and portal entries set only this<br>bit, so each level is checked independently. The lower level enables hub event<br>3000. The Sacred Stone portal from Salvation 152, the applicable Salvation<br>502/0530 route and the return from room 136 all select it. |
| 0138, 0139 | 180 | MithosRoom0138PlacementSelected | The Alicia/Bryant discussion at Altessa's house ends at story stage 13601000 and<br>sets this. Only at that stage, room 138 places Mithos at (-645,1480,103) and<br>room 139 skips his ordinary position at (-92,23,-3). |
| 0143 | 150 | YuanAttackAftermathConversationSeen | At story stage 21904000 after the attack on Altessa's house, speaking to Yuan<br>(messages 177..214) sets this bit to prevent that scene from repeating. Each<br>conversation advances the story to 21904100 if all three are complete. On<br>re-entry, Yuan disappears after his conversation, while Altessa and Tabatha give<br>shorter repeat replies. |
| 0143 | 151 | AltessaAttackAftermathConversationSeen | At story stage 21904000 after the attack on Altessa's house, speaking to Altessa<br>(messages 215..224) sets this bit to prevent that scene from repeating. Each<br>conversation advances the story to 21904100 if all three are complete. On<br>re-entry, Yuan disappears after his conversation, while Altessa and Tabatha give<br>shorter repeat replies. |
| 0143 | 152 | TabathaAttackAftermathConversationSeen | At story stage 21904000 after the attack on Altessa's house, speaking to Tabatha<br>(messages 225..230) sets this bit to prevent that scene from repeating. Each<br>conversation advances the story to 21904100 if all three are complete. On<br>re-entry, Yuan disappears after his conversation, while Altessa and Tabatha give<br>shorter repeat replies. |
| 0152 | 161 | HubLowerLevelLayoutSelected | This bit selects the lower level in Derris. Rooms 131 and 132 have landings at Z<br>0/1004/2010, and hub 130 has corresponding scenery and camera bounds. Returning<br>usually clears the other two bits. Some hub and portal entries set only this<br>bit, so each level is checked independently. The lower level enables hub event<br>3000. The Sacred Stone portal from Salvation 152, the applicable Salvation<br>502/0530 route and the return from room 136 all select it. |
| 0155 | 150 | Salvation0156EntranceWalkPending | Field 155 sets this before entering 156; the destination walks the actor from<br>(27,-80,-1) to (27,80,-1), clears the bit and restores input. |
| 0156 | 150 | EntranceWalkPending |  |
| 0168 | 150 | Door101Open | Interaction 100 toggles the two door-panel translations between zero and<br>+140/-140 Y, removes/recreates passage collision actor 101 and sets/clears this.<br>Entry restores the panel layout and blocker. It is a reversible door position,<br>not a permanent dungeon milestone. |
| 0168 | 151 | Barrier102Cleared | Hitting a barrier target in 200..210 shrinks visual actor 102 to zero width<br>along X over 120 ticks, removes collision actor 103 and the targets, then sets<br>this bit. The passage opens even if the visual actor remains. Entry skips the<br>barrier while the bit is set. |
| 0169 | 152 | Barrier102Cleared | Hitting a barrier target in 200..221 shrinks visual actor 102 to zero width<br>along X over 120 ticks, removes collision actor 103 and the targets, then sets<br>this bit. The passage opens even if the visual actor remains. Entry skips the<br>barrier while the bit is set. |
| 0169 | 153 | Barrier104Cleared | Hitting a barrier target in 300..310 shrinks visual actor 104 to zero width<br>along X over 120 ticks, removes collision actor 105 and the targets, then sets<br>this bit. The passage opens even if the visual actor remains. Entry skips the<br>barrier while the bit is set. |
| 0169 | 154 | Barrier106And108Hit1Marked | The first hit on targets 400..419 sets this bit. Each hit advances just one<br>stage. A hit after the second mark clears the barrier and sets bit 156, leaving<br>both earlier marks set. |
| 0169 | 155 | Barrier106And108Hit2Marked | The second hit on targets 400..419 sets this bit. Each hit advances just one<br>stage. A hit after the second mark clears the barrier and sets bit 156, leaving<br>both earlier marks set. |
| 0169 | 156 | Barrier106And108Cleared | A hit on target group 400..419 while the second-hit marker 155 is set scales<br>visual actors 106 and 108 to zero X, removes passage collider 107 and the hit<br>targets, then sets this. Entry restores the absent barrier from 156; hit-history<br>bits 154/155 remain distinct. |
| 0170 | 160 | Barrier100Cleared | Hitting a barrier target in 200..210 shrinks visual actor 100 to zero width<br>along X over 120 ticks, removes collision actor 101 and the targets, then sets<br>this bit. The passage opens even if the visual actor remains. Entry skips the<br>barrier while the bit is set. |
| 0170 | 161 | Barrier102Cleared | Hitting a barrier target in 300..310 shrinks visual actor 102 to zero width<br>along X over 120 ticks, removes collision actor 103 and the targets, then sets<br>this bit. The passage opens even if the visual actor remains. Entry skips the<br>barrier while the bit is set. |
| 0170 | 162 | Barrier104Cleared | Hitting a barrier target in 400..410 shrinks visual actor 104 to zero width<br>along X over 120 ticks, removes collision actor 105 and the targets, then sets<br>this bit. The passage opens even if the visual actor remains. Entry skips the<br>barrier while the bit is set. |
| 0171 | 163 | Controller101Hit1Marked | The first hit on controller target 101 sets this bit, changes the corresponding<br>nodes on actor 100 and starts its feedback event. Each contact advances one<br>stage. The third hit changes the bridge mode via bit 165 and leaves this mark<br>set. |
| 0171 | 164 | Controller101Hit2Marked | The second hit on controller target 101 sets this bit, changes the corresponding<br>nodes on actor 100 and starts its feedback event. Each contact advances one<br>stage. The third hit changes the bridge mode via bit 165 and leaves this mark<br>set. |
| 0171 | 165 | BridgeLoweredModeEnabled | The third contact with controller 101 lowers scene node 0 by 690 Z, removes<br>visual actor 100, restores the alternate scenery and creates its collision<br>layout, then sets this bit. Entry, tilting and passage triggers all use this<br>bridge mode. The two tilt bits remain independent. |
| 0171 | 166 | BridgeTiltStateBit1 | This bit contributes 1 to the bridge tilt in 166/167. Before the bridge is<br>lowered, state 0 uses the current X rotation value, which can differ from zero.<br>States 1 and 2 restore -35 and +35 degrees. Once lowered, states 0/1/2 restore<br>paired X rotations of +35/0/+35 degrees, with different collision and passage<br>triggers. Tilting normally sets one bit and resetting clears both. |
| 0171 | 167 | BridgeTiltStateBit2 | This bit contributes 2 to the bridge tilt in 166/167. Before the bridge is<br>lowered, state 0 uses the current X rotation value, which can differ from zero.<br>States 1 and 2 restore -35 and +35 degrees. Once lowered, states 0/1/2 restore<br>paired X rotations of +35/0/+35 degrees, with different collision and passage<br>triggers. Tilting normally sets one bit and resetting clears both. |
| 0193, 0197 | 156 | ColetteRescueTeamSelected | Iselia room 194 stores each character's assignment at 150 + ID * 3. The first<br>bit selects Reactor Team when clear and Rescue Team when set (messages 164 and<br>166). The next two bits encode slot 0..3 with weights 2 and 1. Team selection<br>skips Sheena (ID 5). Rooms 193 and 197 use the assignments to filter affinity<br>candidates and stage the party and dialogue. Assignments alone establish neither<br>affinity nor presence nor a completed rescue.<br>Colette (ID 2). |
| 0193, 0197 | 159 | GenisRescueTeamSelected | Genis (ID 3). |
| 0193, 0197 | 162 | RaineRescueTeamSelected | Raine (ID 4). |
| 0193, 0197 | 168 | ZelosRescueTeamSelected | Zelos (ID 6). |
| 0193, 0197 | 171 | PreseaRescueTeamSelected | Presea (ID 7). |
| 0193, 0197 | 174 | RegalRescueTeamSelected | Regal (ID 8). |
| 0193, 0197 | 177 | KratosRescueTeamSelected | Kratos (ID 9). |
| 0198 | 150 | NeilMeetingApproach600Pending | Trigger 600 sets this before the meeting with Neil. The meeting positions Lloyd<br>and his companions for that approach, clears this bit, removes all three<br>approach triggers and takes the party to room 200. |
| 0198 | 151 | NeilMeetingApproach601Pending | Trigger 601 sets this before the meeting with Neil. The meeting positions Lloyd<br>and his companions for that approach, clears this bit, removes all three<br>approach triggers and takes the party to room 200. |
| 0198 | 152 | NeilMeetingApproach602Pending | Trigger 602 sets this before the meeting with Neil. The meeting positions Lloyd<br>and his companions for that approach, clears this bit, removes all three<br>approach triggers and takes the party to room 200. |
| 0198 | 153 | NeilAssaultJoinConversationPending | Room 200's assault choice sets bit 153. Entry in 198 consumes it for Neil asking<br>to join, advances the assault route to 1100 and clears the bit. The Dorr route<br>has a separate marker/global counter. |
| 0200 | 153 | NeilAssaultJoinConversationPending | The attack-the-ranch choice sets the assault-route global to 1000 and bit 153;<br>room 198 consumes this for Neil's request to accompany the party. It is a pending<br>follow-up, not a won battle or completed assault. |
| 0200 | 154 | DorrReturnChoiceMarked | After the party agrees to question Dorr and leave Neil watching the ranch,<br>choosing to return to Palmacosta sets the Dorr route to 1000 and marks this<br>choice. |
| 0201 | 176 | RadarIntroductionStarted | The Radar ring station plays the introduction only while this bit is clear. It<br>sets the bit before Lloyd notices the changed surroundings and Raine explains<br>seeing otherwise invisible things. Radar activation is separate. |
| 0202 | 172 | Path1010Enabled | Path actor 1010. |
| 0202 | 173 | Path1011Enabled | Path actor 1011. |
| 0202 | 174 | Path1012Enabled | Path actor 1012. |
| 0202 | 177 | Block1000UpperSocketLocked | Block 1000 locks at (-900,150,0) as actor 1004. |
| 0202 | 178 | Block1000LeftSocketLocked | Block 1000 locks at (-1050,0,0) as actor 1004. |
| 0202 | 179 | Block1000RightSocketLocked | Block 1000 locks at (-750,0,0) as actor 1004. |
| 0202 | 180 | Block1000LowerSocketLocked | Block 1000 locks at (-900,-150,0) as actor 1004. |
| 0202 | 181 | Block1001UpperSocketLocked | Block 1001 locks at (-900,150,0) as actor 1005. |
| 0202 | 182 | Block1001LeftSocketLocked | Block 1001 locks at (-1050,0,0) as actor 1005. |
| 0202 | 183 | Block1001RightSocketLocked | Block 1001 locks at (-750,0,0) as actor 1005. |
| 0202 | 184 | Block1001LowerSocketLocked | Block 1001 locks at (-900,-150,0) as actor 1005. |
| 0202 | 185 | Block1002UpperSocketLocked | Block 1002 locks at (-900,150,0) as actor 1006. |
| 0202 | 186 | Block1002LeftSocketLocked | Block 1002 locks at (-1050,0,0) as actor 1006. |
| 0202 | 187 | Block1002RightSocketLocked | Block 1002 locks at (-750,0,0) as actor 1006. |
| 0202 | 188 | Block1002LowerSocketLocked | Block 1002 locks at (-900,-150,0) as actor 1006. |
| 0202 | 189 | Block1003UpperSocketLocked | Block 1003 locks at (-900,150,0) as actor 1007. |
| 0202 | 190 | Block1003LeftSocketLocked | Block 1003 locks at (-1050,0,0) as actor 1007. |
| 0202 | 191 | Block1003RightSocketLocked | Block 1003 locks at (-750,0,0) as actor 1007. |
| 0202 | 192 | Block1003LowerSocketLocked | Block 1003 locks at (-900,-150,0) as actor 1007. |
| 0203 | 164 | AppleGelRadarPickupSuppressed | The radar setup recreates hidden pickup actor 2000 only while this session mark<br>is clear. Its reward event checks the separate permanent treasure flag<br>PalmacostaRanch0203AppleGel and the AppleGel stack limit, then sets this mark,<br>grants one item, removes the target and marks the treasure opened. A full stack<br>or already-opened treasure does not set this mark. Keep the radar target<br>suppression separate from inventory and the permanent treasure state. |
| 0203 | 165 | OrangeGel235RadarPickupSuppressed | The radar setup recreates hidden pickup actor 2001 only while this session mark<br>is clear. Its reward event checks the separate permanent treasure flag<br>PalmacostaRanch0203OrangeGelChest235 and the OrangeGel stack limit, then sets<br>this mark, grants one item, removes the target and marks the treasure opened. A<br>full stack or already-opened treasure does not set this mark. Keep the radar<br>target suppression separate from inventory and the permanent treasure state. |
| 0203 | 166 | LifeBottleRadarPickupSuppressed | The radar setup recreates hidden pickup actor 2002 only while this session mark<br>is clear. Its reward event checks the separate permanent treasure flag<br>PalmacostaRanch0203LifeBottle and the LifeBottle stack limit, then sets this<br>mark, grants one item, removes the target and marks the treasure opened. A full<br>stack or already-opened treasure does not set this mark. Keep the radar target<br>suppression separate from inventory and the permanent treasure state. |
| 0203 | 167 | OrangeGel237RadarPickupSuppressed | The radar setup recreates hidden pickup actor 2003 only while this session mark<br>is clear. Its reward event checks the separate permanent treasure flag<br>PalmacostaRanch0203OrangeGelChest237 and the OrangeGel stack limit, then sets<br>this mark, grants one item, removes the target and marks the treasure opened. A<br>full stack or already-opened treasure does not set this mark. Keep the radar<br>target suppression separate from inventory and the permanent treasure state. |
| 0205 | 157 | CardLockedPassageOpened | The passage interaction sets this after all three Purple/Red/Blue card<br>prerequisites are met. Entry and subsequent interactions use it to restore/bypass<br>the opened passage; missing-card prompts leave it unset. The individual<br>card-acquired flags remain separate. |
| 0205 | 163 | Target2000Suppressed | A dummy target (actor 2000, event 5010) can appear only while this bit is clear.<br>Interacting with the target removes it without awarding an item. Whether the<br>target appears in normal play is unknown. |
| 0206 | 168 | AmbushTarget2000Suppressed |  |
| 0206 | 169 | LifeBottleRadarTargetSuppressed | Suppresses radar target 2001. |
| 0206 | 170 | AppleGelRadarTargetSuppressed | Suppresses radar target 2002. |
| 0206 | 171 | AmbushTarget2003Suppressed |  |
| 0206 | 193 | OrangeGelRadarTargetSuppressed | Suppresses radar target 2004. |
| 0206 | 194 | AmbushTarget2005Suppressed |  |
| 0206 | 195 | MelangeGelRadarTargetSuppressed | Suppresses radar target 2006. |
| 0206 | 196 | AmbushTarget2007Suppressed |  |
| 0208 | 185 | EntranceAlternateBlockLayoutSelected | Entry in 215 at Asgard progress 3200 marks this. Room 208 uses it with progress<br><=3200 to switch from its initial four scenery blocks to the alternate<br>three-block layout plus movable block 213; later progress also selects the<br>alternate layout independently. This is a layout selector, not a permanent visit<br>flag. |
| 0210 | 189 | PassageTo0210UnlockMessageShown | Once the unlock message has played in room 215, room 210 omits blocker<br>201 and allows ordinary passage back to 215. The approach triggers<br>also depend on this bit and leave it set. |
| 0211 | 153 | LloydTeamBit |  |
| 0211 | 154 | LloydSlotBit2 |  |
| 0211 | 155 | LloydSlotBit1 |  |
| 0211 | 156 | ColetteTeamBit |  |
| 0211 | 157 | ColetteSlotBit2 |  |
| 0211 | 160 | GenisSlotBit2 |  |
| 0211 | 162 | RaineTeamBit |  |
| 0211 | 164 | RaineSlotBit1 |  |
| 0211 | 165 | SheenaTeamBit |  |
| 0211 | 166 | SheenaSlotBit2 |  |
| 0211 | 167 | SheenaSlotBit1 |  |
| 0211 | 168 | RestoredFieldLeaderBit8 | This bit contributes weight 8 to the field leader restored in room 215.<br>Team selection skips IDs 6, 7 and 8. Only the triplets for IDs 6 and 7<br>overlap the saved leader in bits 168–171. |
| 0211 | 171 | RestoredFieldLeaderBit1 | This bit contributes weight 1 to the field leader restored in room 215.<br>Team selection skips IDs 6, 7 and 8. Only the triplets for IDs 6 and 7<br>overlap the saved leader in bits 168–171. |
| 0211 | 174 | RegalTeamBit | The debug preset for actor 100 sets bit 174, Regal's team bit at 150 + 8 * 3.<br>Room 215 skips ID 8 when restoring team assignments. |
| 0211 | 178 | KratosSlotBit2 |  |
| 0211 | 179 | KratosSlotBit1 |  |
| 0213 | 182 | DoorPanels42And43Open | When this bit is set, entry offsets door panels 42 and 43 by +100 and -100. Each<br>of the three exits restores both offsets to zero and clears the bit. |
| 0213 | 186 | LongRangeFireIntroductionStarted | The ring changer plays the introduction only while this bit is clear. It sets<br>the bit before Lloyd explains that the stronger fire can reach farther. The<br>current ring mode and six target flags are separate. |
| 0213 | 190 | LongRangeFireTarget400Cleared | Long-range fire hitting target 400 hides the corresponding scenery node, disables<br>ring contact, removes emitter 9100, and sets bit 190. Entry restores the cleared<br>state. Once all six target bits are set, the remaining blockers disappear and<br>Asgard progress advances to 3020. |
| 0213 | 191 | LongRangeFireTarget401Cleared | Long-range fire hitting target 401 hides the corresponding scenery node, disables<br>ring contact, removes emitter 9101, and sets bit 191. Entry restores the cleared<br>state. Once all six target bits are set, the remaining blockers disappear and<br>Asgard progress advances to 3020. |
| 0213 | 192 | LongRangeFireTarget402Cleared | Long-range fire hitting target 402 hides the corresponding scenery node, disables<br>ring contact, removes emitter 9102, and sets bit 192. Entry restores the cleared<br>state. Once all six target bits are set, the remaining blockers disappear and<br>Asgard progress advances to 3020. |
| 0213 | 193 | LongRangeFireTarget403Cleared | Long-range fire hitting target 403 hides the corresponding scenery node, disables<br>ring contact, removes emitter 9103, and sets bit 193. Entry restores the cleared<br>state. Once all six target bits are set, the remaining blockers disappear and<br>Asgard progress advances to 3020. |
| 0213 | 194 | LongRangeFireTarget404Cleared | Long-range fire hitting target 404 hides the corresponding scenery node, disables<br>ring contact, removes emitter 9104, and sets bit 194. Entry restores the cleared<br>state. Once all six target bits are set, the remaining blockers disappear and<br>Asgard progress advances to 3020. |
| 0213 | 195 | LongRangeFireTarget405Cleared | Long-range fire hitting target 405 hides the corresponding scenery node, disables<br>ring contact, removes emitter 9105, and sets bit 195. Entry restores the cleared<br>state. Once all six target bits are set, the remaining blockers disappear and<br>Asgard progress advances to 3020. |
| 0214 | 168 | RestoredFieldLeaderBit8 | Asgard room 215 restores the saved field leader from bits 168..171 with weights<br>8/4/2/1. This bit contributes 8. When saving the low bit, room 214 sets bit 172<br>for odd IDs and clears bit 170 for even IDs, leaving bit 171 unchanged. |
| 0214 | 169 | RestoredFieldLeaderBit4 | Asgard room 215 restores the saved field leader from bits 168..171 with weights<br>8/4/2/1. This bit contributes 4. When saving the low bit, room 214 sets bit 172<br>for odd IDs and clears bit 170 for even IDs, leaving bit 171 unchanged. |
| 0214 | 170 | RestoredFieldLeaderBit2 | Asgard room 215 restores the saved field leader from bits 168..171 with weights<br>8/4/2/1. This bit contributes 2. When saving the low bit, room 214 sets bit 172<br>for odd IDs and clears bit 170 for even IDs, leaving bit 171 unchanged. |
| 0214 | 172 | LeaderLowBitSaveMiswrite | Room 214 sets bit 172 for odd leader IDs and clears bit 170 for even IDs. Room<br>215 still restores the low bit from 171. This save error leaves bit 172 unused<br>when restoring the leader. |
| 0217 | 155 | LloydSlotBit1 |  |
| 0217 | 156 | ColetteTeamBit |  |
| 0217 | 157 | ColetteSlotBit2 |  |
| 0217 | 160 | GenisSlotBit2 |  |
| 0217 | 162 | RaineTeamBit |  |
| 0217 | 164 | RaineSlotBit1 |  |
| 0217 | 165 | SheenaTeamBit |  |
| 0217 | 166 | SheenaSlotBit2 |  |
| 0217 | 167 | SheenaSlotBit1 |  |
| 0215, 0217 | 168 | RestoredFieldLeaderBit8 | This bit contributes weight 8 to the field leader restored in room 215.<br>Team selection skips IDs 6, 7 and 8. Only the triplets for IDs 6 and 7<br>overlap the saved leader in bits 168–171. |
| 0215 | 169 | RestoredFieldLeaderBit4 | This bit contributes weight 4 to the field leader restored in room 215.<br>Team selection skips IDs 6, 7 and 8. Only the triplets for IDs 6 and 7<br>overlap the saved leader in bits 168–171. |
| 0215 | 170 | RestoredFieldLeaderBit2 | This bit contributes weight 2 to the field leader restored in room 215.<br>Team selection skips IDs 6, 7 and 8. Only the triplets for IDs 6 and 7<br>overlap the saved leader in bits 168–171. |
| 0215, 0217 | 171 | RestoredFieldLeaderBit1 | This bit contributes weight 1 to the field leader restored in room 215.<br>Team selection skips IDs 6, 7 and 8. Only the triplets for IDs 6 and 7<br>overlap the saved leader in bits 168–171. |
| 0217 | 174 | RegalTeamBit | The debug preset for actor 100 sets bit 174, Regal's team bit at 150 + 8 * 3.<br>Room 215 skips ID 8 when restoring team assignments. |
| 0217 | 178 | KratosSlotBit2 |  |
| 0217 | 179 | KratosSlotBit1 |  |
| 0215 | 183 | LeftSlidingSectionInward | Sliding the left section toggles the bit and scenery layout. Entry restores<br>collision actor 3000 at X -607 when set or X -1247 when clear. Inward means<br>toward the middle of the room. |
| 0215 | 184 | RightSlidingSectionInward | Sliding the right section toggles the bit and scenery layout. Entry restores<br>collision actor 3001 at X 2840 when set or X 3480 when clear. Inward means<br>toward the middle of the room. |
| 0215 | 185 | EntranceAlternateBlockLayoutSelected | Entry in 215 at Asgard progress 3200 marks this. Room 208 uses it with progress<br><=3200 to switch from its initial four scenery blocks to the alternate<br>three-block layout plus movable block 213; later progress also selects the<br>alternate layout independently. This is a layout selector, not a permanent visit<br>flag. |
| 0215 | 187 | LeftSupportSwitchActivated | The support team marks switch 4000 and checks the opposite switch. Dialogue<br>identifies the remaining switch. Entry restores its scenery and trigger. With<br>both marked at the applicable stage, the teams reunite and the saved leader<br>returns. |
| 0215 | 188 | RightSupportSwitchActivated | The support team marks switch 4003 and checks the opposite switch. Dialogue<br>identifies the remaining switch. Entry restores its scenery and trigger. With<br>both marked at the applicable stage, the teams reunite and the saved leader<br>returns. |
| 0215 | 189 | PassageTo0210UnlockMessageShown | On the first passage from room 215 to 210, event 6006 shows the unlock<br>notice and sets this bit before changing fields. Later trips skip the notice. |
| 0218 | 150 | SealEntranceBlockerSuppressed | Colette's oracle-stone entrance scene sets this alongside the separate slab mark<br>151. Before story 1302000, entry creates collision blocker 200 only while this is<br>clear. From story 1302000 the entry instead uses its open-layout override. This<br>flag suppresses the entrance blocker; it does not replace the independent<br>slab/exit state or the permanent story stage. |
| 0218 | 151 | SealEntranceSlabRetracted | The oracle-stone scene translates scenery part 84 to Y offset -250, creates<br>passage 6001 to room 219 and sets this alongside blocker mark 150. Before story<br>1302000, entry restores offset 0 when clear or -250 plus the passage when set.<br>Later stages restore the open layout independently. |
| 0220 | 152 | Boundary5051SideMarked | Crossing boundary 5051 sets this bit and replaces the trigger with boundary 5050<br>at a different location. Crossing 5050 clears the bit and restores 5051. Ring<br>contact has no further effect on either side. |
| 0226, 0227, 0228, 0229 | 150 | LowerElevatorMiddleLandingSelected | Island Ranch 227 restores lower elevator actor 300 at Z 3530 when this bit alone<br>is selected among 150..152. Its first ascent sets it; returning from 228 sets it<br>and clears 151/152. The zero selection restores the bottom landing. This is<br>platform position, not a floor-unlocked milestone. |
| 0226, 0227, 0228, 0229 | 151 | LowerElevatorUpperLandingSelected | When this is the only bit set among 150..152, Island Ranch 227 restores lower<br>elevator actor 300 at Z 7870. The passage is at Z 7970. The ascent after the<br>revolt and the return from room 229 both set this bit and clear 150. |
| 0227, 0228 | 152 | LowerElevatorRestoreSuppressed | This bit prevents restoration of the lower elevator at all three landings in<br>Island Ranch 227. Both the debug down-reset and the return from room 228 clear<br>it. |
| 0227, 0229, 0230, 0232 | 153 | UpperElevatorLowerLandingSelected | Island Ranch 227 restores upper elevator actor 301 at Z 10330 minus 100 when this<br>bit alone is selected among 153..155. Returns from 229/230 select this lower<br>landing; the ascent clears it in favor of 154. Debug upper reset clears all<br>three, while its jump preset sets 153. |
| 0227, 0229, 0230, 0232 | 154 | UpperElevatorMiddleLandingSelected | Island Ranch 227 restores upper elevator actor 301 at Z 12830 minus 100 when this<br>bit alone is selected among 153..155. Moving from either adjacent landing selects<br>it. Room 230 selects it only after all three distinct lock flags are set, before<br>returning through the middle passage. |
| 0227, 0229, 0230, 0232 | 155 | UpperElevatorUpperLandingSelected | Island Ranch 227 restores upper elevator actor 301 at Z 23360 minus 100 when this<br>bit alone is selected among 153..155. The ascent and return from room 232 select<br>it; descending clears it in favor of 154. It records a landing, not ranch<br>completion. |
| 0227 | 156 | ElevatorRevoltPlanIntroduced | The first lower-elevator ascent records this immediately before the conversation<br>in which Raine proposes a captive revolt to make the Desians move the elevator<br>higher. It suppresses repeating that introduction; the actual revolt marker is<br>157. |
| 0227, 0228 | 157 | PrisonerRevoltStarted | After all four switches in room 228 are pressed, the prisoner escape and Desian<br>distraction scene sets this as it begins. Room 228 restores the open layout and<br>room 227 allows the lower elevator to reach its upper landing. |
| 0228 | 160 | Switch300Pressed | Accepting the Push the switch prompt for actor 300 sets bit 160, changes that<br>actor's node visibility and reduces its radius from 100 to 30. Entry restores it.<br>Each interaction checks all four switch bits and starts the prisoner revolt only<br>after all are set; declining leaves the bit clear. |
| 0228 | 161 | Switch301Pressed | Accepting the Push the switch prompt for actor 301 sets bit 161, changes that<br>actor's node visibility and reduces its radius from 100 to 30. Entry restores it.<br>Each interaction checks all four switch bits and starts the prisoner revolt only<br>after all are set; declining leaves the bit clear. |
| 0228 | 162 | Switch302Pressed | Accepting the Push the switch prompt for actor 302 sets bit 162, changes that<br>actor's node visibility and reduces its radius from 100 to 30. Entry restores it.<br>Each interaction checks all four switch bits and starts the prisoner revolt only<br>after all are set; declining leaves the bit clear. |
| 0228 | 163 | Switch303Pressed | Accepting the Push the switch prompt for actor 303 sets bit 163, changes that<br>actor's node visibility and reduces its radius from 100 to 30. Entry restores it.<br>Each interaction checks all four switch bits and starts the prisoner revolt only<br>after all are set; declining leaves the bit clear. |
| 0227 | 170 | SoundRingIntroductionStarted | The first change to Sound ring mode sets this before Lloyd, Raine and Genis<br>discuss using the ring's resonance as a key to the machinery. The introduction<br>and current ring mode are separate. |
| 0236, 0237 | 150 | ChasmDetourNoticed | Earth room 237's blocked-path scene has Lloyd say they cannot get past and Raine<br>suggest another way around, then sets this and removes trigger 1501. Entry<br>recreates that trigger only while clear and before quest step 22000. Room 236's<br>Gnomelette-3 dialogue tests the same mark for its chasm-specific reply. It<br>records noticing the detour, not collapsing the path or reaching Gnome. |
| 0237 | 199 | GnomeletteEarthquakeRetryEnabled | Gnomelette 3's synchronized earthquake challenge sets this before checking the<br>ring mode. With Earthquake selected, retries require this bit and a quest step<br>other than 24000. A successful collapse or declining to continue clears the bit.<br>Using the wrong ring mode leaves it set. |
| 0238 | 151 | TrietDesertStoneMarkerSelected | Landmark 45, Triet Desert. |
| 0238 | 152 | OssaIzooldStoneMarkerSelected | Landmark 46, Ossa Mountains and Izoold. |
| 0238 | 153 | ThodaPalmacostaEastStoneMarkerSelected | Landmark 47, Thoda and eastern Palmacosta. |
| 0238 | 154 | HakonesiaPalmacostaNortheastStoneMarkerSelected | Landmark 48, Hakonesia Peak and northeastern Palmacosta. |
| 0238 | 155 | LuinAsgardStoneMarkerSelected | Landmark 49, Luin and Asgard. |
| 0238 | 156 | KatzIslandStoneMarkerSelected | Landmark 50, Katz Island. |
| 0238 | 157 | HimaLuinWestStoneMarkerSelected | Landmark 51, Hima and western Luin. |
| 0238 | 158 | Landmark52ReturnSelected | Landmark 52 return only. The stone has no unlock branch for this bit. |
| 0238 | 159 | ExSkillTutorialReturnSelected | Landmark 62 return only. The stone has no unlock branch for this bit. |
| 0239 | 194 | HimaCaravanReturnSelected | Selects actor placement on entry and the return to Hima caravan landmark 55. |
| 0239 | 196 | LakeUmacyCaravanReturnSelected | Selects actor placement on entry and the return to Lake Umacy caravan landmark 57. |
| 0239 | 197 | AsgardCaravanReturnSelected | Selects actor placement on entry and the return to Asgard caravan landmark 58. |
| 0243 | 192 | NovasCaravan53ReturnSelected | Both exits test this to return to Nova's caravan at landmark 53. |
| 0243 | 199 | PalmacostaCaravanReturnSelected | World event 60 sets this before entry. Both exits use it to return to<br>Palmacosta caravan landmark 60. Hima's inn reminder reuses bit 199. |
| 0250 | 160 | ColetteBirthdayGiftConversationSeen | At story 1304000 the camp interaction with Colette plays its first conversation<br>about the broken birthday present and her loss of appetite only while this is<br>clear, then marks it. Entry clears all four conversation marks at that stage,<br>without clearing the shared affinity latch 164. Colette's repeat starts the next<br>scene and advances the story; the other companions retain shorter repeat replies.<br>This is the current camp conversation state, not a global story-completion flag. |
| 0250 | 161 | GenisTofuCurryConversationSeen | At story 1304000 the camp interaction with Genis plays its first conversation<br>about the tofu curry and Raine's cooking only while this is clear, then marks it.<br>Entry clears all four conversation marks at that stage, without clearing the<br>shared affinity latch 164. Colette's repeat starts the next scene and advances<br>the story; the other companions retain shorter repeat replies. This is the<br>current camp conversation state, not a global story-completion flag. |
| 0250 | 162 | KratosExsphereAndParentsConversationSeen | At story 1304000 the camp interaction with Kratos plays its first conversation<br>about Exspheres and Lloyd's parents only while this is clear, then marks it.<br>Entry clears all four conversation marks at that stage, without clearing the<br>shared affinity latch 164. Colette's repeat starts the next scene and advances<br>the story; the other companions retain shorter repeat replies. This is the<br>current camp conversation state, not a global story-completion flag. |
| 0250 | 163 | RaineAngelTransformationConversationSeen | At story 1304000 the camp interaction with Raine plays its first conversation<br>about Colette's transformation into an angel only while this is clear, then marks<br>it. Entry clears all four conversation marks at that stage, without clearing the<br>shared affinity latch 164. Colette's repeat starts the next scene and advances<br>the story; the other companions retain shorter repeat replies. This is the<br>current camp conversation state, not a global story-completion flag. |
| 0250 | 164 | CampConversationAffinityAdjustmentClaimed | One shared latch gates the camp's first affinity adjustment: Colette +60; Genis<br>choice 1 +60 or choice 2 -60; Kratos choice 1 +60 or choice 2 +120; Raine choice<br>1 +60. Raine choice 2 neither adjusts affinity nor claims the latch. The four<br>individual conversation marks are independent, and entry clears those at story<br>1304000 without clearing this latch. Preserve the negative adjustment and the<br>branch that leaves eligibility available; this is not an unconditional<br>first-conversation bonus. |
| 0254 | 160 | Lift150UpperLandingSelected | Passenger levels Z 2560 and 5860. |
| 0254 | 161 | Lift151LowerLandingSelected | Passenger levels Z 460 and 2560. Set selects the lower landing, clear the<br>upper. Operation also requires the orb-target-45 flag. |
| 0254 | 162 | Lift152UpperLandingSelected | Passenger levels are Z 10 and 460. Entry translates the scenery by 460 and<br>raising the lift translates it by 450. Both place collision at Z 360. Operation<br>also depends on story stage 12203100. |
| 0254 | 163 | Lift153UpperLandingSelected | Passenger levels are Z 10 and 2560. Operation also depends on story stage<br>12203200. |
| 0252, 0253 | 170 | PassCodePowerOfAcquired | The three pass-code guards choose their phrases from the groups already<br>acquired, so the password depends on defeat order. Orochi in 252 repeats the<br>phrase recorded in bits 170..178. Terminal 220 in room 254 compares these<br>with separate selection bits 180..188. Acquiring a phrase leaves the door<br>locked.<br>The room 261 guard sets this when defeated first. |
| 0254 | 170 | PassCodePowerOfAcquired | The room 261 guard sets this when defeated first. |
| 0252, 0253, 0254 | 171 | PassCodeManaIsAcquired | The room 261 guard sets this when defeated second. |
| 0252, 0253, 0254 | 172 | PassCodeWhisperingOfGiantTreeAcquired | The room 261 guard sets this when defeated third. |
| 0252, 0253, 0254 | 173 | PassCodeLifeOfAcquired | The room 264 guard sets this when defeated first. |
| 0252, 0253, 0254 | 174 | PassCodeSeedIsAcquired | The room 264 guard sets this when defeated second. |
| 0252, 0253, 0254 | 175 | PassCodeRadianceOfLifeAcquired | The room 264 guard sets this when defeated third. |
| 0252, 0253, 0254 | 176 | PassCodeLightOfAcquired | The room 253 guard sets this when defeated first. |
| 0252, 0253, 0254 | 177 | PassCodeStarIsAcquired | The room 253 guard sets this when defeated second. |
| 0252, 0253, 0254 | 178 | PassCodeFoundationOfWorldAcquired | The room 253 guard sets this when defeated third. |
| 0254 | 180 | PassCodePowerOfSelected | Prompt 1, choice line 3. The terminal checks acquired bit 170. |
| 0254 | 181 | PassCodeLifeOfSelected | Prompt 1, choice line 4. The terminal checks acquired bit 173. |
| 0254 | 182 | PassCodeLightOfSelected | Prompt 1, choice line 5. The terminal checks acquired bit 176. |
| 0254 | 183 | PassCodeManaIsSelected | Prompt 2, choice line 3. The terminal checks acquired bit 171. |
| 0254 | 184 | PassCodeSeedIsSelected | Prompt 2, choice line 4. The terminal checks acquired bit 174. |
| 0254 | 185 | PassCodeStarIsSelected | Prompt 2, choice line 5. The terminal checks acquired bit 177. |
| 0254 | 186 | PassCodeWhisperingOfGiantTreeSelected | Prompt 3, choice line 3. The terminal checks acquired bit 172. |
| 0254 | 187 | PassCodeRadianceOfLifeSelected | Prompt 3, choice line 4. The terminal checks acquired bit 175. |
| 0254 | 188 | PassCodeFoundationOfWorldSelected | Prompt 3, choice line 5. The terminal checks acquired bit 178. |
| 0254 | 189 | PassCodeDoorUnlockStarted | The terminal sets this only on the successful pass-code path, after clearing the<br>nine current-selection bits and immediately before removing blocker 230 and<br>sliding the two door panels by -100/+100 X. Entry restores the opened panels and<br>omits the blocker. It is distinct from merely acquiring all three code phrases. |
| 0257 | 155 | BlockRoomEntryFrom0257Marked | The passage from room 257 sets this immediately before entering block room 265.<br>Both room-265 exits clear it along with the other entry marker. Room 265 reads it<br>to restore block actor 200 at (975,20,0) when set, versus (-975,920,0) when<br>clear. |
| 0260 | 156 | BlockRoomEntryFrom0260Marked | The passage from room 260 sets this just before entering block room 265. Both<br>exits from room 265 clear it along with the other entry marker. Any effect<br>beyond marking the entrance is unknown. |
| 0261, 0264 | 170 | PassCodePowerOfAcquired | The three pass-code guards choose their phrases from the groups already<br>acquired, so the password depends on defeat order. Orochi in 252 repeats the<br>phrase recorded in bits 170..178. Terminal 220 in room 254 compares these<br>with separate selection bits 180..188. Acquiring a phrase leaves the door<br>locked.<br>The room 261 guard sets this when defeated first. |
| 0261, 0264 | 171 | PassCodeManaIsAcquired | The room 261 guard sets this when defeated second. |
| 0261, 0264 | 172 | PassCodeWhisperingOfGiantTreeAcquired | The room 261 guard sets this when defeated third. |
| 0261, 0264 | 173 | PassCodeLifeOfAcquired | The room 264 guard sets this when defeated first. |
| 0261, 0264 | 174 | PassCodeSeedIsAcquired | The room 264 guard sets this when defeated second. |
| 0261, 0264 | 175 | PassCodeRadianceOfLifeAcquired | The room 264 guard sets this when defeated third. |
| 0261, 0264 | 176 | PassCodeLightOfAcquired | The room 253 guard sets this when defeated first. |
| 0261, 0264 | 177 | PassCodeStarIsAcquired | The room 253 guard sets this when defeated second. |
| 0261, 0264 | 178 | PassCodeFoundationOfWorldAcquired | The room 253 guard sets this when defeated third. |
| 0265 | 155 | BlockRoomEntryFrom0257Marked | The passage from room 257 sets this immediately before entering block room 265.<br>Both room-265 exits clear it along with the other entry marker. Room 265 reads it<br>to restore block actor 200 at (975,20,0) when set, versus (-975,920,0) when<br>clear. |
| 0265 | 156 | BlockRoomEntryFrom0260Marked | The passage from room 260 sets this just before entering block room 265. Both<br>exits from room 265 clear it along with the other entry marker. Any effect<br>beyond marking the entrance is unknown. |
| 0267, 0268 | 153 | AvoidFightingAloneReminderPending | Before the electric-orb passage opens, battle result 1 in room 268 sets this and<br>returns Lloyd to room 267 at (2252,1082,0). On arrival Lloyd reminds himself to<br>avoid fighting alone, then the request clears. Result 3 triggers a separate<br>recapture that resets the story and cell door. |
| 0267, 0268, 0269 | 154 | ElectricOrbPassageEnabled | Room 268's guard puzzle requires both pad counters above 2 with the Electric Orb<br>ring. Its solution sets this before the opening animation, disables the guards<br>temporarily, removes blocker 200 and creates passage 7010 to room 269. While set<br>it also selects ordinary battle handling instead of solo recapture logic and<br>enables that passage/camera layout before story 1105200. Entries in 267/269<br>consume it only at story 1105100, advancing to 1105200; later layout access<br>follows story progression independently. |
| 0268 | 160 | ElectricOrbIntroductionStarted | Changing the ring to SylvarantElectricOrb plays the introduction only while this<br>bit is clear. It sets the bit before Lloyd explains that the fire became<br>electricity and may stop the machines (messages 195..200). Other rooms use the<br>same bit for a 45-degree component of the Cycle Lock rotation. |
| 0269, 0271, 0272, 0273, 0275 | 160 | CycleLockRotationBit45 | Room 270 encodes the Cycle Lock rotation in bits 160..162. Before entry,<br>room 269 sets [0,1,0] (-90 degrees) and room 275 sets [1,1,1] (-315<br>degrees). Side rooms 271/272/273 test this orientation, including branches<br>with empty bodies. Room 271 creates its 1500-Gald chest for [1,0,0] (-45<br>degrees). The room-268 Electric Orb introduction and passage unlocks are<br>separate.<br>Contributes -45 degrees. |
| 0270 | 160 | CycleLockRotationBit45 | Three signed contributions give the Cycle Lock eight rotations from 0 to -315<br>degrees in 45-degree steps. Entry attaches scenery at that angle, which also<br>determines the exits.<br>Contributes -45 degrees. |
| 0269, 0270, 0271, 0272, 0273, 0275 | 161 | CycleLockRotationBit90 | Contributes -90 degrees. |
| 0269, 0270, 0271, 0272, 0273, 0275 | 162 | CycleLockRotationBit180 | Contributes -180 degrees. |
| 0267, 0268 | 173 | Cell300Open | Prison room 267 restores cell-door scenery track 0 when this is set; while clear<br>it creates interaction 300 and collision blocker 200. That interaction opens the<br>cell, sets this mark and removes the interaction/blocker. The three doors remain<br>independent. Hitting the guard during Lloyd's escape opens this first door too.<br>Room 268's result-3 recapture resets the story to 1101000, restores the Fire ring<br>and clears only this cell-door mark before returning Lloyd to his cell. |
| 0267 | 174 | Cell301Open | Prison room 267 restores cell-door scenery track 1 when this is set; while clear<br>it creates interaction 301 and collision blocker 202. That interaction opens the<br>cell, sets this mark and removes the interaction/blocker. The three doors remain<br>independent. |
| 0267 | 175 | Cell302Open | Prison room 267 restores cell-door scenery track 2 when this is set; while clear<br>it creates interaction 302 and collision blocker 204. That interaction opens the<br>cell, sets this mark and removes the interaction/blocker. The three doors remain<br>independent. |
| 0269 | 190 | RheairdDepartureFrom0269Marked | At story 2404000 the exit from room 269 to room 278 sets this. Room 278 entry at<br>that same story stage tests it before the Rheaird departure scene: Lloyd<br>identifies the craft, Sheena urges haste, and the scene advances to 2405000 and<br>sets the separate RheairdsAvailable flag. The mark itself is not cleared there;<br>preserve the story-stage guard rather than converting it into a permanently<br>acquired-craft flag. |
| 0276 | 164 | Block300TransferPositionRecorded |  |
| 0276 | 165 | Block300TransferLowerRow |  |
| 0276 | 166 | Block300TransferRightColumn |  |
| 0278 | 190 | RheairdDepartureFrom0269Marked | At story 2404000 the exit from room 269 to room 278 sets this. Room 278 entry at<br>that same story stage tests it before the Rheaird departure scene: Lloyd<br>identifies the craft, Sheena urges haste, and the scene advances to 2405000 and<br>sets the separate RheairdsAvailable flag. The mark itself is not cleared there;<br>preserve the story-stage guard rather than converting it into a permanently<br>acquired-craft flag. |
| 0279, 0280 | 163 | BlockTransferPlatformLowered | Powered switch 200 in room 280 sets this to lower the transfer platform node from<br>Z offset 400 to -600, moving any transferred blocks and their collision actors<br>down by 1000. Reversing clears it. Entry restores that height; room 279 omits its<br>platform collision and transferred blocks while lowered. The ring timer remains<br>a separate prerequisite. |
| 0279, 0280 | 164 | Block300TransferPositionRecorded |  |
| 0279, 0280 | 165 | Block300TransferLowerRow |  |
| 0279, 0280 | 166 | Block300TransferRightColumn |  |
| 0279, 0280 | 167 | Block301TransferPositionRecorded |  |
| 0279, 0280 | 168 | Block301TransferLowerRow |  |
| 0279, 0280 | 169 | Block301TransferRightColumn |  |
| 0280 | 181 | Barrier315Lowered | Powered switch 201 requires a positive field countdown before offering its<br>toggle. Set lowers its scenery node by 250 and removes passage blocker actor 315;<br>clear restores zero translation and blocker 315 at (210,1325,0). Entry restores<br>that state. This is separate from the block-transfer platform and its ring-timer<br>prerequisite. |
| 0282, 0284 | 150 | Room0285ArrivalMarked | The passage from Heimdall room 282 and both rest and departure routes from room<br>284 set this just before entering room 285 at (326,-217,0). The routes use<br>different headings. No additional effect is known. |
| 0300 | 150 | PreTowerConversationAffinityBonusClaimed | Before the Tower, the first qualifying conversation in Hima with Colette, Genis,<br>Raine, Sheena or Kratos awards +60 affinity and sets this shared bit. Later<br>conversations can still play. Agreeing to talk with Colette also advances the<br>story to 2202000. |
| 0300 | 199 | PietroInnReminderEnabled | The overworld Hima entry and the Luin escort-arrival branch mark this.<br>Inn-approach event 3000 uses it with SophiaBoltzmanBookQuestExplained and not<br>PietroHealed to select the Pietro/book/horn reminders, then clears it at the end<br>of the event regardless of which branch ran. Accepting the return escort to Luin<br>also clears it before leaving. This is a current reminder switch, not healing<br>Pietro or completing the book quest; the equal-valued caravan selector remains a<br>separate world use. |
| 0309 | 150 | OracleConversationAffinityBonusClaimed | One shared +60 affinity opportunity across the Colette, Genis and Kratos<br>conversations after the oracle. Dialogue repeats; only the bonus is gated. |
| 0317 | 172 | NightInvitationRank2Dispatched | Invitation attempted for affinity rank 2. |
| 0317 | 173 | NightInvitationRank3Dispatched | Invitation attempted for affinity rank 3. |
| 0317 | 174 | NightInvitationRank4Dispatched | Invitation attempted for affinity rank 4. |
| 0317 | 181 | ColetteNightInvitationDeclined |  |
| 0317 | 182 | GenisNightInvitationDeclined |  |
| 0317 | 183 | RaineNightInvitationDeclined |  |
| 0317 | 184 | SheenaNightInvitationDeclined |  |
| 0317 | 185 | ZelosNightInvitationDeclined |  |
| 0317 | 186 | PreseaNightInvitationDeclined |  |
| 0317 | 187 | RegalNightInvitationDeclined |  |
| 0317 | 188 | KratosNightInvitationDeclined |  |
| 0322 | 161 | PreseaDoctorEscortMarked |  |
| 0322 | 162 | ZelosDoctorEscortMarked |  |
| 0322 | 163 | RaineDoctorEscortMarked |  |
| 0322 | 164 | RegalDoctorEscortMarked |  |
| 0322 | 165 | SheenaDoctorEscortMarked |  |
| 0322 | 166 | GenisDoctorEscortMarked | Ranks 7,6,4 mark Genis. Rank 5 removes him without setting this bit. |
| 0322 | 167 | ColetteDoctorEscortMarked |  |
| 0323 | 158 | IceBlock502FormationStarted | Ice-ring contact with droplet actor 500 (suiteki) sets this before the droplet<br>disappears and ice block 502 (koori_block) forms at Z 1050. Event 4501 checks<br>for landing at 744/745/750. Re-entry with this bit set restores the block<br>directly at Z 900, even if formation had only just begun. |
| 0324 | 150 | StatuePuzzleDoorOpened | Statue angles of 270, 0 or 360, 90 and 270 degrees shift the door by -200 X,<br>remove blocker 5012, disable all four statue interactions and set this bit.<br>Entry restores both the open door and solved angles. The clue conversation uses<br>a separate flag. |
| 0324 | 154 | IceBlock5002FormationStarted | Ice-mode ring contact with target 5010 sets this before removing its blocker and<br>forming ice actor 5002 at Z -150. The corresponding oscillating target task stops<br>while it is set. All four normal room exits clear both temporary block bits;<br>these are separate from the permanently frozen lake flag. |
| 0324 | 155 | IceBlock5001FormationStarted | Ice-mode ring contact with target 5011 sets this before removing its blocker and<br>forming ice actor 5001 at Z 600. The corresponding oscillating target task stops<br>while it is set. All four normal room exits clear both temporary block bits;<br>these are separate from the permanently frozen lake flag. |
| 0324 | 165 | DoorRiddleConversationSeen | The first interaction with actor 204 sets this after the party discusses the<br>door clue. Later interactions still show the clue. Bit 150 marks the door<br>opening when the party solves the statue puzzle. |
| 0326, 0327 | 150 | VillageEntranceArrivalAnimationPending | The village entrance sequence from Mizuho 326 attaches and hides the controlled<br>actor, sets this and changes to room 327 at (458,-64,2). Room 327 entry uses it<br>to start scenery track 0 with duration 250; after returning field control it<br>waits 5 ticks and clears the request. Preserve that early clear rather than<br>interpreting it as animation completion or a permanent door-open flag. |
| 0326 | 1700 | KuchinawaDuelConversationAffinityBonusClaimed | At local stage 20001, the seven companion conversations share one +60 affinity<br>opportunity using this single bit. Dialogue repeats; it is not one bonus per<br>character. Accepting Orochi's duel-departure prompt clears the latch before<br>changing to 0329. |
| 0362 | 153 | LloydTeamBit |  |
| 0362 | 154 | LloydSlotBit2 |  |
| 0362 | 155 | LloydSlotBit1 |  |
| 0362 | 156 | ColetteTeamBit |  |
| 0362 | 157 | ColetteSlotBit2 |  |
| 0362 | 158 | ColetteSlotBit1 |  |
| 0362 | 159 | GenisTeamBit |  |
| 0362 | 160 | GenisSlotBit2 |  |
| 0362 | 161 | GenisSlotBit1 |  |
| 0362 | 162 | RaineTeamBit |  |
| 0366 | 162 | RaineTeamBit | At bit 150 + character ID * 3, clear selects team A and set selects<br>team B. Room 366 explicitly tests Raine's ID-4 bit to stage her in the first<br>remote-team communication scene. This is team membership, separately from either<br>saved leader and from Raine's affinity. |
| 0362 | 163 | RaineSlotBit2 |  |
| 0362 | 164 | RaineSlotBit1 |  |
| 0362, 0366 | 168 | TeamALeaderBit8 | Weight 8 in team A's saved leader. |
| 0362, 0366 | 169 | TeamALeaderBit4 | Weight 4 in team A's saved leader. |
| 0362, 0366 | 170 | TeamALeaderBit2 | Weight 2 in team A's saved leader. |
| 0362, 0366 | 171 | TeamALeaderBit1 | Weight 1 in team A's saved leader. |
| 0362, 0366 | 172 | TeamBLeaderBit8 | Weight 8 in team B's saved leader. |
| 0362, 0366 | 173 | TeamBLeaderBit4 | Weight 4 in team B's saved leader. |
| 0362, 0366 | 174 | TeamBLeaderBit2 | Weight 2 in team B's saved leader. |
| 0362, 0366 | 175 | TeamBLeaderBit1 | Weight 1 in team B's saved leader. |
| 0362 | 177 | KratosTeamBit |  |
| 0362 | 178 | KratosSlotBit2 |  |
| 0362 | 179 | KratosSlotBit1 |  |
| 0363 | 180 | Target400RemovalMarked | Below Light Seal progress 13100, contact with target 400 shrinks its scenery<br>node to zero, plays the removal effect, advances progress to 13100 and sets this<br>bit. Completing the Light Seal is a separate milestone. |
| 0361, 0363 | 182 | SheenaEncounterFrom0363Pending | Sheena's encounter in room 363 sets Light Seal progress to 11500, marks this<br>approach and redirects to room 361. Room 361 clears the mark while staging the<br>meeting and advances progress to 12000. The encounter requires Sheena to be<br>absent and no earlier Balacruf encounter. Battle completion and recruitment are<br>separate. |
| 0361, 0364 | 183 | SheenaEncounterFrom0364Pending | Sheena's encounter in room 364 sets Light Seal progress to 11500, marks this<br>approach and redirects to room 361. Room 361 clears the mark while staging the<br>meeting and advances progress to 12000. The encounter requires Sheena to be<br>absent and no earlier Balacruf encounter. Battle completion and recruitment are<br>separate. |
| 0361, 0362 | 184 | SplitPartySetupMarked | The first room-362 entry sets this before sampling Sheena's party presence into<br>bit 185. Room 361 tests it before restoring the saved party during the applicable<br>Light Seal stages. Setup can begin before every team slot and leader<br>has been assigned. |
| 0361, 0362, 0364, 0366 | 185 | ThreeMemberTeamAEnabled | Only the first room-362 setup samples whether Sheena is present and sets this.<br>Set allows team A's third member and the selectable three-plus-three layout;<br>clear uses the initial two-person Lloyd/Colette exploration team with three<br>companions on the circles. The value is a setup snapshot, not a live Sheena<br>party-membership check. Room 361 uses it when restoring the six-member saved<br>party. |
| 0361, 0362 | 186 | TeamSelectionLocked | The room-362 companion interactions allow team selection when Light Seal progress<br>is below 11000 or this bit is clear. Confirming a choice sets it; entry also sets<br>it in fixed story/staging modes. With the applicable progress and set bit, entry<br>restores the existing split rather than reopening selection. Room 361 clears it<br>on entry. The early-stage override remains explicit. |
| 0361, 0362, 0363, 0364, 0366 | 187 | TeamBSelected | Switching teams restores the chosen team's saved leader and sets this bit for<br>team B or clears it for team A. The bit controls entry layouts and passages.<br>Entering room 361 or canceling communication in room 366 also clears it, so it<br>can differ from the current party. |
| 0362, 0364 | 190 | Room0364EntranceWalkPending | Both the normal room-362 passage and its split-party departure scene set this<br>before entering 364 at (-59,700,-2). Room 364 suppresses the immediate<br>transition, walks the controlled actor to (-59,108,-2) and clears the marker. It<br>records arrival staging, not an opened shortcut. |
| 0361, 0362 | 195 | AskaEntranceReminderSuppressed | The normal descent from room 362 sets this before returning to 361. Room 361<br>requires it clear for the conditional Aska/Linkite/Nova reminder chain. The other<br>quest prerequisites and stages remain independent; this marker suppresses that<br>entrance reminder rather than proving Aska was found or a pact formed. |
| 0366, 0368 | 197 | LowerLandingArrivalPending | This marks an arrival at the lower landing of room 368. Room 366 leads to the<br>lower landing near Z 0 and room 367 to the middle landing at Z 2989. Both lead<br>to the upper landing at Z 5965 and 5985 respectively. Room 368 checks each mark<br>independently, selects its scenery and clears the mark. |
| 0367, 0368 | 198 | MiddleLandingArrivalPending | This marks an arrival at the middle landing of room 368. Room 366 leads to the<br>lower landing near Z 0 and room 367 to the middle landing at Z 2989. Both lead<br>to the upper landing at Z 5965 and 5985 respectively. Room 368 checks each mark<br>independently, selects its scenery and clears the mark. |
| 0366, 0367, 0368 | 199 | UpperLandingArrivalPending | This marks an arrival at the upper landing of room 368. Room 366 leads to the<br>lower landing near Z 0 and room 367 to the middle landing at Z 2989. Both lead<br>to the upper landing at Z 5965 and 5985 respectively. Room 368 checks each mark<br>independently, selects its scenery and clears the mark. |
| 0380 | 1700 | ColiseumSoloResultEntryCheckPending | Solo beginner and intermediate results in Meltokio 392 set this before returning<br>to town. Room 380 checks coliseum, Zelos and story requirements for the Tokunaga<br>and Seles follow-ups, then clears the bit even if no scene plays. Permanent<br>class-clear flags are separate. |
| 0390, 0391 | 161 | ColetteColiseumAffinityPick | Solo registration clears bits 161..168 and records the companion with the<br>highest affinity among those present (IDs 2..9), independently of bonuses and<br>the entrant. The encouragement scene pairs Lloyd with that companion and a<br>matching non-Lloyd entrant with Lloyd. Cancellation and the end of the scene<br>clear the bits. The scene may be unreachable in normal play.<br>Affinity pick Colette (ID 2). |
| 0390, 0391 | 162 | GenisColiseumAffinityPick | Affinity pick Genis (ID 3). |
| 0390, 0391 | 163 | RaineColiseumAffinityPick | Affinity pick Raine (ID 4). |
| 0390, 0391 | 164 | SheenaColiseumAffinityPick | Affinity pick Sheena (ID 5). |
| 0390, 0391 | 165 | ZelosColiseumAffinityPick | Affinity pick Zelos (ID 6). |
| 0390, 0391 | 166 | PreseaColiseumAffinityPick | Affinity pick Presea (ID 7). |
| 0390, 0391 | 167 | RegalColiseumAffinityPick | Affinity pick Regal (ID 8). |
| 0390, 0391 | 168 | KratosColiseumAffinityPick | Affinity pick Kratos (ID 9). |
| 0390, 0391 | 170 | LloydColiseumDebutEntrantSelected | Bits 170..177 record the debut entrant only. Room 390 selects the entrant,<br>snapshots the party, removes the others and sets the bit, with the Zelos<br>exception below. It sets coliseum progress to 3000 and transfers to 391. At<br>5000, room 391 restores that entrant and shows the need to save Kate before<br>returning to 390. Regal precedes Presea in this group. |
| 0390, 0391 | 171 | ColetteColiseumDebutEntrantSelected |  |
| 0390, 0391 | 172 | GenisColiseumDebutEntrantSelected |  |
| 0390, 0391 | 173 | RaineColiseumDebutEntrantSelected |  |
| 0390, 0391 | 174 | SheenaColiseumDebutEntrantSelected |  |
| 0390, 0391 | 175 | ZelosColiseumDebutEntrantSelected | Zelos sets this bit before the party snapshot. |
| 0390, 0391 | 176 | RegalColiseumDebutEntrantSelected |  |
| 0390, 0391 | 177 | PreseaColiseumDebutEntrantSelected |  |
| 0392 | 1700 | ColiseumSoloResultEntryCheckPending | Solo beginner and intermediate results in Meltokio 392 set this before returning<br>to town. Room 380 checks coliseum, Zelos and story requirements for the Tokunaga<br>and Seles follow-ups, then clears the bit even if no scene plays. Permanent<br>class-clear flags are separate. |
| 0399, 0400 | 180 | UpstairsRightRoomSelected | The right upstairs door in Meltokio 399 sets this before entering room 400.<br>Entry selects the scenery and exit. Leaving clears the mark and returns to 399<br>at (292,396,425). Right and left follow local X. Each door's flag is checked<br>independently. |
| 0399, 0400 | 181 | UpstairsLeftRoomSelected | The left upstairs door in Meltokio 399 sets this before entering room 400. Entry<br>selects the scenery and exit. Leaving clears the mark and returns to 399 at<br>(-287,396,425). Right and left follow local X. Each door's flag is checked<br>independently. The Kate/Zelos prejudice conversation also requires this mark<br>along with its quest and party conditions. That scene and an unused return path<br>both clear it before returning. The permanent conversation mark is separate. |
| 0399 | 1700 | ColetteBanquetTerraceCompanionSelected |  |
| 0401, 0402 | 1700 | ColetteBanquetTerraceCompanionSelected | Meltokio 401/402 choose a banquet terrace companion explicitly or by highest<br>affinity. Bits 1700..1706 select the terrace scene. Room 402 omits that<br>companion from ordinary hall actors. The eighth selection branch also awards<br>Kratos affinity. |
| 0399, 0401, 0402 | 1701 | GenisBanquetTerraceCompanionSelected |  |
| 0399, 0401, 0402 | 1702 | RaineBanquetTerraceCompanionSelected |  |
| 0399, 0401, 0402 | 1703 | SheenaBanquetTerraceCompanionSelected |  |
| 0399, 0401, 0402 | 1704 | ZelosBanquetTerraceCompanionSelected |  |
| 0399, 0401, 0402 | 1705 | PreseaBanquetTerraceCompanionSelected |  |
| 0399, 0401, 0402 | 1706 | RegalBanquetTerraceCompanionSelected |  |
| 0399 | 1707 | ColetteBanquetTitleConversationSeen | Awards FairLady. |
| 0401, 0402 | 1707 | ColetteBanquetTitleConversationSeen | The first outfit conversation awards a title and sets its bit (1707..1713)<br>for repeat dialogue. The aftermath in 399 clears both groups independently<br>of permanent title ownership.<br>Awards FairLady. |
| 0399, 0401, 0402 | 1708 | GenisBanquetTitleConversationSeen | Awards EasterSunday. |
| 0399, 0401, 0402 | 1709 | RaineBanquetTitleConversationSeen | Awards GlamorousBeauty. |
| 0399, 0401, 0402 | 1710 | SheenaBanquetTitleConversationSeen | Awards YouLookGreat. |
| 0399, 0401, 0402 | 1711 | ZelosBanquetTitleConversationSeen | Awards Narcissist. |
| 0399, 0401, 0402 | 1712 | PreseaBanquetTitleConversationSeen | Awards LittleMadam. |
| 0399, 0401, 0402 | 1713 | RegalBanquetTitleConversationSeen | Awards Dandy. |
| 0411 | 170 | LloydColiseumDebutEntrantSelected | Room 411's event-test choice also sets this bit and sets KateRescueRoute to<br>5000, leaving the other entrant bits unchanged. |
| 0411 | 171 | ColetteColiseumDebutEntrantSelected |  |
| 0411 | 172 | GenisColiseumDebutEntrantSelected |  |
| 0411 | 173 | RaineColiseumDebutEntrantSelected |  |
| 0411 | 174 | SheenaColiseumDebutEntrantSelected |  |
| 0411 | 175 | ZelosColiseumDebutEntrantSelected |  |
| 0411 | 176 | RegalColiseumDebutEntrantSelected |  |
| 0411 | 177 | PreseaColiseumDebutEntrantSelected |  |
| 0412 | 150 | Lift101BranchDetourEnabled | Ring-contact actor 200 toggles this cable-switch state and separately sets the<br>permanent ToizeMineCartSwitchDiscovered flag. Entry restores the switch pose.<br>When set, lift actor 101 takes the extra curved branch to (3004,3450,-150) and<br>back before continuing its normal loop; when clear that detour is skipped.<br>Dialogue 31/35/40 describes the split lift cable, old tunnel and lever. This is<br>the current route setting, not discovery or a permanently opened route. |
| 0412 | 151 | Lift101FastModeEnabled | Interaction with control actor 202 toggles this, light node moa_d00_light00 and<br>rotating actor 203. Entry and the toggle both restore the same lift-101 duration<br>table: clear uses 325/60/60/162/162/60/60/275/275/325, set uses<br>108/20/20/54/54/20/20/91/91/108. Preserve these exact rounded durations rather<br>than deriving them by division. The route bit 150 is independent. |
| 0413 | 152 | TunnelLight00Enabled | Room 413 entry sets scenery node moa_d01_light00 visible exactly when this bit is<br>set and pauses control actor 105 while clear. Its interaction toggles the same<br>node, actor animation and bit. This is that tunnel light/control state; the<br>boulder trap, bombed obstacles and treasure milestones use separate flags. |
| 0413 | 153 | TunnelLight01Enabled | Room 413 entry sets scenery node moa_d01_light01 visible exactly when this bit is<br>set and pauses control actor 106 while clear. Its interaction toggles the same<br>node, actor animation and bit. This is that tunnel light/control state; the<br>boulder trap, bombed obstacles and treasure milestones use separate flags. |
| 0425 | 170 | PapalKnightSceneLowerApproachSelected | The two story-11806000 approach triggers select the same Papal Knight<br>confrontation. Record 5999 at Z 626/627 sets this for the lower staging with<br>Lloyd at Z 628; record 5998 at Z 807 clears it for the upper staging with Lloyd<br>at Z 807. This bit controls the camera and party placement. Battle victory and<br>Presea's awakening are separate. |
| 0434 | 1701 | LostChildDenialAtRecord301Heard | Record 301 denies knowing the child. On first inquiry it sets<br>the side event counter to 130001 even if the counter was higher. |
| 0434 | 1702 | LostChildProductsComplaintHeard | Record 302 objects to the child approaching the merchandise.<br>Only the first inquiry increments the side event counter. |
| 0434 | 1703 | LostChildDismissalAtRecord203Heard | Record 203 asks the party to leave. Only the first inquiry<br>increments the side event counter. |
| 0434 | 1704 | LostChildDirtyChildRemarkHeard | Record 20 remarks on the child's appearance. Only the first<br>inquiry increments the side event counter. |
| 0434 | 1705 | LostChildBathComplaintHeard | Record 21 asks whether the child has ever bathed. Only the first<br>inquiry increments the side event counter. |
| 0434 | 1706 | LostChildEntryPermissionQuestionHeard | Record 22 questions the child's permission to enter. Only the first<br>inquiry increments the side event counter. |
| 0434 | 1707 | LostChildOdorComplaintHeard | Record 23 complains about the smell. Only the first inquiry<br>increments the side event counter. |
| 0434 | 1708 | LostChildMotherInquiryHeard | Record 24 denies knowing the child's mother. Only the first<br>inquiry increments the side event counter. |
| 0434 | 1709 | LostChildAcademyEntryWarningHeard | Record 25 warns the child against entering the Academy. Only<br>the first inquiry increments the side event counter. |
| 0436 | 1710 | LostChildTakeHimAwayRemarkHeard | Records 58 and 59 share this response demanding the party take<br>the child away. Only the first inquiry increments the side event counter. |
| 0436 | 1711 | LostChildAskSomeonePoorRemarkHeard | Record 20 suggests asking someone poor. Only the first inquiry<br>increments the side event counter. |
| 0436 | 1712 | LostChildSlumsRemarkCountSuppressed | Record 21 increments the side event counter for its Meltokio-slums remark while<br>bit 1712 is clear. It then sets 1713, leaving 1712 clear so the remark can count<br>again. |
| 0436 | 1713 | LibraryInquiryCountSuppressionMarked | Record 21 sets 1713 after testing 1712. This suppresses the<br>increment for the library-entry refusal in room 445. |
| 0437 | 161 | HallTo0437LowerSelected | Sybak uses shared hall resource 438 for different layouts. This mode selects the<br>lower entrance to room 437 at (-476,-347,2), room-439 door variants, and the<br>passage to the hall selected by 163. Hall entry restores its own scenery, NPC<br>group and passage records without consuming the selector. The relevant outer exit<br>clears it; transitions between the 161/163 halls set one and clear the other. The<br>6003 transition is blocked at early story stages 10406000/10406500, so retain<br>those guards and all independent mode tests. |
| 0437 | 162 | HallTo0437UpperSelected | Sybak uses shared hall resource 438 for different layouts. This mode selects the<br>upper entrance to room 437 at (-482,367,525) and room-440 door variants. Hall<br>entry restores its own scenery, NPC group and passage records without consuming<br>the selector. The relevant outer exit clears it; transitions between the 161/163<br>halls set one and clear the other. The 6003 transition is blocked at early story<br>stages 10406000/10406500, so retain those guards and all independent mode tests. |
| 0437 | 172 | Room0439CenterDoorSelected | Door event 6011 in hall 438 sets this before entering room 439. Each door<br>independently selects scenery, collision and NPCs. Leaving clears the selector<br>and returns to hall 438 at (85,65,2). Right, center and left follow the hall's<br>local X. Hall layout bits are separate. The initial scholar-guided Key Crest<br>visit from room 437 selects this variant together with hall bit 161. Room 439<br>also checks it before playing its story scene. |
| 0438 | 161 | HallTo0437LowerSelected | Selects the lower entrance to room 437 at (-476,-347,2), room-439 door<br>variants, and the passage to the hall selected by 163. |
| 0438 | 162 | HallTo0437UpperSelected | Selects the upper entrance to room 437 at (-482,367,525) and room-440 door<br>variants. |
| 0438 | 163 | HallTo0442Selected | Selects room 442 at (1065,9,400), room-441 door variants, and the passage to<br>the hall selected by 161. |
| 0438 | 171 | Room0439RightDoorSelected | Event 6010 enters 439 and returns to (956,65,2). This variant also contains<br>the Zircon storage pickup, gated by its separate story/unlock and inventory<br>checks. |
| 0438 | 172 | Room0439CenterDoorSelected | Event 6011 enters 439 and returns to (85,65,2). The initial scholar-guided<br>Key Crest visit from room 437 directly selects this variant together with<br>hall bit 161; room 439 also tests it before its story-stage scene dispatch. |
| 0438 | 173 | Room0439LeftDoorSelected | Event 6012 enters 439 and returns to (-736,65,2). |
| 0438 | 174 | Room0440RightDoorSelected | Event 6013 enters 440 and returns to (956,65,2). |
| 0438 | 175 | Room0440CenterDoorSelected | Event 6014 enters 440 and returns to (85,65,2). |
| 0438 | 176 | Room0440LeftDoorSelected | Event 6015 enters 440 and returns to (-736,65,2). |
| 0438 | 177 | Room0441RightDoorSelected | Event 6016 enters 441 and returns to (956,65,2). |
| 0438 | 178 | Room0441CenterDoorSelected | Event 6017 enters 441 and returns to (85,65,2). |
| 0438 | 179 | Room0441LeftDoorSelected | Event 6018 enters 441 and returns to (-736,65,2). |
| 0439 | 171 | Room0439RightDoorSelected | Door event 6010 in hall 438 sets this before entering room 439. Each door<br>independently selects scenery, collision and NPCs. Leaving clears the selector<br>and returns to hall 438 at (956,65,2). Right, center and left follow the hall's<br>local X. Hall layout bits are separate. This variant includes the Zircon storage<br>pickup with its own story, unlock and inventory requirements. |
| 0439 | 172 | Room0439CenterDoorSelected | Door event 6011 in hall 438 sets this before entering room 439. Each door<br>independently selects scenery, collision and NPCs. Leaving clears the selector<br>and returns to hall 438 at (85,65,2). Right, center and left follow the hall's<br>local X. Hall layout bits are separate. The initial scholar-guided Key Crest<br>visit from room 437 selects this variant together with hall bit 161. Room 439<br>also checks it before playing its story scene. |
| 0439 | 173 | Room0439LeftDoorSelected | Door event 6012 in hall 438 sets this before entering room 439. Each door<br>independently selects scenery, collision and NPCs. Leaving clears the selector<br>and returns to hall 438 at (-736,65,2). Right, center and left follow the hall's<br>local X. Hall layout bits are separate. |
| 0440 | 174 | Room0440RightDoorSelected | Door event 6013 in hall 438 sets this before entering room 440. Each door<br>independently selects scenery, collision and NPCs. Leaving clears the selector<br>and returns to hall 438 at (956,65,2). Right, center and left follow the hall's<br>local X. Hall layout bits are separate. |
| 0440 | 175 | Room0440CenterDoorSelected | Door event 6014 in hall 438 sets this before entering room 440. Each door<br>independently selects scenery, collision and NPCs. Leaving clears the selector<br>and returns to hall 438 at (85,65,2). Right, center and left follow the hall's<br>local X. Hall layout bits are separate. |
| 0440 | 176 | Room0440LeftDoorSelected | Door event 6015 in hall 438 sets this before entering room 440. Each door<br>independently selects scenery, collision and NPCs. Leaving clears the selector<br>and returns to hall 438 at (-736,65,2). Right, center and left follow the hall's<br>local X. Hall layout bits are separate. |
| 0441 | 177 | Room0441RightDoorSelected | Door event 6016 in hall 438 sets this before entering room 441. Each door<br>independently selects scenery, collision and NPCs. Leaving clears the selector<br>and returns to hall 438 at (956,65,2). Right, center and left follow the hall's<br>local X. Hall layout bits are separate. |
| 0441 | 178 | Room0441CenterDoorSelected | Door event 6017 in hall 438 sets this before entering room 441. Each door<br>independently selects scenery, collision and NPCs. Leaving clears the selector<br>and returns to hall 438 at (85,65,2). Right, center and left follow the hall's<br>local X. Hall layout bits are separate. |
| 0441 | 179 | Room0441LeftDoorSelected | Door event 6018 in hall 438 sets this before entering room 441. Each door<br>independently selects scenery, collision and NPCs. Leaving clears the selector<br>and returns to hall 438 at (-736,65,2). Right, center and left follow the hall's<br>local X. Hall layout bits are separate. |
| 0442 | 163 | HallTo0442Selected | Sybak uses shared hall resource 438 for different layouts. This mode selects room<br>442 at (1065,9,400), room-441 door variants, and the passage to the hall selected<br>by 161. Hall entry restores its own scenery, NPC group and passage records<br>without consuming the selector. The relevant outer exit clears it; transitions<br>between the 161/163 halls set one and clear the other. The 6003 transition is<br>blocked at early story stages 10406000/10406500, so retain those guards and all<br>independent mode tests. |
| 0445 | 1713 | LostChildLibraryInquiryCountSuppressed | The library-entry refusal increments the side event counter while 1713 is clear,<br>then sets it. Room 436's record-21 remark also writes 1713 while testing 1712, so<br>this bit does not prove the library conversation has already occurred. |
| 0447, 0448, 0449, 0450, 0452, 0453 | 199 | RebuildingUpdateOnExitRequested | Reaching a donation target in Luin rooms 447/449/452/455 sets this<br>alongside LuinDonationGoalReached. Town exit event 1000 checks<br>this request and advances the current LuinRebuilding stage once through<br>1600,2000,3000,10000,11000,12000,13000,100000,200000,300000,400000,500000,600000.<br>The exit uses the current stage and leaves 199 set. At stage 600000 this<br>exit does nothing. Only exits 455 and 456 can add a statue. |
| 0453 | 1701 | AifreadReentrySpawnSuppressed | The Aifread actor-67 interaction sets this before dispatching any of its<br>lease/errand/refusal branches. Entry in both Luin variants requires it clear to<br>spawn Aifread alongside the other quest, inventory and Gald prerequisites. It<br>suppresses reentry spawning until reset, without proving a successful errand. |
| 0455, 0456 | 199 | RebuildingUpdateOnExitRequested | Reaching a donation target in Luin rooms 447/449/452/455 sets this<br>alongside LuinDonationGoalReached. Town exit event 1000 checks<br>this request and advances the current LuinRebuilding stage once through<br>1600,2000,3000,10000,11000,12000,13000,100000,200000,300000,400000,500000,600000.<br>The exit uses the current stage and leaves 199 set. At stage 600000 it<br>marks just the first missing statue in Sheena/Lloyd/Raine order. |
| 0456 | 1701 | AifreadReentrySpawnSuppressed | The Aifread actor-67 interaction sets this before dispatching any of its<br>lease/errand/refusal branches. Entry in both Luin variants requires it clear to<br>spawn Aifread alongside the other quest, inventory and Gald prerequisites. It<br>suppresses reentry spawning until reset, without proving a successful errand. |
| 0466, 0467, 0468 | 150 | Sewer0467LowerEntryLayoutSelected | The 466 low exit sets this before entering 467 at Z 0; its upper exit clears it<br>before entering at Z 775. Room 468 also sets it before entering 467 at Z 345.<br>Room 467 hides scenery nodes 40/41 when selected. Preserve the explicit latch<br>rather than recomputing it from a modded position. |
| 0466, 0467, 0468, 0469 | 151 | PlayerShrinkEnabled | Using the Shrink ring in the Meltokio sewers sets bit 151, resets the transition<br>counter and selects radius 14 and session mode 12. Exits and areas that restore<br>normal size clear it and restore the usual radius and session state. Movement<br>and passages use this bit independently of the ring setting and animation<br>progress. |
| 0466 | 152 | RideArrivalFrom0467Pending | Riding actor 3001 while shrunken in room 467 sets this before entering 466. Room<br>466 clears the request while attaching the player to actor 3705 for the rest of<br>the ride. The arrival depends on which of two scene states is active. |
| 0467 | 152 | Sewer0466RideArrivalPending | The shrunken-player ride on actor 3001 sets this before changing to 466. The<br>destination consumes it for the continued ride and clears it; no material or<br>object identity for the moving prop is inferred from its numeric resource slot. |
| 0466, 0469 | 153 | EXGemLv2PassageSelected | Sewer 466 sets bit 153 on the shrunken-player passage transfer to shared room<br>469. That entry selects the EXGemLv2 treasure passage (separate treasure flag<br>89), its treasure actor and its return trigger. Leaving clears the selector and<br>returns to room 466. This is a passage variant, not an opened-treasure flag. |
| 0466, 0469 | 154 | GreatAxPassageSelected | Sewer 466 sets bit 154 on the shrunken-player passage transfer to shared room<br>469. That entry selects the GreatAx treasure passage (separate treasure flag 93),<br>its treasure actor and its return trigger. Leaving clears the selector and<br>returns to room 466. This is a passage variant, not an opened-treasure flag. |
| 0467, 0469 | 155 | EXGemLv1PassageSelected | Sewer 467 sets bit 155 on the shrunken-player passage transfer to shared room<br>469. That entry selects the EXGemLv1 treasure passage (separate treasure flag<br>87), its treasure actor and its return trigger. Leaving clears the selector and<br>returns to room 467. This is a passage variant, not an opened-treasure flag. |
| 0468, 0469 | 156 | ThunderboltPassageSelected | Sewer 468 sets bit 156 on the shrunken-player passage transfer to shared room<br>469. That entry selects the Thunderbolt treasure passage (separate treasure flag<br>91), its treasure actor and its return trigger. Leaving clears the selector and<br>returns to room 468. This is a passage variant, not an opened-treasure flag. |
| 0468, 0469 | 157 | CardOfLightningPassageSelected | Sewer 468 sets bit 157 on the shrunken-player passage transfer to shared room<br>469. That entry selects the CardOfLightning treasure passage (separate treasure<br>flag 92), its treasure actor and its return trigger. Leaving clears the selector<br>and returns to room 468. This is a passage variant, not an opened-treasure flag. |
| 0475, 0476 | 150 | BlueElectricitySelected |  |
| 0475, 0476 | 151 | YellowElectricitySelected |  |
| 0477 | 151 | YellowElectricitySelected | The shared Lightning ring changers in 475/476 set bit 151 for Yellow electricity<br>and clear it for the other settings. Room 477 tests it during Lightning-ring<br>target handling; this is a current color selector, not a permanent ring-upgrade<br>flag. |
| 0475, 0476 | 152 | RedElectricitySelected |  |
| 0475 | 157 | Block301Destroyed | Blue electricity. |
| 0475 | 158 | Block302Destroyed | Blue electricity. |
| 0475 | 160 | Block304Destroyed | Blue electricity. Whether this affects actor 304 on re-entry is unknown. |
| 0475 | 162 | Block311Destroyed | Yellow electricity. |
| 0475 | 163 | Block312Destroyed | Yellow electricity. |
| 0475 | 167 | Block321Destroyed | Red electricity. |
| 0475 | 168 | Block322Destroyed | Red electricity. |
| 0475 | 170 | DebugNecessaryNpcTalkMarked | The debug command for completing the required NPC conversation sets this bit<br>and the raised flag for rod 4112. Its effect in normal play is unknown. |
| 0476 | 172 | Rod103Raised | Installs collision actor 123. |
| 0476 | 173 | Rod104Raised | Installs collision actor 124. |
| 0476 | 174 | Rod105Raised | Installs collision actor 125. |
| 0476 | 176 | ElectrifiedWaterShockReactionSeen | Water electrified by raised rod 101 runs the controlled character's<br>electric-shock response and records this bit. Attempting that dangerous rod later<br>also reads it before the warning/response branches. The party's explanation uses<br>a separate permanent flag. |
| 0476 | 177 | Block301Destroyed | Blue electricity. |
| 0476 | 179 | Block303Destroyed | Blue electricity. |
| 0476 | 180 | Block304Destroyed | Blue electricity. |
| 0476 | 181 | Block305Destroyed | Blue electricity. |
| 0476 | 182 | Block306Destroyed | Blue electricity. |
| 0476 | 184 | Block321Destroyed | Red electricity. |
| 0476 | 185 | Block322Destroyed | Red electricity. |
| 0476 | 187 | Rod101WaterWarningHeard | After the water shock, inspecting rod 101 can prompt Genis and Raine to explain<br>that raising the rod electrifies the water. Their conversation sets this bit so<br>later attempts can use a shorter warning. |
| 0477 | 189 | UnpoweredMachineDiscussionSeen | With machinery-power flag clear, Lloyd, Genis and Raine discuss the huge inactive<br>machine and a possible remote control apparatus, then set this bit. Later<br>unpowered interactions show only the short not-on response; the powered-machine<br>introduction is separate. |
| 0477 | 191 | MachineResultReactionIntroduced | The machine result branch with local result 1 runs the first<br>look-around/head-turn/exclamation sequence around the result-1 prop animation and<br>sets this bit. Repeats still perform the result behavior and dialogue but omit<br>those first reaction gestures. This does not mark the machinery puzzle solved. |
| 0475 | 194 | DarkPathFallCinematicSuppressed | On returning from any of the four dark-path falls, this bit skips the descending<br>camera motion, rumble and release of actor 4301's temporary animation. What<br>enables it is unknown. |
| 0475, 0476, 0477, 0478 | 196 | DarkPathLowerRightPassageSelected | Passage near X 700, Y -3750. |
| 0475, 0476, 0477, 0478 | 197 | DarkPathLowerLeftPassageSelected | Passage near X -700, Y -3750. |
| 0475, 0476, 0477, 0478 | 198 | DarkPathUpperLeftPassageSelected | Passage near X -700, Y 2160. |
| 0475, 0476, 0477, 0478 | 199 | DarkPathUpperRightPassageSelected | Passage near X 700, Y 2160. |
| 0479 | 199 | BushBabyIntroductionTriggered | The forest entry omits the bush-baby actor 201 and its introduction trigger after<br>this latch is set. Trigger 6100 sets it at the start of the movement/emote<br>sequence and removes the trigger. The model resource is shared with the later<br>forest chase; this does not mark successful tracking or a permanent quest<br>completion. |
| 0482 | 190 | BushBabyLostNoticeEnabled | Unless bit 196 suppresses cleanup, this mark clears and enables the pending<br>notice at 197. Room 481 clears 197 and reports that the party lost the bush<br>baby's trail. What enables this mark is unknown. |
| 0482 | 194 | RetainedActor201CleanupEnabled | With both 195 and 196 clear, this mark allows cleanup to remove touch triggers<br>6100 and actor 201, clearing the mark. A later check can also clear the mark<br>without removing the actor. |
| 0482 | 195 | RetainedActor201CleanupSuppressed | This skips only removal of actor 201 and trigger 6100. With 196 clear, the later<br>notice and state cleanup still run and clear 195. |
| 0482 | 196 | RetainedCleanupSuppressed | This preserves the current state by skipping both actor cleanup and the request<br>to display the lost notice. What enables it is unknown. |
| 0481, 0482 | 197 | BushBabyLostNoticePending | When forest 482 clears bit 190 during cleanup, it sets this request. Entering<br>room 481 clears the request and reports that the party lost the bush baby's<br>trail. This sequence may be unreachable in normal play. |
| 0485 | 1749 | WorldEntranceArrivalPending | World region event 3 sets this before entering Triet 485. Triet entry checks it<br>among the early Raine Sisterly Love prerequisites, then always clears it before<br>returning control. It does not mean that the title event completed. Later Derris<br>routes reuse this same session bit. |
| 0495 | 168 | WideEntryCameraPending | Latheon 497 sets this before returning to 495; the hidden-cave discussion in 495<br>also sets it before reloading that room. Entry 495 uses auxiliary camera end<br>distance 7500 instead of 5000 and transition value 3450 instead of 2300, then<br>clears the bit. No additional waterfall/puzzle-completion state is implied. |
| 0497 | 168 | Latheon0495WideEntryCameraPending | Latheon 497 sets this before returning to 495; the hidden-cave discussion in 495<br>also sets it before reloading that room. Entry 495 uses auxiliary camera end<br>distance 7500 instead of 5000 and transition value 3450 instead of 2300, then<br>clears the bit. No additional waterfall/puzzle-completion state is implied. |
| 0502 | 161 | HubLowerLevelLayoutSelected | This bit selects the lower level in Derris. Rooms 131 and 132 have landings at Z<br>0/1004/2010, and hub 130 has corresponding scenery and camera bounds. Returning<br>usually clears the other two bits. Some hub and portal entries set only this<br>bit, so each level is checked independently. The lower level enables hub event<br>3000. The Sacred Stone portal from Salvation 152, the applicable Salvation<br>502/0530 route and the return from room 136 all select it. |
| 0502, 0503 | 180 | GiantTransporterHintShown | Region 522 in room 502 stages Genis pointing out a giant transporter, Raine<br>identifying it and Lloyd wondering whether it returns to the ground, then sets<br>this and removes the trigger. Entry requires the bit clear before restoring the<br>hint trigger. At story stage 21605000, leaving room 503 for 153 clears it so the<br>hint can play again. |
| 0502 | 1749 | DerrisKharlan0530RouteVia0129Selected | The 502 event entering the north end of 0530 sets this; the event entering its<br>south end clears it. Bit 1749 selects the 0530 corridor connections: set means<br>the north portal leads to Salvation 502 and south to Derris 129; clear means<br>north to Derris 130 and south to Salvation 502. These are alternate routes, not<br>disabled portals. |
| 0505 | 150 | ElevatorFloor1Selected | Entry at (-6,-273) also selects floor 1 without clearing other floor bits.<br>The normal exit clears 150. |
| 0506 | 150 | ElevatorFloor1Selected | Room 505's Choose a floor menu maps this bit to 1F. Selecting a marked floor<br>fails. A successful choice clears the other four bits, sets the chosen bit and<br>swaps that floor's angels. Each floor is checked independently. Entering at<br>(-6,-273) also selects floor 1 without clearing other floor bits. The normal<br>exit clears 150. Floor 1 removes exit blocker 410. Room 506 combines this with<br>its left-side entrance marker to show the Apocalypse book. |
| 0505 | 151 | ElevatorFloor2Selected |  |
| 0505 | 152 | ElevatorFloor3Selected |  |
| 0505 | 153 | ElevatorFloor4Selected |  |
| 0505 | 154 | ElevatorFloor5Selected |  |
| 0505, 0506 | 155 | SideRoomLeftEntranceSelected | Room 505's left passage 401 sets this before entering shared side room 506; its<br>right passage 402 clears it. Room 506 returns to X -676 when set or +676 when<br>clear. Floor 1 plus the left entrance enables the Apocalypse book. This is an<br>entrance selector, separately from which elevator floor is selected and from the<br>acquired Devil's Arm flag. |
| 0508 | 150 | Torch3000Lit | Emitter 5700 records lighting only while obstruction actor 5000 is absent. A<br>temporary flame can appear without setting this bit. |
| 0508 | 151 | Torch3001Lit | Emitter 5701 records lighting only while obstruction actor 5001 is absent. A<br>temporary flame can appear without setting this bit. |
| 0508 | 152 | Torch3002Lit | Emitter 5702. |
| 0508 | 153 | Torch3003Lit | Emitter 5703. |
| 0508 | 154 | Torch3004Lit | Emitter 5704. |
| 0508 | 155 | Torch3005Extinguished | Emitter 5705. Inverted, clear when lit and set when extinguished. |
| 0508 | 158 | Torch3008Extinguished | Emitter 5708. Inverted, clear when lit and set when extinguished. |
| 0509 | 165 | SealRoomDoorOpeningRequested | The five-windmill order 1,4,2,3,5 with the permanent seal-door flag clear spawns<br>event 2001 and sets this request. Other checks clear it. Event 2000 tests it<br>before opening the passage to field 510 and setting the distinct permanent<br>door-open flag. A valid sequence leaves the request set. |
| 0513, 0518 | 150 | ReturnTo0513UpperPassageSelected | Return to room 513 at (2825, 3906, -110). |
| 0513, 0518 | 151 | ReturnTo0513LowerPassageSelected | Return to room 513 at (1371, -5195, -114). |
| 0515, 0518 | 152 | ReturnTo0515UpperPassageSelected | Return to room 515 at (3341, 3092, 72). |
| 0513, 0514 | 160 | EntryFrom0513UpperPassagePending | Enter from 513 at (101, 3682, -35). This branch creates actor 711 and scales<br>actor 710 without creating it. |
| 0513, 0514 | 161 | EntryFrom0513MiddlePassagePending | Enter from 513 at (63, 47, 30). |
| 0513, 0514 | 162 | EntryFrom0513LowerPassagePending | Enter from 513 at (71, -2809, 0). |
| 0514, 0515 | 163 | EntryFrom0515UpperPassagePending | Enter from 515 at (3870, 2369, 181). |
| 0514, 0515 | 164 | EntryFrom0515MiddlePassagePending | Enter from 515 at (3900, -857, 122). |
| 0514, 0515 | 165 | EntryFrom0515LowerPassagePending | Enter from 515 at (3900, -3860, 73). |
| 0519 | 150 | Enemy8200RespawnSuppressed |  |
| 0519 | 151 | Enemy8201RespawnSuppressed |  |
| 0519 | 152 | Enemy8202RespawnSuppressed |  |
| 0519 | 153 | Enemy8203RespawnSuppressed |  |
| 0520 | 154 | Enemy8200RespawnSuppressed |  |
| 0520 | 155 | Enemy8201RespawnSuppressed |  |
| 0520 | 156 | Enemy8202RespawnSuppressed |  |
| 0520 | 157 | Enemy8203RespawnSuppressed | Also requires Ymir quest step 1100 or later. |
| 0521 | 158 | Enemy8200RespawnSuppressed |  |
| 0521 | 159 | Enemy8201RespawnSuppressed |  |
| 0521 | 160 | Enemy8202RespawnSuppressed |  |
| 0521 | 161 | Enemy8203RespawnSuppressed |  |
| 0520, 0521 | 170 | WestPassageArrivalFrom0521Marked | Room 521 event 2011 sets this immediately before entering room 520 at<br>(-2571,748,0). Room 520 clears it in each of four ordinary exits and in regions<br>1030/1031/1032. Any camera or collision effect is unknown. |
| 0520 | 171 | FruitKnockdownMarked | At Ymir quest step 1600 the animal-call sequence knocks actor 3601 from<br>(2259,626,762) down to Z -70, sets this mark and advances the step to 1700. Its<br>dialogue identifies the unreachable Ymir Fruit and suggests help from the little<br>fish. A separate flag tracks whether the party received the fruit. |
| 0520, 0521 | 172 | WormLureMarked | Room 520 at quest step 1700 drops EncounterWorm actor 3900, waits for its event,<br>moves the dangerous fish actor 3003 to (345,311,-50), starts event 4600, sets<br>this mark and advances to 1710. Room 521 explicitly clears the same shared mark<br>when its White Seed chest sequence advances to 1400. The lure mark alone<br>establishes neither lasting distraction nor fruit delivery. |
| 0519, 0521 | 173 | BoulderHitFromPositiveXMarked | Call from local X 2689 and move to X 1636 against the boulder. |
| 0519, 0521 | 174 | BoulderHitFromNegativeXMarked | Call from local X -1191 and move to X 985 against the boulder. |
| 0519, 0520 | 175 | CarrierTransferBetween0519And0520Pending | Carrier transfer between rooms 519 and 520. |
| 0520, 0521 | 176 | CarrierTransferBetween0520And0521Pending | Carrier transfer between rooms 520 and 521. |
| 0519, 0521 | 177 | CarrierTransferBetween0519And0521Pending | Carrier transfer between rooms 519 and 521. |
| 0519, 0521 | 178 | PassageTransferBetween0519And0521Pending | Using the ordinary passage between rooms 519 and 521 sets this before departure.<br>Entry clears it and selects controller state 8 in room 519 or state 6 in room<br>521. Carrier travel between these rooms has a separate request. |
| 0520, 0521 | 179 | FruitRouteArrivalFrom0520Marked | Room 520 exits 2021/2023 set this before entering 521 only at Ymir steps 1725 or<br>1800. Room 521 at 1725 tests it to run the fish-interception failure sequence,<br>which resets the quest step to 1600; that branch does not clear the bit. At 1800<br>entry instead unconditionally clears it and starts event 4103. Preserve this<br>step-dependent protocol rather than treating the mark as successful fruit<br>delivery or an always-consumed arrival request. |
| 0519, 0521 | 180 | FruitRouteArrivalFrom0521Marked | Room 521 exit 2000 sets this at quest step 1900 before returning to 519 at<br>(-2078,1544,316). Room 519 entry at that step consumes it to start event 4800.<br>When set, the same bit skips the carrier departure animation from 519 to 520.<br>The transfer request and trip still take place. |
| 0520 | 181 | CarrierDepartureTo0519Suppressed | Skip carrier departure animation from 520 to 519. |
| 0520 | 182 | CarrierDepartureTo0521Suppressed | Skip carrier departure animation from 520 to 521. |
| 0521 | 183 | CarrierDepartureTo0520Suppressed | Skip carrier departure animation from 521 to 520. |
| 0519 | 184 | CarrierDepartureTo0521Suppressed | Skip carrier departure animation from 519 to 521. |
| 0521 | 185 | CarrierDepartureTo0519Suppressed | Skip carrier departure animation from 521 to 519. |
| 0521 | 187 | PassageFrom0521To0519Marked | From quest step 1500 onward, the room 521 passage sets this bit if clear before<br>returning to 519 at (0,-436,0). It records passage use separately from pending<br>transfer bit 178 and has no other known effect. |
| 0519, 0521 | 188 | BlueFlowerCameraTourPending | Rooms 519 and 521 hide the blue flower (actor 3201) while this bit is set. Room<br>521 clears it on entry, moves camera actor 90020 along the path, grows the<br>flower from scale zero and returns to 519 at (-451,-227,0). Planting and<br>possession of Blue Seed are separate. |
| 0522 | 195 | AngelNightCampSequenceStarted | When Wind, Light or Water Seal progress is 30000, entering camp room 522<br>disables input, stops the music, heals the party, selects Lloyd and sets this<br>bit. ColetteAngelProgress then determines the scene about insomnia after the<br>first seal, loss of pain on the second night or Sheena's explanation of the two<br>worlds. The bit marks the start of the sequence. Progress changes and return<br>trips occur later. |
| 0522 | 1700 | IgaguriAftermathFirstConversationAffinityBonusClaimed | The first conversation with any of the seven sets this shared bit and awards<br>the only +60 affinity bonus. |
| 0522 | 1701 | ColetteIgaguriAftermathConversationCounted |  |
| 0522 | 1702 | GenisIgaguriAftermathConversationCounted |  |
| 0522 | 1703 | RaineIgaguriAftermathConversationCounted |  |
| 0522 | 1704 | ZelosIgaguriAftermathConversationCounted |  |
| 0522 | 1705 | PreseaIgaguriAftermathConversationCounted |  |
| 0522 | 1706 | RegalIgaguriAftermathConversationCounted |  |
| 0522 | 1707 | KratosIgaguriAftermathConversationCounted |  |
| 0530 | 161 | HubLowerLevelLayoutSelected | This bit selects the lower level in Derris. Rooms 131 and 132 have landings at Z<br>0/1004/2010, and hub 130 has corresponding scenery and camera bounds. Returning<br>usually clears the other two bits. Some hub and portal entries set only this<br>bit, so each level is checked independently. The lower level enables hub event<br>3000. The Sacred Stone portal from Salvation 152, the applicable Salvation<br>502/0530 route and the return from room 136 all select it. |
| 0530 | 1749 | RouteVia0129Selected | Entry chooses both end portals from this selector. Bit 1749 selects the 0530<br>corridor connections: set means the north portal leads to Salvation 502 and south<br>to Derris 129; clear means north to Derris 130 and south to Salvation 502. These<br>are alternate routes, not disabled portals. |

## Indexed fields

| Field | Notes |
|---|---|
| 0130, 0135 | Dynamic block-transfer marks shared by hub 0130 and receiving room 0135. |
| 0193, 0194, 0195, 0197, 0210, 0211, 0214, 0215, 0216, 0217, 0361, 0362, 0366 | Field-local flags for splitting the party into teams. |

## Flag bases

| Field | Bit | Name | Notes |
|---|---|---|---|
| 0130 | 164 | BlockTransferPending | Add block index 0..7 (hub actor 1000+index, receiver actor 3000+index). The hub<br>marks the block at either inscription door. Room 0135 spawns the marked block<br>and clears that request. Bit 172 selects the transfer side and clears after<br>placing a block on the future side. Permanent block placement flags are<br>separate. |
| 0135 | 164 | BlockTransferPending | Add block index 0..7. Entry spawns actor 3000+index for each marked block at X<br>-1282 or 1282, then clears its mark. Placing a block on the future side clears<br>transfer-side bit 172, so later queued blocks appear on the past side. |
| 0193, 0194, 0195, 0197 | 150 | PartyAssignmentBank | Iselia Ranch assignment bank. At 150 + character ID*3, clear/set of the first bit<br>selects Reactor/Rescue Team. The next two bits encode slot 0..3 with weights 2/1.<br>Team selection skips Sheena (ID 5). Affinity and rescue completion are separate. |
| 0210, 0211, 0214, 0215, 0216, 0217 | 150 | PartyAssignmentBank | At 150 + character ID * 3, clear selects team A and set selects team B.<br>The next two bits encode slots 1–3 with weights 2 and 1. Asgard Ranch<br>skips IDs 6, 7 and 8. Only IDs 6 and 7 overlap the saved<br>leader in bits 168–171. Room 214 miswrites the low bit to 172. |
| 0361, 0362, 0366 | 150 | PartyAssignmentBank | Tower of Mana assignments start at 150 + character ID * 3. The first bit selects<br>team A when clear or team B when set. The next two bits encode slots 1..3 with<br>weights 2 and 1. Team selection skips IDs 6, 7 and 8 because their bits overlap<br>the two saved leaders. Room 361 resets flags 150..179, including bits without<br>character assignments. |
