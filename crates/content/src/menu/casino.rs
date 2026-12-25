//! Casino artwork is optional. Its named sheets share the menu's sprite reader.
use super::Sprite;

pub const SHEETS: [(&str, Sprite); 4] = [
    ("blackjack", Sprite::Blackjack),
    ("slots", Sprite::Slots),
    ("casino_portraits", Sprite::CasinoPortraits),
    ("casino_labels", Sprite::CasinoLabels),
];

// The first 79 bindings belong to windows, icons, maps and portraits.
pub(super) const FIRST_TEXTURE: usize = 79;

// The first 52 sprites are the four suits in ace-to-king order.
pub const BACK: usize = 52;
pub const LLOYD: usize = 53;
pub const COLETTE: usize = 54;
pub const TABLE: usize = 55;
pub const FELT: usize = 56;
pub const SEAL: usize = 57;
pub const STAR: usize = 58;
pub const BORDER: usize = 62;
pub const RANK: usize = 70;

// Seven symbols, four jackpot frames and seven pairs of payout signs.
pub const JACKPOT: usize = 7;
pub const PAYOUT: usize = 11;
pub const CABINET: usize = 25;
pub const COINS: usize = 26;
pub const LINE: usize = 27;
pub const WOOD: usize = 47;
pub const TRIM: usize = 48;
pub const BUTTON_SIDE: usize = 49;
pub const FILIGREE: usize = 50;
pub const BUTTON_WELL: usize = 51;

pub const WIN: usize = 0;
pub const LOSE: usize = 1;
pub const DRAW: usize = 2;
pub const SPIN: usize = 3;
pub const MAX: usize = 5;
pub const BET: usize = 7;

pub const fn portrait(character: usize, expression: usize, frame: usize) -> usize {
    (character * 4 + expression) * 3 + frame
}
pub const FEATHER: usize = portrait(10, 0, 0);

pub(super) fn roles(group: Sprite) -> Vec<String> {
    const RANKS: [&str; 13] = [
        "ace", "2", "3", "4", "5", "6", "7", "8", "9", "10", "jack", "queen", "king",
    ];
    let mut names = Vec::new();
    match group {
        Sprite::Blackjack => {
            for suit in ["spades", "diamonds", "clubs", "hearts"] {
                names.extend(RANKS.map(|rank| format!("{suit}_{rank}")));
            }
            names.extend(["back", "lloyd", "colette", "table", "felt", "seal"].map(String::from));
            names.extend((1..=4).map(|i| format!("star_{i}")));
            names.extend(
                [
                    "top_left",
                    "top",
                    "top_right",
                    "left",
                    "right",
                    "bottom_left",
                    "bottom",
                    "bottom_right",
                ]
                .map(String::from),
            );
            names.extend(RANKS.map(|rank| format!("rank_{rank}")));
        }
        Sprite::Slots => {
            names.extend(
                ["bar", "seven", "swords", "shield", "armor", "crest", "gel"].map(String::from),
            );
            names.extend((1..=4).map(|i| format!("jackpot_{i}")));
            for value in [25, 500, 100, 1, 5, 10, 50] {
                names.extend([format!("payout_{value}"), format!("payout_{value}_lit")]);
            }
            names.extend(["cabinet", "coins"].map(String::from));
            for side in ["left", "right"] {
                for line in 1..=5 {
                    names.extend([format!("{side}_{line}"), format!("{side}_{line}_lit")]);
                }
            }
            names.extend(
                ["wood", "trim", "button_side", "filigree", "button_well"].map(String::from),
            );
        }
        Sprite::CasinoPortraits => {
            for who in [
                "dealer", "lloyd", "colette", "genis", "raine", "sheena", "zelos", "presea",
                "regal", "kratos",
            ] {
                for expression in ["neutral", "happy", "surprised", "sad"] {
                    for frame in ["rest", "blink", "talk"] {
                        names.push(format!("{who}_{expression}_{frame}"));
                    }
                }
            }
            names.extend(["feather_1", "feather_2"].map(String::from));
        }
        Sprite::CasinoLabels => {
            names.extend(
                [
                    "win",
                    "lose",
                    "draw",
                    "spin",
                    "spin_disabled",
                    "max",
                    "max_disabled",
                    "bet",
                    "bet_disabled",
                ]
                .map(String::from),
            );
        }
        _ => unreachable!(),
    }
    names
}
