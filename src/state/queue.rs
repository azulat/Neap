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

#[derive(Debug, Clone, Default)]
pub struct PlaybackQueue {
    tracks: Vec<Track>,
    current_index: Option<usize>,
    shuffle_indices: Vec<usize>,
    shuffle_pos: usize,
    is_shuffled: bool,
    repeat_mode: RepeatMode,
    history: Vec<usize>,
}

impl PlaybackQueue {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_tracks(&mut self, tracks: Vec<Track>, start_index: Option<usize>) {
        let len = tracks.len();
        self.tracks = tracks;
        self.current_index = start_index;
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
                self.history.push(idx);
            }
        }
    }

    pub fn current_track(&self) -> Option<&Track> {
        self.current_index.and_then(|idx| self.tracks.get(idx))
    }

    pub fn current_index(&self) -> Option<usize> {
        self.current_index
    }

    pub fn tracks(&self) -> &[Track] {
        &self.tracks
    }

    pub fn is_empty(&self) -> bool {
        self.tracks.is_empty()
    }

    pub fn len(&self) -> usize {
        self.tracks.len()
    }

    pub fn is_shuffled(&self) -> bool {
        self.is_shuffled
    }

    pub fn repeat_mode(&self) -> RepeatMode {
        self.repeat_mode
    }

    pub fn set_repeat_mode(&mut self, mode: RepeatMode) {
        self.repeat_mode = mode;
    }

    pub fn set_shuffled(&mut self, shuffled: bool) {
        if self.is_shuffled != shuffled {
            self.toggle_shuffle();
        }
    }

    pub fn cycle_repeat(&mut self) -> RepeatMode {
        self.repeat_mode = self.repeat_mode.next();
        self.repeat_mode
    }

    pub fn toggle_shuffle(&mut self) -> bool {
        self.is_shuffled = !self.is_shuffled;
        if self.is_shuffled {
            self.generate_shuffle(self.current_index);
        } else {
            self.shuffle_indices.clear();
            self.shuffle_indices.shrink_to_fit();
            self.shuffle_pos = 0;
        }
        self.is_shuffled
    }

    fn generate_shuffle(&mut self, anchor_index: Option<usize>) {
        let len = self.tracks.len();
        if len == 0 {
            self.shuffle_indices.clear();
            self.shuffle_pos = 0;
            return;
        }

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

        self.shuffle_indices = indices;
        self.shuffle_pos = 0;
    }

    /// Select the next track in the queue, taking repeat mode and shuffle into account.
    pub fn advance_next(&mut self, is_natural_end: bool) -> Option<&Track> {
        if self.tracks.is_empty() {
            return None;
        }

        if is_natural_end && self.repeat_mode == RepeatMode::Once {
            return self.current_track();
        }

        let next_idx = if self.is_shuffled && !self.shuffle_indices.is_empty() {
            if self.shuffle_pos + 1 < self.shuffle_indices.len() {
                self.shuffle_pos += 1;
                Some(self.shuffle_indices[self.shuffle_pos])
            } else if self.repeat_mode == RepeatMode::All {
                self.generate_shuffle(None);
                self.shuffle_pos = 0;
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
            self.history.push(idx);
            self.tracks.get(idx)
        } else {
            None
        }
    }

    /// Select the previous track in the queue or return to start of current track.
    pub fn advance_previous(&mut self) -> Option<&Track> {
        if self.tracks.is_empty() {
            return None;
        }

        // Pop current track from history if there are previous tracks
        if self.history.len() > 1 {
            self.history.pop();
            let prev_idx = self.history.last().copied()?;
            self.current_index = Some(prev_idx);

            if self.is_shuffled {
                if let Some(pos) = self.shuffle_indices.iter().position(|&x| x == prev_idx) {
                    self.shuffle_pos = pos;
                }
            }

            return self.tracks.get(prev_idx);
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

    /// Insert a track to be played immediately after the current track.
    /// If the queue is empty, sets this track as the current track.
    pub fn insert_next(&mut self, track: Track) {
        if self.tracks.is_empty() || self.current_index.is_none() {
            self.tracks.push(track);
            self.current_index = Some(0);
            if self.is_shuffled {
                self.shuffle_indices = vec![0];
                self.shuffle_pos = 0;
            }
            return;
        }

        let curr = self.current_index.unwrap();
        let insert_idx = curr + 1;
        self.tracks.insert(insert_idx, track);

        // Adjust history indices if any historical items were after curr
        for h in &mut self.history {
            if *h >= insert_idx {
                *h += 1;
            }
        }

        // Adjust shuffle indices
        if self.is_shuffled {
            for idx in &mut self.shuffle_indices {
                if *idx >= insert_idx {
                    *idx += 1;
                }
            }
            // Insert the new track right after current shuffle position
            let next_shuffle_pos = (self.shuffle_pos + 1).min(self.shuffle_indices.len());
            self.shuffle_indices.insert(next_shuffle_pos, insert_idx);
        }
    }

    /// Loads tracks into the queue and starts sequential playback from the specified index.
    /// Disables shuffle mode and resets the history stack to the starting track.
    pub fn play_sequential(&mut self, tracks: Vec<Track>, start_index: usize) -> Option<&Track> {
        self.is_shuffled = false;
        self.shuffle_indices.clear();
        self.shuffle_pos = 0;
        self.tracks = tracks;
        self.history.clear();

        if start_index < self.tracks.len() {
            self.current_index = Some(start_index);
            self.history.push(start_index);
            self.tracks.get(start_index)
        } else {
            self.current_index = None;
            None
        }
    }

    /// Loads tracks into the queue and starts shuffled playback.
    /// Enables shuffle mode, creates a random permutation, and starts on the first randomized track.
    pub fn play_shuffled(&mut self, tracks: Vec<Track>) -> Option<&Track> {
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
        self.history.push(first_idx);
        self.tracks.get(first_idx)
    }

    pub fn play_index(&mut self, index: usize) -> Option<&Track> {
        if index >= self.tracks.len() {
            return None;
        }

        if self.history.last() != Some(&index) {
            self.history.push(index);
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
        assert_eq!(queue.history[0], 1);

        // Playing same track does not push duplicate into history
        queue.play_index(1);
        assert_eq!(queue.history.len(), 1);

        // Playing a different track pushes it
        queue.play_index(2);
        assert_eq!(queue.history.len(), 2);
        assert_eq!(queue.history, vec![1, 2]);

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
}
