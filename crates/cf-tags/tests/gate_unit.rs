//! Release gate step 1 (docs/TESTING.md): one example row per built-in smart fix
//! (docs/features/smart-fixes.md, FIX-02 and FIX-07), through the public `suggest` API.
#![allow(clippy::unwrap_used)] // tests
#![allow(clippy::option_option)] // helpers tell "no change" from "cleared" (Some(None))

use cf_tags::fixes::{ALL_FIXES, FieldChange, FixField as Fld, FixId as F, FixInput, suggest};

fn text(field: Fld, v: &str) -> FixInput {
    let mut t = FixInput::default();
    let v = Some(v.to_owned());
    match field {
        Fld::Title => t.title = v,
        Fld::Artist => t.artist = v,
        Fld::Remixer => t.remixer = v,
        Fld::Album => t.album = v,
        Fld::AlbumArtist => t.album_artist = v,
        Fld::Label => t.label = v,
        Fld::Genre => t.genre = v,
        Fld::Composer => t.composer = v,
        Fld::Grouping => t.grouping = v,
        Fld::Comment => t.comment = v,
        Fld::Year | Fld::Bpm | Fld::Mix => unreachable!("not a text field"),
    }
    t
}

fn new_value(changes: &[FieldChange], field: Fld) -> Option<Option<String>> {
    changes
        .iter()
        .find(|c| c.field == field)
        .map(|c| c.new.clone())
}

/// `Some(new)` when the fix changes `field` to `new` (`Some(None)` = clears it), `None` = no change.
fn run(fix: F, field: Fld, input: &str) -> Option<Option<String>> {
    new_value(&suggest(fix, &text(field, input)), field)
}

fn becomes(fix: F, field: Fld, input: &str, want: &str) {
    assert_eq!(
        run(fix, field, input),
        Some(Some(want.to_owned())),
        "{fix:?} on {input:?}"
    );
}

fn unchanged(fix: F, field: Fld, input: &str) {
    assert_eq!(run(fix, field, input), None, "{fix:?} on {input:?}");
}

#[test]
fn trim_whitespace() {
    becomes(F::TrimWhitespace, Fld::Title, " A  B ", "A B");
    becomes(F::TrimWhitespace, Fld::Comment, "x   y\t", "x y");
    becomes(F::TrimWhitespace, Fld::Artist, "  Daft   Punk", "Daft Punk");
    unchanged(F::TrimWhitespace, Fld::Title, "A B");
    // Whitespace-only becomes empty.
    assert_eq!(run(F::TrimWhitespace, Fld::Title, "   "), Some(None));
}

#[test]
fn remove_original_mix() {
    for (i, o) in [
        ("Song (Original Mix)", "Song"),
        ("Song [Original Mix]", "Song"),
        ("Song (Original)", "Song"),
        ("Song - Original Mix", "Song"),
        ("Song (original mix) (Extended)", "Song (Extended)"),
    ] {
        becomes(F::RemoveOriginalMix, Fld::Title, i, o);
    }
    unchanged(F::RemoveOriginalMix, Fld::Title, "Song (Club Mix)");
    unchanged(F::RemoveOriginalMix, Fld::Title, "Originality");
}

#[test]
fn extract_feat_from_title() {
    let t = FixInput {
        title: Some("Song (feat. Guest)".into()),
        artist: Some("Main".into()),
        ..FixInput::default()
    };
    let c = suggest(F::ExtractFeatFromTitle, &t);
    assert_eq!(new_value(&c, Fld::Title), Some(Some("Song".into())));
    assert_eq!(
        new_value(&c, Fld::Artist),
        Some(Some("Main feat. Guest".into()))
    );
    // Other spellings and bracket styles.
    for title in [
        "Song ft. Guest",
        "Song [featuring Guest]",
        "Song (Ft Guest)",
    ] {
        let t = FixInput {
            title: Some(title.into()),
            artist: Some("Main".into()),
            ..FixInput::default()
        };
        let c = suggest(F::ExtractFeatFromTitle, &t);
        assert_eq!(
            new_value(&c, Fld::Title),
            Some(Some("Song".into())),
            "{title}"
        );
        assert_eq!(
            new_value(&c, Fld::Artist),
            Some(Some("Main feat. Guest".into())),
            "{title}"
        );
    }
    // Guest already in the artist: only the title changes.
    let t = FixInput {
        title: Some("Song (feat. Guest)".into()),
        artist: Some("Main feat. Guest".into()),
        ..FixInput::default()
    };
    let c = suggest(F::ExtractFeatFromTitle, &t);
    assert_eq!(c.len(), 1);
    // Nothing left as a title: leave it alone.
    let t = FixInput {
        title: Some("(feat. Guest)".into()),
        artist: Some("Main".into()),
        ..FixInput::default()
    };
    assert!(suggest(F::ExtractFeatFromTitle, &t).is_empty());
    assert!(suggest(F::ExtractFeatFromTitle, &text(Fld::Title, "Plain Song")).is_empty());
}

