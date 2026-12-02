//! Symphonia audio decoder source for Rodio.
//!
//! Directly decodes FLAC, AAC, ISO MP4, MP3, and WAV using pure Rust Symphonia decoders,
//! providing fast seek times and gapless stream processing.

use rodio::source::SeekError;
use rodio::Source;
use std::time::Duration;
use symphonia::core::audio::{AudioBufferRef, SampleBuffer, SignalSpec};
use symphonia::core::codecs::{Decoder, DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::errors::Error;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo, SeekedTo};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use symphonia::core::units::{self, Time};
use symphonia::default::{get_codecs, get_probe};

const MAX_DECODE_RETRIES: usize = 3;

pub struct SymphoniaSource {
    decoder: Box<dyn Decoder>,
    format: Box<dyn FormatReader>,
    total_duration: Option<Duration>,
    buffer: SampleBuffer<f32>,
    spec: SignalSpec,
    current_frame_offset: usize,
    track_id: u32,
    exhausted: bool,
}

impl SymphoniaSource {
    pub fn new<R: MediaSource + 'static>(
        source: R,
        hint_extension: Option<&str>,
    ) -> Result<Self, crate::AudioError> {
        let mss = MediaSourceStream::new(Box::new(source), Default::default());

        let mut hint = Hint::new();
        if let Some(ext) = hint_extension {
            hint.with_extension(ext);
        }

        let format_opts = FormatOptions {
            enable_gapless: true,
            ..Default::default()
        };
        let metadata_opts = MetadataOptions::default();

        let mut probed = get_probe()
            .format(&hint, mss, &format_opts, &metadata_opts)
            .map_err(|e| crate::AudioError::Decoder(format!("Probe failed: {e}")))?;

        // Find primary audio track
        let track = probed
            .format
            .tracks()
            .iter()
            .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
            .ok_or_else(|| {
                crate::AudioError::Decoder("No supported audio tracks found".to_string())
            })?;

        let track_id = track.id;
        let codec_params = track.codec_params.clone();

        let total_duration =
            codec_params
                .time_base
                .zip(codec_params.n_frames)
                .map(|(base, frames)| {
                    let time = base.calc_time(frames);
                    Duration::from_secs_f64(time.seconds as f64 + time.frac)
                });

        let mut decoder = get_codecs()
            .make(&codec_params, &DecoderOptions::default())
            .map_err(|e| {
                crate::AudioError::Decoder(format!("Decoder instantiation failed: {e}"))
            })?;

        // Decode first packet to obtain signal spec and initial samples
        let mut decode_errors = 0;
        let decoded = loop {
            let packet = match probed.format.next_packet() {
                Ok(p) => p,
                Err(Error::IoError(_)) => break decoder.last_decoded(),
                Err(e) => {
                    return Err(crate::AudioError::Decoder(format!(
                        "Failed to read first packet: {e}"
                    )))
                }
            };

            if packet.track_id() != track_id {
                continue;
            }

            match decoder.decode(&packet) {
                Ok(decoded) => break decoded,
                Err(e) => {
                    decode_errors += 1;
                    if decode_errors > MAX_DECODE_RETRIES {
                        return Err(crate::AudioError::Decoder(format!(
                            "Failed to decode initial audio packet: {e}"
                        )));
                    }
                }
            }
        };

        let mut spec = decoded.spec().to_owned();
        let mut buffer = Self::alloc_buffer(decoded.capacity(), &spec);
        Self::fill_buffer_into(&mut buffer, &mut spec, decoded);
        let mut src = Self {
            decoder,
            format: probed.format,
            total_duration,
            buffer,
            spec,
            current_frame_offset: 0,
            track_id,
            exhausted: false,
        };
        if src.buffer.samples().is_empty() {
            src.advance_packet();
        }
        Ok(src)
    }

    /// Returns `true` once the last decoded sample of this stream has been yielded.
    #[inline]
    pub fn is_exhausted(&self) -> bool {
        self.exhausted
    }

    fn advance_packet(&mut self) -> bool {
        if self.exhausted {
            return false;
        }
        loop {
            let packet = match self.format.next_packet() {
                Ok(p) => p,
                Err(_) => {
                    self.exhausted = true;
                    return false;
                }
            };
            if packet.track_id() != self.track_id {
                continue;
            }

            let mut decoded = self.decoder.decode(&packet);
            for _ in 0..MAX_DECODE_RETRIES {
                if decoded.is_err() {
                    let Ok(next_packet) = self.format.next_packet() else {
                        self.exhausted = true;
                        return false;
                    };
                    if next_packet.track_id() == self.track_id {
                        decoded = self.decoder.decode(&next_packet);
                    }
                }
            }

            let Ok(decoded) = decoded else {
                self.exhausted = true;
                return false;
            };
            Self::fill_buffer_into(&mut self.buffer, &mut self.spec, decoded);
            self.current_frame_offset = 0;
            if !self.buffer.samples().is_empty() {
                return true;
            }
        }
    }

    fn alloc_buffer(frame_capacity: usize, spec: &SignalSpec) -> SampleBuffer<f32> {
        let duration = units::Duration::from(frame_capacity.max(1) as u64);
        SampleBuffer::<f32>::new(duration, *spec)
    }

    fn fill_buffer_into(
        buffer: &mut SampleBuffer<f32>,
        spec: &mut SignalSpec,
        decoded: AudioBufferRef<'_>,
    ) {
        let new_spec = *decoded.spec();
        let needed_samples = decoded.capacity() * new_spec.channels.count();
        if new_spec != *spec || needed_samples > buffer.capacity() {
            *spec = new_spec;
            *buffer = Self::alloc_buffer(decoded.capacity(), spec);
        }
        buffer.copy_interleaved_ref(decoded);
    }

    fn refine_position(&mut self, seek_res: SeekedTo) -> Result<(), SeekError> {
        let mut samples_to_pass = seek_res.required_ts.saturating_sub(seek_res.actual_ts);
        let packet = loop {
            let candidate = match self.format.next_packet() {
                Ok(p) => p,
                Err(_) => {
                    return Err(SeekError::NotSupported {
                        underlying_source: "Symphonia::refine",
                    })
                }
            };
            if candidate.track_id() != self.track_id {
                continue;
            }
            if candidate.dur() > samples_to_pass {
                break candidate;
            } else {
                samples_to_pass -= candidate.dur();
            }
        };

        let mut decoded = self.decoder.decode(&packet);
        for _ in 0..MAX_DECODE_RETRIES {
            if decoded.is_err() {
                if let Ok(next) = self.format.next_packet() {
                    if next.track_id() == self.track_id {
                        decoded = self.decoder.decode(&next);
                    }
                }
            }
        }

        let decoded = decoded.map_err(|_| SeekError::NotSupported {
            underlying_source: "Symphonia::decode",
        })?;
        Self::fill_buffer_into(&mut self.buffer, &mut self.spec, decoded);
        self.current_frame_offset = samples_to_pass as usize * self.channels() as usize;
        Ok(())
    }
}

