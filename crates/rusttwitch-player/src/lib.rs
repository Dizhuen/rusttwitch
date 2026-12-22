//! Playback state, HLS controller, and bounded desktop ffmpeg RGBA preview decoder.

pub mod demux;
pub mod fmp4;
pub mod hls;

use std::io::{Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::thread::{self, JoinHandle};

pub const PREVIEW_W: u32 = 640;
pub const PREVIEW_H: u32 = 360;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackState {
    Idle,
    Buffering,
    Playing,
    Paused,
    Error,
}

/// Decoded desktop preview RGBA video frame for GLES2 texture upload.
pub struct VideoFrame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Bounded, non-blocking `ffmpeg` subprocess decoder for desktop Xvfb/GLES2 live stream preview.
///
/// Uses a dedicated writer thread (`sync_channel(8)`) and bounded frame channel
/// (`sync_channel(2)`) so a slow decoder can never stall HLS fetching or cause OOM.
pub struct DesktopFfmpegDecoder {
    chunk_tx: Option<mpsc::SyncSender<Vec<u8>>>,
    frame_rx: mpsc::Receiver<VideoFrame>,
    stop: Arc<AtomicBool>,
    child: Option<Child>,
    writer_handle: Option<JoinHandle<()>>,
    reader_handle: Option<JoinHandle<()>>,
}

impl DesktopFfmpegDecoder {
    pub fn spawn() -> Option<Self> {
        let mut child = Command::new("ffmpeg")
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-fflags",
                "+discardcorrupt",
                "-analyzeduration",
                "1000000",
                "-probesize",
                "1500000",
                "-i",
                "pipe:0",
                "-vf",
                &format!("scale={PREVIEW_W}:{PREVIEW_H}"),
                "-r",
                "15",
                "-pix_fmt",
                "rgba",
                "-f",
                "rawvideo",
                "-flush_packets",
                "1",
                "pipe:1",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;

        let mut stdin = child.stdin.take()?;
        let mut stdout = child.stdout.take()?;

        let (chunk_tx, chunk_rx) = mpsc::sync_channel::<Vec<u8>>(8);
        let (frame_tx, frame_rx) = mpsc::sync_channel::<VideoFrame>(2);
        let stop = Arc::new(AtomicBool::new(false));

        let stop_w = Arc::clone(&stop);
        let writer_handle = thread::spawn(move || {
            while let Ok(chunk) = chunk_rx.recv() {
                if stop_w.load(Ordering::Relaxed) {
                    break;
                }
                if stdin.write_all(&chunk).is_err() {
                    break;
                }
            }
        });

        let stop_r = Arc::clone(&stop);
        let reader_handle = thread::spawn(move || {
            let frame_bytes = (PREVIEW_W * PREVIEW_H * 4) as usize;
            let mut buf = vec![0u8; frame_bytes];
            while !stop_r.load(Ordering::Relaxed) {
                if stdout.read_exact(&mut buf).is_err() {
                    break;
                }
                let frame = VideoFrame {
                    width: PREVIEW_W,
                    height: PREVIEW_H,
                    rgba: buf.clone(),
                };
                // Drop frame if UI thread hasn't consumed previous one yet (never OOM).
                let _ = frame_tx.try_send(frame);
            }
        });

        Some(Self {
            chunk_tx: Some(chunk_tx),
            frame_rx,
            stop,
            child: Some(child),
            writer_handle: Some(writer_handle),
            reader_handle: Some(reader_handle),
        })
    }

    /// Non-blocking push of a raw MPEG-TS segment into ffmpeg.
    pub fn push_ts_chunk(&self, bytes: Vec<u8>) {
        if let Some(tx) = &self.chunk_tx {
            let _ = tx.try_send(bytes);
        }
    }

    /// Drains to the freshest available RGBA frame.
    pub fn poll_latest_frame(&self) -> Option<VideoFrame> {
        let mut latest = None;
        while let Ok(f) = self.frame_rx.try_recv() {
            latest = Some(f);
        }
        latest
    }
}

impl Drop for DesktopFfmpegDecoder {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.chunk_tx.take();
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
        if let Some(h) = self.writer_handle.take() {
            let _ = h.join();
        }
        if let Some(h) = self.reader_handle.take() {
            let _ = h.join();
        }
    }
}