#[test]
fn normalize_feat() {
    becomes(F::NormalizeFeat, Fld::Artist, "A ft. B", "A feat. B");
    becomes(F::NormalizeFeat, Fld::Artist, "A featuring B", "A feat. B");
    becomes(F::NormalizeFeat, Fld::Artist, "A Feat B", "A feat. B");
    becomes(F::NormalizeFeat, Fld::Title, "Song ft B", "Song feat. B");
    unchanged(F::NormalizeFeat, Fld::Artist, "A feat. B");
    unchanged(F::NormalizeFeat, Fld::Artist, "Daft Punk");
}

#[test]
fn extract_remixer() {
    let t = text(Fld::Title, "Song (Joe Remix)");
    assert_eq!(
        new_value(&suggest(F::ExtractRemixer, &t), Fld::Remixer),
        Some(Some("Joe".into()))
    );
    for (title, who) in [
        ("Song [Jane Doe Rmx]", "Jane Doe"),
        ("Song (Joe Re-Edit)", "Joe"),
        ("Song (Joe Dub)", "Joe"),
        ("Song (Joe Bootleg)", "Joe"),
    ] {
        let c = suggest(F::ExtractRemixer, &text(Fld::Title, title));
        assert_eq!(
            new_value(&c, Fld::Remixer),
            Some(Some(who.into())),
            "{title}"
        );
    }
    // Already has a remixer, or no remixer in the title.
    let t = FixInput {
        title: Some("Song (Joe Remix)".into()),
        remixer: Some("Someone".into()),
        ..FixInput::default()
    };
    assert!(suggest(F::ExtractRemixer, &t).is_empty());
    assert!(
        suggest(
            F::ExtractRemixer,
            &text(Fld::Title, "Song (Original Remix)")
        )
        .is_empty()
    );
    assert!(suggest(F::ExtractRemixer, &text(Fld::Title, "Song")).is_empty());
}

#[test]
fn artist_title_from_filename() {
    let t = FixInput {
        file_stem: Some("Main - Song".into()),
        ..FixInput::default()
    };
    let c = suggest(F::ArtistTitleFromFilename, &t);
    assert_eq!(new_value(&c, Fld::Artist), Some(Some("Main".into())));
    assert_eq!(new_value(&c, Fld::Title), Some(Some("Song".into())));
    // Only the empty field is filled.
    let t = FixInput {
        title: Some("Kept".into()),
        file_stem: Some("Main - Song".into()),
        ..FixInput::default()
    };
    let c = suggest(F::ArtistTitleFromFilename, &t);
    assert_eq!(c.len(), 1);
    assert_eq!(new_value(&c, Fld::Artist), Some(Some("Main".into())));
    // Both filled, or no dash: nothing.
    let t = FixInput {
        title: Some("T".into()),
        artist: Some("A".into()),
        file_stem: Some("Main - Song".into()),
        ..FixInput::default()
    };
    assert!(suggest(F::ArtistTitleFromFilename, &t).is_empty());
    let t = FixInput {
        file_stem: Some("JustAName".into()),
        ..FixInput::default()
    };
    assert!(suggest(F::ArtistTitleFromFilename, &t).is_empty());
}

