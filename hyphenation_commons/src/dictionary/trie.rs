use fst::raw;
use fst::Map;
use serde::de::{self, Deserialize, Deserializer, Visitor};
use serde::ser::{Serialize, Serializer};
use wincode::config::ConfigCore;
use wincode::io::{Reader, Writer};
use wincode::{ReadError, ReadResult, SchemaRead, SchemaWrite, WriteResult};

use std::convert::From;
use std::error;
use std::fmt;
use std::mem::MaybeUninit;
use std::slice;


#[derive(Clone, Debug, Default)]
pub struct Trie(Map<Vec<u8>>);

impl Trie {
    pub fn as_bytes(&self) -> &[u8] { self.0.as_fst().as_bytes() }

    pub fn from_bytes(bs : Vec<u8>) -> Result<Self, Error> {
        let map = Map::new(bs)?;
        Ok(Trie(map))
    }

    pub fn from_iter<I>(iter : I) -> Result<Self, Error>
        where I : Iterator<Item = (String, u64)>
    {
        let m = fst::Map::from_iter(iter)?;
        Ok(Trie(m))
    }

    pub fn get_prefixes<'f, 'q>(&'f self, query : &'q [u8]) -> PrefixMatches<'f, 'q> {
        let fst = self.0.as_fst();
        PrefixMatches { fst,
                        node : fst.root(),
                        output : raw::Output::zero(),
                        query : query.iter() }
    }
}

#[derive(Clone)]
pub struct PrefixMatches<'f, 'q> {
    fst :    &'f raw::Fst<Vec<u8>>,
    node :   raw::Node<'f>,
    output : raw::Output,
    query :  slice::Iter<'q, u8>,
}

impl<'f, 'q> Iterator for PrefixMatches<'f, 'q> {
    type Item = u64;

    fn next(&mut self) -> Option<u64> {
        let prefix = &mut self.query;
        for &b in prefix {
            match self.node.find_input(b) {
                None => return None,
                Some(i) => {
                    let t = self.node.transition(i);
                    self.output = self.output.cat(t.out);
                    self.node = self.fst.node(t.addr);
                    if self.node.is_final() {
                        let final_output = self.output.cat(self.node.final_output());
                        return Some(final_output.value());
                    }
                }
            }
        }

        None
    }
}


impl AsRef<fst::Map<Vec<u8>>> for Trie {
    fn as_ref(&self) -> &fst::Map<Vec<u8>> { &self.0 }
}

impl AsMut<fst::Map<Vec<u8>>> for Trie {
    fn as_mut(&mut self) -> &mut fst::Map<Vec<u8>> { &mut self.0 }
}

impl From<fst::Map<Vec<u8>>> for Trie {
    fn from(m : fst::Map<Vec<u8>>) -> Self { Trie(m) }
}


/*
Serialization
*/

#[derive(Copy, Clone, Debug)]
struct FstVisitor;

const NOM_DE_SER : &str = "Trie";

impl<'de> Visitor<'de> for FstVisitor {
    type Value = Trie;

    fn expecting(&self, f : &mut fmt::Formatter) -> fmt::Result {
        f.write_str("the internal trie of a hyphenation dictionary")
    }

    fn visit_bytes<E>(self, bs : &[u8]) -> Result<Self::Value, E>
        where E : de::Error
    {
        Trie::from_bytes(bs.to_vec()).map_err(E::custom)
    }

    fn visit_byte_buf<E>(self, bs : Vec<u8>) -> Result<Self::Value, E>
        where E : de::Error
    {
        Trie::from_bytes(bs).map_err(E::custom)
    }

    fn visit_newtype_struct<D>(self, de : D) -> Result<Self::Value, D::Error>
        where D : Deserializer<'de>
    {
        de.deserialize_bytes(FstVisitor)
    }
}

impl Serialize for Trie {
    fn serialize<S>(&self, ser : S) -> Result<S::Ok, S::Error>
        where S : Serializer
    {
        ser.serialize_newtype_struct(NOM_DE_SER, self.as_bytes())
    }
}

impl<'de> Deserialize<'de> for Trie {
    fn deserialize<D>(de : D) -> Result<Self, D::Error>
        where D : Deserializer<'de>
    {
        de.deserialize_newtype_struct(NOM_DE_SER, FstVisitor)
    }
}


/// `wincode` schema of a [`Trie`]: the length-prefixed bytes of its underlying
/// FST, which is also its `serde` representation.
pub struct TrieAsBytes;

// SAFETY: `size_of` and `write` both delegate to the `[u8]` schema, so the
// announced size is the written size.
unsafe impl<C> SchemaWrite<C> for TrieAsBytes
    where C : ConfigCore,
          [u8] : SchemaWrite<C, Src = [u8]>
{
    type Src = Trie;

    fn size_of(src : &Trie) -> WriteResult<usize> {
        <[u8] as SchemaWrite<C>>::size_of(src.as_bytes())
    }

    fn write(writer : impl Writer, src : &Trie) -> WriteResult<()> {
        <[u8] as SchemaWrite<C>>::write(writer, src.as_bytes())
    }
}

// SAFETY: `read` initializes `dst` whenever it returns `Ok`.
unsafe impl<'de, C> SchemaRead<'de, C> for TrieAsBytes
    where C : ConfigCore,
          Vec<u8> : SchemaRead<'de, C, Dst = Vec<u8>>
{
    type Dst = Trie;

    fn read(reader : impl Reader<'de>, dst : &mut MaybeUninit<Trie>) -> ReadResult<()> {
        let bytes = <Vec<u8> as SchemaRead<'de, C>>::get(reader)?;
        let trie = Trie::from_bytes(bytes)
            .map_err(|_| ReadError::InvalidValue("invalid hyphenation trie"))?;
        dst.write(trie);
        Ok(())
    }
}


#[derive(Debug)]
pub struct Error(pub fst::Error);

impl fmt::Display for Error {
    fn fmt(&self, f : &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = format!("The dictionary's internal trie could not be built:\n{}",
                              &self.0);

        f.write_str(&message)
    }
}

impl error::Error for Error {
    fn source(&self) -> Option<&(dyn error::Error + 'static)> { Some(&self.0) }
}

impl From<fst::Error> for Error {
    fn from(err : fst::Error) -> Self { Error(err) }
}
