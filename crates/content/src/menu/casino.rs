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
