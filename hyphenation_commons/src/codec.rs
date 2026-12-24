/*!
The binary format of hyphenation dictionaries.

The format is that of `bincode` 1.x in its default configuration, which was
formerly used to write dictionaries. All integers are little-endian:

- `u8`: a single byte;
- `usize`: a `u64`;
- [`Language`]: the index of the variant, as a `u32`;
- `Option`: a `0` byte, or a `1` byte followed by the value;
- strings, sequences, maps, and tries: the length as a `u64`, followed by the
  contents;
- structs and tuples: their fields, in order.

[`Language`]: ../enum.Language.html
*/

use std::collections::HashMap;
use std::convert::TryFrom;
use std::error;
use std::fmt;
use std::hash::Hash;
use std::io::{self, Read, Write};

use crate::dictionary;


/// The greatest number of items to allocate in advance. The length of a sequence
/// is not to be trusted until its items have been read.
const MAX_PREALLOCATION : usize = 1024;

/// Likewise, for the length of byte strings.
const MAX_PREALLOCATED_BYTES : usize = 64 * 1024;

/// Types which can be written to a dictionary.
pub trait Encode {
    fn encode<W>(&self, writer : &mut W) -> io::Result<()>
        where W : Write;
}

/// Types which can be read from a dictionary.
pub trait Decode: Sized {
    /// Read a value, consuming no more bytes than it occupies.
    fn decode<R>(reader : &mut R) -> Result<Self, Error>
        where R : Read;
}


/// Implement `Encode` and `Decode` for a struct, field by field. The order of the
/// fields is part of the format.
macro_rules! impl_codec {
    ($struct:ident { $($field:ident),* }) => {
        impl $crate::codec::Encode for $struct {
            fn encode<W>(&self, writer : &mut W) -> ::std::io::Result<()>
                where W : ::std::io::Write
            {
                $( self.$field.encode(writer)?; )*
                Ok(())
            }
        }

        impl $crate::codec::Decode for $struct {
            fn decode<R>(reader : &mut R) -> Result<Self, $crate::codec::Error>
                where R : ::std::io::Read
            {
                // Field initializers are evaluated in the order they are written.
                Ok($struct { $( $field : $crate::codec::Decode::decode(reader)? ),* })
            }
        }
    };
}


pub(crate) fn encode_bytes<W>(bytes : &[u8], writer : &mut W) -> io::Result<()>
    where W : Write
{
    bytes.len().encode(writer)?;
    writer.write_all(bytes)
}

pub(crate) fn decode_bytes<R>(reader : &mut R) -> Result<Vec<u8>, Error>
    where R : Read
{
    let len = usize::decode(reader)?;
    let mut bytes = Vec::with_capacity(len.min(MAX_PREALLOCATED_BYTES));
    let read = reader.by_ref().take(len as u64).read_to_end(&mut bytes)?;
    if read == len {
        Ok(bytes)
    } else {
        Err(Error::IO(io::ErrorKind::UnexpectedEof.into()))
    }
}


impl Encode for u8 {
    fn encode<W>(&self, writer : &mut W) -> io::Result<()>
        where W : Write
    {
        writer.write_all(&[*self])
    }
}

impl Decode for u8 {
    fn decode<R>(reader : &mut R) -> Result<Self, Error>
        where R : Read
    {
        let mut byte = [0];
        reader.read_exact(&mut byte)?;
        Ok(byte[0])
    }
}

impl Encode for u32 {
    fn encode<W>(&self, writer : &mut W) -> io::Result<()>
        where W : Write
    {
        writer.write_all(&self.to_le_bytes())
    }
}

impl Decode for u32 {
    fn decode<R>(reader : &mut R) -> Result<Self, Error>
        where R : Read
    {
        let mut bytes = [0; 4];
        reader.read_exact(&mut bytes)?;
        Ok(u32::from_le_bytes(bytes))
    }
}

impl Encode for usize {
    fn encode<W>(&self, writer : &mut W) -> io::Result<()>
        where W : Write
    {
        writer.write_all(&(*self as u64).to_le_bytes())
    }
}

