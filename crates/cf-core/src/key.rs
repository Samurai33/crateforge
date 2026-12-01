//! Musical key notation (CLAUDE.md: keys are stored as Camelot + Open Key + musical).
//!
//! Tags hold keys in many spellings: `Am`, `A min`, `A minor`, `8A`, `1m`, `F#m`, `Gb`, `Ebmaj`…
//! [`parse_key`] normalizes any of them.

/// A key in the three notations we store.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Key {
    /// Camelot wheel, e.g. `8A`.
    pub camelot: &'static str,
    /// Open Key notation, e.g. `1m`.
    pub open: &'static str,
    /// Musical, e.g. `Am` / `C` (flats for black keys, as most DJ software shows them).
    pub musical: &'static str,
}

/// (pitch class 0=C … 11=B, minor) → notations. Camelot: minor = A, major = B.
const TABLE: [(u8, bool, Key); 24] = [
    (
        0,
        false,
        Key {
            camelot: "8B",
            open: "1d",
            musical: "C",
        },
    ),
    (
        7,
        false,
        Key {
            camelot: "9B",
            open: "2d",
            musical: "G",
        },
    ),
    (
        2,
        false,
        Key {
            camelot: "10B",
            open: "3d",
            musical: "D",
        },
    ),
    (
        9,
        false,
        Key {
            camelot: "11B",
            open: "4d",
            musical: "A",
        },
    ),
    (
        4,
        false,
        Key {
            camelot: "12B",
            open: "5d",
            musical: "E",
        },
    ),
    (
        11,
        false,
        Key {
            camelot: "1B",
            open: "6d",
            musical: "B",
        },
    ),
    (
        6,
        false,
        Key {
            camelot: "2B",
            open: "7d",
            musical: "Gb",
        },
    ),
    (
        1,
        false,
        Key {
            camelot: "3B",
            open: "8d",
            musical: "Db",
        },
    ),
    (
        8,
        false,
        Key {
            camelot: "4B",
            open: "9d",
            musical: "Ab",
        },
    ),
    (
        3,
        false,
        Key {
            camelot: "5B",
            open: "10d",
            musical: "Eb",
        },
    ),
    (
        10,
        false,
        Key {
            camelot: "6B",
            open: "11d",
            musical: "Bb",
        },
    ),
    (
        5,
        false,
        Key {
            camelot: "7B",
            open: "12d",
            musical: "F",
        },
    ),
    (
        9,
        true,
        Key {
            camelot: "8A",
            open: "1m",
            musical: "Am",
        },
    ),
    (
        4,
        true,
        Key {
            camelot: "9A",
            open: "2m",
            musical: "Em",
        },
    ),
    (
        11,
        true,
        Key {
            camelot: "10A",
            open: "3m",
            musical: "Bm",
        },
    ),
    (
        6,
        true,
        Key {
            camelot: "11A",
            open: "4m",
            musical: "F#m",
        },
    ),
    (
        1,
        true,
        Key {
            camelot: "12A",
            open: "5m",
            musical: "C#m",
        },
    ),
    (
        8,
        true,
        Key {
            camelot: "1A",
            open: "6m",
            musical: "G#m",
        },
    ),
    (
        3,
        true,
        Key {
            camelot: "2A",
            open: "7m",
            musical: "Ebm",
        },
    ),
    (
        10,
        true,
        Key {
            camelot: "3A",
            open: "8m",
            musical: "Bbm",
        },
    ),
    (
        5,
        true,
        Key {
            camelot: "4A",
            open: "9m",
            musical: "Fm",
        },
    ),
    (
        0,
        true,
        Key {
            camelot: "5A",
            open: "10m",
            musical: "Cm",
        },
    ),
    (
        7,
        true,
        Key {
            camelot: "6A",
            open: "11m",
            musical: "Gm",
        },
    ),
    (
        2,
        true,
        Key {
            camelot: "7A",
            open: "12m",
            musical: "Dm",
        },
    ),
];

/// Parses a key in Camelot (`8A`), Open Key (`1m`) or musical notation (`Am`, `A min`, `F#m`,
/// `Gb major`, `Ebmaj`, `a`). Returns `None` for anything else (including Rekordbox's "o" = off-key).
pub fn parse_key(input: &str) -> Option<Key> {
    let s: String = input
        .trim()
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    if s.is_empty() || s.len() > 12 {
        return None;
    }
    let lower = s.to_ascii_lowercase();
    // Camelot / Open Key: number + letter
    let digits: String = lower.chars().take_while(char::is_ascii_digit).collect();
    if !digits.is_empty() {
        let n: u8 = digits.parse().ok()?;
        let rest = &lower[digits.len()..];
        return TABLE.iter().map(|(_, _, k)| *k).find(|k| match rest {
            "a" | "b" => k.camelot.eq_ignore_ascii_case(&format!("{n}{rest}")),
            "m" | "d" => k.open == format!("{n}{rest}"),
            _ => false,
        });
    }
    // Musical: letter, accidental, quality
    let mut chars = s.chars();
    let letter = chars.next()?.to_ascii_uppercase();
    let mut pc: i8 = match letter {
        'C' => 0,
        'D' => 2,
        'E' => 4,
        'F' => 5,
        'G' => 7,
        'A' => 9,
        'B' => 11,
        _ => return None,
    };
    let mut rest: String = chars.collect();
    if let Some(r) = rest.strip_prefix(['#', '♯']) {
        pc += 1;
        rest = r.to_owned();
    } else if let Some(r) = rest.strip_prefix(['♭', 'b']) {
        // No quality word starts with 'b', so a 'b' right after the letter is a flat ("Ebm").
        pc -= 1;
        rest = r.to_owned();
    }
    let minor = match rest.to_ascii_lowercase().as_str() {
        "" | "maj" | "major" | "dur" => {
            // a lowercase single letter ("a") conventionally means minor in some tools
            input.trim().len() == 1 && input.trim().chars().all(char::is_lowercase)
        }
        "m" | "min" | "minor" | "moll" => true,
        _ => return None,
    };
    let pc = u8::try_from(pc.rem_euclid(12)).ok()?;
    TABLE
        .iter()
        .find(|(p, m, _)| *p == pc && *m == minor)
        .map(|(_, _, k)| *k)
}

#[cfg(test)]
mod tests {
    use super::parse_key;

    #[test]
    fn notations_agree() {
        for (input, camelot) in [
            ("Am", "8A"),
            ("A min", "8A"),
            ("a minor", "8A"),
            ("8A", "8A"),
            ("8a", "8A"),
            ("1m", "8A"),
            ("C", "8B"),
            ("1d", "8B"),
            ("F#m", "11A"),
            ("Gbm", "11A"),
            ("Ebm", "2A"),
            ("Eb", "5B"),
            ("Ebmaj", "5B"),
            ("Bb", "6B"),
            ("Bbm", "3A"),
            ("Bm", "10A"),
            ("B", "1B"),
            ("Db", "3B"),
            ("C#", "3B"),
            ("12A", "12A"),
            ("Abmin", "1A"),
            ("G♯m", "1A"),
        ] {
            assert_eq!(
                parse_key(input).map(|k| k.camelot),
                Some(camelot),
                "{input}"
            );
        }
        for bad in ["", "o", "H", "13A", "8C", "Am7", "hello"] {
            assert_eq!(parse_key(bad), None, "{bad}");
        }
    }
}