impl Iterator for SymphoniaSource {
    type Item = f32;

    #[inline]
    fn next(&mut self) -> Option<f32> {
        if self.exhausted {
            return None;
        }
        if self.current_frame_offset >= self.buffer.len() && !self.advance_packet() {
            return None;
        }

        let sample = *self.buffer.samples().get(self.current_frame_offset)?;
        self.current_frame_offset += 1;

        // Pre-decode the next packet (or detect EOF) immediately after yielding the last
        // sample of the current packet so `current_frame_len()`, `channels()`, and
        // `sample_rate()` reflect the upcoming audio before `UniformSourceIterator`
        // bootstraps the next frame.
        if self.current_frame_offset >= self.buffer.len() {
            let _ = self.advance_packet();
        }
        Some(sample)
    }
}

impl Source for SymphoniaSource {
    #[inline]
    fn current_frame_len(&self) -> Option<usize> {
        if self.exhausted {
            None
        } else {
            Some(
                self.buffer
                    .samples()
                    .len()
                    .saturating_sub(self.current_frame_offset),
            )
        }
    }

    #[inline]
    fn channels(&self) -> u16 {
        self.spec.channels.count() as u16
    }

    #[inline]
    fn sample_rate(&self) -> u32 {
        self.spec.rate
    }

    #[inline]
    fn total_duration(&self) -> Option<Duration> {
        self.total_duration
    }

    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        let time = Time::from(pos.as_secs_f64());
        let to_skip = self.current_frame_offset % self.channels() as usize;

        let seek_res = self
            .format
            .seek(
                SeekMode::Accurate,
                SeekTo::Time {
                    time,
                    track_id: Some(self.track_id),
                },
            )
            .map_err(|_| SeekError::NotSupported {
                underlying_source: "SymphoniaFormat::seek",
            })?;

        self.exhausted = false;
        self.decoder.reset();
        self.refine_position(seek_res)?;
        self.current_frame_offset = (self.current_frame_offset + to_skip).min(self.buffer.len());
        if self.current_frame_offset >= self.buffer.len() {
            let _ = self.advance_packet();
        }
        Ok(())
    }
}
