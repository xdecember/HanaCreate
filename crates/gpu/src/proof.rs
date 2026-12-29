//! Whether the GPU did a readback's work at all.
//!
//! A driver can refuse work it was sent and say nothing of it that wgpu passes on: Apple's refuses
//! what an app sends from the background, and gives up work that ran too long, while the
//! submission counts as done and the device as well. The buffer read back then holds what it held
//! before (nothing, or another layer's pixels), and a save would write that over the layer's file.
//! So each readback has a mark of its own copied in behind its pixels, by the same commands: found
//! there, the commands ran; not found, the readback fails.

use crate::Gpu;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};

/// How many words the marks are made of (two to a mark, so a buffer meets a mark again only after
/// 16 million readbacks).
const WORDS: u32 = 1 << 12;

/// How many bytes a mark takes behind what is read back.
pub(crate) const MARK_BYTES: u64 = 8;

/// A device's marks: the words, on the GPU once first asked for, and how many marks were given.
#[derive(Default)]
pub(crate) struct Marks {
    words: OnceLock<wgpu::Buffer>,
    given: AtomicU32,
}

/// The mark one readback should find at byte `at` of its buffer.
#[derive(Clone, Copy, Debug)]
pub struct Mark {
    at: u64,
    words: [u32; 2],
}

/// Word `i` of the marks: each another, none 0 (what a buffer never written holds).
fn word(i: u32) -> u32 {
    (i + 1).wrapping_mul(0x9E37_79B1)
}

impl Mark {
    /// Where the mark ends: how much of the buffer is to be mapped.
    pub(crate) fn end(self) -> u64 {
        self.at + MARK_BYTES
    }

    /// Whether `bytes`, the buffer from its start, hold the mark.
    pub(crate) fn found(self, bytes: &[u8]) -> bool {
        let at = usize::try_from(self.at).unwrap_or(usize::MAX);
        let [a, b] = self.words.map(u32::to_le_bytes);
        bytes.get(at..).and_then(|rest| rest.get(..MARK_BYTES as usize)).is_some_and(|m| m == [a, b].concat())
    }
}

impl Gpu {
    /// Has `encoder` copy a mark into `buffer` at byte `at`, behind what is read back through it. None
    /// where the buffer has no room for one (its pixels alone as big as the device allows a buffer).
    pub(crate) fn mark(&self, encoder: &mut wgpu::CommandEncoder, buffer: &wgpu::Buffer, at: u64) -> Option<Mark> {
        if buffer.size() < at + MARK_BYTES {
            return None;
        }
        // (written as it is made, by the CPU: no work of the GPU's own that could be refused)
        let words = self.marks.words.get_or_init(|| {
            let made = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("readback marks"),
                size: u64::from(WORDS) * 4,
                usage: wgpu::BufferUsages::MAP_WRITE | wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: true,
            });
            let bytes: Vec<u8> = (0..WORDS).flat_map(|i| word(i).to_le_bytes()).collect();
            match made.slice(..).get_mapped_range_mut() {
                Ok(mut to) => to.slice(..).copy_from_slice(&bytes),
                Err(e) => log::error!("the readbacks' marks: {e}"),
            }
            made.unmap();
            made
        });
        let n = self.marks.given.fetch_add(1, Ordering::Relaxed);
        let picked = [n % WORDS, (n / WORDS) % WORDS];
        for (to, i) in (0u64..).zip(picked) {
            encoder.copy_buffer_to_buffer(words, u64::from(i) * 4, buffer, at + to * 4, 4);
        }
        Some(Mark { at, words: picked.map(word) })
    }

    /// `size` bytes of a readback with room for its mark, where the device allows a buffer that big.
    pub(crate) fn marked_size(&self, size: u64) -> u64 {
        let marked = size.saturating_add(MARK_BYTES);
        if marked <= self.device.limits().max_buffer_size { marked } else { size }
    }

    /// Sends a readback's commands, or leaves them undone as a test asks (see [`Gpu::refuse_work`]).
    pub(crate) fn submit_readback(&self, encoder: wgpu::CommandEncoder) {
        let buffers = [encoder.finish()];
        if self.refuses_work.load(Ordering::Relaxed) {
            drop(buffers);
            self.queue.submit([]);
        } else {
            self.queue.submit(buffers);
        }
    }

    /// Whether the GPU does the work it is sent, found by sending it some and waiting for it: to be
    /// asked before work whose loss would lose someone's (a save lays what strokes have left).
    pub fn takes_work(&self) -> Result<(), crate::GpuError> {
        let buffer = self.readback_buffer(4);
        let mut encoder =
            self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("does it work") });
        let mark = self.mark(&mut encoder, &buffer, 0);
        self.submit_readback(encoder);
        crate::canvas::Readback::started(self, buffer, 0, 4, 4, mark).pixels().map(|_| ())
    }

    /// Refuses the readback work sent from now on (`on`), as Apple's driver does an app's in the
    /// background: it counts as done, nothing done and nothing said. For tests on other GPUs.
    #[doc(hidden)]
    pub fn refuse_work(&self, on: bool) {
        self.refuses_work.store(on, Ordering::Relaxed);
    }
}
