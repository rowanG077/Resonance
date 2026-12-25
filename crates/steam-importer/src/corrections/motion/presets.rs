//! Model keys grouped by the dynamics of their shared rig.
use super::{Motion, motion};

#[rustfmt::skip]
pub(super) const RIGS: &[(&[&str], &[Motion])] = &[
    // Colette's shoulder guards pivot against each arm. The two cape layers
    // sit on opposite sides of her spine.
    (&[
        "battle/party/colette/angel", "battle/party/colette/costume-5", "battle/party/colette/costume-6",
        "battle/party/colette/default", "battle/party/colette/fair-lady", "battle/party/colette/maid",
        "battle/party/colette/mermaid", "models/field/characters/colette/costume-5",
        "models/field/characters/colette/costume-6", "models/field/characters/colette/fair-lady",
        "models/field/characters/colette/maid", "models/field/characters/colette/mermaid",
        "models/field/characters/colette", "models/field/characters/colette/story",
        "models/field/props/model-131329", "models/field/props/model-131413",
        "models/field/unidentified/model-131325", "models/field/unidentified/model-131326",
        "models/field/unidentified/model-131327", "models/field/unidentified/model-131405",
        "models/field/unidentified/model-131447", "models/previews/figurines/colette-brunel-0001",
        "models/previews/figurines/colette-formal-dress-0011", "models/previews/figurines/colette-lloyd",
        "models/previews/figurines/colette-maid-0019", "models/previews/figurines/colette-swimsuit-0028",
        "world/models/actors/colette"
    ], &[
        motion(&["hair-1"], 0.966 * 1.66, 0.633 * 1.66, 0.116).tapered().lock_y().plane("spine-02", -1.0, 1.0, 0.2),
        motion(&["shoulder-cloth-left"], 0.133, 0.633, 0.133).lock_x().plane("arm-01-left", 1.0, 0.0, 1.0),
        motion(&["cape-1-left", "cape-1-right"], 0.9, 0.3, 0.179).lock_y().plane("spine-02", 1.0, 0.0, 1.0),
        motion(&["cape-2-left", "cape-2-right"], 0.966, 0.633, 0.116).lock_y().plane("spine-02", -1.0, 1.0, 0.2),
        motion(&["shoulder-cloth-right"], 0.133, 0.633, 0.133).lock_x().plane("arm-01-right", 1.0, 0.0, 1.0),
        motion(&["hair-2"], 0.733, 0.733, 0.1623),
    ]),
    // Genis
    (&[
        "battle/party/genis/beach-comber", "battle/party/genis/costume-5", "battle/party/genis/costume-6",
        "battle/party/genis/default", "battle/party/genis/easter-sunday",
        "models/field/characters/genis/beach-comber", "models/field/characters/genis/costume-5",
        "models/field/characters/genis/costume-6", "models/field/characters/genis/easter-sunday",
        "models/field/characters/genis", "models/field/props/model-131414",
        "models/field/unidentified/model-131330", "models/field/unidentified/model-131331",
        "models/field/unidentified/model-131406", "models/field/unidentified/model-131448",
        "models/previews/figurines/genis-formal-dress-0012", "models/previews/figurines/genis-sage-0002",
        "models/previews/figurines/genis-snowboarder", "models/previews/figurines/genis-swimsuit-0029",
        "world/models/actors/genis"
    ], &[
        motion(&["cloth-1-left", "cloth-1-right", "hair-1"], 0.733, 0.733, 0.1623),
        motion(&["hair-3-left", "hair-3-right"], -0.3, 0.6, 0.204),
    ]),
    // Kratos
    (&[
        "battle/party/kratos/alternate", "battle/party/kratos/costume-6", "battle/party/kratos/default",
        "battle/party/kratos/judgment", "models/field/characters/kratos/alternate",
        "models/field/characters/kratos/costume-4", "models/field/characters/kratos/costume-5",
        "models/field/characters/kratos/costume-6", "models/field/characters/kratos/judgment",
        "models/field/characters/kratos", "models/field/characters/kratos/story",
        "models/field/unidentified/model-131075", "models/field/unidentified/model-131350",
        "models/field/unidentified/model-131351", "models/field/unidentified/model-131352",
        "models/field/unidentified/model-131454", "models/previews/figurines/kratos-ancient-swordsman",
        "models/previews/figurines/kratos-aurion-0008", "models/previews/figurines/kratos-cruxis-0026",
        "models/previews/monsters/kratos-aurion-0241", "models/previews/monsters/kratos-aurion-0242",
        "world/models/actors/kratos"
    ], &[
        motion(&["hair-1"], 0.733, 0.733, 0.1623),
        motion(&["cape-2-left", "cape-2-right"], 1.6, 0.633, 0.0665).tapered().lock_y(),
        motion(&["cape-1-left", "cape-1-right"], 0.633, 0.133, 0.133),
    ]),
    // Lloyd
    (&[
        "battle/party/lloyd/arrgh-me-hearties", "battle/party/lloyd/beach-boy",
        "battle/party/lloyd/costume-5", "battle/party/lloyd/costume-6", "battle/party/lloyd/default",
        "battle/party/lloyd/nobleman", "models/field/characters/lloyd/arrgh-me-hearties",
        "models/field/characters/lloyd/beach-boy", "models/field/characters/lloyd/costume-5",
        "models/field/characters/lloyd/costume-6", "models/field/characters/lloyd",
        "models/field/characters/lloyd/nobleman", "models/field/characters/lloyd/story",
        "models/field/fields/flying-dragon-0137/unidentified-1", "models/field/props/model-131412",
        "models/field/unidentified/model-131322", "models/field/unidentified/model-131323",
        "models/field/unidentified/model-131324", "models/field/unidentified/model-131404",
        "models/field/unidentified/model-131446", "models/previews/figurines/lloyd-ancient-swordsman",
        "models/previews/figurines/lloyd-formal-dress-0010", "models/previews/figurines/lloyd-irving-0000",
        "models/previews/figurines/lloyd-pirate-0018", "models/previews/figurines/lloyd-swimsuit-0027",
        "world/models/actors/lloyd"
    ], &[
        motion(&["cape-left", "cape-right"], 0.333, 0.766, 0.03).plane("spine-02", -1.0, 0.0, 1.0),
        motion(&["hair"], -0.7333, 0.7666, 0.4165),
    ]),
    // Presea and Meredy
    (&[
        "battle/party/presea/costume-6", "battle/party/presea/default",
        "battle/party/presea/dream-traveler", "battle/party/presea/first-timer-at-sea",
        "battle/party/presea/initial", "battle/party/presea/little-madam",
        "models/field/characters/presea/costume-6", "models/field/characters/presea/dream-traveler",
        "models/field/characters/presea/first-timer-at-sea", "models/field/characters/presea/initial",
        "models/field/characters/presea/little-madam", "models/field/characters/presea",
        "models/field/props/model-131418", "models/field/unidentified/model-131343",
        "models/field/unidentified/model-131344", "models/field/unidentified/model-131345",
        "models/field/unidentified/model-131346", "models/field/unidentified/model-131410",
        "models/previews/figurines/presea-combatir-0006",
        "models/previews/figurines/presea-formal-dress-0016",
        "models/previews/figurines/presea-klonoa-0024", "models/previews/figurines/presea-swimsuit-0033",
        "models/previews/monsters/meredy-0233", "world/models/actors/presea"
    ], &[
        motion(&["hair-1"], 0.733, 0.733, 0.1623),
        motion(&["braid-left", "braid-right"], 1.266, 0.366, 0.04).lock_y(),
    ]),
    // Raine
    (&[
        "battle/party/raine/costume-5", "battle/party/raine/costume-6", "battle/party/raine/default",
        "battle/party/raine/glamorous-beauty", "models/field/characters/raine/costume-5",
        "models/field/characters/raine/costume-6", "models/field/characters/raine/glamorous-beauty",
        "models/field/characters/raine", "models/field/unidentified/model-131333",
        "models/field/unidentified/model-131334", "models/field/unidentified/model-131449",
        "models/previews/figurines/raine-bunny", "models/previews/figurines/raine-formal-dress-0013",
        "models/previews/figurines/raine-sage-0003", "world/models/actors/raine"
    ], &[
        motion(&["cloth-1", "hair-1"], 0.733, 0.733, 0.1623),
        motion(&["cape-3-right"], 1.6, 0.633, 0.008167).tapered().lock_y().plane("leg-01-right", 1.0, 0.0, 1.0),
        motion(&["cape-3-left"], 1.6, 0.633, 0.008167).tapered().lock_y().plane("leg-01-left", 1.0, 0.0, 1.0),
        motion(&["cape-4-right"], 3.933, 0.666, 0.04).lock_y().plane("leg-01-right", -1.0, -1.0, 1.0),
        motion(&["cape-4-left"], 3.933, 0.666, 0.04).lock_y().plane("leg-01-left", -1.0, -1.0, 1.0),
        motion(&["cape-1-left", "cape-1-right"], 0.666, 0.533, 0.004).plane("spine-03", 1.0, -1.0, 0.4),
        motion(&["cape-2-left", "cape-2-right"], 1.6, 0.633, 0.008167).tapered().plane("spine-03", -1.0, 0.0, 1.0),
    ]),
    // Regal and the Convict
    (&[
        "battle/party/regal/costume-5", "battle/party/regal/costume-6", "battle/party/regal/dandy",
        "battle/party/regal/default", "battle/party/regal/god-of-the-kitchen", "battle/party/regal/swimmer",
        "models/field/characters/regal/costume-5", "models/field/characters/regal/costume-6",
        "models/field/characters/regal/dandy", "models/field/characters/regal/god-of-the-kitchen",
        "models/field/characters/regal", "models/field/characters/regal/story",
        "models/field/characters/regal/swimmer", "models/field/props/model-131419",
        "models/field/unidentified/model-131347", "models/field/unidentified/model-131348",
        "models/field/unidentified/model-131349", "models/field/unidentified/model-131411",
        "models/field/unidentified/model-131453", "models/previews/figurines/regal-bryant-0007",
        "models/previews/figurines/regal-chef-0025", "models/previews/figurines/regal-formal-dress-0017",
        "models/previews/figurines/regal-president", "models/previews/figurines/regal-swimsuit-0034",
        "models/previews/monsters/convict-0226", "world/models/actors/regal"
    ], &[
        motion(&["hair"], 0.966 * 1.66, 0.633 * 1.66, 0.116).tapered().plane("neck", -1.0, -10.0, 1.0),
        motion(&["sideburns"], 2.566, 0.4, 0.158167),
        motion(&["shoulder-cloth-left", "shoulder-cloth-right"], 0.766, 0.333, 0.03),
    ]),
    // Sheena and both assassin battles
    (&[
        "battle/party/sheena/costume-5", "battle/party/sheena/costume-6", "battle/party/sheena/default",
        "battle/party/sheena/you-look-great", "models/field/characters/sheena/alternate",
        "models/field/characters/sheena/costume-5", "models/field/characters/sheena/costume-6",
        "models/field/characters/sheena", "models/field/characters/sheena/you-look-great",
        "models/field/unidentified/model-131336", "models/field/unidentified/model-131337",
        "models/field/unidentified/model-131450", "models/previews/figurines/sheena-biker",
        "models/previews/figurines/sheena-formal-dress-0014",
        "models/previews/figurines/sheena-fujibayashi-0004",
        "models/previews/monsters/clumsy-assassin-0224", "models/previews/monsters/resolute-assassin-0225",
        "world/models/actors/sheena"
    ], &[
        motion(&["hair-1", "kazari-1-left", "kazari-1-right"], 0.733, 0.733, 0.1623),
        motion(&["cloth-1-left", "cloth-1-right"], 0.766, 0.333, 0.03),
        motion(&["cloth-2-left", "cloth-2-right"], 1.6, 0.633, 0.008167).tapered().lock_y().plane("spine-01", -1.0, 0.0, 1.0),
    ]),
    // Zelos
    (&[
        "battle/party/zelos/costume-5", "battle/party/zelos/costume-6", "battle/party/zelos/default",
        "battle/party/zelos/masked-swordsman", "battle/party/zelos/narcissist",
        "battle/party/zelos/pickup-artist", "models/field/characters/zelos/costume-5",
        "models/field/characters/zelos/costume-6", "models/field/characters/zelos/masked-swordsman",
        "models/field/characters/zelos", "models/field/characters/zelos/narcissist",
        "models/field/characters/zelos/pickup-artist", "models/field/characters/zelos/story",
        "models/field/props/model-131417", "models/field/unidentified/model-131340",
        "models/field/unidentified/model-131341", "models/field/unidentified/model-131342",
        "models/field/unidentified/model-131409", "models/field/unidentified/model-131451",
        "models/previews/figurines/zelos-biker", "models/previews/figurines/zelos-formal-dress-0015",
        "models/previews/figurines/zelos-masked-0023", "models/previews/figurines/zelos-swimsuit-0032",
        "models/previews/figurines/zelos-wilder-0005", "models/previews/monsters/zelos-wilder-0235",
        "world/models/actors/zelos"
    ], &[
        motion(&["hair-2", "tai-1"], 0.733, 0.733, 0.1623),
        motion(&["hair-3"], 0.966 * 1.66, 0.633 * 1.66, 0.116).tapered().plane("spine-02", -1.0, 0.0, 1.0),
        motion(&["waist-cloth"], 1.6, 0.633, 0.0665).tapered().lock_y().plane("spine-01", -1.0, 0.0, 1.0),
    ]),
    // Common hair, clothes, ears and tails
    (&[
        "battle/party/raine/no-not-the-sun", "battle/party/sheena/queen-of-the-beach",
        "models/field/characters/aisha", "models/field/characters/alicia-combatir",
        "models/field/characters/beth-and-girl-ozette", "models/field/characters/boy-mizuho",
        "models/field/characters/bunny-girl", "models/field/characters/celsius/field",
        "models/field/characters/celsius", "models/field/characters/clara/field",
        "models/field/characters/clara", "models/field/characters/colette-s-imposter",
        "models/field/characters/diana-and-girl-tethe-alla-and-mary", "models/field/characters/dirk",
        "models/field/characters/forcystus", "models/field/characters/genis-imposter",
        "models/field/characters/genis/katz-katz-katz", "models/field/characters/genis/story",
        "models/field/characters/girl-mizuho", "models/field/characters/kate",
        "models/field/characters/king-of-tethe-alla", "models/field/characters/lloyd-s-imposter",
        "models/field/characters/mage-sylvarant/field", "models/field/characters/mage-sylvarant",
        "models/field/characters/mage-tethe-alla/field", "models/field/characters/mage-tethe-alla",
        "models/field/characters/magnius", "models/field/characters/maid-tethe-alla/field",
        "models/field/characters/maid-tethe-alla", "models/field/characters/mascot-character",
        "models/field/characters/minister-tethe-alla", "models/field/characters/noishe",
        "models/field/characters/nurse-tethe-alla", "models/field/characters/presea/costume-5",
        "models/field/characters/pronyma", "models/field/characters/raine-s-imposter",
        "models/field/characters/raine/maiden", "models/field/characters/raine/no-not-the-sun",
        "models/field/characters/raine/story", "models/field/characters/remiel",
        "models/field/characters/rosa", "models/field/characters/seles",
        "models/field/characters/sheena/queen-of-the-beach", "models/field/characters/sheena/successor",
        "models/field/fields/asgard-0046/model-225", "models/field/fields/asgard-0047/model-225",
        "models/field/fields/izoold-0353/model-219", "models/field/props/model-131415",
        "models/field/props/model-131416", "models/field/unidentified/model-131117",
        "models/field/unidentified/model-131332", "models/field/unidentified/model-131335",
        "models/field/unidentified/model-131338", "models/field/unidentified/model-131353",
        "models/field/unidentified/model-131407", "models/field/unidentified/model-131408",
        "models/field/unidentified/model-131452", "models/field/unidentified/model-380",
        "models/field/unidentified/model-87", "models/field/unidentified/standalone-model-32",
        "models/previews/figurines/aisha-0105", "models/previews/figurines/alicia-combatir-0060",
        "models/previews/figurines/beth-0139", "models/previews/figurines/boy-mizuho-0225",
        "models/previews/figurines/bunny-girl-0246", "models/previews/figurines/celsius-0083",
        "models/previews/figurines/clara-0070", "models/previews/figurines/colette-s-imposter-0092",
        "models/previews/figurines/diana-0140", "models/previews/figurines/dirk-0048",
        "models/previews/figurines/forcystus-0046", "models/previews/figurines/genis-imposter-0093",
        "models/previews/figurines/genis-katz-0020", "models/previews/figurines/girl-mizuho-0226",
        "models/previews/figurines/girl-ozette-0231", "models/previews/figurines/girl-tethe-alla-0266",
        "models/previews/figurines/kate-0075", "models/previews/figurines/king-of-tethe-alla-0072",
        "models/previews/figurines/lloyd-s-imposter-0091", "models/previews/figurines/mage-sylvarant-0192",
        "models/previews/figurines/mage-tethe-alla-0281", "models/previews/figurines/magnius-0043",
        "models/previews/figurines/maid-tethe-alla-0279", "models/previews/figurines/mary-0141",
        "models/previews/figurines/mascot-character-0247",
        "models/previews/figurines/minister-tethe-alla-0196", "models/previews/figurines/noishe-0009",
        "models/previews/figurines/nurse-tethe-alla-0278", "models/previews/figurines/presea-snowboarder",
        "models/previews/figurines/pronyma-0047", "models/previews/figurines/raine-maiden-0021",
        "models/previews/figurines/raine-s-imposter-0094", "models/previews/figurines/raine-swimsuit-0030",
        "models/previews/figurines/remiel-0042", "models/previews/figurines/rosa-0134",
        "models/previews/figurines/seles-0052", "models/previews/figurines/sheena-next-chief-0022",
        "models/previews/figurines/sheena-swimsuit-0031", "models/previews/monsters/celsius-0199",
        "models/previews/monsters/farah-oersted-0232", "models/previews/monsters/forcystus-0220",
        "models/previews/monsters/idun-0193", "models/previews/monsters/magnius-0216",
        "models/previews/monsters/model-0251", "models/previews/monsters/model-0252",
        "models/previews/monsters/model-0253", "models/previews/monsters/pronyma-0222",
        "models/previews/monsters/pronyma-0223", "models/previews/monsters/remiel-0244",
        "models/previews/monsters/seles-0230", "world/models/actors/noishe"
    ], &[
        motion(&["ear", "hair", "hair-0", "hair-1", "hair-2", "hair-front", "hair-left", "hair-right", "tail"], 0.733, 0.733, 0.1623),
        motion(&["belt", "front-belt", "hair-back", "waist-cloth"], 0.666, 0.533, 0.004),
        motion(&["beard"], 0.733, 0.733, 0.3),
        motion(&["skirt"], 0.666, 0.533, 0.0),
    ]),
    // Short hair with low attraction
    (&[
        "models/field/characters/aifread", "models/field/characters/elder-of-exire",
        "models/field/characters/girl-brown-hair/field", "models/field/characters/girl-brown-hair",
        "models/field/characters/girl-sylvarant/field", "models/field/characters/girl-sylvarant",
        "models/field/characters/girl-triet", "models/field/characters/man-goggles-red-hair",
        "models/field/characters/man-towel", "models/field/characters/may",
        "models/field/characters/steamship-crewman/field", "models/field/characters/steamship-crewman",
        "models/field/characters/tour-guide", "models/field/characters/woman-triet/field",
        "models/field/characters/woman-triet", "models/field/fields/asgard-0043/model-48",
        "models/field/fields/iselia-0332/model-48", "models/field/fields/izoold-0355/model-48",
        "models/field/fields/novas-caravan-0243/model-85",
        "models/field/fields/novas-caravan-0247/model-85", "models/field/fields/triet-0487/model-70",
        "models/field/fields/triet-0491/model-70", "models/field/unidentified/model-131124",
        "models/field/unidentified/model-131131", "models/field/unidentified/model-131133",
        "models/field/unidentified/model-131151", "models/field/unidentified/model-131156",
        "models/field/unidentified/model-131158", "models/field/unidentified/model-131210",
        "models/previews/figurines/aifread-0101", "models/previews/figurines/elder-of-exire-0124",
        "models/previews/figurines/girl-sylvarant-0177", "models/previews/figurines/girl-triet-0158",
        "models/previews/figurines/may-0098", "models/previews/figurines/steamship-crewman-0170",
        "models/previews/figurines/tour-guide-0164", "models/previews/figurines/woman-triet-0160"
    ], &[motion(&["hair", "hair-left", "hair-right"], 0.666, 0.533, 0.004)]),
    // NPC ornaments
    (&[
        "models/field/characters/cacao", "models/field/characters/sylph-fairess",
        "models/field/characters/sylph-sephie", "models/field/characters/sylph-yutis",
        "models/field/characters/virginia", "models/field/characters/yuan",
        "models/previews/figurines/cacao-0067", "models/previews/figurines/sylph-fairess-0079",
        "models/previews/figurines/sylph-sephie-0077", "models/previews/figurines/sylph-yutis-0078",
        "models/previews/figurines/virginia-0054", "models/previews/figurines/yuan-0038",
        "models/previews/monsters/fairess-0207", "models/previews/monsters/model-0254",
        "models/previews/monsters/sephie-0205", "models/previews/monsters/yuan-0243",
        "models/previews/monsters/yutis-0206"
    ], &[
        motion(&["hair-1"], 0.733, 0.733, 0.1623),
        motion(&["cape-1-left", "cape-1-right", "cape-2-left", "cape-2-right", "hair-2", "unidentified"], 0.666, 0.533, 0.004),
    ]),
    // Beards and ears
    (&[
        "models/field/characters/altessa", "models/field/characters/desian-mage/field",
        "models/field/characters/desian-mage", "models/field/characters/harley",
        "models/field/fields/asgard-0046/model-223", "models/field/fields/asgard-0049/model-223",
        "models/field/fields/palmacosta-ranch-0202/model-45", "models/field/unidentified/model-131115",
        "models/previews/figurines/altessa-0040", "models/previews/figurines/desian-mage-0148",
        "models/previews/figurines/harley-0103", "models/previews/monsters/commander-0101",
        "models/previews/monsters/druid-0094", "models/previews/monsters/evil-sorcerer-0106",
        "models/previews/monsters/evil-warrior-0104", "models/previews/monsters/sorcerer-0093"
    ], &[
        motion(&["beard", "ear-1", "ear-2", "unidentified", "unidentified-hane-1", "unidentified-hane-2", "unidentified-kzl", "unidentified-kzr"], 0.733, 0.733, 0.3),
        motion(&["beard-2"], 0.666, 0.533, 0.12),
    ]),
    // These chains swing freely between authored poses
    (&[
        "models/field/characters/chocolat/field", "models/field/characters/chocolat",
        "models/field/characters/dorr/field", "models/field/characters/dorr",
        "models/field/characters/steamship-captain", "models/field/fields/palmacosta-0066/model-216",
        "models/previews/figurines/chocolat-0066", "models/previews/figurines/dorr-0068",
        "models/previews/figurines/steamship-captain-0169"
    ], &[motion(&["hair", "unidentified"], 0.666, 0.533, 0.0)]),
    // Long hair on NPCs
    (&[
        "models/field/characters/hilda", "models/field/characters/martel",
        "models/field/characters/tabatha", "models/field/characters/yggdrasill",
        "models/previews/figurines/hilda-0073", "models/previews/figurines/martel-0037",
        "models/previews/figurines/tabatha-0041", "models/previews/figurines/yggdrasill-0035",
        "models/previews/monsters/yggdrasill-0236", "models/previews/monsters/yggdrasill-0237",
        "models/previews/monsters/yggdrasill-0238"
    ], &[
        motion(&["hair-2"], 0.733, 0.733, 0.1623),
        motion(&["cape-1"], 0.666, 0.533, 0.004),
        motion(&["hair-1"], 0.966, 0.633, 0.116),
    ]),
    // Kratos's first boss model uses different drag on the back of the cape
    (&[
        "models/previews/monsters/kratos-aurion-0215", "models/previews/monsters/model-0255"
    ], &[
        motion(&["hair-1"], 0.733, 0.733, 0.1623),
        motion(&["cape-1-left", "cape-1-right"], 0.633, 0.133, 0.133),
        motion(&["cape-2-left", "cape-2-right"], 0.766, 0.333, 0.03),
    ]),
    // Enemy casters
    (&[
        "models/previews/monsters/sorceress-0092", "models/previews/monsters/witch-0091"
    ], &[motion(&["hair", "hair-left", "hair-right"], 0.03, 0.8, 0.5)]),
    // Hair with negative damping
    (&[
        "models/field/characters/marble", "models/field/characters/phaidra-brunel",
        "models/field/characters/sophia", "models/previews/figurines/marble-0065",
        "models/previews/figurines/phaidra-brunel-0049", "models/previews/figurines/sophia-0106"
    ], &[motion(&["hair", "hair-left", "hair-right"], 0.733, -0.733, 0.1623)]),
    // Headbands, capes, beards and shoulder cloth
    (&[
        "models/field/characters/kuchinawa", "models/field/characters/maxwell",
        "models/field/characters/sheena/alternate-field", "models/field/props/model-131423",
        "models/previews/figurines/kuchinawa-0058", "models/previews/figurines/maxwell-0087",
        "models/previews/monsters/abyssion-0234", "models/previews/monsters/gatekeeper-0245",
        "models/previews/monsters/kuchinawa-0227", "models/previews/monsters/maxwell-0203"
    ], &[
        motion(&["hair-1"], 0.733, 0.733, 0.1623),
        motion(&["beard", "cape", "cloth-1-left", "cloth-1-right", "cloth-2-left", "cloth-2-right", "eyebrows", "hair", "headband", "unidentified-kzl", "unidentified-kzl-2"], 0.766, 0.333, 0.03),
    ]),
    (&[
        "models/field/characters/abyssion", "models/field/characters/dogs/variant-3",
        "models/previews/figurines/abyssion-0063"
    ], &[motion(&["hair"], 0.733, 0.733, 0.12)]),
    (&[
        "models/field/characters/kilia/field", "models/field/characters/kilia",
        "models/field/fields/palmacosta-0066/model-218", "models/previews/figurines/kilia-0069"
    ], &[motion(&["hair-left", "hair-right", "unidentified-nemoto-left", "unidentified-nemoto-right"], 0.666, 0.533, 0.04)]),
    (&[
        "models/field/characters/lyla", "models/previews/figurines/lyla-0100"
    ], &[motion(&["unidentified"], 0.8, 0.1, 0.5)]),
    (&[
        "models/field/characters/mithos", "models/field/props/model-131074",
        "models/previews/figurines/mithos-0036", "models/previews/monsters/mithos-0239",
        "models/previews/monsters/model-0256"
    ], &[
        motion(&["hair-1"], 0.733, 0.733, 0.1623),
        motion(&["cape-2"], 0.966, 0.633, 0.116),
        motion(&["cape-1-left", "cape-1-right"], 0.9, 0.3, 0.179),
    ]),
    (&[
        "models/field/characters/regal-young", "models/previews/figurines/regal-young-0061"
    ], &[motion(&["sideburns"], 0.733, 0.733, 0.1623)]),
    (&[
        "models/field/characters/rodyle", "models/previews/figurines/rodyle-0045"
    ], &[
        motion(&["hair"], 0.733, 0.733, 0.1623),
        motion(&["cape"], 0.3, 0.9, 0.179),
    ]),
    (&[
        "models/field/characters/sebastian", "models/previews/figurines/sebastian-0051"
    ], &[motion(&["fuku"], 0.666, 0.533, 0.15)]),
    (&[
        "models/previews/monsters/garr-0231"
    ], &[motion(&["hair"], 0.733, 0.733, 0.1)]),
    (&[
        "models/previews/monsters/rogue-0083", "models/previews/monsters/thief-0082"
    ], &[motion(&["turban-left", "turban-right"], 0.333, 0.766, 0.03)]),
];
