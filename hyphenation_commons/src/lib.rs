/*
Hyphenation internals
*/

#[macro_use] pub mod codec;
pub mod dictionary;
mod language;
pub mod parse;

pub use language::*;
