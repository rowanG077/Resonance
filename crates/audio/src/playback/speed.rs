/// Discrete playback rates shared by the game clock and audio transport.
/// Tenths represent every supported rate exactly, without fractional drift.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Speed {
    Tenth,
    Fifth,
    Half,
    #[default]
    Normal,
    Double,
}

impl Speed {
    const fn ratio(self) -> (u64, &'static str) {
        match self {
            Self::Tenth => (1, "1/10X"),
            Self::Fifth => (2, "1/5X"),
            Self::Half => (5, "1/2X"),
            Self::Normal => (10, "1X"),
            Self::Double => (20, "2X"),
        }
    }

    pub(crate) const fn tenths(self) -> u64 {
        self.ratio().0
    }

    pub fn factor(self) -> f64 {
        self.tenths() as f64 / 10.
    }

    pub fn label(self) -> &'static str {
        self.ratio().1
    }
}
