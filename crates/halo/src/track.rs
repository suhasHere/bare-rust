//! The Full Track Name: a MoQ namespace and track name (§4.1).

use core::fmt;

use crate::MAX_NAMESPACE_FIELDS;
use crate::wire::{DecodeError, EncodeError, Reader, Writer, bytes_len};

/// A MoQ full track name: one to 32 namespace fields and a track name, each
/// raw bytes (§4.1).
///
/// A decoded name is a view over the frame; nothing is copied. A name to send
/// is built with [`FullTrackName::new`] from borrowed parts, which are copied
/// once, when the frame is encoded.
#[derive(Clone, Copy)]
pub struct FullTrackName<'a> {
    fields: Fields<'a>,
    name: &'a [u8],
}

/// Where the namespace fields are. Both forms hold 1 to 32 fields.
#[derive(Clone, Copy)]
enum Fields<'a> {
    /// `count` fields, already encoded as `Bytes`, checked when decoded.
    Wire { count: u8, encoded: &'a [u8] },
    /// The fields of a name being built.
    Parts(&'a [&'a [u8]]),
}

impl<'a> FullTrackName<'a> {
    /// A name from its namespace fields and track name. Fails unless there
    /// are 1 to 32 fields.
    ///
    /// ```
    /// use halo::FullTrackName;
    /// let name = FullTrackName::new(&[b".local", b"tone"], b"rate=8000").unwrap();
    /// assert!(name.is_local());
    /// ```
    pub fn new(namespace: &'a [&'a [u8]], name: &'a [u8]) -> Result<Self, EncodeError> {
        if namespace.is_empty() || namespace.len() > MAX_NAMESPACE_FIELDS {
            return Err(EncodeError::BadTrackName);
        }
        Ok(FullTrackName {
            fields: Fields::Parts(namespace),
            name,
        })
    }

    /// Reads a name, checking the field count and every length once, so the
    /// accessors cannot fail later.
    pub(crate) fn decode(r: &mut Reader<'a>) -> Result<Self, DecodeError> {
        let count = r.u8()?;
        if count == 0 || usize::from(count) > MAX_NAMESPACE_FIELDS {
            return Err(DecodeError::BadTrackName);
        }
        let mut start = *r;
        let mut encoded_len = 0;
        for _ in 0..count {
            encoded_len += bytes_len(r.bytes()?);
        }
        let encoded = start.take(encoded_len)?;
        let name = r.bytes()?;
        Ok(FullTrackName {
            fields: Fields::Wire { count, encoded },
            name,
        })
    }

    /// The namespace fields, in order.
    pub fn namespace(&self) -> Namespace<'a> {
        match self.fields {
            Fields::Wire { count, encoded } => Namespace(Iter::Wire {
                left: count,
                r: Reader::new(encoded),
            }),
            Fields::Parts(parts) => Namespace(Iter::Parts(parts.iter())),
        }
    }

    /// The track name.
    pub const fn name(&self) -> &'a [u8] {
        self.name
    }

    /// True for a local track, served by the Net chip itself: the first
    /// namespace field is `.local` (§6).
    pub fn is_local(&self) -> bool {
        self.namespace().next() == Some(b".local")
    }

    /// The encoded size, including the count and length prefixes.
    pub fn encoded_len(&self) -> usize {
        let fields = match self.fields {
            Fields::Wire { encoded, .. } => encoded.len(),
            Fields::Parts(parts) => parts.iter().map(|f| bytes_len(f)).sum(),
        };
        1 + fields + bytes_len(self.name)
    }

    pub(crate) fn encode(&self, w: &mut Writer<'_>) -> Result<(), EncodeError> {
        match self.fields {
            Fields::Wire { count, encoded } => {
                w.u8(count)?;
                w.put(encoded)?;
            }
            Fields::Parts(parts) => {
                // `new` allows at most 32 fields
                w.u8(u8::try_from(parts.len()).map_err(|_| EncodeError::BadTrackName)?)?;
                for field in parts {
                    w.bytes(field)?;
                }
            }
        }
        w.bytes(self.name)
    }
}

/// Two names are equal when their fields and track name are, whichever way
/// each was made.
impl PartialEq for FullTrackName<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name && self.namespace().eq(other.namespace())
    }
}

impl Eq for FullTrackName<'_> {}

impl fmt::Debug for FullTrackName<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FullTrackName")
            .field("namespace", &self.namespace())
            .field("name", &Text(self.name))
            .finish()
    }
}

/// The namespace fields of a [`FullTrackName`], front to back.
#[derive(Clone)]
pub struct Namespace<'a>(Iter<'a>);

#[derive(Clone)]
enum Iter<'a> {
    Wire { left: u8, r: Reader<'a> },
    Parts(core::slice::Iter<'a, &'a [u8]>),
}

impl<'a> Iterator for Namespace<'a> {
    type Item = &'a [u8];

    fn next(&mut self) -> Option<&'a [u8]> {
        match &mut self.0 {
            Iter::Wire { left, r } => {
                *left = left.checked_sub(1)?;
                // every field was checked by `FullTrackName::decode`
                r.bytes().ok()
            }
            Iter::Parts(parts) => parts.next().copied(),
        }
    }
}

impl fmt::Debug for Namespace<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.clone().map(Text)).finish()
    }
}

/// Shows bytes as text when they are UTF-8, else as a byte list.
struct Text<'a>(&'a [u8]);

impl fmt::Debug for Text<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match core::str::from_utf8(self.0) {
            Ok(s) => fmt::Debug::fmt(s, f),
            Err(_) => fmt::Debug::fmt(self.0, f),
        }
    }
}
