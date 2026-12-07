//! Model keys grouped by the dynamics of their shared rig.
use super::{Motion, Rules, motion};

/// Most owners already have a stable native selector in the importer. Only
/// party aliases and locally named field props need literal relative names.
#[derive(Clone, Copy)]
pub(super) enum Owner {
    Party(&'static str),
    Costume((u8, u8)),
    Field(u32),
    Local(&'static str),
    Figurine(u16),
    Monster(u16),
    World(u16),
}

// A rig supplies a chain selector shared by all its appearances. Keep the
// native owner order for focused updates. The match also catches duplicate names.
macro_rules! rigs {
    ($( $( $kind:ident [$($id:expr),+] )+ => {
        $( $names:pat => $rule:expr ),+ $(,)?
    } )+) => {
        pub(super) const RIGS: &[(&[Owner], Rules)] = &[
            $((&[$($(Owner::$kind($id),)+)+], |name| match name {
                $( $names => Some($rule), )+
                _ => None,
            })),+
        ];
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
    Party ["colette/angel", "colette/costume-5", "colette/costume-6", "colette/default",
        "colette/fair-lady", "colette/maid", "colette/mermaid"]
    Costume [(2, 5), (2, 6), (2, 1), (2, 2), (2, 4), (2, 0), (2, 3)]
    Field [131329, 131413, 131325, 131326, 131327, 131405, 131447]
    Figurine [1, 11, 36, 19, 28]
    World [2] => {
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
    Party ["genis/beach-comber", "genis/costume-5", "genis/costume-6", "genis/default",
        "genis/easter-sunday"]
    Costume [(3, 4), (3, 5), (3, 6), (3, 1), (3, 0)]
    Field [131414, 131330, 131331, 131406, 131448]
    Figurine [12, 2, 37, 29]
    World [3] => {
        "cloth-1-left" | "cloth-1-right" | "hair-1" => HAIR,
        "hair-3-left" | "hair-3-right" => motion(-0.3, 0.6, 0.204),
    }
    // Kratos
    Party ["kratos/alternate", "kratos/costume-6", "kratos/default", "kratos/judgment"]
    Costume [(9, 2), (9, 4), (9, 5), (9, 6), (9, 1), (9, 0), (9, 3)]
    Field [131075, 131350, 131351, 131352, 131454]
    Figurine [43, 8, 26]
    Monster [241, 242]
    World [9] => {
        "hair-1" => HAIR,
        "cape-2-left" | "cape-2-right" => motion(1.6, 0.633, 0.0665).tapered().lock_y(),
        "cape-1-left" | "cape-1-right" => LOW_DRAG_CAPE,
    }
    // Lloyd
    Party ["lloyd/arrgh-me-hearties", "lloyd/beach-boy", "lloyd/costume-5", "lloyd/costume-6",
        "lloyd/default", "lloyd/nobleman"]
    Costume [(1, 2), (1, 4), (1, 5), (1, 6), (1, 0), (1, 1), (1, 3)]
    Local ["fields/flying-dragon-0137/unidentified-1"]
    Field [131412, 131322, 131323, 131324, 131404, 131446]
    Figurine [35, 10, 0, 18, 27]
    World [1] => {
        "cape-left" | "cape-right" =>
            motion(0.333, 0.766, 0.03).plane("spine-02", -1.0, 0.0, 1.0),
        "hair" => motion(-0.7333, 0.7666, 0.4165),
    }
    // Presea and Meredy
    Party ["presea/costume-6", "presea/default", "presea/dream-traveler",
        "presea/first-timer-at-sea", "presea/initial", "presea/little-madam"]
    Costume [(7, 6), (7, 2), (7, 4), (7, 3), (7, 1), (7, 0)]
    Field [131418, 131343, 131344, 131345, 131346, 131410]
    Figurine [6, 16, 24, 33]
    Monster [233]
    World [7] => {
        "hair-1" => HAIR,
        "braid-left" | "braid-right" => motion(1.266, 0.366, 0.04).lock_y(),
    }
    // Raine
    Party ["raine/costume-5", "raine/costume-6", "raine/default", "raine/glamorous-beauty"]
    Costume [(4, 5), (4, 6), (4, 1), (4, 0)]
    Field [131333, 131334, 131449]
    Figurine [38, 13, 3]
    World [4] => {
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
    Party ["regal/costume-5", "regal/costume-6", "regal/dandy", "regal/default",
        "regal/god-of-the-kitchen", "regal/swimmer"]
    Costume [(8, 5), (8, 6), (8, 1), (8, 2), (8, 0), (8, 3), (8, 4)]
    Field [131419, 131347, 131348, 131349, 131411, 131453]
    Figurine [7, 25, 17, 42, 34]
    Monster [226]
    World [8] => {
        "hair" => LONG_HAIR.plane("neck", -1.0, -10.0, 1.0),
        "sideburns" => motion(2.566, 0.4, 0.158167),
        "shoulder-cloth-left" | "shoulder-cloth-right" => CLOTH,
    }
    // Sheena and both assassin battles
    Party ["sheena/costume-5", "sheena/costume-6", "sheena/default", "sheena/you-look-great"]
    Costume [(5, 3), (5, 5), (5, 6), (5, 0), (5, 1)]
    Field [131336, 131337, 131450]
    Figurine [39, 14, 4]
    Monster [224, 225]
    World [5] => {
        "hair-1" | "kazari-1-left" | "kazari-1-right" => HAIR,
        "cloth-1-left" | "cloth-1-right" => CLOTH,
        "cloth-2-left" | "cloth-2-right" => LONG_CAPE.lock_y().plane("spine-01", -1.0, 0.0, 1.0),
    }
    // Zelos
    Party ["zelos/costume-5", "zelos/costume-6", "zelos/default", "zelos/masked-swordsman",
        "zelos/narcissist", "zelos/pickup-artist"]
    Costume [(6, 5), (6, 6), (6, 2), (6, 0), (6, 1), (6, 4), (6, 3)]
    Field [131417, 131340, 131341, 131342, 131409, 131451]
    Figurine [40, 15, 23, 32, 5]
    Monster [235]
    World [6] => {
        "hair-2" | "tai-1" => HAIR,
        "hair-3" => LONG_HAIR.plane("spine-02", -1.0, 0.0, 1.0),
        "waist-cloth" =>
            motion(1.6, 0.633, 0.0665).tapered().lock_y().plane("spine-01", -1.0, 0.0, 1.0),
    }
    // Common hair, clothes, ears and tails
    Party ["raine/no-not-the-sun", "sheena/queen-of-the-beach"]
    Field [225, 131381, 131299, 131373, 131266, 256, 131148, 219, 131111, 131104, 131212,
        131083, 131081, 131105]
    Costume [(3, 2), (3, 3)]
    Field [131374, 131123, 131090, 131103, 57, 131183, 96, 131221, 131079, 98, 131223, 131389,
        131243, 32, 131233]
    Costume [(7, 5)]
    Field [131287, 131106]
    Costume [(4, 2), (4, 4), (4, 3)]
    Field [131077, 131304, 131321]
    Costume [(5, 4), (5, 2)]
    Local ["fields/asgard-0046/model-225", "fields/asgard-0047/model-225",
        "fields/izoold-0353/model-219"]
    Field [131415, 131416, 131117, 131332, 131335, 131338, 131353, 131407, 131408, 131452,
        380, 87]
    Local ["unidentified/standalone-model-32"]
    Figurine [114, 69, 148, 234, 255, 92, 79, 101, 149, 57, 55, 102, 20, 235, 240, 275, 84,
        81, 100, 201, 290, 52, 288, 150, 256, 205, 9, 287, 41, 56, 21, 103, 30, 51, 143, 61,
        22, 31]
    Monster [199, 232, 220, 193, 216, 251, 252, 253, 222, 223, 244, 230]
    World [202] => {
        "ear" | "hair" | "hair-0" | "hair-1" | "hair-2" | "hair-front" | "hair-left"
        | "hair-right" | "tail" => HAIR,
        "belt" | "front-belt" | "hair-back" | "waist-cloth" => ORNAMENT,
        "beard" => motion(0.733, 0.733, 0.3),
        "skirt" => motion(0.666, 0.533, 0.0),
    }
    // Short hair with low attraction
    Field [131401, 131274, 331, 131291, 48, 131174, 131198, 131366, 131384, 85, 64, 131190,
        131113, 70, 131196]
    Local ["fields/asgard-0043/model-48", "fields/iselia-0332/model-48",
        "fields/izoold-0355/model-48", "fields/novas-caravan-0243/model-85",
        "fields/novas-caravan-0247/model-85", "fields/triet-0487/model-70",
        "fields/triet-0491/model-70"]
    Field [131124, 131131, 131133, 131151, 131156, 131158, 131210]
    Figurine [110, 133, 186, 167, 107, 179, 173, 169] => {
        "hair" | "hair-left" | "hair-right" => ORNAMENT,
    }
    // NPC ornaments
    Field [131107, 131398, 131144, 131397, 131132, 131076]
    Figurine [76, 88, 86, 87, 63, 47]
    Monster [207, 254, 205, 243, 206] => {
        "hair-1" => HAIR,
        "cape-1-left" | "cape-1-right" | "cape-2-left" | "cape-2-right" | "hair-2"
        | "unidentified" => ORNAMENT,
    }
    // Beards and ears
    Field [131092, 45, 131171, 223]
    Local ["fields/asgard-0046/model-223", "fields/asgard-0049/model-223",
        "fields/palmacosta-ranch-0202/model-45"]
    Field [131115]
    Figurine [49, 157, 112]
    Monster [101, 94, 106, 104, 93] => {
        "beard" | "ear-1" | "ear-2" | "unidentified" | "unidentified-hane-1"
        | "unidentified-hane-2" | "unidentified-kzl" | "unidentified-kzr" =>
            motion(0.733, 0.733, 0.3),
        "beard-2" => motion(0.666, 0.533, 0.12),
    }
    // These chains swing freely between authored poses
    Field [197, 131089, 216, 131108, 131191]
    Local ["fields/palmacosta-0066/model-216"]
    Figurine [75, 77, 178] => { "hair" | "unidentified" => motion(0.666, 0.533, 0.0) }
    // Long hair on NPCs
    Field [131091, 131096, 131093, 131072]
    Figurine [82, 46, 50, 44]
    Monster [236, 237, 238] => {
        "hair-2" => HAIR,
        "cape-1" => ORNAMENT,
        "hair-1" => motion(0.966, 0.633, 0.116),
    }
    // Kratos's first boss model uses different drag on the back of the cape
    Monster [215, 255] => {
        "hair-1" => HAIR,
        "cape-1-left" | "cape-1-right" => LOW_DRAG_CAPE,
        "cape-2-left" | "cape-2-right" => CLOTH,
    }
    // Enemy casters
    Monster [92, 91] => { "hair" | "hair-left" | "hair-right" => motion(0.03, 0.8, 0.5) }
    // Hair with negative damping
    Field [131084, 131085, 131118] Figurine [74, 58, 115] => {
        "hair" | "hair-left" | "hair-right" => motion(0.733, -0.733, 0.1623),
    }
    // Headbands, capes, beards and shoulder cloth
    Field [131140, 131153, 131339, 131423]
    Figurine [67, 96]
    Monster [234, 245, 227, 203] => {
        "hair-1" => HAIR,
        "beard" | "cape" | "cloth-1-left" | "cloth-1-right" | "cloth-2-left"
        | "cloth-2-right" | "eyebrows" | "hair" | "headband" | "unidentified-kzl"
        | "unidentified-kzl-2" => CLOTH,
    }
    Field [131364] Local ["characters/dogs/variant-3"] Figurine [72] => {
        "hair" => motion(0.733, 0.733, 0.12),
    }
    Field [218, 131110] Local ["fields/palmacosta-0066/model-218"] Figurine [78] => {
        "hair-left" | "hair-right" | "unidentified-nemoto-left"
        | "unidentified-nemoto-right" => motion(0.666, 0.533, 0.04),
    }
    Field [131101] Figurine [109] => { "unidentified" => motion(0.8, 0.1, 0.5) }
    Field [131073, 131074] Figurine [45] Monster [239, 256] => {
        "hair-1" => HAIR,
        "cape-2" => motion(0.966, 0.633, 0.116),
        "cape-1-left" | "cape-1-right" => motion(0.9, 0.3, 0.179),
    }
    Field [131098] Figurine [70] => { "sideburns" => HAIR }
    Field [131080] Figurine [54] => {
        "hair" => HAIR,
        "cape" => motion(0.3, 0.9, 0.179),
    }
    Field [131267] Figurine [60] => { "fuku" => motion(0.666, 0.533, 0.15) }
    Monster [231] => { "hair" => motion(0.733, 0.733, 0.1) }
    Monster [83, 82] => { "turban-left" | "turban-right" => motion(0.333, 0.766, 0.03) }
}
