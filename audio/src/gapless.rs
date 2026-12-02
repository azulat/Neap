//! Sample-accurate gapless playback source and lock-free clock tracking.
//!
//! Wraps the active [`SymphoniaSource`] and an optional hot-swappable prepared next track
//! so Rodio/CPAL pulls consecutive tracks without silence, clicks, or `Sink` gaps,
//! while retiring finished decoders onto a background Tokio task to avoid deallocations
//! on the real-time audio thread.

use crate::SymphoniaSource;
use rodio::source::SeekError;
use rodio::Source;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::mpsc;

const GEN_MASK: u64 = 0xF_FFFF;
const SAMPLE_MASK: u64 = (1u64 << 44) - 1;
const CLOCK_BATCH_MASK: u64 = 1023;

/// Prepared decoder ready for instant gapless or manual promotion.
pub struct PreparedTrack {
    pub track_id: u64,
    pub generation: u64,
    pub source: SymphoniaSource,
    pub is_promoted: Option<Arc<AtomicBool>>,
    pub promote_notify: Option<Arc<tokio::sync::Notify>>,
}

impl PreparedTrack {
    /// Create a prepared track without preload promotion hooks.
    pub fn new(track_id: u64, generation: u64, source: SymphoniaSource) -> Self {
        Self {
            track_id,
            generation,
            source,
            is_promoted: None,
            promote_notify: None,
        }
    }

    /// Mark a preloaded track as promoted to active playback and wake its download loop.
    pub fn mark_promoted(&self) {
        if let Some(ref flag) = self.is_promoted {
            flag.store(true, Ordering::Release);
        }
        if let Some(ref notify) = self.promote_notify {
            notify.notify_one();
        }
    }
}

/// Internal event emitted from the real-time audio thread on track boundary transitions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GaplessInternalEvent {
    Transitioned {
        from_generation: u64,
        to_generation: u64,
        track_id: u64,
    },
}

/// Lock-free packed atomic clock for tracking per-track sample progress across gapless boundaries.
#[derive(Debug, Default)]
pub struct GaplessClock {
    packed_progress: AtomicU64,
    packed_format: AtomicU64,
}

impl GaplessClock {
    pub fn new() -> Self {
        Self::default()
    }

    #[inline]
    pub fn set_active(&self, generation: u64, channels: u16, sample_rate: u32) {
        let gen_tag = (generation & GEN_MASK) << 44;
        let fmt_val =
            gen_tag | (((channels as u64) & 0xFFF) << 32) | ((sample_rate as u64) & 0xFFFF_FFFF);
        self.packed_format.store(fmt_val, Ordering::Release);
        self.packed_progress.store(gen_tag, Ordering::Release);
    }

    #[inline]
    pub fn record_samples(&self, generation: u64, samples: u64) {
        let val = ((generation & GEN_MASK) << 44) | (samples & SAMPLE_MASK);
        self.packed_progress.store(val, Ordering::Relaxed);
    }

    /// Compute elapsed playback duration for `expected_generation` if it is currently active.
    pub fn position_for_generation(&self, expected_generation: u64) -> Option<Duration> {
        let fmt = self.packed_format.load(Ordering::Acquire);
        let prog = self.packed_progress.load(Ordering::Acquire);
        let expected_tag = expected_generation & GEN_MASK;
        if (fmt >> 44) != expected_tag || (prog >> 44) != expected_tag {
            return None;
        }
        let channels = (fmt >> 32) & 0xFFF;
        let sample_rate = fmt & 0xFFFF_FFFF;
        let samples = prog & SAMPLE_MASK;
        let samples_per_sec = channels.saturating_mul(sample_rate);
        if samples_per_sec == 0 {
            return Some(Duration::ZERO);
        }
        let secs = samples / samples_per_sec;
        let rem_samples = samples % samples_per_sec;
        let nanos = (rem_samples as u128 * 1_000_000_000) / samples_per_sec as u128;
        Some(Duration::new(secs, nanos as u32))
    }
}

/// Rodio `Source` that transitions seamlessly from the current [`SymphoniaSource`]
/// into a prepared next [`PreparedTrack`] at the exact sample boundary.
pub struct GaplessSource {
    current: PreparedTrack,
    local_samples: u64,
    next_slot: Arc<Mutex<Option<PreparedTrack>>>,
    clock: Arc<GaplessClock>,
    retire_tx: mpsc::UnboundedSender<SymphoniaSource>,
    event_tx: mpsc::UnboundedSender<GaplessInternalEvent>,
}

impl GaplessSource {
    pub fn new(
        current: PreparedTrack,
        next_slot: Arc<Mutex<Option<PreparedTrack>>>,
        clock: Arc<GaplessClock>,
        retire_tx: mpsc::UnboundedSender<SymphoniaSource>,
        event_tx: mpsc::UnboundedSender<GaplessInternalEvent>,
    ) -> Self {
        clock.set_active(
            current.generation,
            current.source.channels(),
            current.source.sample_rate(),
        );
        Self {
            current,
            local_samples: 0,
            next_slot,
            clock,
            retire_tx,
            event_tx,
        }
    }

    #[inline]
    fn try_advance_to_next(&mut self) -> bool {
        let Ok(mut slot) = self.next_slot.try_lock() else {
            return false;
        };
        let Some(next) = slot.take() else {
            return false;
        };
        drop(slot);
        next.mark_promoted();

        let from_generation = self.current.generation;
        let to_generation = next.generation;
        let track_id = next.track_id;

        self.clock.set_active(
            to_generation,
            next.source.channels(),
            next.source.sample_rate(),
        );
        self.local_samples = 0;

        let retired = std::mem::replace(&mut self.current, next);
        let _ = self.retire_tx.send(retired.source);
        let _ = self.event_tx.send(GaplessInternalEvent::Transitioned {
            from_generation,
            to_generation,
            track_id,
        });
        true
    }
}

impl Iterator for GaplessSource {
    type Item = f32;

    #[inline]
    fn next(&mut self) -> Option<f32> {
        if self.current.source.is_exhausted() && !self.try_advance_to_next() {
            self.clock
                .record_samples(self.current.generation, self.local_samples);
            return None;
        }

        let sample = match self.current.source.next() {
            Some(s) => s,
            None => {
                if !self.try_advance_to_next() {
                    self.clock
                        .record_samples(self.current.generation, self.local_samples);
                    return None;
                }
                self.current.source.next()?
            }
        };

        self.local_samples += 1;
        if (self.local_samples & CLOCK_BATCH_MASK) == 0 {
            self.clock
                .record_samples(self.current.generation, self.local_samples);
        }

        // Immediately swap to the prepared next track when the final sample of the
        // current track has been yielded so `UniformSourceIterator::bootstrap` sees
        // the incoming track's channel count, sample rate, and frame length.
        if self.current.source.is_exhausted() {
            self.clock
                .record_samples(self.current.generation, self.local_samples);
            let _ = self.try_advance_to_next();
        }

        Some(sample)
    }
}

impl Source for GaplessSource {
    #[inline]
    fn current_frame_len(&self) -> Option<usize> {
        self.current.source.current_frame_len()
    }

    #[inline]
    fn channels(&self) -> u16 {
        self.current.source.channels()
    }

    #[inline]
    fn sample_rate(&self) -> u32 {
        self.current.source.sample_rate()
    }

    #[inline]
    fn total_duration(&self) -> Option<Duration> {
        self.current.source.total_duration()
    }

    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        self.current.source.try_seek(pos)
    }
}