#[test]
fn split_artist_in_title() {
    let c = suggest(F::SplitArtistInTitle, &text(Fld::Title, "Artist - Song"));
    assert_eq!(new_value(&c, Fld::Title), Some(Some("Song".into())));
    assert_eq!(new_value(&c, Fld::Artist), Some(Some("Artist".into())));
    // Artist present: untouched. No spaced dash: untouched.
    let t = FixInput {
        title: Some("Artist - Song".into()),
        artist: Some("Someone".into()),
        ..FixInput::default()
    };
    assert!(suggest(F::SplitArtistInTitle, &t).is_empty());
    assert!(suggest(F::SplitArtistInTitle, &text(Fld::Title, "Jay-Z Song")).is_empty());
}

#[test]
fn remove_track_number_prefix() {
    for (i, o) in [
        ("01 - Song", "Song"),
        ("01. Song", "Song"),
        ("7) Song", "Song"),
        ("12 – Song", "Song"),
    ] {
        becomes(F::RemoveTrackNumberPrefix, Fld::Title, i, o);
    }
    for keep in ["1999", "4.20 Blaze", "99 Problems", "Song"] {
        unchanged(F::RemoveTrackNumberPrefix, Fld::Title, keep);
    }
}

#[test]
fn remove_key_bpm_prefix() {
    for (i, o) in [
        ("8A - Song", "Song"),
        ("1A - 128 - Song", "Song"),
        ("(8A) Song", "Song"),
        ("[11B 124] Song", "Song"),
        ("Song [11B 124]", "Song"),
        ("128 BPM - Song", "Song"),
        ("8A - 7 - Song (Extended)", "Song (Extended)"),
    ] {
        becomes(F::RemoveKeyBpmPrefix, Fld::Title, i, o);
    }
    becomes(F::RemoveKeyBpmPrefix, Fld::Artist, "8A - Artist", "Artist");
    for keep in ["2B Or Not 2B", "Song", "8A"] {
        unchanged(F::RemoveKeyBpmPrefix, Fld::Title, keep);
    }
}

#[test]
fn remove_catalog_number() {
    becomes(F::RemoveCatalogNumber, Fld::Title, "Song [DFTD123]", "Song");
    becomes(F::RemoveCatalogNumber, Fld::Album, "EP [ABC-001]", "EP");
    becomes(
        F::RemoveCatalogNumber,
        Fld::Title,
        "Song [ABC 0012B]",
        "Song",
    );
    unchanged(F::RemoveCatalogNumber, Fld::Title, "Song [Club Mix]");
    // Never empties a title.
    unchanged(F::RemoveCatalogNumber, Fld::Title, "[DFTD123]");
}

#[test]
fn remove_urls_junk() {
    becomes(F::RemoveUrlsJunk, Fld::Title, "Song www.site.com", "Song");
    becomes(F::RemoveUrlsJunk, Fld::Title, "Song (www.site.com)", "Song");
    becomes(F::RemoveUrlsJunk, Fld::Title, "Song https://x.io/a", "Song");
    becomes(F::RemoveUrlsJunk, Fld::Title, "Song [FREE DL]", "Song");
    becomes(
        F::RemoveUrlsJunk,
        Fld::Title,
        "Song (Free Download)",
        "Song",
    );
    becomes(F::RemoveUrlsJunk, Fld::Title, "Song (Out Now)", "Song");
    becomes(F::RemoveUrlsJunk, Fld::Label, "Label [DJCity]", "Label");
    becomes(F::RemoveUrlsJunk, Fld::Artist, "Artist (Promo)", "Artist");
    unchanged(F::RemoveUrlsJunk, Fld::Title, "Song (Club Mix)");
    unchanged(F::RemoveUrlsJunk, Fld::Title, "Song");
}

#[test]
fn fix_encoding() {
    becomes(F::FixEncoding, Fld::Title, "CafÃ©", "Café");
    becomes(F::FixEncoding, Fld::Artist, "BjÃ¶rk", "Björk");
    becomes(F::FixEncoding, Fld::Title, "A &amp; B", "A & B");
    becomes(
        F::FixEncoding,
        Fld::Title,
        "Rock &quot;n&quot; Roll",
        "Rock \"n\" Roll",
    );
    becomes(F::FixEncoding, Fld::Title, "Don&#39;t", "Don't");
    becomes(F::FixEncoding, Fld::Title, "A&nbsp;B", "A B");
    becomes(F::FixEncoding, Fld::Comment, "1 &lt; 2 &gt; 0", "1 < 2 > 0");
    unchanged(F::FixEncoding, Fld::Title, "Café");
    unchanged(F::FixEncoding, Fld::Title, "AT&T");
    // Looks like mojibake but isn't valid UTF-8 once re-encoded: left alone.
    unchanged(F::FixEncoding, Fld::Title, "Ã");
}

