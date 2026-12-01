//! Track color labels. The eight colors DJ apps share (rekordbox's palette), stored as RGB so they
//! round-trip to DJ formats without a mapping table. Colors from elsewhere snap to the nearest one.

use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum TrackColor {
    Pink,
    Red,
    Orange,
    Yellow,
    Green,
    Aqua,
    Blue,
    Purple,
}

impl TrackColor {
    pub const ALL: [Self; 8] = [
        Self::Pink,
        Self::Red,
        Self::Orange,
        Self::Yellow,
        Self::Green,
        Self::Aqua,
        Self::Blue,
        Self::Purple,
    ];

    /// The stored value (rekordbox XML `Colour`).
    pub const fn rgb(self) -> u32 {
        match self {
            Self::Pink => 0x00FF_007F,
            Self::Red => 0x00FF_0000,
            Self::Orange => 0x00FF_A500,
            Self::Yellow => 0x00FF_FF00,
            Self::Green => 0x0000_FF00,
            Self::Aqua => 0x0025_FDE9,
            Self::Blue => 0x0000_00FF,
            Self::Purple => 0x0066_0099,
        }
    }

    /// The name users type (`color:red`) and the UI's i18n key suffix.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Pink => "pink",
            Self::Red => "red",
            Self::Orange => "orange",
            Self::Yellow => "yellow",
            Self::Green => "green",
            Self::Aqua => "aqua",
            Self::Blue => "blue",
            Self::Purple => "purple",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|c| c.name().eq_ignore_ascii_case(name.trim()))
    }

    /// Nearest palette color to any RGB value (imported colors may be arbitrary).
    pub fn nearest(rgb: u32) -> Self {
        let channels = |v: u32| [(v >> 16) & 0xFF, (v >> 8) & 0xFF, v & 0xFF].map(i64::from);
        let target = channels(rgb);
        let distance = |c: &Self| {
            channels(c.rgb())
                .iter()
                .zip(target)
                .map(|(a, b)| (a - b) * (a - b))
                .sum::<i64>()
        };
        Self::ALL
            .into_iter()
            .min_by_key(distance)
            .unwrap_or(Self::Pink)
    }
}

#[cfg(test)]
mod tests {
    use super::TrackColor;

    #[test]
    fn names_and_nearest() {
        for c in TrackColor::ALL {
            assert_eq!(TrackColor::from_name(c.name()), Some(c));
            assert_eq!(TrackColor::nearest(c.rgb()), c);
        }
        assert_eq!(TrackColor::from_name(" RED "), Some(TrackColor::Red));
        assert_eq!(TrackColor::from_name("teal"), None);
        assert_eq!(TrackColor::nearest(0x00EE_1111), TrackColor::Red);
    }
}
