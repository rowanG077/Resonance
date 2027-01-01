//! Model keys grouped by the dynamics of their shared rig.
use super::{Motion, Rules, motion};

/// Mapped actors share a profile across fields. Bank-local props use the
/// field and slot because their resource numbers start over in each bank.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum Owner {
    // Battle packages can omit the chains of the corresponding field costume.
    Battle(u8, u8),
    Costume(u8, u8),
    Field(u32),
    Local(u32, u32),
    Figurine(u16),
    Monster(u16),
    World(u16),
}

// Each owner selects one rig. Matching the native selectors and chain names
// makes duplicates visible without assembling a map of publication paths.
macro_rules! rigs {
    ($( $owners:pat => { $( $names:pat => $rule:expr ),+ $(,)? } )+) => {
        impl Owner {
            pub(super) fn rules(self) -> Option<Rules> {
                use Owner::*;
                match self {
                    $( $owners => Some(|name| match name {
                        $( $names => Some($rule), )+
                        _ => None,
                    }), )+
                    _ => None,
                }
            }
        }
    };
}

const HAIR: Motion = motion(0.733, 0.733, 0.1623);
const ORNAMENT: Motion = motion(0.666, 0.533, 0.004);
const CLOTH: Motion = motion(0.766, 0.333, 0.03);
const LOW_DRAG_CAPE: Motion = motion(0.633, 0.133, 0.133);
const LONG_HAIR: Motion = motion(0.966 * 1.66, 0.633 * 1.66, 0.116).tapered();
const LONG_CAPE: Motion = motion(1.6, 0.633, 0.008167).tapered();

