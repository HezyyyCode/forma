//! Immutable title pieces. Text and native objects stay in the rendered
//! frame, including the runs that carry a viewport adjustment.
mod runs;
use crate::{directory::Directory, text};
use bytes::Bytes;
use forma_render::{Anchor, ComponentSize, GlyphStream};
use pumpkin_nbt::{
    END_ID,
    serializer::{NbtWriteHelper, NbtWriteHelperJava},
};
use pumpkin_protocol::{ClientPacket, ser::WritingError};
use runs::Runs;
use rustc_hash::FxHasher;
use smallvec::SmallVec;
use std::{
    hash::{Hash, Hasher},
    io::Write,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};

const MAX_ENCODED: usize = 2 * 1024 * 1024;
const MAX_ENTRY: usize = 64 * 1024;

#[derive(Default)]
pub(super) struct Segments {
    pieces: Directory<Segment, 128>,
    titles: Directory<Composition, 128>,
    bytes: Arc<AtomicUsize>,
}

impl Segments {
    pub fn get(&self, stream: &Arc<GlyphStream>, anchor: Option<Anchor>) -> Arc<Segment> {
        let mut hash = FxHasher::default();
        Arc::as_ptr(stream).hash(&mut hash);
        anchor.map(|a| a as u8).hash(&mut hash);
        let id = hash.finish() as usize;
        if let Some(existing) = self.pieces.get(id, |s| s.matches(stream, anchor)) {
            return existing;
        }
        self.pieces.intern(
            id,
            Segment::new(stream, anchor, Arc::clone(&self.bytes)),
            |existing, new| existing.matches(&new.stream, new.anchor),
        )
    }

    // Match the exact ordered sequence, including the viewport adjustment
    // of each piece. Never key a packet by a player's identity or a hash alone.
    pub fn share(&self, title: Composition) -> Arc<Composition> {
        let mut hash = FxHasher::default();
        for segment in title.segments() {
            Arc::as_ptr(segment).hash(&mut hash);
        }
        self.titles
            .intern(hash.finish() as usize, title, Composition::same_segments)
    }
}

// Whole packets and reusable list elements draw from the same cache budget.
// A racing publication that loses its OnceLock slot returns its reservation.
struct Cached {
    data: Bytes,
    budget: Arc<AtomicUsize>,
}
impl Drop for Cached {
    fn drop(&mut self) {
        self.budget.fetch_sub(self.data.len(), Ordering::Relaxed);
    }
}

#[derive(Default)]
struct Encoding {
    seen: AtomicBool,
    cached: OnceLock<Cached>,
}

impl Encoding {
    fn get(&self) -> Option<&Bytes> {
        self.cached.get().map(|entry| &entry.data)
    }

    fn repeated(&self, budget: &AtomicUsize) -> bool {
        self.seen.swap(true, Ordering::Relaxed) && budget.load(Ordering::Relaxed) < MAX_ENCODED
    }

    fn retain(&self, data: &Bytes, budget: &Arc<AtomicUsize>) {
        let size = data.len();
        if size <= MAX_ENTRY
            && budget
                .try_update(Ordering::Relaxed, Ordering::Relaxed, |used| {
                    (used + size <= MAX_ENCODED).then_some(used + size)
                })
                .is_ok()
        {
            let _ = self.cached.set(Cached {
                data: data.clone(),
                budget: Arc::clone(budget),
            });
        }
    }
}

pub(super) struct Segment {
    anchor: Option<Anchor>,
    stream: Arc<GlyphStream>,
    pub glyphs: usize,
    size: ComponentSize,
    encoded: Encoding,
    bytes: Arc<AtomicUsize>,
}
impl Segment {
    fn matches(&self, stream: &Arc<GlyphStream>, anchor: Option<Anchor>) -> bool {
        self.anchor == anchor && Arc::ptr_eq(&self.stream, stream)
    }

