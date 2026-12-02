//! Audio playback queue management.
//!
//! Handles sequential track order, history stack, Fisher-Yates shuffle permutations,
//! and 3-state repeat modes (Off, All, Once).

use api::Track;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum RepeatMode {
    #[default]
    Off,
    All,
    Once,
}

impl RepeatMode {
    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::All,
            Self::All => Self::Once,
            Self::Once => Self::Off,
        }
    }

    pub fn is_active(self) -> bool {
        matches!(self, Self::All | Self::Once)
    }
}

struct SimpleRng(u64);

impl SimpleRng {
    fn new() -> Self {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos() as u64;
        Self(seed ^ 0x517c_c1b7_2722_0a95)
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn gen_range(&mut self, max: usize) -> usize {
        if max == 0 {
            0
        } else {
            (self.next_u64() % (max as u64)) as usize
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueueSection {
    Manual,
    Context,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
enum QueueHistoryItem {
    Context(usize),
    Manual(Box<Track>),
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PlaybackQueue {
    #[serde(default)]
    tracks: Vec<Track>,
    #[serde(default)]
    current_index: Option<usize>,
    #[serde(default)]
    manual_queue: Vec<Track>,
    #[serde(default)]
    current_manual_track: Option<Track>,
    #[serde(default)]
    context_label: Option<String>,
    #[serde(default)]
    shuffle_indices: Vec<usize>,
    #[serde(default)]
    shuffle_pos: usize,
    #[serde(default)]
    is_shuffled: bool,
    #[serde(default)]
    repeat_mode: RepeatMode,
    #[serde(default)]
    history: Vec<QueueHistoryItem>,
    #[serde(skip)]
    next_shuffle_indices: Option<Vec<usize>>,
}

impl PlaybackQueue {
    pub fn new() -> Self {
        Self::default()
    }

    /// Revalidates internal indices and shuffle permutations after loading a
    /// persisted queue snapshot from disk so malformed data can never panic.
    pub fn sanitize_after_load(&mut self) {
        let len = self.tracks.len();
        if let Some(idx) = self.current_index {
            if idx >= len {
                self.current_index = if len > 0 { Some(0) } else { None };
            }
        }

        self.history.retain(|item| match item {
            QueueHistoryItem::Context(idx) => *idx < len,
            QueueHistoryItem::Manual(_) => true,
        });

        if self.is_shuffled {
            let valid_perm = self.shuffle_indices.len() == len && {
                let mut seen = vec![false; len];
                self.shuffle_indices.iter().all(|&i| {
                    if i < len && !seen[i] {
                        seen[i] = true;
                        true
                    } else {
                        false
                    }
                })
            };

            if !valid_perm {
                self.generate_shuffle(self.current_index);
            } else if len == 0 {
                self.shuffle_pos = 0;
            } else {
                self.shuffle_pos = self.shuffle_pos.min(len - 1);
            }
        } else {
            self.shuffle_indices.clear();
            self.shuffle_pos = 0;
        }
    }

    pub fn set_tracks(&mut self, tracks: Vec<Track>, start_index: Option<usize>) {
        let len = tracks.len();
        self.tracks = tracks;
        self.current_index = start_index;
        self.manual_queue.clear();
        self.current_manual_track = None;
        self.history.clear();

        if self.is_shuffled {
            self.generate_shuffle(start_index);
        } else {
            self.shuffle_indices.clear();
            self.shuffle_indices.shrink_to_fit();
            self.shuffle_pos = 0;
        }

        if let Some(idx) = start_index {
            if idx < len {
                self.history.push(QueueHistoryItem::Context(idx));
            }
        }
    }

    pub fn set_context_label(&mut self, label: Option<String>) {
        self.context_label = label;
    }

    pub fn context_label(&self) -> Option<&str> {
        self.context_label.as_deref()
    }

    pub fn current_track(&self) -> Option<&Track> {
        self.current_manual_track
            .as_ref()
            .or_else(|| self.current_index.and_then(|idx| self.tracks.get(idx)))
    }

    /// Clear the active track and finished queue context (preserving shuffle/repeat preferences)
    /// when the final track in the queue finishes playing naturally.
    pub fn clear_finished(&mut self) {
        self.current_manual_track = None;
        self.current_index = None;
        self.tracks.clear();
        self.manual_queue.clear();
        self.shuffle_indices.clear();
        self.next_shuffle_indices = None;
        self.shuffle_pos = 0;
        self.context_label = None;
        self.history.clear();
    }

    pub fn current_index(&self) -> Option<usize> {
        self.current_index
    }

    pub fn tracks(&self) -> &[Track] {
        &self.tracks
    }

    pub fn manual_upcoming(&self) -> &[Track] {
        &self.manual_queue
    }

    /// Returns the remaining context tracks in effective playback order (sequential or shuffled).
    pub fn context_upcoming(&self) -> Vec<&Track> {
        if self.tracks.is_empty() {
            return Vec::new();
        }

        if self.is_shuffled && !self.shuffle_indices.is_empty() {
            let start = if self.current_index.is_some() {
                (self.shuffle_pos + 1).min(self.shuffle_indices.len())
            } else {
                0
            };
            self.shuffle_indices[start..]
                .iter()
                .filter_map(|&idx| self.tracks.get(idx))
                .collect()
        } else {
            let start = self
                .current_index
                .map(|c| (c + 1).min(self.tracks.len()))
                .unwrap_or(0);
            self.tracks[start..].iter().collect()
        }
    }

    pub fn total_upcoming_count(&self) -> usize {
        self.manual_queue.len() + self.context_upcoming().len()
    }

    pub fn total_upcoming_duration_secs(&self) -> u64 {
        let manual_secs: u64 = self.manual_queue.iter().map(|t| t.duration).sum();
        let context_secs: u64 = self
            .context_upcoming()
            .into_iter()
            .map(|t| t.duration)
            .sum();
        manual_secs + context_secs
    }

    pub fn is_empty(&self) -> bool {
        self.tracks.is_empty()
            && self.manual_queue.is_empty()
            && self.current_manual_track.is_none()
    }

    pub fn len(&self) -> usize {
        self.tracks.len()
            + self.manual_queue.len()
            + usize::from(self.current_manual_track.is_some())
    }

    pub fn is_shuffled(&self) -> bool {
        self.is_shuffled
    }

    pub fn repeat_mode(&self) -> RepeatMode {
        self.repeat_mode
    }

    pub fn set_repeat_mode(&mut self, mode: RepeatMode) {
        self.repeat_mode = mode;
        if mode != RepeatMode::All {
            self.next_shuffle_indices = None;
        }
    }

    pub fn set_shuffled(&mut self, shuffled: bool) {
        if self.is_shuffled != shuffled {
            self.toggle_shuffle();
        }
    }

    pub fn cycle_repeat(&mut self) -> RepeatMode {
        self.repeat_mode = self.repeat_mode.next();
        if self.repeat_mode != RepeatMode::All {
            self.next_shuffle_indices = None;
        }
        self.repeat_mode
    }

    pub fn toggle_shuffle(&mut self) -> bool {
        self.is_shuffled = !self.is_shuffled;
        self.next_shuffle_indices = None;
        if self.is_shuffled {
            self.generate_shuffle(self.current_index);
        } else {
            self.shuffle_indices.clear();
            self.shuffle_indices.shrink_to_fit();
            self.shuffle_pos = 0;
        }
        self.is_shuffled
    }

    fn build_shuffle_order(len: usize, anchor_index: Option<usize>) -> Vec<usize> {
        let mut indices: Vec<usize> = (0..len).collect();
        let mut rng = SimpleRng::new();

        // Fisher-Yates shuffle
        for i in (1..len).rev() {
            let j = rng.gen_range(i + 1);
            indices.swap(i, j);
        }

        // If an anchor track is currently playing, place it first
        if let Some(anchor) = anchor_index {
            if let Some(pos) = indices.iter().position(|&x| x == anchor) {
                indices.swap(0, pos);
            }
        }

        indices
    }

    fn generate_shuffle(&mut self, anchor_index: Option<usize>) {
        self.next_shuffle_indices = None;
        let len = self.tracks.len();
        if len == 0 {
            self.shuffle_indices.clear();
            self.shuffle_pos = 0;
            return;
        }

        self.shuffle_indices = Self::build_shuffle_order(len, anchor_index);
        self.shuffle_pos = 0;
    }

    /// Preview the track that `advance_next(is_natural_end)` would select next without mutating playback position.
    /// Pre-generates the next shuffle cycle if needed on `RepeatMode::All` wrap-around so preview and advance match.
    pub fn peek_next(&mut self, is_natural_end: bool) -> Option<&Track> {
        if self.is_empty() {
            return None;
        }

        if is_natural_end && self.repeat_mode == RepeatMode::Once {
            return self.current_track();
        }

        if !self.manual_queue.is_empty() {
            return self.manual_queue.first();
        }

        if self.tracks.is_empty() {
            return None;
        }

        if self.is_shuffled && !self.shuffle_indices.is_empty() {
            if self.shuffle_pos + 1 < self.shuffle_indices.len() {
                let idx = self.shuffle_indices[self.shuffle_pos + 1];
                self.tracks.get(idx)
            } else if self.repeat_mode == RepeatMode::All {
                let len = self.tracks.len();
                let next_order = self
                    .next_shuffle_indices
                    .get_or_insert_with(|| Self::build_shuffle_order(len, None));
                if next_order.len() != len {
                    *next_order = Self::build_shuffle_order(len, None);
                }
                next_order.first().and_then(|&idx| self.tracks.get(idx))
            } else {
                None
            }
        } else if let Some(curr) = self.current_index {
            if curr + 1 < self.tracks.len() {
                self.tracks.get(curr + 1)
            } else if self.repeat_mode == RepeatMode::All {
                self.tracks.first()
            } else {
                None
            }
        } else {
            self.tracks.first()
        }
    }

    /// Select the next track in the queue, prioritizing manual queue items,
    /// then taking repeat mode and shuffle into account for context tracks.
    pub fn advance_next(&mut self, is_natural_end: bool) -> Option<&Track> {
        if self.is_empty() {
            return None;
        }

        if is_natural_end && self.repeat_mode == RepeatMode::Once {
            return self.current_track();
        }

        if !self.manual_queue.is_empty() {
            let next_manual = self.manual_queue.remove(0);
            self.current_manual_track = Some(next_manual.clone());
            self.history
                .push(QueueHistoryItem::Manual(Box::new(next_manual)));
            return self.current_manual_track.as_ref();
        }

        self.current_manual_track = None;

        if self.tracks.is_empty() {
            return None;
        }

        let next_idx = if self.is_shuffled && !self.shuffle_indices.is_empty() {
            if self.shuffle_pos + 1 < self.shuffle_indices.len() {
                self.shuffle_pos += 1;
                Some(self.shuffle_indices[self.shuffle_pos])
            } else if self.repeat_mode == RepeatMode::All {
                if let Some(prebuilt) = self
                    .next_shuffle_indices
                    .take()
                    .filter(|v| v.len() == self.tracks.len())
                {
                    self.shuffle_indices = prebuilt;
                    self.shuffle_pos = 0;
                } else {
                    self.generate_shuffle(None);
                }
                self.shuffle_indices.first().copied()
            } else {
                None
            }
        } else if let Some(curr) = self.current_index {
            if curr + 1 < self.tracks.len() {
                Some(curr + 1)
            } else if self.repeat_mode == RepeatMode::All {
                Some(0)
            } else {
                None
            }
        } else {
            Some(0)
        };

        if let Some(idx) = next_idx {
            self.current_index = Some(idx);
            self.history.push(QueueHistoryItem::Context(idx));
            self.tracks.get(idx)
        } else {
            None
        }
    }

    /// Select the previous track in the queue or return to start of current track.
    pub fn advance_previous(&mut self) -> Option<&Track> {
        if self.is_empty() {
            return None;
        }

        // Pop current track from history if there are previous tracks
        if self.history.len() > 1 {
            self.history.pop();
            let prev_item = self.history.last().cloned()?;
            match prev_item {
                QueueHistoryItem::Manual(track) => {
                    self.current_manual_track = Some(*track);
                    return self.current_manual_track.as_ref();
                }
                QueueHistoryItem::Context(prev_idx) => {
                    self.current_manual_track = None;
                    if prev_idx < self.tracks.len() {
                        self.current_index = Some(prev_idx);
                        if self.is_shuffled {
                            if let Some(pos) =
                                self.shuffle_indices.iter().position(|&x| x == prev_idx)
                            {
                                self.shuffle_pos = pos;
                            }
                        }
                        return self.tracks.get(prev_idx);
                    }
                }
            }
        }

        self.current_manual_track = None;
        if self.tracks.is_empty() {
            return self.current_track();
        }

        // Fallback to sequential previous if history is empty
        let prev_idx = if let Some(curr) = self.current_index {
            if curr > 0 {
                curr - 1
            } else if self.repeat_mode == RepeatMode::All {
                self.tracks.len().saturating_sub(1)
            } else {
                0
            }
        } else {
            0
        };

        self.current_index = Some(prev_idx);
        self.tracks.get(prev_idx)
    }

    /// Insert a track into the priority manual queue to be played next.
    /// If the queue is empty, sets this track as the current track.
    pub fn insert_next(&mut self, track: Track) {
        let _ = self.add_manual_single(track, true);
    }

    /// Append a track to the end of the priority manual queue.
    /// Returns `true` if the queue was empty and the track was promoted to active.
    pub fn enqueue_manual(&mut self, track: Track) -> bool {
        self.add_manual_single(track, false)
    }

    fn add_manual_single(&mut self, track: Track, at_front: bool) -> bool {
        if self.is_empty() {
            self.tracks.push(track);
            self.current_index = Some(0);
            self.history.push(QueueHistoryItem::Context(0));
            if self.is_shuffled {
                self.shuffle_indices = vec![0];
                self.shuffle_pos = 0;
            }
            return true;
        }

        if at_front {
            self.manual_queue.insert(0, track);
        } else {
            self.manual_queue.push(track);
        }
        false
    }

    /// Insert multiple tracks at the front of `manual_queue` preserving their order.
    /// If the queue was empty, starts playback with the first track and returns it.
    pub fn insert_next_many(&mut self, tracks: Vec<Track>) -> Option<Track> {
        self.add_manual_batch(tracks, true)
    }

    /// Append multiple tracks to the end of `manual_queue` preserving their order.
    /// If the queue was empty, starts playback with the first track and returns it.
    pub fn enqueue_manual_many(&mut self, tracks: Vec<Track>) -> Option<Track> {
        self.add_manual_batch(tracks, false)
    }

    fn add_manual_batch(&mut self, tracks: Vec<Track>, at_front: bool) -> Option<Track> {
        if tracks.is_empty() {
            return None;
        }
        if self.is_empty() {
            let mut iter = tracks.into_iter();
            let first = iter.next()?;
            self.set_tracks(vec![first.clone()], Some(0));
            self.manual_queue.extend(iter);
            return Some(first);
        }
        if at_front {
            self.manual_queue.splice(0..0, tracks);
        } else {
            self.manual_queue.extend(tracks);
        }
        None
    }

    /// Loads tracks into the queue and starts sequential playback from the specified index.
    /// Disables shuffle mode and resets the history stack to the starting track.
    pub fn play_sequential(&mut self, tracks: Vec<Track>, start_index: usize) -> Option<&Track> {
        self.is_shuffled = false;
        self.shuffle_indices.clear();
        self.shuffle_pos = 0;
        self.tracks = tracks;
        self.manual_queue.clear();
        self.current_manual_track = None;
        self.history.clear();

        if start_index < self.tracks.len() {
            self.current_index = Some(start_index);
            self.history.push(QueueHistoryItem::Context(start_index));
            self.tracks.get(start_index)
        } else {
            self.current_index = None;
            None
        }
    }

    /// Loads tracks into the queue and starts shuffled playback.
    /// Enables shuffle mode, creates a random permutation, and starts on the first randomized track.
    pub fn play_shuffled(&mut self, tracks: Vec<Track>) -> Option<&Track> {
        self.manual_queue.clear();
        self.current_manual_track = None;
        if tracks.is_empty() {
            self.tracks.clear();
            self.current_index = None;
            self.shuffle_indices.clear();
            self.shuffle_pos = 0;
            self.history.clear();
            return None;
        }

        self.tracks = tracks;
        self.is_shuffled = true;
        self.history.clear();
        self.generate_shuffle(None);

        let first_idx = self.shuffle_indices.first().copied().unwrap_or(0);
        self.current_index = Some(first_idx);
        self.shuffle_pos = 0;
        self.history.push(QueueHistoryItem::Context(first_idx));
        self.tracks.get(first_idx)
    }

    pub fn play_index(&mut self, index: usize) -> Option<&Track> {
        if index >= self.tracks.len() {
            return None;
        }

        self.current_manual_track = None;
        if self.history.last() != Some(&QueueHistoryItem::Context(index)) {
            self.history.push(QueueHistoryItem::Context(index));
        }
        self.current_index = Some(index);

        if self.is_shuffled {
            if let Some(pos) = self.shuffle_indices.iter().position(|&x| x == index) {
                self.shuffle_pos = pos;
            } else {
                self.generate_shuffle(Some(index));
            }
        }

        self.tracks.get(index)
    }

    /// Jump directly to a track inside `manual_queue`, discarding any earlier manual items.
    pub fn play_manual_at(&mut self, idx: usize) -> Option<&Track> {
        if idx >= self.manual_queue.len() {
            return None;
        }
        self.manual_queue.drain(0..idx);
        let track = self.manual_queue.remove(0);
        self.current_manual_track = Some(track.clone());
        self.history.push(QueueHistoryItem::Manual(Box::new(track)));
        self.current_manual_track.as_ref()
    }

    /// Jump directly to an upcoming track in the context queue (0-based within `context_upcoming()`).
    pub fn play_context_upcoming(&mut self, upcoming_idx: usize) -> Option<&Track> {
        let track_idx = self.resolve_context_upcoming_index(upcoming_idx)?;
        self.play_index(track_idx)
    }

    pub fn remove_manual(&mut self, idx: usize) -> bool {
        if idx < self.manual_queue.len() {
            self.manual_queue.remove(idx);
            true
        } else {
            false
        }
    }

    pub fn remove_context_upcoming(&mut self, upcoming_idx: usize) -> bool {
        self.next_shuffle_indices = None;
        let Some(track_idx) = self.resolve_context_upcoming_index(upcoming_idx) else {
            return false;
        };

        if self.is_shuffled && !self.shuffle_indices.is_empty() {
            let start = if self.current_index.is_some() {
                (self.shuffle_pos + 1).min(self.shuffle_indices.len())
            } else {
                0
            };
            let shuffle_slot = start + upcoming_idx;
            if shuffle_slot < self.shuffle_indices.len() {
                self.shuffle_indices.remove(shuffle_slot);
            }
            for idx in &mut self.shuffle_indices {
                if *idx > track_idx {
                    *idx -= 1;
                }
            }
        }

        self.tracks.remove(track_idx);
        if let Some(curr) = self.current_index {
            if curr > track_idx {
                self.current_index = Some(curr - 1);
            } else if curr == track_idx {
                self.current_index = None;
            }
        }

        self.history.retain_mut(|item| match item {
            QueueHistoryItem::Context(h) => {
                if *h == track_idx {
                    false
                } else {
                    if *h > track_idx {
                        *h -= 1;
                    }
                    true
                }
            }
            QueueHistoryItem::Manual(_) => true,
        });

        true
    }

    pub fn move_manual(&mut self, from: usize, to: usize) -> bool {
        if from >= self.manual_queue.len() || to >= self.manual_queue.len() || from == to {
            return false;
        }
        let item = self.manual_queue.remove(from);
        self.manual_queue.insert(to, item);
        true
    }

    pub fn move_context_upcoming(&mut self, from: usize, to: usize) -> bool {
        self.next_shuffle_indices = None;
        let upcoming_len = self.context_upcoming().len();
        if from >= upcoming_len || to >= upcoming_len || from == to {
            return false;
        }

        if self.is_shuffled && !self.shuffle_indices.is_empty() {
            let start = if self.current_index.is_some() {
                (self.shuffle_pos + 1).min(self.shuffle_indices.len())
            } else {
                0
            };
            let from_slot = start + from;
            let to_slot = start + to;
            let moved = self.shuffle_indices.remove(from_slot);
            self.shuffle_indices.insert(to_slot, moved);
            return true;
        }

        let base = self.current_index.map(|c| c + 1).unwrap_or(0);
        let from_idx = base + from;
        let to_idx = base + to;
        if from_idx >= self.tracks.len() || to_idx >= self.tracks.len() {
            return false;
        }

        let moved = self.tracks.remove(from_idx);
        self.tracks.insert(to_idx, moved);

        for item in &mut self.history {
            if let QueueHistoryItem::Context(h) = item {
                if *h == from_idx {
                    *h = to_idx;
                } else if from_idx < to_idx && *h > from_idx && *h <= to_idx {
                    *h -= 1;
                } else if from_idx > to_idx && *h >= to_idx && *h < from_idx {
                    *h += 1;
                }
            }
        }

        true
    }

    pub fn clear_manual(&mut self) {
        self.manual_queue.clear();
    }

    /// Clear all upcoming tracks (`manual_queue` and remaining context tracks)
    /// while preserving the currently playing track uninterrupted.
    pub fn clear_upcoming(&mut self) {
        self.next_shuffle_indices = None;
        self.manual_queue.clear();

        if self.current_manual_track.is_some() {
            self.tracks.clear();
            self.current_index = None;
            self.shuffle_indices.clear();
            self.shuffle_pos = 0;
            self.history
                .retain(|item| matches!(item, QueueHistoryItem::Manual(_)));
            return;
        }

        let Some(curr) = self.current_index else {
            self.tracks.clear();
            self.shuffle_indices.clear();
            self.shuffle_pos = 0;
            self.history.clear();
            return;
        };

        if self.is_shuffled && !self.shuffle_indices.is_empty() {
            self.shuffle_indices.truncate(self.shuffle_pos + 1);
            let kept_indices: Vec<usize> = self.shuffle_indices.clone();
            let mut new_tracks = Vec::with_capacity(kept_indices.len());
            let mut old_to_new = std::collections::HashMap::with_capacity(kept_indices.len());

            for &old_idx in &kept_indices {
                if let Some(track) = self.tracks.get(old_idx).cloned() {
                    if let std::collections::hash_map::Entry::Vacant(e) = old_to_new.entry(old_idx)
                    {
                        let new_idx = new_tracks.len();
                        new_tracks.push(track);
                        e.insert(new_idx);
                    }
                }
            }

            self.tracks = new_tracks;
            self.shuffle_indices = kept_indices
                .into_iter()
                .filter_map(|old| old_to_new.get(&old).copied())
                .collect();
            self.current_index = old_to_new.get(&curr).copied();
            self.history.retain_mut(|item| match item {
                QueueHistoryItem::Context(h) => {
                    if let Some(&new_idx) = old_to_new.get(h) {
                        *h = new_idx;
                        true
                    } else {
                        false
                    }
                }
                QueueHistoryItem::Manual(_) => true,
            });
        } else {
            self.tracks.truncate(curr + 1);
            self.history.retain(|item| match item {
                QueueHistoryItem::Context(h) => *h <= curr,
                QueueHistoryItem::Manual(_) => true,
            });
        }
    }

    fn resolve_context_upcoming_index(&self, upcoming_idx: usize) -> Option<usize> {
        if self.tracks.is_empty() {
            return None;
        }

        if self.is_shuffled && !self.shuffle_indices.is_empty() {
            let start = if self.current_index.is_some() {
                (self.shuffle_pos + 1).min(self.shuffle_indices.len())
            } else {
                0
            };
            self.shuffle_indices.get(start + upcoming_idx).copied()
        } else {
            let start = self
                .current_index
                .map(|c| (c + 1).min(self.tracks.len()))
                .unwrap_or(0);
            let idx = start + upcoming_idx;
            (idx < self.tracks.len()).then_some(idx)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn create_dummy_tracks(count: usize) -> Vec<Track> {
        (0..count)
            .map(|i| Track {
                id: i as u64,
                title: format!("Track {i}"),
                duration: 180,
                track_number: Some(i as u32 + 1),
                volume_number: None,
                audio_quality: Some(api::AudioQuality::Lossless),
                audio_modes: vec!["STEREO".into()],
                artist: None,
                artists: vec![],
                album: None,
                explicit: false,
                media_metadata: None,
                replay_gain: None,
                date_added: None,
            })
            .collect()
    }

    #[test]
    fn test_repeat_mode_cycle() {
        let mut queue = PlaybackQueue::new();
        assert_eq!(queue.repeat_mode(), RepeatMode::Off);
        assert_eq!(queue.cycle_repeat(), RepeatMode::All);
        assert_eq!(queue.cycle_repeat(), RepeatMode::Once);
        assert_eq!(queue.cycle_repeat(), RepeatMode::Off);
    }

    #[test]
    fn test_sequential_advance() {
        let mut queue = PlaybackQueue::new();
        queue.set_tracks(create_dummy_tracks(3), Some(0));

        assert_eq!(queue.current_track().unwrap().id, 0);
        let next = queue.advance_next(false).unwrap();
        assert_eq!(next.id, 1);
        let next = queue.advance_next(false).unwrap();
        assert_eq!(next.id, 2);
        assert!(queue.advance_next(false).is_none());
    }

    #[test]
    fn test_repeat_all() {
        let mut queue = PlaybackQueue::new();
        queue.set_tracks(create_dummy_tracks(2), Some(1));
        queue.cycle_repeat(); // All

        let next = queue.advance_next(true).unwrap();
        assert_eq!(next.id, 0);
    }

    #[test]
    fn test_repeat_once_natural_end() {
        let mut queue = PlaybackQueue::new();
        queue.set_tracks(create_dummy_tracks(2), Some(0));
        queue.cycle_repeat(); // All
        queue.cycle_repeat(); // Once

        let next = queue.advance_next(true).unwrap();
        assert_eq!(next.id, 0);

        // Manual skip ignores repeat once and goes to next
        let manual_next = queue.advance_next(false).unwrap();
        assert_eq!(manual_next.id, 1);
    }

    #[test]
    fn test_history_previous() {
        let mut queue = PlaybackQueue::new();
        queue.set_tracks(create_dummy_tracks(4), Some(0));

        queue.advance_next(false); // 1
        queue.advance_next(false); // 2

        let prev = queue.advance_previous().unwrap();
        assert_eq!(prev.id, 1);
        let prev = queue.advance_previous().unwrap();
        assert_eq!(prev.id, 0);
    }

    #[test]
    fn test_shuffle_permutation() {
        let mut queue = PlaybackQueue::new();
        queue.set_tracks(create_dummy_tracks(5), Some(0));
        queue.toggle_shuffle();

        assert!(queue.is_shuffled());
        assert_eq!(queue.shuffle_indices.len(), 5);
        assert_eq!(queue.shuffle_indices[0], 0); // Anchored to current
    }

    #[test]
    fn test_queue_play_shuffled() {
        let mut queue = PlaybackQueue::new();
        let tracks = create_dummy_tracks(5);
        let first_id = queue
            .play_shuffled(tracks)
            .expect("Should return first track")
            .id;

        assert!(queue.is_shuffled());
        assert_eq!(queue.current_track().unwrap().id, first_id);
        assert_eq!(queue.len(), 5);

        // Advance through all shuffled tracks and verify all are visited without duplicates
        let mut visited_ids = vec![first_id];
        for _ in 0..4 {
            let next = queue.advance_next(false).expect("Should have next track");
            visited_ids.push(next.id);
        }
        assert!(queue.advance_next(false).is_none());
        assert_eq!(visited_ids.len(), 5);

        let mut sorted = visited_ids.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, vec![0, 1, 2, 3, 4]);

        // Empty track list edge case
        let mut empty_queue = PlaybackQueue::new();
        assert!(empty_queue.play_shuffled(Vec::new()).is_none());
        assert!(!empty_queue.is_shuffled() || empty_queue.current_track().is_none());
    }

    #[test]
    fn test_queue_play_sequential() {
        let mut queue = PlaybackQueue::new();
        queue.toggle_shuffle(); // Pre-enable shuffle
        assert!(queue.is_shuffled());

        let tracks = create_dummy_tracks(3);
        let first_id = queue
            .play_sequential(tracks, 0)
            .expect("Should return first track")
            .id;

        assert!(!queue.is_shuffled()); // play_sequential disables shuffle
        assert_eq!(first_id, 0);
        assert_eq!(queue.current_track().unwrap().id, 0);

        let next = queue.advance_next(false).unwrap();
        assert_eq!(next.id, 1);
        let next = queue.advance_next(false).unwrap();
        assert_eq!(next.id, 2);
        assert!(queue.advance_next(false).is_none());
    }

    #[test]
    fn test_queue_history_dedup() {
        let mut queue = PlaybackQueue::new();
        let tracks = create_dummy_tracks(4);
        queue.play_sequential(tracks, 1);

        assert_eq!(queue.history.len(), 1);
        assert_eq!(queue.history[0], QueueHistoryItem::Context(1));

        // Playing same track does not push duplicate into history
        queue.play_index(1);
        assert_eq!(queue.history.len(), 1);

        // Playing a different track pushes it
        queue.play_index(2);
        assert_eq!(queue.history.len(), 2);
        assert_eq!(
            queue.history,
            vec![QueueHistoryItem::Context(1), QueueHistoryItem::Context(2)]
        );

        // Playing same track 2 again does not push duplicate
        queue.play_index(2);
        assert_eq!(queue.history.len(), 2);
    }

    #[test]
    fn test_insert_next_sequential() {
        let mut queue = PlaybackQueue::new();
        let tracks = create_dummy_tracks(3); // IDs 0, 1, 2
        queue.play_sequential(tracks, 0); // Currently playing 0

        // Insert new track with ID 999
        let mut inserted_track = create_dummy_tracks(1).pop().unwrap();
        inserted_track.id = 999;
        inserted_track.title = "Inserted Track".into();
        queue.insert_next(inserted_track);

        // Queue length is now 4
        assert_eq!(queue.len(), 4);
        assert_eq!(queue.current_track().unwrap().id, 0);

        // Next track advance must yield the inserted track (ID 999)
        let next_track = queue.advance_next(false).expect("Should play next track");
        assert_eq!(next_track.id, 999);

        // After 999, original tracks resume (ID 1, then ID 2)
        let next_track2 = queue.advance_next(false).expect("Should play track 1");
        assert_eq!(next_track2.id, 1);

        let next_track3 = queue.advance_next(false).expect("Should play track 2");
        assert_eq!(next_track3.id, 2);

        assert!(queue.advance_next(false).is_none());
    }

    #[test]
    fn test_insert_next_shuffled() {
        let mut queue = PlaybackQueue::new();
        let tracks = create_dummy_tracks(5);
        queue.play_shuffled(tracks);

        let current_id = queue.current_track().unwrap().id;

        let mut inserted_track = create_dummy_tracks(1).pop().unwrap();
        inserted_track.id = 888;
        queue.insert_next(inserted_track);

        assert_eq!(queue.len(), 6);
        assert_eq!(queue.current_track().unwrap().id, current_id);

        // In shuffle mode, next advanced track must be the inserted track
        let next = queue.advance_next(false).expect("Should play next track");
        assert_eq!(next.id, 888);
    }

    #[test]
    fn test_insert_next_empty() {
        let mut queue = PlaybackQueue::new();
        assert!(queue.is_empty());

        let mut track = create_dummy_tracks(1).pop().unwrap();
        track.id = 777;
        queue.insert_next(track);

        assert_eq!(queue.len(), 1);
        assert_eq!(queue.current_track().unwrap().id, 777);
    }

    #[test]
    fn test_manual_queue_priority_and_shuffle_immunity() {
        let mut queue = PlaybackQueue::new();
        queue.play_sequential(create_dummy_tracks(4), 0); // Playing 0; context upcoming: 1, 2, 3

        let mut m1 = create_dummy_tracks(1).pop().unwrap();
        m1.id = 100;
        let mut m2 = create_dummy_tracks(1).pop().unwrap();
        m2.id = 200;

        queue.insert_next(m1);
        queue.insert_next(m2); // Next in queue order: [200, 100]

        // Toggle shuffle on and off: manual queue order must remain intact
        queue.toggle_shuffle();
        assert_eq!(
            queue
                .manual_upcoming()
                .iter()
                .map(|t| t.id)
                .collect::<Vec<_>>(),
            vec![200, 100]
        );
        queue.toggle_shuffle();
        assert_eq!(
            queue
                .manual_upcoming()
                .iter()
                .map(|t| t.id)
                .collect::<Vec<_>>(),
            vec![200, 100]
        );

        assert_eq!(queue.advance_next(false).unwrap().id, 200);
        assert_eq!(queue.advance_next(false).unwrap().id, 100);
        assert_eq!(queue.advance_next(false).unwrap().id, 1);
    }

    #[test]
    fn test_queue_move_and_remove_manual_and_context_sequential() {
        let mut queue = PlaybackQueue::new();
        queue.play_sequential(create_dummy_tracks(5), 0); // Current: 0; upcoming: 1, 2, 3, 4

        let mut m1 = create_dummy_tracks(1).pop().unwrap();
        m1.id = 101;
        let mut m2 = create_dummy_tracks(1).pop().unwrap();
        m2.id = 102;
        queue.insert_next(m1);
        queue.insert_next(m2); // manual: [102, 101]

        assert!(queue.move_manual(0, 1));
        assert_eq!(
            queue
                .manual_upcoming()
                .iter()
                .map(|t| t.id)
                .collect::<Vec<_>>(),
            vec![101, 102]
        );

        // Move context upcoming index 2 (id 3) to front (index 0)
        assert!(queue.move_context_upcoming(2, 0));
        assert_eq!(
            queue
                .context_upcoming()
                .iter()
                .map(|t| t.id)
                .collect::<Vec<_>>(),
            vec![3, 1, 2, 4]
        );

        // Remove manual item and context item
        assert!(queue.remove_manual(0));
        assert_eq!(queue.manual_upcoming()[0].id, 102);
        assert!(queue.remove_context_upcoming(1)); // removes id 1
        assert_eq!(
            queue
                .context_upcoming()
                .iter()
                .map(|t| t.id)
                .collect::<Vec<_>>(),
            vec![3, 2, 4]
        );

        // Jump directly to context upcoming index 1 (id 2)
        assert_eq!(queue.play_context_upcoming(1).unwrap().id, 2);
        assert_eq!(queue.current_track().unwrap().id, 2);
        assert_eq!(
            queue
                .context_upcoming()
                .iter()
                .map(|t| t.id)
                .collect::<Vec<_>>(),
            vec![4]
        );
    }

    #[test]
    fn test_queue_move_and_remove_context_shuffled() {
        let mut queue = PlaybackQueue::new();
        queue.play_shuffled(create_dummy_tracks(6));
        let current_id = queue.current_track().unwrap().id;
        let initial_upcoming: Vec<u64> = queue.context_upcoming().iter().map(|t| t.id).collect();
        assert_eq!(initial_upcoming.len(), 5);

        // Move last upcoming to first
        assert!(queue.move_context_upcoming(4, 0));
        let after_move: Vec<u64> = queue.context_upcoming().iter().map(|t| t.id).collect();
        assert_eq!(after_move[0], initial_upcoming[4]);
        assert_eq!(queue.current_track().unwrap().id, current_id);

        // Remove second upcoming
        let removed_id = after_move[1];
        assert!(queue.remove_context_upcoming(1));
        let after_remove: Vec<u64> = queue.context_upcoming().iter().map(|t| t.id).collect();
        assert!(!after_remove.contains(&removed_id));
        assert_eq!(after_remove.len(), 4);
        assert_eq!(queue.current_track().unwrap().id, current_id);
        assert_eq!(queue.advance_next(false).unwrap().id, after_remove[0]);
    }

    #[test]
    fn test_queue_clear_manual_and_clear_upcoming_preserves_current() {
        let mut queue = PlaybackQueue::new();
        queue.play_sequential(create_dummy_tracks(4), 1); // Playing 1, upcoming: 2, 3
        let mut m1 = create_dummy_tracks(1).pop().unwrap();
        m1.id = 99;
        queue.insert_next(m1);

        queue.clear_manual();
        assert!(queue.manual_upcoming().is_empty());
        assert_eq!(queue.current_track().unwrap().id, 1);
        assert_eq!(queue.context_upcoming().len(), 2);

        queue.insert_next(create_dummy_tracks(1).pop().unwrap());
        queue.clear_upcoming();
        assert_eq!(queue.total_upcoming_count(), 0);
        assert_eq!(queue.current_track().unwrap().id, 1);
        assert!(queue.advance_next(false).is_none());
    }

    #[test]
    fn test_queue_sanitize_after_load_repairs_out_of_bounds_state() {
        let mut queue = PlaybackQueue {
            tracks: create_dummy_tracks(3),
            current_index: Some(99),
            manual_queue: Vec::new(),
            current_manual_track: None,
            context_label: Some("Broken".into()),
            shuffle_indices: vec![0, 99, 1],
            shuffle_pos: 50,
            is_shuffled: true,
            repeat_mode: RepeatMode::All,
            history: vec![QueueHistoryItem::Context(1), QueueHistoryItem::Context(99)],
            next_shuffle_indices: None,
        };

        queue.sanitize_after_load();
        assert_eq!(queue.current_index(), Some(0));
        assert_eq!(queue.shuffle_indices.len(), 3);
        assert!(queue.shuffle_pos < 3);
        assert_eq!(queue.history.len(), 1);
        assert_eq!(queue.current_track().unwrap().id, 0);
    }

    #[test]
    fn test_peek_next_matches_advance_next_across_modes() {
        let mut queue = PlaybackQueue::new();
        queue.play_sequential(create_dummy_tracks(3), 0);

        // Sequential
        assert_eq!(queue.peek_next(true).unwrap().id, 1);
        assert_eq!(queue.advance_next(true).unwrap().id, 1);

        // Manual queue priority
        let mut manual = create_dummy_tracks(1).pop().unwrap();
        manual.id = 900;
        queue.insert_next(manual);
        assert_eq!(queue.peek_next(true).unwrap().id, 900);
        assert_eq!(queue.advance_next(true).unwrap().id, 900);

        // Repeat Once (natural vs manual)
        queue.set_repeat_mode(RepeatMode::Once);
        assert_eq!(queue.peek_next(true).unwrap().id, 900);
        assert_eq!(queue.peek_next(false).unwrap().id, 2);
        assert_eq!(queue.advance_next(true).unwrap().id, 900);

        // Shuffle + Repeat All wrap-around
        queue.set_repeat_mode(RepeatMode::All);
        queue.play_shuffled(create_dummy_tracks(4));
        queue.set_repeat_mode(RepeatMode::All);
        for _ in 0..3 {
            let expected = queue.peek_next(true).unwrap().id;
            assert_eq!(queue.advance_next(true).unwrap().id, expected);
        }
        // At last track in shuffle cycle, peek_next(true) wraps to next cycle consistently
        let wrap_expected = queue.peek_next(true).unwrap().id;
        assert_eq!(queue.advance_next(true).unwrap().id, wrap_expected);
    }

    #[test]
    fn test_enqueue_manual_and_batch_ordering() {
        let mut queue = PlaybackQueue::new();
        queue.play_sequential(create_dummy_tracks(5), 0); // Playing 0, context upcoming: 1..4

        let mut next_track = create_dummy_tracks(1).pop().unwrap();
        next_track.id = 100;
        let mut end1 = create_dummy_tracks(1).pop().unwrap();
        end1.id = 200;
        let mut end2 = create_dummy_tracks(1).pop().unwrap();
        end2.id = 300;

        assert!(!queue.enqueue_manual(end1));
        queue.insert_next(next_track);
        assert!(!queue.enqueue_manual(end2));

        // Manual queue order: Play next (100), then Add to queue (200, 300)
        assert_eq!(
            queue
                .manual_upcoming()
                .iter()
                .map(|t| t.id)
                .collect::<Vec<_>>(),
            vec![100, 200, 300]
        );

        // Batch insert_next_many preserves relative order before existing manual items
        let mut b1 = create_dummy_tracks(1).pop().unwrap();
        b1.id = 50;
        let mut b2 = create_dummy_tracks(1).pop().unwrap();
        b2.id = 51;
        assert!(queue.insert_next_many(vec![b1, b2]).is_none());

        // Batch enqueue_manual_many appends at end of manual queue
        let mut e1 = create_dummy_tracks(1).pop().unwrap();
        e1.id = 400;
        let mut e2 = create_dummy_tracks(1).pop().unwrap();
        e2.id = 401;
        assert!(queue.enqueue_manual_many(vec![e1, e2]).is_none());

        assert_eq!(
            queue
                .manual_upcoming()
                .iter()
                .map(|t| t.id)
                .collect::<Vec<_>>(),
            vec![50, 51, 100, 200, 300, 400, 401]
        );

        // Empty queue starts first track immediately and queues remainder
        let mut empty = PlaybackQueue::new();
        let batch = create_dummy_tracks(3);
        let first = empty
            .enqueue_manual_many(batch)
            .expect("should start first");
        assert_eq!(first.id, 0);
        assert_eq!(empty.current_track().unwrap().id, 0);
        assert_eq!(
            empty
                .manual_upcoming()
                .iter()
                .map(|t| t.id)
                .collect::<Vec<_>>(),
            vec![1, 2]
        );
    }

    #[test]
    fn test_clear_finished_after_queue_ends() {
        let mut queue = PlaybackQueue::new();
        queue.set_tracks(create_dummy_tracks(2), Some(1));
        queue.set_context_label(Some("Album".to_string()));
        assert_eq!(queue.current_track().unwrap().id, 1);

        assert!(queue.advance_next(true).is_none());
        queue.clear_finished();
        assert!(queue.current_track().is_none());
        assert!(queue.current_index().is_none());
        assert!(queue.context_upcoming().is_empty());
        assert!(queue.is_empty());
        assert!(queue.context_label().is_none());
    }
}
