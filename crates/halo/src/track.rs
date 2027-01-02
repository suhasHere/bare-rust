//! The Track Namespace and the Full Track Name: a MoQ namespace, and a
//! namespace with a track name (§4.1).

use core::fmt;

use crate::wire::{DecodeError, EncodeError, Reader, Writer, bytes_len};
use crate::{MAX_FULL_TRACK_NAME, MAX_NAMESPACE_FIELDS};

/// A MoQ track namespace: one to 32 fields, each raw bytes (§4.1). On its
/// own it is the prefix of a namespace subscription (§4.3.11).
///
/// A decoded namespace is a view over the frame; nothing is copied. One to
/// send is built with [`TrackNamespace::new`] from borrowed fields, which are
/// copied once, when the frame is encoded.
#[derive(Clone, Copy)]
pub struct TrackNamespace<'a>(Fields<'a>);

/// Where the namespace fields are. Both forms hold 1 to 32 fields.
#[derive(Clone, Copy)]
enum Fields<'a> {
    /// `count` fields, already encoded as `Bytes`, checked when decoded.
    Wire { count: u8, encoded: &'a [u8] },
    /// The fields of a namespace being built.
    Parts(&'a [&'a [u8]]),
}

impl<'a> TrackNamespace<'a> {
    /// A namespace from its fields. Fails unless there are 1 to 32.
    ///
    /// ```
    /// use halo::{FullTrackName, TrackNamespace};
    /// let room = TrackNamespace::new(&[b"chat", b"room1"]).unwrap();
    /// let alice = FullTrackName::new(&[b"chat", b"room1", b"alice"], b"msg").unwrap();
    /// assert!(room.is_prefix_of(&alice));
    /// ```
    pub fn new(fields: &'a [&'a [u8]]) -> Result<Self, EncodeError> {
        if fields.is_empty() || fields.len() > MAX_NAMESPACE_FIELDS {
            return Err(EncodeError::BadTrackName);
        }
        Ok(TrackNamespace(Fields::Parts(fields)))
    }

    /// Reads a namespace, checking the field count and every length once, so
    /// the accessors cannot fail later.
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
        Ok(TrackNamespace(Fields::Wire { count, encoded }))
    }

    /// The fields, in order.
    pub fn fields(&self) -> Namespace<'a> {
        match self.0 {
            Fields::Wire { count, encoded } => Namespace(Iter::Wire {
                left: count,
                r: Reader::new(encoded),
            }),
            Fields::Parts(parts) => Namespace(Iter::Parts(parts.iter())),
        }
    }

    /// The number of fields, 1 to 32.
    pub fn field_count(&self) -> usize {
        match self.0 {
            Fields::Wire { count, .. } => usize::from(count),
            Fields::Parts(parts) => parts.len(),
        }
    }

    /// True if `name` is under this namespace: its namespace starts with
    /// these fields, compared whole (§4.1).
    pub fn is_prefix_of(&self, name: &FullTrackName<'_>) -> bool {
        let mut theirs = name.namespace();
        self.fields().all(|field| theirs.next() == Some(field))
    }

    /// The encoded size, including the count and length prefixes.
    pub fn encoded_len(&self) -> usize {
        1 + match self.0 {
            Fields::Wire { encoded, .. } => encoded.len(),
            Fields::Parts(parts) => parts.iter().map(|f| bytes_len(f)).sum(),
        }
    }

    pub(crate) fn encode(&self, w: &mut Writer<'_>) -> Result<(), EncodeError> {
        match self.0 {
            Fields::Wire { count, encoded } => {
                w.u8(count)?;
                w.put(encoded)
            }
            Fields::Parts(parts) => {
                // `new` allows at most 32 fields
                w.u8(u8::try_from(parts.len()).map_err(|_| EncodeError::BadTrackName)?)?;
                for field in parts {
                    w.bytes(field)?;
                }
                Ok(())
            }
        }
    }
}

/// Two namespaces are equal when their fields are, whichever way each was
/// made.
impl PartialEq for TrackNamespace<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.fields().eq(other.fields())
    }
}

impl Eq for TrackNamespace<'_> {}

impl fmt::Debug for TrackNamespace<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.fields(), f)
    }
}

/// A MoQ full track name: a [`TrackNamespace`] and a track name, raw bytes
/// (§4.1). At most [`MAX_FULL_TRACK_NAME`] bytes encoded.
///
/// A decoded name is a view over the frame; nothing is copied. A name to send
/// is built with [`FullTrackName::new`] from borrowed parts, which are copied
/// once, when the frame is encoded.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct FullTrackName<'a> {
    namespace: TrackNamespace<'a>,
    name: &'a [u8],
}

impl<'a> FullTrackName<'a> {
    /// A name from its namespace fields and track name. Fails unless there
    /// are 1 to 32 fields and the name fits in 1018 bytes encoded.
    ///
    /// ```
    /// use halo::FullTrackName;
    /// let name = FullTrackName::new(&[b".local", b"tone"], b"rate=8000").unwrap();
    /// assert!(name.is_local());
    /// ```
    pub fn new(namespace: &'a [&'a [u8]], name: &'a [u8]) -> Result<Self, EncodeError> {
        let full = FullTrackName {
            namespace: TrackNamespace::new(namespace)?,
            name,
        };
        if full.encoded_len() > MAX_FULL_TRACK_NAME {
            return Err(EncodeError::TooLong);
        }
        Ok(full)
    }

    /// Reads a name, checking the field count and every length once, so the
    /// accessors cannot fail later.
    pub(crate) fn decode(r: &mut Reader<'a>) -> Result<Self, DecodeError> {
        let full = FullTrackName {
            namespace: TrackNamespace::decode(r)?,
            name: r.bytes()?,
        };
        if full.encoded_len() > MAX_FULL_TRACK_NAME {
            return Err(DecodeError::BadTrackName);
        }
        Ok(full)
    }

    /// The namespace fields, in order.
    pub fn namespace(&self) -> Namespace<'a> {
        self.namespace.fields()
    }

    /// The namespace, for example to compare with a prefix.
    pub const fn track_namespace(&self) -> TrackNamespace<'a> {
        self.namespace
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
        self.namespace.encoded_len() + bytes_len(self.name)
    }

    pub(crate) fn encode(&self, w: &mut Writer<'_>) -> Result<(), EncodeError> {
        self.namespace.encode(w)?;
        w.bytes(self.name)
    }
}

impl fmt::Debug for FullTrackName<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FullTrackName")
            .field("namespace", &self.namespace())
            .field("name", &Text(self.name))
            .finish()
    }
}

/// The fields of a [`TrackNamespace`], front to back.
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
                // every field was checked by `TrackNamespace::decode`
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