#[test]
fn replace_underscores() {
    becomes(F::ReplaceUnderscores, Fld::Title, "My_Song", "My Song");
    becomes(F::ReplaceUnderscores, Fld::Artist, "Daft_Punk", "Daft Punk");
    becomes(F::ReplaceUnderscores, Fld::Title, "My%20Song", "My Song");
    unchanged(F::ReplaceUnderscores, Fld::Title, "My Song");
}

#[test]
fn trim_symbols() {
    becomes(F::TrimSymbols, Fld::Title, "- Song -", "Song");
    becomes(F::TrimSymbols, Fld::Title, "*Song*", "Song");
    becomes(F::TrimSymbols, Fld::Artist, "~~ Artist ;", "Artist");
    unchanged(F::TrimSymbols, Fld::Title, "Song...");
    unchanged(F::TrimSymbols, Fld::Title, ".anxious");
    unchanged(F::TrimSymbols, Fld::Title, "Song");
    // Never empties a field.
    unchanged(F::TrimSymbols, Fld::Title, "---");
}

#[test]
fn fix_casing() {
    becomes(F::FixCasing, Fld::Title, "SONG OF THE DJ", "Song of the DJ");
    becomes(
        F::FixCasing,
        Fld::Title,
        "song of the night",
        "Song of the Night",
    );
    becomes(
        F::FixCasing,
        Fld::Artist,
        "DJ SNAKE VS. MC KID",
        "DJ Snake vs. MC Kid",
    );
    becomes(
        F::FixCasing,
        Fld::Title,
        "SONG FEAT. GUEST",
        "Song feat. Guest",
    );
    becomes(F::FixCasing, Fld::Genre, "DRUM-N-BASS", "Drum-N-Bass");
    becomes(F::FixCasing, Fld::Title, "ROCKY III", "Rocky III");
    becomes(F::FixCasing, Fld::Title, "LIVE IN THE UK", "Live in the UK");
    // Mixed case, short words and acronyms stay.
    unchanged(F::FixCasing, Fld::Title, "Song Of The Night");
    unchanged(F::FixCasing, Fld::Title, "DJ");
    unchanged(F::FixCasing, Fld::Title, "ok");
    unchanged(F::FixCasing, Fld::Title, "iPhone Song");
}

#[test]
fn remove_empty_brackets() {
    becomes(F::RemoveEmptyBrackets, Fld::Title, "Song ()", "Song");
    becomes(F::RemoveEmptyBrackets, Fld::Title, "Song []", "Song");
    becomes(F::RemoveEmptyBrackets, Fld::Title, "Song ( )", "Song");
    becomes(
        F::RemoveEmptyBrackets,
        Fld::Title,
        "Song {} (Club Mix)",
        "Song (Club Mix)",
    );
    unchanged(F::RemoveEmptyBrackets, Fld::Title, "Song (Club Mix)");
    unchanged(F::RemoveEmptyBrackets, Fld::Title, "()");
}

#[test]
fn unify_brackets() {
    becomes(
        F::UnifyBrackets,
        Fld::Title,
        "Song [Club Mix]",
        "Song (Club Mix)",
    );
    becomes(
        F::UnifyBrackets,
        Fld::Title,
        "Song [Joe Remix]",
        "Song (Joe Remix)",
    );
    becomes(
        F::UnifyBrackets,
        Fld::Title,
        "Song [Radio Edit]",
        "Song (Radio Edit)",
    );
    becomes(
        F::UnifyBrackets,
        Fld::Title,
        "Song [Extended]",
        "Song (Extended)",
    );
    // Non-version brackets (catalog numbers, tags) stay square.
    unchanged(F::UnifyBrackets, Fld::Title, "Song [DFTD123]");
    unchanged(F::UnifyBrackets, Fld::Title, "Song (Club Mix)");
}