impl Decode for usize {
    fn decode<R>(reader : &mut R) -> Result<Self, Error>
        where R : Read
    {
        let mut bytes = [0; 8];
        reader.read_exact(&mut bytes)?;
        usize::try_from(u64::from_le_bytes(bytes))
            .map_err(|_| Error::Invalid("integer too large for this platform"))
    }
}

impl Encode for String {
    fn encode<W>(&self, writer : &mut W) -> io::Result<()>
        where W : Write
    {
        encode_bytes(self.as_bytes(), writer)
    }
}

impl Decode for String {
    fn decode<R>(reader : &mut R) -> Result<Self, Error>
        where R : Read
    {
        String::from_utf8(decode_bytes(reader)?).map_err(|_| Error::Invalid("malformed UTF-8"))
    }
}

impl<T : Encode> Encode for Option<T> {
    fn encode<W>(&self, writer : &mut W) -> io::Result<()>
        where W : Write
    {
        match self {
            None => 0u8.encode(writer),
            Some(value) => {
                1u8.encode(writer)?;
                value.encode(writer)
            }
        }
    }
}

impl<T : Decode> Decode for Option<T> {
    fn decode<R>(reader : &mut R) -> Result<Self, Error>
        where R : Read
    {
        match u8::decode(reader)? {
            0 => Ok(None),
            1 => T::decode(reader).map(Some),
            _ => Err(Error::Invalid("unknown tag for an optional value")),
        }
    }
}

impl<A : Encode, B : Encode> Encode for (A, B) {
    fn encode<W>(&self, writer : &mut W) -> io::Result<()>
        where W : Write
    {
        self.0.encode(writer)?;
        self.1.encode(writer)
    }
}

impl<A : Decode, B : Decode> Decode for (A, B) {
    fn decode<R>(reader : &mut R) -> Result<Self, Error>
        where R : Read
    {
        Ok((A::decode(reader)?, B::decode(reader)?))
    }
}

impl<T : Encode> Encode for Vec<T> {
    fn encode<W>(&self, writer : &mut W) -> io::Result<()>
        where W : Write
    {
        self.len().encode(writer)?;
        self.iter().try_for_each(|item| item.encode(writer))
    }
}

impl<T : Decode> Decode for Vec<T> {
    fn decode<R>(reader : &mut R) -> Result<Self, Error>
        where R : Read
    {
        let len = usize::decode(reader)?;
        let mut items = Vec::with_capacity(len.min(MAX_PREALLOCATION));
        for _ in 0..len {
            items.push(T::decode(reader)?);
        }
        Ok(items)
    }
}

impl<K : Encode + Eq + Hash, V : Encode> Encode for HashMap<K, V> {
    fn encode<W>(&self, writer : &mut W) -> io::Result<()>
        where W : Write
    {
        self.len().encode(writer)?;
        self.iter().try_for_each(|(key, value)| {
                       key.encode(writer)?;
                       value.encode(writer)
                   })
    }
}

impl<K : Decode + Eq + Hash, V : Decode> Decode for HashMap<K, V> {
    fn decode<R>(reader : &mut R) -> Result<Self, Error>
        where R : Read
    {
        let len = usize::decode(reader)?;
        let mut map = HashMap::with_capacity(len.min(MAX_PREALLOCATION));
        for _ in 0..len {
            map.insert(K::decode(reader)?, V::decode(reader)?);
        }
        Ok(map)
    }
}


/// Failure modes of dictionary decoding.
#[derive(Debug)]
pub enum Error {
    /// The dictionary could not be read, or ended prematurely.
    IO(io::Error),
    /// The data does not represent a dictionary.
    Invalid(&'static str),
    /// The dictionary's internal trie is malformed.
    Trie(dictionary::Error),
}

impl error::Error for Error {
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        match self {
            Error::IO(e) => Some(e),
            Error::Invalid(_) => None,
            Error::Trie(e) => Some(e),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f : &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::IO(e) => write!(f, "the dictionary could not be read: {}", e),
            Error::Invalid(reason) => write!(f, "invalid dictionary: {}", reason),
            Error::Trie(e) => write!(f, "invalid dictionary trie: {}", e.0),
        }
    }
}

impl From<io::Error> for Error {
    fn from(err : io::Error) -> Error { Error::IO(err) }
}

impl From<dictionary::Error> for Error {
    fn from(err : dictionary::Error) -> Error { Error::Trie(err) }
}