    fn new(stream: &Arc<GlyphStream>, anchor: Option<Anchor>, bytes: Arc<AtomicUsize>) -> Self {
        let runs = Runs::new(&stream.runs, anchor);
        Self {
            anchor,
            glyphs: stream.glyphs + runs.offset_glyphs,
            size: runs.size(),
            stream: Arc::clone(stream),
            encoded: Encoding::default(),
            bytes,
        }
    }
    fn runs(&self) -> Runs<'_> {
        Runs::new(&self.stream.runs, self.anchor)
    }
    fn write(
        &self,
        out: &mut impl NbtWriteHelper,
        promote: bool,
    ) -> pumpkin_nbt::serializer::Result<()> {
        if let Some(bytes) = self.encoded.get() {
            return out.write_slice(bytes);
        }
        // Only differing compositions benefit from caching their common pieces.
        if promote
            && self.size.runs() >= 4
            && self.size.bytes() <= MAX_ENTRY
            && self.encoded.repeated(&self.bytes)
        {
            let mut buf = Vec::with_capacity(self.size.bytes());
            self.runs().write(&mut NbtWriteHelperJava::new(&mut buf))?;
            let bytes = Bytes::from(buf.into_boxed_slice());
            self.encoded.retain(&bytes, &self.bytes);
            return out.write_slice(&bytes);
        }
        self.runs().write(out)
    }
}

pub(crate) struct Composition {
    first: Arc<Segment>,
    extra: SmallVec<[Arc<Segment>; 2]>,
    packet: Encoding,
    pub(super) size: ComponentSize,
    pub(super) glyphs: usize,
}
impl Composition {
    pub(super) fn new(first: Arc<Segment>) -> Self {
        Self {
            size: first.size,
            glyphs: first.glyphs,
            first,
            extra: SmallVec::new(),
            packet: Encoding::default(),
        }
    }
    pub(super) fn reserve(&mut self, additional: usize) {
        self.extra.reserve_exact(additional);
    }
    pub(super) fn append(&mut self, next: Arc<Segment>) {
        self.packet = Encoding::default();
        self.size.append(next.size);
        self.glyphs += next.glyphs;
        self.extra.push(next);
    }
    fn segments(&self) -> impl Iterator<Item = &Arc<Segment>> {
        std::iter::once(&self.first).chain(&self.extra)
    }
    fn same_segments(&self, other: &Self) -> bool {
        self.extra.len() == other.extra.len()
            && self
                .segments()
                .zip(other.segments())
                .all(|(a, b)| Arc::ptr_eq(a, b))
    }

    pub(super) fn packet(&self) -> Result<Bytes, WritingError> {
        if let Some(bytes) = self.packet.get() {
            return Ok(bytes.clone());
        }
        // Pumpkin enqueues unframed packets in its canonical Java version.
        // Its connection writer performs any per-client transformations later.
        let mut data = Vec::with_capacity(self.size.bytes().min(MAX_ENTRY));
        super::draw::RawTitleNbtPacket::Composed(self)
            .write_packet(&pumpkin_data::packet::CURRENT_MC_VERSION, &mut data)?;
        if data.len() <= MAX_ENTRY && self.packet.repeated(&self.first.bytes) {
            let bytes = Bytes::from(data.into_boxed_slice());
            self.packet.retain(&bytes, &self.first.bytes);
            return Ok(bytes);
        }
        Ok(data.into())
    }
    pub(super) fn write(&self, writer: impl Write) -> Result<(), WritingError> {
        let promote = !self.extra.is_empty() && !self.packet.seen.load(Ordering::Relaxed);
        let mut out = NbtWriteHelperJava::new(writer);
        text::write_header(self.size.runs(), &mut out)
            .and_then(|()| {
                self.segments()
                    .try_for_each(|part| part.write(&mut out, promote))
            })
            .and_then(|()| out.write_u8(END_ID))
            .map_err(|err| WritingError::Message(err.to_string()))
    }
}
impl PartialEq for Composition {
    fn eq(&self, other: &Self) -> bool {
        if self.size.runs() != other.size.runs() {
            return false;
        }
        // Keep equal text split across different segment boundaries equivalent.
        // Skip the shared prefix before comparing a changing personal overlay.
        let common = self
            .segments()
            .zip(other.segments())
            .take_while(|(a, b)| Arc::ptr_eq(a, b))
            .count();
        self.segments()
            .skip(common)
            .flat_map(|s| s.runs().iter())
            .eq(other.segments().skip(common).flat_map(|s| s.runs().iter()))
    }
}

impl Eq for Composition {}

#[cfg(test)]
mod tests;
