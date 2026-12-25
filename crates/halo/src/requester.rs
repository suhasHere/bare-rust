//! The UI side of request/response: Request IDs, the outstanding requests,
//! and matching responses to them (§3.8).

use core::num::NonZeroU16;

use crate::MAX_OUTSTANDING;
use crate::frame::Header;
use crate::types::{RequestId, Type};

/// Why a response did not match an outstanding request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatchError {
    /// No request with this ID is outstanding: a late response to a request
    /// that timed out, or a corrupt one.
    UnknownId(RequestId),
    /// The ID matches, but the Type is neither the request's response nor
    /// `Error`. The request stays outstanding.
    WrongType {
        /// The outstanding request's Type.
        request: Type,
        /// The response's Type.
        response: Type,
    },
}

/// A request that got no response in time. It is no longer outstanding; the
/// caller may send it again, which takes a new Request ID.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Timeout {
    /// The lost request's ID.
    pub id: RequestId,
    /// The lost request's Type.
    pub ty: Type,
}

/// 8 bytes. Type 0 is never sent (§4.7), so `ty` is non-zero and
/// `Option<Slot>` needs no extra tag.
#[derive(Clone, Copy)]
struct Slot {
    id: RequestId,
    ty: NonZeroU16,
    sent: u32,
}

impl Slot {
    const fn ty(&self) -> Type {
        Type(self.ty.get())
    }
}

/// Tracks up to 8 outstanding requests (§3.8).
///
/// Times are `u32` in units the caller chooses, such as milliseconds, and may
/// wrap. Lost requests are reported by [`expired`](Requester::expired) and
/// are never resent automatically.
pub struct Requester {
    slots: [Option<Slot>; MAX_OUTSTANDING],
    next: u16,
}

const _: () = assert!(size_of::<Requester>() <= 96);
const _: () = assert!(size_of::<Option<Slot>>() == 8);

impl Requester {
    /// No requests outstanding.
    pub const fn new() -> Self {
        Requester {
            slots: [None; MAX_OUTSTANDING],
            next: 0,
        }
    }

    /// Records a new request of Type `ty` sent at `now` and returns its
    /// Request ID, or `None` if 8 are already outstanding or `ty` is the
    /// reserved Type 0.
    ///
    /// IDs count up and wrap from 0xFFFF to 0, skipping any still in use.
    pub fn start(&mut self, ty: Type, now: u32) -> Option<RequestId> {
        let ty = NonZeroU16::new(ty.0)?;
        let free = self.slots.iter().position(Option::is_none)?;
        let id = loop {
            let id = RequestId(self.next);
            self.next = self.next.wrapping_add(1);
            if self.find(id).is_none() {
                break id;
            }
        };
        if let Some(slot) = self.slots.get_mut(free) {
            *slot = Some(Slot { id, ty, sent: now });
        }
        Some(id)
    }

    /// Matches a response by its Request ID, frees the request, and returns
    /// the request's Type. The response must be the request's own response
    /// Type or `Error`.
    pub fn finish(&mut self, response: &Header) -> Result<Type, MatchError> {
        let i = self
            .find(response.id)
            .ok_or(MatchError::UnknownId(response.id))?;
        let slot = self
            .slots
            .get_mut(i)
            .ok_or(MatchError::UnknownId(response.id))?;
        let Some(request) = *slot else {
            return Err(MatchError::UnknownId(response.id));
        };
        if response.ty != request.ty().response() && response.ty != Type::ERROR {
            return Err(MatchError::WrongType {
                request: request.ty(),
                response: response.ty,
            });
        }
        *slot = None;
        Ok(request.ty())
    }

    /// Frees and returns one request sent more than `timeout` before `now`.
    /// Call it until it returns `None`.
    pub fn expired(&mut self, now: u32, timeout: u32) -> Option<Timeout> {
        self.slots.iter_mut().find_map(|slot| {
            let s = (*slot)?;
            if now.wrapping_sub(s.sent) <= timeout {
                return None;
            }
            *slot = None;
            Some(Timeout {
                id: s.id,
                ty: s.ty(),
            })
        })
    }

    /// Forgets a request that was started but could not be sent, so its slot
    /// and ID are free again.
    pub fn cancel(&mut self, id: RequestId) {
        if let Some(slot) = self.find(id).and_then(|i| self.slots.get_mut(i)) {
            *slot = None;
        }
    }

    /// True if a request of Type `ty` is outstanding.
    pub fn is_pending(&self, ty: Type) -> bool {
        self.slots.iter().flatten().any(|s| s.ty() == ty)
    }

    /// The number of outstanding requests.
    pub fn outstanding(&self) -> usize {
        self.slots.iter().flatten().count()
    }

    fn find(&self, id: RequestId) -> Option<usize> {
        self.slots
            .iter()
            .position(|s| s.is_some_and(|s| s.id == id))
    }
}

impl Default for Requester {
    fn default() -> Self {
        Requester::new()
    }
}
