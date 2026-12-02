//! Serato `database V2` / crate / smart crate TLV records, `neworder.pref`, and the snapshot reader.
#![no_main]
use cf_formats::serato::{Files, parse, parse_order, read};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let _ = parse(data, 64 << 20);
    let _ = parse_order(data);
    let half = data.len() / 2;
    let files = Files {
        database: Some(data[..half].to_vec()),
        crates: vec![("%%A".to_owned(), data[half..].to_vec())],
        smart: vec![("A".to_owned(), data[half..].to_vec())],
        order: Some(data.to_vec()),
    };
    let _ = read(&files, "C:/");
});