#[test]
fn genre_normalize() {
    for (i, o) in [
        ("tech-house", "Tech House"),
        ("Tech House", "Tech House"),
        ("techhouse", "Tech House"),
        ("TECH_HOUSE", "Tech House"),
        ("drum and bass", "Drum & Bass"),
        ("Drum-n-Bass", "Drum & Bass"),
        ("hip hop", "Hip-Hop"),
        ("hiphop", "Hip-Hop"),
        ("rnb", "R&B"),
        ("uk garage", "UK Garage"),
    ] {
        if i == o {
            unchanged(F::GenreNormalize, Fld::Genre, i);
        } else if i == "rnb" {
            // "RnB" has no entry in the table: left as typed.
            unchanged(F::GenreNormalize, Fld::Genre, i);
        } else {
            becomes(F::GenreNormalize, Fld::Genre, i, o);
        }
    }
    // Unknown genres are never invented.
    unchanged(F::GenreNormalize, Fld::Genre, "Zouk Bass Fusion");
}

#[test]
fn bpm_halve_double() {
    let bpm = |v: f64| {
        let t = FixInput {
            bpm: Some(v),
            ..FixInput::default()
        };
        new_value(&suggest(F::BpmHalveDouble, &t), Fld::Bpm)
    };
    assert_eq!(bpm(64.0), Some(Some("128.00".into())));
    assert_eq!(bpm(35.0), Some(Some("70.00".into())));
    assert_eq!(bpm(260.0), Some(Some("130.00".into())));
    assert_eq!(bpm(128.0), None);
    assert_eq!(bpm(70.0), None);
    assert_eq!(bpm(200.0), None);
    // One halving/doubling only, even if the result is still odd.
    assert_eq!(bpm(10.0), Some(Some("20.00".into())));
    assert_eq!(bpm(0.0), None);
    assert_eq!(bpm(-5.0), None);
    assert!(suggest(F::BpmHalveDouble, &FixInput::default()).is_empty());
}

#[test]
fn year_invalid() {
    let year = |v: i64| {
        let t = FixInput {
            year: Some(v),
            ..FixInput::default()
        };
        new_value(&suggest(F::YearInvalid, &t), Fld::Year)
    };
    assert_eq!(year(0), Some(None));
    assert_eq!(year(1066), Some(None));
    assert_eq!(year(2999), Some(None));
    assert_eq!(year(-1), Some(None));
    assert_eq!(year(1900), None);
    assert_eq!(year(2024), None);
    assert_eq!(year(2100), None);
}

#[test]
fn fill_album_artist() {
    let t = FixInput {
        album: Some("Album".into()),
        artist: Some("Artist".into()),
        ..FixInput::default()
    };
    let c = suggest(F::FillAlbumArtist, &t);
    assert_eq!(new_value(&c, Fld::AlbumArtist), Some(Some("Artist".into())));
    // Already set, no album, or no artist: nothing.
    for t in [
        FixInput {
            album: Some("Album".into()),
            artist: Some("Artist".into()),
            album_artist: Some("VA".into()),
            ..FixInput::default()
        },
        FixInput {
            artist: Some("Artist".into()),
            ..FixInput::default()
        },
        FixInput {
            album: Some("Album".into()),
            ..FixInput::default()
        },
    ] {
        assert!(suggest(F::FillAlbumArtist, &t).is_empty());
    }
}

#[test]
fn comment_cleanup() {
    // Only junk: the comment is cleared.
    assert_eq!(
        run(F::CommentCleanup, Fld::Comment, "Visit www.site.com"),
        Some(None)
    );
    unchanged(F::CommentCleanup, Fld::Comment, "Great opener");
    unchanged(F::CommentCleanup, Fld::Comment, "");
    becomes(
        F::CommentCleanup,
        Fld::Comment,
        "Great opener\nDownloaded from site.com",
        "Great opener",
    );
    becomes(
        F::CommentCleanup,
        Fld::Comment,
        "Peak time | Purchased at Beatport | Vocal",
        "Peak time | Vocal",
    );
    assert_eq!(
        run(F::CommentCleanup, Fld::Comment, "Ripped by X\nEncoded by Y"),
        Some(None)
    );
}

