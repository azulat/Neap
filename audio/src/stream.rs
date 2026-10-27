//! Progressive audio stream buffering with HTTP Range random access.
//!
//! Allows starting playback immediately once the initial audio frames are received,
//! while continuing to download the remainder of the track in the background using
//! a quality-aware sliding window to cap memory usage strictly.
//! Also provides instant random-access seeking by maintaining a pinned initial
//! header (SEEKTABLE / metadata) and requesting HTTP Range streams for distant jumps.

use std::io::{Read, Result, Seek, SeekFrom};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;
use symphonia::core::io::MediaSource;

struct BufferInner {
    /// Pinned initial stream header (e.g. first 512 KB) containing metadata and seek tables.
    header: Vec<u8>,
    header_cap: usize,

    /// Active sliding window of downloaded audio data.
    window_offset: u64,
    window: Vec<u8>,
    keep_behind_bytes: usize,

    total_len: Option<u64>,
    seek_request: Option<u64>,
    is_finished: bool,
    is_aborted: bool,
    error: Option<String>,
    active_writers: usize,
    reader_pos: u64,
}

pub struct StreamBufferWriter {
    inner: Arc<(Mutex<BufferInner>, Condvar)>,
    seek_notify: Arc<tokio::sync::Notify>,
}

impl Clone for StreamBufferWriter {
    fn clone(&self) -> Self {
        let (lock, _) = &*self.inner;
        {
            let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
            guard.active_writers += 1;
        }
        Self {
            inner: self.inner.clone(),
            seek_notify: self.seek_notify.clone(),
        }
    }
}

impl Drop for StreamBufferWriter {
    fn drop(&mut self) {
        let (lock, cvar) = &*self.inner;
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        guard.active_writers = guard.active_writers.saturating_sub(1);
        if guard.active_writers == 0 && !guard.is_finished {
            guard.is_finished = true;
            cvar.notify_all();
        }
    }
}

impl StreamBufferWriter {
    pub fn append(&self, chunk: &[u8]) {
        let (lock, cvar) = &*self.inner;
        {
            let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());

            // If we are streaming from start (window_offset == 0) and header is not full, fill header
            if guard.window_offset == 0 && guard.header.len() < guard.header_cap {
                let needed = guard.header_cap - guard.header.len();
                let take = chunk.len().min(needed);
                guard.header.extend_from_slice(&chunk[..take]);
            }

            guard.window.extend_from_slice(chunk);
        }
        cvar.notify_all();
    }

    pub fn finish(&self) {
        let (lock, cvar) = &*self.inner;
        {
            let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
            guard.is_finished = true;
        }
        cvar.notify_all();
    }

    pub fn abort(&self) {
        let (lock, cvar) = &*self.inner;
        {
            let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
            guard.is_aborted = true;
            guard.is_finished = true;
        }
        cvar.notify_all();
        self.seek_notify.notify_waiters();
    }

    pub fn fail(&self, err: String) {
        let (lock, cvar) = &*self.inner;
        {
            let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
            guard.error = Some(err);
            guard.is_finished = true;
        }
        cvar.notify_all();
        self.seek_notify.notify_waiters();
    }

    pub fn current_len(&self) -> usize {
        let (lock, _) = &*self.inner;
        let guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        guard.window.len()
    }

    pub fn is_finished(&self) -> bool {
        let (lock, _) = &*self.inner;
        lock.lock().unwrap_or_else(|e| e.into_inner()).is_finished
    }

    pub fn is_aborted(&self) -> bool {
        let (lock, _) = &*self.inner;
        lock.lock().unwrap_or_else(|e| e.into_inner()).is_aborted
    }

    /// Return how many unconsumed bytes have been downloaded ahead of the reader position in the active window.
    pub fn buffered_ahead(&self) -> usize {
        let (lock, _) = &*self.inner;
        let guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        let window_end = guard.window_offset + guard.window.len() as u64;
        if window_end >= guard.reader_pos {
            (window_end - guard.reader_pos) as usize
        } else {
            0
        }
    }

    pub fn wait_for_bytes(&self, count: usize) {
        let (lock, cvar) = &*self.inner;
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        while guard.window.len() < count && !guard.is_finished && !guard.is_aborted {
            guard = cvar.wait(guard).unwrap_or_else(|e| e.into_inner());
        }
    }

    pub fn get_buffered_data(&self) -> Vec<u8> {
        let (lock, _) = &*self.inner;
        lock.lock()
            .unwrap_or_else(|e| e.into_inner())
            .window
            .clone()
    }

    /// Retrieve and clear any pending range seek request from the reader.
    pub fn take_seek_request(&self) -> Option<u64> {
        let (lock, _) = &*self.inner;
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        guard.seek_request.take()
    }

    pub fn has_seek_request(&self) -> bool {
        let (lock, _) = &*self.inner;
        let guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        guard.seek_request.is_some()
    }

    /// Reposition the active sliding window to a new byte offset (e.g. after an HTTP Range response).
    pub fn reset_window(&self, offset: u64) {
        let (lock, cvar) = &*self.inner;
        {
            let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
            guard.window_offset = offset;
            guard.window.clear();
            guard.seek_request = None;
            guard.is_finished = false;
        }
        cvar.notify_all();
    }

    /// Access the async notification handle used to immediately wake the background download loop on seek.
    pub fn seek_notify(&self) -> Arc<tokio::sync::Notify> {
        self.seek_notify.clone()
    }
}

