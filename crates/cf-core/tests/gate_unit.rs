//! Release gate step 1: key notation round-trips (24 keys x every notation).
#![allow(clippy::unwrap_used)]

use cf_core::key::parse_key;

/// (camelot, open key, musical flats, musical sharps, long form)
const KEYS: [(&str, &str, &str, &str, &str); 24] = [
    ("1A", "6m", "G#m", "G#m", "G# minor"),
    ("2A", "7m", "Ebm", "D#m", "Eb minor"),
    ("3A", "8m", "Bbm", "A#m", "Bb minor"),
    ("4A", "9m", "Fm", "Fm", "F minor"),
    ("5A", "10m", "Cm", "Cm", "C minor"),
    ("6A", "11m", "Gm", "Gm", "G minor"),
    ("7A", "12m", "Dm", "Dm", "D minor"),
    ("8A", "1m", "Am", "Am", "A minor"),
    ("9A", "2m", "Em", "Em", "E minor"),
    ("10A", "3m", "Bm", "Bm", "B minor"),
    ("11A", "4m", "F#m", "F#m", "F# minor"),
    ("12A", "5m", "C#m", "C#m", "C# minor"),
    ("1B", "6d", "B", "B", "B major"),
    ("2B", "7d", "Gb", "F#", "Gb major"),
    ("3B", "8d", "Db", "C#", "Db major"),
    ("4B", "9d", "Ab", "G#", "Ab major"),
    ("5B", "10d", "Eb", "D#", "Eb major"),
    ("6B", "11d", "Bb", "A#", "Bb major"),
    ("7B", "12d", "F", "F", "F major"),
    ("8B", "1d", "C", "C", "C major"),
    ("9B", "2d", "G", "G", "G major"),
    ("10B", "3d", "D", "D", "D major"),
    ("11B", "4d", "A", "A", "A major"),
    ("12B", "5d", "E", "E", "E major"),
];

#[test]
fn every_notation_round_trips_to_the_same_key() {
    for (cam, open, flat, sharp, long) in KEYS {
        let k = parse_key(cam).unwrap();
        assert_eq!(k.camelot, cam);
        assert_eq!(k.open, open, "{cam}");
        assert_eq!(k.musical, flat, "{cam}");
        for s in [open, flat, sharp, long, &cam.to_lowercase()] {
            assert_eq!(parse_key(s), Some(k), "{s} should equal {cam}");
        }
        // Canonical fields of the parsed key re-parse to the same key.
        assert_eq!(parse_key(k.camelot), Some(k));
        assert_eq!(parse_key(k.open), Some(k));
        assert_eq!(parse_key(k.musical), Some(k));
    }
}

#[test]
fn all_24_keys_are_distinct() {
    let mut seen = std::collections::HashSet::new();
    for (cam, ..) in KEYS {
        assert!(seen.insert(parse_key(cam).unwrap().camelot));
    }
    assert_eq!(seen.len(), 24);
}