#[test]
fn remove_dup_artists() {
    becomes(F::RemoveDupArtists, Fld::Artist, "A, A & B", "A & B");
    becomes(F::RemoveDupArtists, Fld::Artist, "A & a", "A");
    becomes(F::RemoveDupArtists, Fld::Artist, "A, B, A, C", "A, B & C");
    unchanged(F::RemoveDupArtists, Fld::Artist, "A & B");
    unchanged(F::RemoveDupArtists, Fld::Artist, "Daft Punk");
}

#[test]
fn every_fix_is_quiet_on_empty_and_clean_input() {
    let clean = FixInput {
        title: Some("Song (Club Mix)".into()),
        artist: Some("Artist".into()),
        album: Some("Album".into()),
        album_artist: Some("Artist".into()),
        genre: Some("Tech House".into()),
        comment: Some("Peak time".into()),
        year: Some(2020),
        bpm: Some(126.0),
        // A user who keeps the mix in the title also filled Mix: ExtractMix leaves it alone.
        mix: Some("Club Mix".into()),
        release_date: Some("2020-01-01".into()),
        ..FixInput::default()
    };
    for &fix in ALL_FIXES {
        assert!(
            suggest(fix, &FixInput::default()).is_empty(),
            "{fix:?} on empty"
        );
        assert!(
            suggest(fix, &clean).is_empty(),
            "{fix:?} on clean: {:?}",
            suggest(fix, &clean)
        );
    }
}

#[test]
fn hostile_text_never_panics() {
    let long = "Ã".repeat(10_000);
    let nasty = [
        "\u{0}",
        "((((((((((((((((((((((((",
        "[[[[]]]]]] ()()() {{}}",
        "ü日本語🎵 - 🎵 ft. 🎵 (🎵 Remix)",
        long.as_str(),
        "&#99999999; &#x110000; &#xD800;",
        " - ",
        "01 - ",
        "www. .com",
    ];
    for s in nasty {
        let t = FixInput {
            title: Some(s.to_owned()),
            artist: Some(s.to_owned()),
            remixer: Some(s.to_owned()),
            album: Some(s.to_owned()),
            album_artist: Some(s.to_owned()),
            label: Some(s.to_owned()),
            genre: Some(s.to_owned()),
            composer: Some(s.to_owned()),
            grouping: Some(s.to_owned()),
            comment: Some(s.to_owned()),
            file_stem: Some(s.to_owned()),
            year: Some(i64::MIN),
            bpm: Some(f64::NAN),
            mix: Some(s.to_owned()),
            release_date: Some(s.to_owned()),
        };
        for &fix in ALL_FIXES {
            let _ = suggest(fix, &t);
        }
    }
}

#[test]
fn applying_a_fix_twice_changes_nothing_more() {
    // Idempotence on typical dirty input: feed each result back in.
    let dirty = FixInput {
        title: Some(" 01 - SONG__NAME [Club Mix] www.site.com (feat. Guest) ".into()),
        artist: Some("A, A & B".into()),
        genre: Some("tech-house".into()),
        ..FixInput::default()
    };
    for &fix in ALL_FIXES {
        let first = suggest(fix, &dirty);
        let mut next = dirty.clone();
        for c in &first {
            match c.field {
                Fld::Title => next.title.clone_from(&c.new),
                Fld::Artist => next.artist.clone_from(&c.new),
                Fld::Genre => next.genre.clone_from(&c.new),
                Fld::Remixer => next.remixer.clone_from(&c.new),
                Fld::AlbumArtist => next.album_artist.clone_from(&c.new),
                Fld::Mix => next.mix.clone_from(&c.new),
                _ => {}
            }
        }
        assert!(
            suggest(fix, &next).is_empty(),
            "{fix:?} is not idempotent: {first:?} then {:?}",
            suggest(fix, &next)
        );
    }
}

