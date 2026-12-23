//! Dictionaries written by `bincode` 1.x must remain readable.

extern crate hyphenation;

use hyphenation::{extended::Extended, Load, Standard};
use std::fs;

#[test]
fn reads_every_bincode_dictionary() {
    let mut loaded = 0;

    for entry in fs::read_dir("dictionaries").unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap().to_owned();
        let bytes = fs::read(&path).unwrap();
        let mut unread = &bytes[..];

        if name.ends_with(".standard.bincode") {
            Standard::any_from_reader(&mut unread).expect(&name);
        } else if name.ends_with(".extended.bincode") {
            Extended::any_from_reader(&mut unread).expect(&name);
        } else {
            panic!("unexpected file in dictionaries: {}", name);
        }

        assert!(unread.is_empty(), "{}: {} bytes left unread", name, unread.len());
        loaded += 1;
    }

    assert_eq!(loaded, 82);
}