rigs! {
    // Colette's shoulder guards pivot against each arm. The two cape layers
    // sit on opposite sides of her spine.
    Battle(2, _) | Costume(2, _)
    | Field(131325..=131327 | 131329 | 131405 | 131413 | 131447)
    | Figurine(1 | 11 | 19 | 28 | 36) => {
        "hair-1" => LONG_HAIR.lock_y().plane("spine-02", -1.0, 1.0, 0.2),
        "shoulder-cloth-left" =>
            motion(0.133, 0.633, 0.133).lock_x().plane("arm-01-left", 1.0, 0.0, 1.0),
        "cape-1-left" | "cape-1-right" =>
            motion(0.9, 0.3, 0.179).lock_y().plane("spine-02", 1.0, 0.0, 1.0),
        "cape-2-left" | "cape-2-right" =>
            motion(0.966, 0.633, 0.116).lock_y().plane("spine-02", -1.0, 1.0, 0.2),
        "shoulder-cloth-right" =>
            motion(0.133, 0.633, 0.133).lock_x().plane("arm-01-right", 1.0, 0.0, 1.0),
        "hair-2" => HAIR,
    }
    // Genis
    Battle(3, 0 | 1 | 4..=6) | Costume(3, 0 | 1 | 4..=6)
    | Field(131330 | 131331 | 131406 | 131414 | 131448) | Figurine(2 | 12 | 29 | 37) => {
        "cloth-1-left" | "cloth-1-right" | "hair-1" => HAIR,
        "hair-3-left" | "hair-3-right" => motion(-0.3, 0.6, 0.204),
    }
    // Kratos
    Battle(9, 0..=4 | 6) | Costume(9, _) | Field(131075 | 131350..=131352 | 131454)
    | Figurine(8 | 26 | 43) | Monster(241 | 242) => {
        "hair-1" => HAIR,
        "cape-2-left" | "cape-2-right" => motion(1.6, 0.633, 0.0665).tapered().lock_y(),
        "cape-1-left" | "cape-1-right" => LOW_DRAG_CAPE,
    }
    // Lloyd
    Battle(1, _) | Costume(1, _) | Local(137, 1)
    | Field(131322..=131324 | 131404 | 131412 | 131446) | Figurine(0 | 10 | 18 | 27 | 35) => {
        "cape-left" | "cape-right" =>
            motion(0.333, 0.766, 0.03).plane("spine-02", -1.0, 0.0, 1.0),
        "hair" => motion(-0.7333, 0.7666, 0.4165),
    }
    // Presea and Meredy
    Battle(7, 0..=4 | 6) | Costume(7, 0..=4 | 6) | Field(131343..=131346 | 131410 | 131418)
    | Figurine(6 | 16 | 24 | 33) | Monster(233) => {
        "hair-1" => HAIR,
        "braid-left" | "braid-right" => motion(1.266, 0.366, 0.04).lock_y(),
    }
    // Raine
    Battle(4, 0 | 1 | 5 | 6) | Costume(4, 0 | 1 | 5 | 6) | Field(131333 | 131334 | 131449)
    | Figurine(3 | 13 | 38) => {
        "cloth-1" | "hair-1" => HAIR,
        "cape-3-right" => LONG_CAPE.lock_y().plane("leg-01-right", 1.0, 0.0, 1.0),
        "cape-3-left" => LONG_CAPE.lock_y().plane("leg-01-left", 1.0, 0.0, 1.0),
        "cape-4-right" =>
            motion(3.933, 0.666, 0.04).lock_y().plane("leg-01-right", -1.0, -1.0, 1.0),
        "cape-4-left" =>
            motion(3.933, 0.666, 0.04).lock_y().plane("leg-01-left", -1.0, -1.0, 1.0),
        "cape-1-left" | "cape-1-right" => ORNAMENT.plane("spine-03", 1.0, -1.0, 0.4),
        "cape-2-left" | "cape-2-right" => LONG_CAPE.plane("spine-03", -1.0, 0.0, 1.0),
    }
    // Regal and the Convict
    Battle(8, _) | Costume(8, _) | Field(131347..=131349 | 131411 | 131419 | 131453)
    | Figurine(7 | 17 | 25 | 34 | 42) | Monster(226) => {
        "hair" => LONG_HAIR.plane("neck", -1.0, -10.0, 1.0),
        "sideburns" => motion(2.566, 0.4, 0.158167),
        "shoulder-cloth-left" | "shoulder-cloth-right" => CLOTH,
    }
    // Sheena and both assassin battles
    Battle(5, 0 | 1 | 3 | 5 | 6) | Costume(5, 0 | 1 | 3 | 5 | 6)
    | Field(131336 | 131337 | 131450) | Figurine(4 | 14 | 39) | Monster(224 | 225) => {
        "hair-1" | "kazari-1-left" | "kazari-1-right" => HAIR,
        "cloth-1-left" | "cloth-1-right" => CLOTH,
        "cloth-2-left" | "cloth-2-right" => LONG_CAPE.lock_y().plane("spine-01", -1.0, 0.0, 1.0),
    }
    // Zelos
    Battle(6, _) | Costume(6, _) | Field(131340..=131342 | 131409 | 131417 | 131451)
    | Figurine(5 | 15 | 23 | 32 | 40) | Monster(235) => {
        "hair-2" | "tai-1" => HAIR,
        "hair-3" => LONG_HAIR.plane("spine-02", -1.0, 0.0, 1.0),
        "waist-cloth" =>
            motion(1.6, 0.633, 0.0665).tapered().lock_y().plane("spine-01", -1.0, 0.0, 1.0),
    }
    // Common hair, clothes, ears and tails
    Battle(4 | 5, 4) | Costume(3, 2 | 3) | Costume(4, 2..=4) | Costume(5, 2 | 4)
    | Costume(7, 5)
    | Field(
        32 | 57 | 87 | 96 | 98 | 219 | 225 | 256 | 380 | 131077 | 131079 | 131081 | 131083
        | 131090 | 131103..=131106 | 131111 | 131117 | 131123 | 131148 | 131183 | 131212
        | 131221 | 131223 | 131233 | 131243 | 131266 | 131287 | 131299 | 131304 | 131321
        | 131332 | 131335 | 131338 | 131353 | 131373 | 131374 | 131381 | 131389 | 131407
        | 131408 | 131415 | 131416 | 131452
    )
    | Figurine(
        9 | 20..=22 | 30 | 31 | 41 | 51 | 52 | 55..=57 | 61 | 69 | 79 | 81 | 84 | 92
        | 100..=103 | 114 | 143 | 148..=150 | 201 | 205 | 234 | 235 | 240 | 255 | 256 | 275
        | 287 | 288 | 290
    )
    | Monster(193 | 199 | 216 | 220 | 222 | 223 | 230 | 232 | 244 | 251..=253) | World(202) => {
        "ear" | "hair" | "hair-0" | "hair-1" | "hair-2" | "hair-front" | "hair-left"
        | "hair-right" | "tail" => HAIR,
        "belt" | "front-belt" | "hair-back" | "waist-cloth" => ORNAMENT,
        "beard" => motion(0.733, 0.733, 0.3),
        "skirt" => motion(0.666, 0.533, 0.0),
    }
    // Short hair with low attraction
    Field(
        48 | 64 | 70 | 85 | 331 | 131113 | 131124 | 131131 | 131133 | 131151 | 131156 | 131158
        | 131174 | 131190 | 131196 | 131198 | 131210 | 131274 | 131291 | 131366 | 131384
        | 131401
    )
    | Figurine(107 | 110 | 133 | 167 | 169 | 173 | 179 | 186) => {
        "hair" | "hair-left" | "hair-right" => ORNAMENT,
    }
    // NPC ornaments
    Field(131076 | 131107 | 131132 | 131144 | 131397 | 131398)
    | Figurine(47 | 63 | 76 | 86..=88) | Monster(205..=207 | 243 | 254) => {
        "hair-1" => HAIR,
        "cape-1-left" | "cape-1-right" | "cape-2-left" | "cape-2-right" | "hair-2"
        | "unidentified" => ORNAMENT,
    }
    // Beards and ears
    Field(45 | 223 | 131092 | 131115 | 131171) | Figurine(49 | 112 | 157)
    | Monster(93 | 94 | 101 | 104 | 106) => {
        "beard" | "ear-1" | "ear-2" | "unidentified" | "unidentified-hane-1"
        | "unidentified-hane-2" | "unidentified-kzl" | "unidentified-kzr" =>
            motion(0.733, 0.733, 0.3),
        "beard-2" => motion(0.666, 0.533, 0.12),
    }
    // These chains swing freely between authored poses
    Field(197 | 216 | 131089 | 131108 | 131191) | Figurine(75 | 77 | 178) => {
        "hair" | "unidentified" => motion(0.666, 0.533, 0.0)
    }
    // Long hair on NPCs
    Field(131072 | 131091 | 131093 | 131096) | Figurine(44 | 46 | 50 | 82)
    | Monster(236..=238) => {
        "hair-2" => HAIR,
        "cape-1" => ORNAMENT,
        "hair-1" => motion(0.966, 0.633, 0.116),
    }
    // Kratos's first boss model uses different drag on the back of the cape
    Monster(215 | 255) => {
        "hair-1" => HAIR,
        "cape-1-left" | "cape-1-right" => LOW_DRAG_CAPE,
        "cape-2-left" | "cape-2-right" => CLOTH,
    }
    // Enemy casters
    Monster(91 | 92) => { "hair" | "hair-left" | "hair-right" => motion(0.03, 0.8, 0.5) }
    // Hair with negative damping
    Field(131084 | 131085 | 131118) | Figurine(58 | 74 | 115) => {
        "hair" | "hair-left" | "hair-right" => motion(0.733, -0.733, 0.1623),
    }
    // Headbands, capes, beards and shoulder cloth
    Field(131140 | 131153 | 131339 | 131423) | Figurine(67 | 96)
    | Monster(203 | 227 | 234 | 245) => {
        "hair-1" => HAIR,
        "beard" | "cape" | "cloth-1-left" | "cloth-1-right" | "cloth-2-left"
        | "cloth-2-right" | "eyebrows" | "hair" | "headband" | "unidentified-kzl"
        | "unidentified-kzl-2" => CLOTH,
    }
    Field(17 | 131364) | Figurine(72) => {
        "hair" => motion(0.733, 0.733, 0.12),
    }
    Field(218 | 131110) | Figurine(78) => {
        "hair-left" | "hair-right" | "unidentified-nemoto-left"
        | "unidentified-nemoto-right" => motion(0.666, 0.533, 0.04),
    }
    Field(131101) | Figurine(109) => { "unidentified" => motion(0.8, 0.1, 0.5) }
    Field(131073 | 131074) | Figurine(45) | Monster(239 | 256) => {
        "hair-1" => HAIR,
        "cape-2" => motion(0.966, 0.633, 0.116),
        "cape-1-left" | "cape-1-right" => motion(0.9, 0.3, 0.179),
    }
    Field(131098) | Figurine(70) => { "sideburns" => HAIR }
    Field(131080) | Figurine(54) => {
        "hair" => HAIR,
        "cape" => motion(0.3, 0.9, 0.179),
    }
    Field(131267) | Figurine(60) => { "fuku" => motion(0.666, 0.533, 0.15) }
    Monster(231) => { "hair" => motion(0.733, 0.733, 0.1) }
    Monster(82 | 83) => { "turban-left" | "turban-right" => motion(0.333, 0.766, 0.03) }
}