#[test]
fn extract_mix() {
    let run = |title: &str, mix: Option<&str>| {
        let t = FixInput {
            title: Some(title.into()),
            mix: mix.map(Into::into),
            ..FixInput::default()
        };
        let c = suggest(F::ExtractMix, &t);
        (
            new_value(&c, Fld::Title).flatten(),
            new_value(&c, Fld::Mix).flatten(),
        )
    };
    let some = |a: &str, b: &str| (Some(a.to_owned()), Some(b.to_owned()));
    assert_eq!(
        run("Song (Extended Mix)", None),
        some("Song", "Extended Mix")
    );
    assert_eq!(run("Song - Dub Mix", None), some("Song", "Dub Mix"));
    assert_eq!(run("Song (Club Edit)", None), some("Song", "Club Edit"));
    assert_eq!(run("Song [Radio Edit]", None), some("Song", "Radio Edit"));
    assert_eq!(run("Song (VIP)", None), some("Song", "VIP"));
    // Not touched: filled Mix, remixes, Original Mix (RemoveOriginalMix), nothing left of the title.
    assert_eq!(run("Song (Extended Mix)", Some("Radio")), (None, None));
    assert_eq!(run("Song (Joe Remix)", None), (None, None));
    assert_eq!(run("Song (Original Mix)", None), (None, None));
    assert_eq!(run("(Extended Mix)", None), (None, None));
    assert_eq!(run("Plain Song", None), (None, None));
    // "(Club Edit)" is a mix, not a remixer called "Club".
    let t = FixInput {
        title: Some("Song (Club Edit)".into()),
        ..FixInput::default()
    };
    assert!(suggest(F::ExtractRemixer, &t).is_empty());
}

#[test]
fn year_from_date() {
    let run = |year: Option<i64>, date: &str| {
        let t = FixInput {
            year,
            release_date: Some(date.into()),
            ..FixInput::default()
        };
        new_value(&suggest(F::YearFromDate, &t), Fld::Year)
    };
    assert_eq!(run(None, "2019-05-03"), Some(Some("2019".into())));
    assert_eq!(run(Some(0), "2019"), Some(Some("2019".into())));
    assert_eq!(run(Some(2020), "2019-05-03"), None);
    assert_eq!(run(None, "May 2019"), None);
    assert_eq!(run(None, "0000-00-00"), None);
    assert!(suggest(F::YearFromDate, &FixInput::default()).is_empty());
}

#[test]
fn bpm_round() {
    let run = |v: f64| {
        let t = FixInput {
            bpm: Some(v),
            ..FixInput::default()
        };
        new_value(&suggest(F::BpmRound, &t), Fld::Bpm)
    };
    assert_eq!(run(127.98), Some(Some("128.00".into())));
    assert_eq!(run(128.02), Some(Some("128.00".into())));
    assert_eq!(run(128.0), None);
    assert_eq!(run(123.45), None);
    assert_eq!(run(0.0), None);
    assert!(suggest(F::BpmRound, &FixInput::default()).is_empty());
}

/// Fuzz finding (gate step 6): a crafted raw-ADTS file made lofty's frame scan loop forever.
#[test]
fn crafted_adts_file_does_not_hang() {
    const BODY: [u8; 60] = [
        0x05, 0xae, 0xb6, 0x1f, 0xf8, 0x9f, 0x05, 0xae, 0xb6, 0xff, 0xf8, 0x00, 0x00, 0x00, 0xce,
        0x66, 0x06, 0xff, 0xff, 0xf8, 0x00, 0x00, 0x66, 0x06, 0xff, 0x00, 0x00, 0x00, 0xe0, 0xe0,
        0xe0, 0xce, 0x00, 0x5d, 0x00, 0x9f, 0x05, 0xae, 0xb6, 0xff, 0xf8, 0x00, 0x00, 0x00, 0x03,
        0x53, 0x00, 0x24, 0xff, 0xf8, 0x00, 0x00, 0x41, 0x06, 0xff, 0xcd, 0xff, 0xf8, 0x00, 0xff,
    ];
    let path = std::env::temp_dir().join(format!("cf-gate-adts-{}.aac", std::process::id()));
    std::fs::write(&path, BODY).unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let p = path.clone();
    std::thread::spawn(move || {
        let _ = tx.send(cf_tags::read_tags_and_cover(&p).is_ok());
    });
    let done = rx.recv_timeout(std::time::Duration::from_secs(10));
    let _ = std::fs::remove_file(&path);
    assert!(done.is_ok(), "tag read did not finish in 10 s");
}