pub struct StreamReader {
    inner: Arc<(Mutex<BufferInner>, Condvar)>,
    seek_notify: Arc<tokio::sync::Notify>,
    position: u64,
}

impl StreamReader {
    pub fn new(total_len: Option<u64>, keep_behind_bytes: usize) -> (StreamBufferWriter, Self) {
        let header_cap = total_len
            .map(|l| (l as usize).min(512 * 1024))
            .unwrap_or(512 * 1024);
        let initial_cap = total_len.unwrap_or(512 * 1024).min(2 * 1024 * 1024) as usize;

        let inner = Arc::new((
            Mutex::new(BufferInner {
                header: Vec::with_capacity(header_cap),
                header_cap,
                window_offset: 0,
                window: Vec::with_capacity(initial_cap),
                keep_behind_bytes,
                total_len,
                seek_request: None,
                is_finished: false,
                is_aborted: false,
                error: None,
                active_writers: 1,
                reader_pos: 0,
            }),
            Condvar::new(),
        ));
        let seek_notify = Arc::new(tokio::sync::Notify::new());

        (
            StreamBufferWriter {
                inner: inner.clone(),
                seek_notify: seek_notify.clone(),
            },
            Self {
                inner,
                seek_notify,
                position: 0,
            },
        )
    }

    pub fn clone_stream(&self) -> Self {
        Self {
            inner: self.inner.clone(),
            seek_notify: self.seek_notify.clone(),
            position: 0,
        }
    }
}

