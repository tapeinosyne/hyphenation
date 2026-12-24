//! The dictionary format must remain that of `bincode` 1.x, and malformed
//! dictionaries must be rejected.

extern crate hyphenation;
extern crate hyphenation_commons;

use hyphenation::load::Error;
use hyphenation::{extended::Extended, Load, Standard};
use hyphenation_commons::codec::{Decode, Encode};
use std::fs;

/// Read a dictionary written by `bincode`, then ensure that we write it alike.
fn check<D>(name : &str, bytes : &[u8], count_exceptions : fn(&D) -> usize)
    where D : Load + Encode + Decode
{
    let mut unread = bytes;
    let dict = D::any_from_reader(&mut unread).expect(name);
    assert!(unread.is_empty(), "{}: {} bytes left unread", name, unread.len());

    let mut written = Vec::new();
    dict.encode(&mut written).unwrap();
    assert_eq!(written.len(), bytes.len(), "{}", name);
    // Exceptions are stored in the arbitrary order of a hashmap.
    if count_exceptions(&dict) < 2 {
        assert!(written == bytes, "{}: contents differ", name);
    }

    let reread = D::any_from_reader(&mut &written[..]).expect(name);
    assert_eq!(count_exceptions(&reread), count_exceptions(&dict), "{}", name);
}

#[test]
fn reads_and_writes_every_bundled_dictionary() {
    let mut checked = 0;

    for entry in fs::read_dir("dictionaries").unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap();
        let bytes = fs::read(&path).unwrap();

        if name.ends_with(".standard.bincode") {
            check::<Standard>(name, &bytes, |d| d.exceptions.0.len());
        } else if name.ends_with(".extended.bincode") {
            check::<Extended>(name, &bytes, |d| d.exceptions.0.len());
        } else {
            panic!("unexpected file in dictionaries: {}", name);
        }
        checked += 1;
    }

    assert_eq!(checked, 82);
}

fn assert_rejected(bytes : &[u8]) {
    match Standard::any_from_reader(&mut &bytes[..]) {
        Err(Error::Deserialization(_)) => (),
        other => panic!("expected a deserialization error, found {:?}", other),
    }
}

#[test]
fn rejects_truncated_dictionaries() {
    let bytes = fs::read("dictionaries/la.standard.bincode").unwrap();
    for len in 0..bytes.len() {
        assert_rejected(&bytes[..len]);
    }
}

#[test]
fn rejects_unknown_languages() {
    let mut bytes = fs::read("dictionaries/la.standard.bincode").unwrap();
    bytes[..4].copy_from_slice(&u32::max_value().to_le_bytes());
    assert_rejected(&bytes);
}

#[test]
fn rejects_excessive_lengths() {
    let huge = u64::max_value().to_le_bytes();

    // The number of tallies.
    let mut bytes = fs::read("dictionaries/la.standard.bincode").unwrap();
    bytes[4..12].copy_from_slice(&huge);
    assert_rejected(&bytes);

    // The size of the trie, following an empty list of tallies.
    let mut bytes = vec![0; 12];
    bytes.extend_from_slice(&huge);
    assert_rejected(&bytes);
}

#[test]
fn rejects_malformed_values() {
    assert!(Option::<u8>::decode(&mut &[2, 0][..]).is_err());

    let mut not_utf8 = 1u64.to_le_bytes().to_vec();
    not_utf8.push(0xff);
    assert!(String::decode(&mut &not_utf8[..]).is_err());
}
