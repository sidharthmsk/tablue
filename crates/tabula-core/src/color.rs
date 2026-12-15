use rand::RngExt;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum TagColor {
    Gray,
    Blue,
    Green,
    Orange,
    Purple,
    Red,
    Yellow,
}

impl TagColor {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Gray => "gray",
            Self::Blue => "blue",
            Self::Green => "green",
            Self::Orange => "orange",
            Self::Purple => "purple",
            Self::Red => "red",
            Self::Yellow => "yellow",
        }
    }

    /// Every color but gray, which reads as "disabled" next to the others.
    pub const PALETTE: [TagColor; 6] = [
        TagColor::Blue,
        TagColor::Green,
        TagColor::Orange,
        TagColor::Purple,
        TagColor::Red,
        TagColor::Yellow,
    ];

    pub fn random_for_avatar() -> Self {
        Self::PALETTE[rand::rng().random_range(0..Self::PALETTE.len())]
    }
}

impl From<String> for TagColor {
    fn from(s: String) -> Self {
        match s.as_str() {
            "blue" => Self::Blue,
            "green" => Self::Green,
            "orange" => Self::Orange,
            "purple" => Self::Purple,
            "red" => Self::Red,
            "yellow" => Self::Yellow,
            _ => Self::Gray,
        }
    }
}