impl Read for StreamReader {
    fn read(&mut self, buf: &mut [u8]) -> Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }

        let (lock, cvar) = &*self.inner;
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());

        loop {
            if guard.is_aborted {
                return Ok(0);
            }

            let pos = self.position;

            // 1. Can we satisfy from pinned header?
            if (pos as usize) < guard.header.len() {
                let h_pos = pos as usize;
                let available = guard.header.len() - h_pos;
                let to_read = buf.len().min(available);
                buf[..to_read].copy_from_slice(&guard.header[h_pos..h_pos + to_read]);
                self.position += to_read as u64;
                guard.reader_pos = self.position;
                return Ok(to_read);
            }

            // 2. Can we satisfy from active sliding window?
            if pos >= guard.window_offset && pos < guard.window_offset + guard.window.len() as u64 {
                let offset_in_window = (pos - guard.window_offset) as usize;
                let available = guard.window.len() - offset_in_window;
                let to_read = buf.len().min(available);
                buf[..to_read]
                    .copy_from_slice(&guard.window[offset_in_window..offset_in_window + to_read]);
                self.position += to_read as u64;
                guard.reader_pos = self.position;

                // Compact window behind reader position if it exceeds keep_behind_bytes.
                // Never compact/drain if the stream fits within normal memory bounds (<= 35 MB) or if finished;
                // keeping the full stream in memory enables transparent random-access seeks across MP4 sample tables
                // and FLAC headers without false EOF errors or needing repeated HTTP Range requests.
                let fits_in_memory = guard
                    .total_len
                    .map(|l| l <= 35 * 1024 * 1024)
                    .unwrap_or(guard.window.len() < 35 * 1024 * 1024);
                if !guard.is_finished
                    && !fits_in_memory
                    && guard.reader_pos > guard.window_offset + guard.keep_behind_bytes as u64
                {
                    let discard =
                        (guard.reader_pos - guard.window_offset - guard.keep_behind_bytes as u64)
                            as usize;
                    if discard >= 256 * 1024 {
                        guard.window.drain(0..discard);
                        guard.window_offset += discard as u64;
                    }
                }
                return Ok(to_read);
            }

            // Reader is outside currently available buffer.
            guard.reader_pos = self.position;

            if guard.is_finished {
                if let Some(ref err) = guard.error {
                    return Err(std::io::Error::other(err.clone()));
                }
                // If pos was drained behind window_offset, request range seek backwards
                if pos < guard.window_offset {
                    if guard.seek_request.is_none() {
                        guard.seek_request = Some(pos);
                        self.seek_notify.notify_waiters();
                        cvar.notify_all();
                    }
                    let (new_guard, _) = cvar
                        .wait_timeout(guard, Duration::from_millis(100))
                        .unwrap_or_else(|e| e.into_inner());
                    guard = new_guard;
                    continue;
                }
                return Ok(0);
            }

            // If the position is a distant jump (not just slightly ahead of current window end),
            // trigger an HTTP Range seek request to reposition the background stream.
            let window_end = guard.window_offset + guard.window.len() as u64;
            let is_nearby_forward =
                self.position >= window_end && self.position < window_end + 256 * 1024;

            if !is_nearby_forward && guard.seek_request.is_none() {
                guard.seek_request = Some(self.position);
                self.seek_notify.notify_waiters();
                cvar.notify_all();
            }

            // Wait with a timeout (100ms) to prevent freezing and ensure abort reactivity
            let (new_guard, _) = cvar
                .wait_timeout(guard, Duration::from_millis(100))
                .unwrap_or_else(|e| e.into_inner());
            guard = new_guard;
        }
    }
}

impl Seek for StreamReader {
    fn seek(&mut self, pos: SeekFrom) -> Result<u64> {
        let (lock, cvar) = &*self.inner;
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());

        let total_buffered = guard.window_offset + guard.window.len() as u64;
        let new_pos = match pos {
            SeekFrom::Start(offset) => offset as i64,
            SeekFrom::Current(offset) => self.position as i64 + offset,
            SeekFrom::End(offset) => {
                let len = guard.total_len.unwrap_or(total_buffered) as i64;
                len + offset
            }
        };

        if new_pos < 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "invalid seek to negative position",
            ));
        }

        self.position = new_pos as u64;
        guard.reader_pos = self.position;

        let window_end = guard.window_offset + guard.window.len() as u64;
        let in_header = (self.position as usize) < guard.header.len();
        let in_window = self.position >= guard.window_offset && self.position < window_end;

        if !in_header
            && !in_window
            && (self.position < guard.window_offset || self.position >= window_end + 256 * 1024)
        {
            guard.seek_request = Some(self.position);
            self.seek_notify.notify_waiters();
            cvar.notify_all();
        }

        Ok(self.position)
    }
}

impl MediaSource for StreamReader {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        let (lock, _) = &*self.inner;
        let guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .total_len
            .or(Some(guard.window_offset + guard.window.len() as u64))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_stream_buffer_progressive_read() {
        let (writer, mut reader) = StreamReader::new(Some(100), 512 * 1024);

        let t = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(20));
            writer.append(b"hello ");
            std::thread::sleep(std::time::Duration::from_millis(20));
            writer.append(b"world!");
            writer.finish();
        });

        let mut out = String::new();
        let mut buf = [0u8; 4];
        loop {
            let n = reader.read(&mut buf).unwrap();
            if n == 0 {
                break;
            }
            out.push_str(std::str::from_utf8(&buf[..n]).unwrap());
        }

        t.join().unwrap();
        assert_eq!(out, "hello world!");
    }

    #[test]
    fn test_stream_buffer_drop_prevents_deadlock() {
        let (writer, mut reader) = StreamReader::new(Some(100), 512 * 1024);
        writer.append(b"part1");
        drop(writer);

        let mut buf = [0u8; 10];
        let n = reader.read(&mut buf).expect("read should not deadlock");
        assert_eq!(&buf[..n], b"part1");
        let n_eof = reader
            .read(&mut buf)
            .expect("subsequent read should return EOF");
        assert_eq!(n_eof, 0);
    }

    #[test]
    fn test_stream_buffer_forward_and_backward_seek() {
        let (writer, mut reader) = StreamReader::new(Some(2000), 512 * 1024);

        // Initially 100 bytes downloaded
        let initial_chunk = vec![0x42u8; 100];
        writer.append(&initial_chunk);

        // Seek forward past currently buffered data (e.g. to byte 500)
        let new_pos = reader.seek(SeekFrom::Start(500)).unwrap();
        assert_eq!(new_pos, 500);

        // Background thread appends data reaching up to byte 600
        let t = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(30));
            let chunk2 = vec![0x77u8; 500]; // 100 + 500 = 600 bytes
            writer.append(&chunk2);
            writer.finish();
        });

        let mut buf = [0u8; 10];
        let n = reader
            .read(&mut buf)
            .expect("read after forward seek should succeed");
        assert_eq!(n, 10);
        assert_eq!(buf, [0x77u8; 10]);
        assert_eq!(reader.position, 510);

        // Now seek backward to byte 10
        let back_pos = reader.seek(SeekFrom::Start(10)).unwrap();
        assert_eq!(back_pos, 10);
        let n_back = reader
            .read(&mut buf)
            .expect("backward seek read should succeed");
        assert_eq!(n_back, 10);
        assert_eq!(buf, [0x42u8; 10]);

        t.join().unwrap();
    }

    #[test]
    fn test_stream_buffer_abort_unblocks_waiting_reader() {
        let (writer, mut reader) = StreamReader::new(Some(1000), 512 * 1024);
        let writer_clone = writer.clone();

        let t = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(50));
            writer_clone.abort();
        });

        // Reader tries to read when no data has been appended yet; abort() must wake it immediately
        let mut buf = [0u8; 10];
        let n = reader
            .read(&mut buf)
            .expect("read should return Ok(0) on abort");
        assert_eq!(n, 0);

        t.join().unwrap();
    }

    #[test]
    fn test_stream_buffer_range_seek_request_and_reset_window() {
        let (writer, mut reader) = StreamReader::new(Some(10_000_000), 512 * 1024);

        // Append initial header
        writer.append(&vec![0xAAu8; 1024]);
        assert!(!writer.has_seek_request());

        // Seek far forward to byte 5,000,000 (outside header and initial window)
        let _ = reader.seek(SeekFrom::Start(5_000_000)).unwrap();
        assert_eq!(writer.take_seek_request(), Some(5_000_000));

        // Background worker responds by resetting window at 5_000_000 and appending chunk
        writer.reset_window(5_000_000);
        writer.append(&vec![0xBBu8; 1024]);

        let mut buf = [0u8; 4];
        let n = reader.read(&mut buf).unwrap();
        assert_eq!(n, 4);
        assert_eq!(buf, [0xBBu8; 4]);
        assert_eq!(reader.position, 5_000_004);

        // Seek back to header (byte 100) - satisfied instantly from pinned header!
        let _ = reader.seek(SeekFrom::Start(100)).unwrap();
        let n2 = reader.read(&mut buf).unwrap();
        assert_eq!(n2, 4);
        assert_eq!(buf, [0xAAu8; 4]);
    }
}
