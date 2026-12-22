//! Background workers:
//! - 2-worker Thumbnail & Emote Loader (24 MB disk cache)
//! - Decoupled 2-thread Zero-Stutter HLS Prefetcher + Dedicated 8ms Starfish Feeder
//! - Live WSS IRCv3 Chat with non-blocking 7TV global + channel emote hot-loading

use std::collections::{HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex, RwLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use rusttwitch_core::cache::DiskLruCache;
use rusttwitch_core::http::{HttpClient, HttpRequest};
use rusttwitch_core::irc::{anon_handshake_lines, parse_irc_line, IrcEvent, TwitchWsClient};
use rusttwitch_core::jpeg::{decode_image_rgba, RgbaImage};
use rusttwitch_core::logger;
use rusttwitch_core::models::{AuthTokens, CategoryInfo, ChatMessage, DeviceCodeInfo, StreamInfo};
use rusttwitch_core::seventv::SevenTvEmoteSet;
use rusttwitch_core::twitch;
use rusttwitch_player::demux::{EsKind, EsSample, LiveTsDemuxer};
use rusttwitch_player::fmp4::LiveFmp4Demuxer;
use rusttwitch_player::hls::{parse_master_playlist, parse_media_playlist, select_variant};
use rusttwitch_player::{DesktopFfmpegDecoder, VideoFrame};
use rusttwitch_webos::starfish::StarfishSession;

pub enum AsyncMsg {
    TopStreams(Result<Vec<StreamInfo>, String>),
    Categories(Result<Vec<CategoryInfo>, String>),
    CategoryStreams(String, Result<Vec<StreamInfo>, String>),
    SearchResults(Result<Vec<StreamInfo>, String>),
    FollowingStreams(Result<Vec<StreamInfo>, String>),
    PlayerQualities(Vec<String>, String),
    PlayerStatus(String),
    ChatConnected,
    ChatMessage(ChatMessage),
    SevenTvLoaded(usize),
    VideoFrame(VideoFrame),
    AuthDeviceCode(DeviceCodeInfo),
    AuthStatus(String),
    AuthSuccess(AuthTokens),
    AuthExpired,
}

/// Starts a background Twitch OAuth 2.0 Device Code Flow worker (`twitch.tv/activate`).
pub fn spawn_device_auth_worker(
    http: Arc<dyn HttpClient>,
    client_id: String,
    stop: Arc<AtomicBool>,
    tx: mpsc::Sender<AsyncMsg>,
) {
    thread::spawn(move || {
        let cid = if client_id.trim().is_empty() {
            twitch::TV_OAUTH_CLIENT_ID.to_string()
        } else {
            client_id.trim().to_string()
        };
        match twitch::start_device_code_flow(http.as_ref(), &cid) {
            Ok(info) => {
                logger::log_line(
                    "INFO",
                    "auth",
                    &format!("Twitch DCF code issued: {} ({})", info.user_code, info.verification_uri),
                );
                let device_code = info.device_code.clone();
                let mut interval_secs = info.interval.max(4);
                let deadline = Instant::now() + Duration::from_secs(info.expires_in.min(1800));
                let _ = tx.send(AsyncMsg::AuthDeviceCode(info));

                while !stop.load(Ordering::Relaxed) && Instant::now() < deadline {
                    for _ in 0..(interval_secs * 4) {
                        if stop.load(Ordering::Relaxed) {
                            return;
                        }
                        thread::sleep(Duration::from_millis(250));
                    }
                    if stop.load(Ordering::Relaxed) {
                        return;
                    }
                    match twitch::poll_device_code_token(http.as_ref(), &cid, &device_code) {
                        Ok(twitch::DevicePollResult::Authorized(tokens)) => {
                            logger::log_line(
                                "INFO",
                                "auth",
                                &format!("Twitch DCF authorized as @{}", tokens.user_login),
                            );
                            let _ = tx.send(AsyncMsg::AuthSuccess(tokens));
                            return;
                        }
                        Ok(twitch::DevicePollResult::SlowDown) => {
                            interval_secs = (interval_secs + 2).min(15);
                        }
                        Ok(twitch::DevicePollResult::Expired) => {
                            let _ = tx.send(AsyncMsg::AuthExpired);
                            return;
                        }
                        Ok(twitch::DevicePollResult::Pending) => {}
                        Err(e) => {
                            logger::log_line("WARN", "auth", &format!("DCF poll error: {e}"));
                        }
                    }
                }
                if !stop.load(Ordering::Relaxed) {
                    let _ = tx.send(AsyncMsg::AuthExpired);
                }
            }
            Err(e) => {
                logger::log_line("WARN", "auth", &format!("DCF start failed: {e}"));
                let _ = tx.send(AsyncMsg::AuthStatus(format!("Auth error: {e}")));
            }
        }
    });
}

/// Hard-capped 2-worker thumbnail & emote loader with 24 MB disk cache (AGENTS.md Invariant #3.4).
pub struct ThumbnailLoader {
    queue: Arc<(Mutex<VecDeque<String>>, Condvar)>,
    in_flight: Arc<Mutex<HashSet<String>>>,
    stop: Arc<AtomicBool>,
    workers: Vec<JoinHandle<()>>,
}

impl ThumbnailLoader {
    pub fn start(
        http: Arc<dyn HttpClient>,
        cache_dir: PathBuf,
        tx: mpsc::Sender<(String, RgbaImage)>,
    ) -> Self {
        let queue = Arc::new((Mutex::new(VecDeque::<String>::new()), Condvar::new()));
        let in_flight = Arc::new(Mutex::new(HashSet::<String>::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let disk_shared = Arc::new(Mutex::new(DiskLruCache::open(
            cache_dir.join("thumbs"),
            24 * 1024 * 1024,
        )));
        let mut workers = Vec::with_capacity(2);

        for _worker_idx in 0..2 {
            let q = Arc::clone(&queue);
            let inf = Arc::clone(&in_flight);
            let st = Arc::clone(&stop);
            let http_c = Arc::clone(&http);
            let tx_c = tx.clone();
            let disk = Arc::clone(&disk_shared);

            workers.push(thread::spawn(move || {
                loop {
                    let url = {
                        let (lock, cv) = &*q;
                        let mut guard = match lock.lock() {
                            Ok(g) => g,
                            Err(_) => return,
                        };
                        while guard.is_empty() && !st.load(Ordering::Relaxed) {
                            guard = match cv.wait(guard) {
                                Ok(g) => g,
                                Err(_) => return,
                            };
                        }
                        if st.load(Ordering::Relaxed) {
                            return;
                        }
                        guard.pop_front()
                    };

                    if let Some(u) = url {
                        let bytes = disk.lock().ok().and_then(|mut d| d.get(&u));
                        let raw = match bytes {
                            Some(b) => Some(b),
                            None => http_c
                                .execute(&HttpRequest::get(u.clone()).with_timeout_ms(6_000))
                                .ok()
                                .filter(|r| r.status == 200)
                                .map(|r| {
                                    if let Ok(mut d) = disk.lock() {
                                        d.put(&u, &r.body);
                                    }
                                    r.body
                                }),
                        };
                        if let Some(data) = raw {
                            if let Some(img) = decode_image_rgba(&data, 320, 180) {
                                let _ = tx_c.send((u.clone(), img));
                            }
                        }
                        if let Ok(mut guard) = inf.lock() {
                            guard.remove(&u);
                        }
                    }
                }
            }));
        }

        Self {
            queue,
            in_flight,
            stop,
            workers,
        }
    }

    pub fn request(&self, url: &str) {
        if url.is_empty() {
            return;
        }
        if let Ok(mut inf) = self.in_flight.lock() {
            if !inf.insert(url.to_string()) {
                return;
            }
        }
        let (lock, cv) = &*self.queue;
        if let Ok(mut q) = lock.lock() {
            q.push_back(url.to_string());
            cv.notify_one();
        }
    }

    pub fn clear_pending(&self) {
        let (lock, _) = &*self.queue;
        if let Ok(mut q) = lock.lock() {
            q.clear();
        }
        if let Ok(mut inf) = self.in_flight.lock() {
            inf.clear();
        }
    }
}

impl Drop for ThumbnailLoader {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.queue.1.notify_all();
        for w in self.workers.drain(..) {
            let _ = w.join();
        }
    }
}

/// Demuxed segment payload sent from HLS Prefetcher Thread -> Dedicated Starfish Feeder Thread.
struct SegmentBatch {
    reset_decoder: bool,
    width: u32,
    height: u32,
    fps: f32,
    audio_sample_rate: u32,
    audio_channels: u32,
    samples: Vec<EsSample>,
}

/// Active live stream session (Decoupled HLS Prefetcher + 8ms Starfish Feeder + IRCv3 + 7TV).
pub struct ActivePlayback {
    stop: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    video_area: Arc<Mutex<(i32, i32, i32, i32)>>,
    area_dirty: Arc<AtomicBool>,
    volume_pct: Arc<AtomicU8>,
    volume_dirty: Arc<AtomicBool>,
    hls_handle: Option<JoinHandle<()>>,
    feeder_handle: Option<JoinHandle<()>>,
    irc_handle: Option<JoinHandle<()>>,
}

impl ActivePlayback {
    #[allow(clippy::too_many_arguments)]
    pub fn start(
        http: Arc<dyn HttpClient>,
        stream: StreamInfo,
        preferred_quality: String,
        prefer_60fps: bool,
        initial_area: (i32, i32, i32, i32),
        initial_volume_pct: u8,
        seventv_enabled: bool,
        low_latency: bool,
        tx: mpsc::Sender<AsyncMsg>,
    ) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let paused = Arc::new(AtomicBool::new(false));
        let video_area = Arc::new(Mutex::new(initial_area));
        let area_dirty = Arc::new(AtomicBool::new(false));
        let volume_pct = Arc::new(AtomicU8::new(initial_volume_pct.min(100)));
        let volume_dirty = Arc::new(AtomicBool::new(initial_volume_pct < 100));

        let use_starfish = StarfishSession::is_available();
        let (batch_tx, batch_rx) = mpsc::sync_channel::<SegmentBatch>(6);

        // 1. Dedicated HLS Prefetcher + Demuxer thread (never blocks on Starfish!)
        let stop_hls = Arc::clone(&stop);
        let paused_hls = Arc::clone(&paused);
        let http_hls = Arc::clone(&http);
        let tx_hls = tx.clone();
        let login = stream.login.clone();
        let hls_handle = thread::spawn(move || {
            run_hls_prefetch_worker(
                http_hls,
                login,
                preferred_quality,
                prefer_60fps,
                low_latency,
                use_starfish,
                stop_hls,
                paused_hls,
                batch_tx,
                tx_hls,
            );
        });

        // 2. Dedicated 8ms Starfish Hardware Feeder thread (never blocks on HTTP!)
        let feeder_handle = if use_starfish {
            let stop_f = Arc::clone(&stop);
            let paused_f = Arc::clone(&paused);
            let area_f = Arc::clone(&video_area);
            let dirty_f = Arc::clone(&area_dirty);
            let vol_f = Arc::clone(&volume_pct);
            let vol_dirty_f = Arc::clone(&volume_dirty);
            Some(thread::spawn(move || {
                run_starfish_feeder_worker(
                    stop_f,
                    paused_f,
                    area_f,
                    dirty_f,
                    vol_f,
                    vol_dirty_f,
                    batch_rx,
                );
            }))
        } else {
            drop(batch_rx);
            None
        };

        // 3. Live IRCv3 + non-blocking 7TV thread
        let stop_irc = Arc::clone(&stop);
        let http_irc = Arc::clone(&http);
        let tx_irc = tx;
        let ch_login = stream.login.clone();
        let ch_id = stream.broadcaster_id.clone();
        let irc_handle = thread::spawn(move || {
            run_live_irc_worker(http_irc, ch_login, ch_id, seventv_enabled, stop_irc, tx_irc);
        });

        Self {
            stop,
            paused,
            video_area,
            area_dirty,
            volume_pct,
            volume_dirty,
            hls_handle: Some(hls_handle),
            feeder_handle,
            irc_handle: Some(irc_handle),
        }
    }

    pub fn set_paused(&self, p: bool) {
        self.paused.store(p, Ordering::Relaxed);
    }

    /// Updates the Starfish hardware video plane rectangle live (without reopening Starfish).
    pub fn set_video_area(&self, x: i32, y: i32, w: i32, h: i32) {
        if let Ok(mut g) = self.video_area.lock() {
            if *g != (x, y, w, h) {
                *g = (x, y, w, h);
                self.area_dirty.store(true, Ordering::Release);
            }
        }
    }

    /// Updates per-pipeline Starfish audio volume live (0..=100%, used by Sleep Mode ceiling & fade-out).
    pub fn set_volume(&self, volume_pct: u8) {
        let clamped = volume_pct.min(100);
        if self.volume_pct.swap(clamped, Ordering::AcqRel) != clamped {
            self.volume_dirty.store(true, Ordering::Release);
        }
    }
}

impl Drop for ActivePlayback {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.feeder_handle.take() {
            let _ = h.join();
        }
        if let Some(h) = self.hls_handle.take() {
            let _ = h.join();
        }
        if let Some(h) = self.irc_handle.take() {
            let _ = h.join();
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn run_hls_prefetch_worker(
    http: Arc<dyn HttpClient>,
    login: String,
    preferred_quality: String,
    prefer_60fps: bool,
    low_latency: bool,
    use_starfish: bool,
    stop: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    batch_tx: mpsc::SyncSender<SegmentBatch>,
    tx: mpsc::Sender<AsyncMsg>,
) {
    let _ = tx.send(AsyncMsg::PlayerStatus(format!("Usher token: {login}...")));
    let pat = match twitch::fetch_playback_access_token(http.as_ref(), &login) {
        Ok(p) => p,
        Err(e) => {
            logger::log_line("ERROR", "player", &format!("PAT failed for {login}: {e}"));
            let _ = tx.send(AsyncMsg::PlayerStatus(format!("Ошибка токена: {e}")));
            return;
        }
    };

    let master_resp =
        match http.execute(&HttpRequest::get(pat.master_playlist_url.clone()).with_timeout_ms(10_000))
        {
            Ok(r) if r.status == 200 => r,
            Ok(r) => {
                let _ = tx.send(AsyncMsg::PlayerStatus(format!("Usher HTTP {}", r.status)));
                return;
            }
            Err(e) => {
                let _ = tx.send(AsyncMsg::PlayerStatus(format!("Usher error: {e}")));
                return;
            }
        };

    let master_text = match master_resp.text() {
        Ok(t) => t,
        Err(_) => return,
    };
    let variants = parse_master_playlist(&master_text, &pat.master_playlist_url);
    let mut selected = match select_variant(&variants, &preferred_quality, prefer_60fps) {
        Some(v) => v.clone(),
        None => {
            let _ = tx.send(AsyncMsg::PlayerStatus("Нет доступных потоков HLS".into()));
            return;
        }
    };

    // Pass ACTUAL stream dimensions (clamped only to >=320x180) so webOS Starfish & AcbAPI
    // scale 360p/480p/720p/1080p cleanly to 100% fullscreen without shrinking!
    let stream_w = selected.width.max(320);
    let stream_h = selected.height.max(180);
    let stream_fps = selected.fps.max(24.0);

    let names: Vec<String> = variants.iter().map(|v| v.name.clone()).collect();
    let _ = tx.send(AsyncMsg::PlayerQualities(names, selected.name.clone()));
    let _ = tx.send(AsyncMsg::PlayerStatus(format!("LIVE • {}", selected.name)));
    logger::log_line(
        "INFO",
        "player",
        &format!(
            "Selected variant {} ({}x{}@{:.0}) for {} (use_starfish={})",
            selected.name, stream_w, stream_h, stream_fps, login, use_starfish
        ),
    );

    let desktop_dec = if !use_starfish {
        DesktopFfmpegDecoder::spawn()
    } else {
        None
    };

    let mut demux = LiveTsDemuxer::new();
    let mut fmp4_demux = LiveFmp4Demuxer::new();
    let mut loaded_map_uri: Option<String> = None;
    let mut pending_reset = false;
    let mut last_seq: Option<u64> = None;
    let mut logged_first_frame = false;
    let mut auth_err_streak = 0u32;

    while !stop.load(Ordering::Relaxed) {
        if paused.load(Ordering::Relaxed) {
            thread::sleep(Duration::from_millis(30));
            continue;
        }

        let media_resp =
            match http.execute(&HttpRequest::get(selected.url.clone()).with_timeout_ms(8_000)) {
                Ok(r) if r.status == 200 => {
                    auth_err_streak = 0;
                    r
                }
                Ok(r) => {
                    if r.status == 403 || r.status == 410 {
                        auth_err_streak += 1;
                        http.reset_connections();
                        // Refresh expired Usher PlaybackAccessToken automatically during long sessions.
                        if auth_err_streak >= 3 {
                            auth_err_streak = 0;
                            if let Ok(new_pat) = twitch::fetch_playback_access_token(http.as_ref(), &login) {
                                if let Ok(mr) = http.execute(&HttpRequest::get(new_pat.master_playlist_url.clone()).with_timeout_ms(10_000)) {
                                    if mr.status == 200 {
                                        if let Ok(mt) = mr.text() {
                                            let vars = parse_master_playlist(&mt, &new_pat.master_playlist_url);
                                            if let Some(v) = select_variant(&vars, &selected.name, prefer_60fps) {
                                                logger::log_line("INFO", "player", "Refreshed expired Usher HLS token seamlessly");
                                                selected = v.clone();
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    thread::sleep(Duration::from_millis(500));
                    continue;
                }
                Err(_) => {
                    thread::sleep(Duration::from_millis(500));
                    continue;
                }
            };

        let m3u8 = match media_resp.text() {
            Ok(t) => t,
            Err(_) => continue,
        };
        let pl = parse_media_playlist(&m3u8, &selected.url);
        if let Some(ref map_url) = pl.map_uri {
            if loaded_map_uri.as_deref() != Some(map_url.as_str()) {
                let mut map_resp = None;
                for attempt in 0..2 {
                    if let Ok(r) = http.execute(&HttpRequest::get(map_url.clone()).with_timeout_ms(8_000)) {
                        if r.status == 200 && !r.body.is_empty() {
                            map_resp = Some(r);
                            break;
                        }
                    }
                    if attempt == 0 {
                        thread::sleep(Duration::from_millis(120));
                    }
                }
                if let Some(resp) = map_resp {
                    if true {
                        let is_transition = loaded_map_uri.is_some();
                        let ok = fmp4_demux.parse_init(&resp.body);
                        logger::log_line(
                            "INFO",
                            "player",
                            &format!(
                                "Loaded CMAF init segment ({}B, tracks_ok={ok}, transition={is_transition})",
                                resp.body.len()
                            ),
                        );
                        if is_transition {
                            fmp4_demux.reset_timeline();
                            pending_reset = true;
                        }
                        if let Some(dec) = &desktop_dec {
                            dec.push_ts_chunk(resp.body);
                        }
                        loaded_map_uri = Some(map_url.clone());
                    }
                }
            }
        }
        if pl.segments.is_empty() {
            thread::sleep(Duration::from_millis(350));
            continue;
        }

        // Join near live edge: 2 segments (low latency) or 4 segments (extra smooth buffer).
        let edge_keep = if low_latency { 2 } else { 4 };
        let start_idx = if last_seq.is_none() {
            pl.segments.len().saturating_sub(edge_keep)
        } else {
            0
        };

        let mut fetched_any = false;
        for seg in &pl.segments[start_idx..] {
            if stop.load(Ordering::Relaxed) || paused.load(Ordering::Relaxed) {
                break;
            }
            if let Some(prev) = last_seq {
                if seg.seq <= prev {
                    continue;
                }
            }

            let mut seg_bytes_opt = None;
            for attempt in 0..2 {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                match http.execute(&HttpRequest::get(seg.url.clone()).with_timeout_ms(8_000)) {
                    Ok(r) if r.status == 200 && !r.body.is_empty() => {
                        seg_bytes_opt = Some(r.body);
                        break;
                    }
                    _ if attempt == 0 => {
                        thread::sleep(Duration::from_millis(120));
                    }
                    _ => {}
                }
            }
            let Some(seg_bytes) = seg_bytes_opt else {
                last_seq = Some(seg.seq);
                continue;
            };
            last_seq = Some(seg.seq);
            fetched_any = true;

            if let Some(dec) = &desktop_dec {
                dec.push_ts_chunk(seg_bytes.clone());
                if let Some(frame) = dec.poll_latest_frame() {
                    if !logged_first_frame {
                        logged_first_frame = true;
                        logger::log_line(
                            "INFO",
                            "player",
                            &format!("First desktop video frame {}x{}", frame.width, frame.height),
                        );
                    }
                    let _ = tx.send(AsyncMsg::VideoFrame(frame));
                }
            }

            if use_starfish {
                let mut samples = Vec::with_capacity(256);
                let is_ts = seg_bytes.first().copied() == Some(0x47);
                let reset = pending_reset;
                pending_reset = false;
                if seg.discontinuity {
                    // Only rebase PTS monotonically — do NOT tear down Starfish unless #EXT-X-MAP changed!
                    if is_ts {
                        demux.on_discontinuity(&mut samples);
                        samples.clear();
                    } else {
                        fmp4_demux.on_discontinuity();
                    }
                }

                if is_ts {
                    demux.push_ts(&seg_bytes, &mut samples);
                    demux.flush(&mut samples);
                } else if fmp4_demux.is_initialized() {
                    fmp4_demux.parse_segment(&seg_bytes, &mut samples);
                }

                if !samples.is_empty() || reset {
                    let (sr, ch) = if is_ts {
                        (demux.audio_sample_rate, demux.audio_channels)
                    } else {
                        (fmp4_demux.audio_sample_rate, fmp4_demux.audio_channels)
                    };
                    let mut batch = SegmentBatch {
                        reset_decoder: reset,
                        width: stream_w,
                        height: stream_h,
                        fps: stream_fps,
                        audio_sample_rate: sr,
                        audio_channels: ch,
                        samples,
                    };
                    // Non-blocking retry send so we always respect `stop` immediately
                    loop {
                        if stop.load(Ordering::Relaxed) {
                            break;
                        }
                        match batch_tx.try_send(batch) {
                            Ok(()) => break,
                            Err(mpsc::TrySendError::Full(b)) => {
                                batch = b;
                                thread::sleep(Duration::from_millis(15));
                            }
                            Err(mpsc::TrySendError::Disconnected(_)) => return,
                        }
                    }
                }
            }
        }

        // Short poll cadence so new 2s HLS segments are fetched immediately without starving Starfish.
        let sleep_ms = if fetched_any { 80 } else { 360 };
        let steps = sleep_ms / 40;
        for _ in 0..steps {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            if let Some(dec) = &desktop_dec {
                if let Some(frame) = dec.poll_latest_frame() {
                    if !logged_first_frame {
                        logged_first_frame = true;
                        logger::log_line(
                            "INFO",
                            "player",
                            &format!("First desktop video frame {}x{}", frame.width, frame.height),
                        );
                    }
                    let _ = tx.send(AsyncMsg::VideoFrame(frame));
                }
            }
            thread::sleep(Duration::from_millis(40));
        }
    }

    drop(desktop_dec);
}

/// Dedicated 8ms Starfish hardware feeder thread — zero HTTP blocking, audio-first draining,
/// live `AcbAPI_setDisplayWindow` updates, and automatic discontinuity/error recovery.
fn run_starfish_feeder_worker(
    stop: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    video_area: Arc<Mutex<(i32, i32, i32, i32)>>,
    area_dirty: Arc<AtomicBool>,
    volume_pct: Arc<AtomicU8>,
    volume_dirty: Arc<AtomicBool>,
    batch_rx: mpsc::Receiver<SegmentBatch>,
) {
    let mut starfish: Option<StarfishSession> = None;
    let mut v_queue: VecDeque<EsSample> = VecDeque::with_capacity(600);
    let mut a_queue: VecDeque<EsSample> = VecDeque::with_capacity(1200);
    let mut wait_for_idr = true;
    let mut last_paused = false;
    let mut last_play_retry = Instant::now();
    let mut stream_meta: Option<(u32, u32, f32, u32, u32)> = None;
    let mut clock_ns: i64 = 0;

    while !stop.load(Ordering::Relaxed) {
        // 1. Handle pause/resume state
        let is_paused = paused.load(Ordering::Relaxed);
        if is_paused != last_paused {
            last_paused = is_paused;
            if let Some(sf) = starfish.as_mut() {
                if is_paused {
                    sf.pause();
                } else {
                    sf.play();
                }
            }
        }

        // 2. Apply live AcbAPI display window & Starfish volume updates
        if area_dirty.swap(false, Ordering::AcqRel) {
            if let Some(sf) = starfish.as_mut() {
                if let Ok(a) = video_area.lock() {
                    sf.set_display_window(a.0, a.1, a.2, a.3);
                }
            }
        }
        if volume_dirty.swap(false, Ordering::AcqRel) {
            if let Some(sf) = starfish.as_mut() {
                let v = volume_pct.load(Ordering::Acquire);
                let _ = sf.set_volume(v);
            }
        }

        // 3. Drain all prefetched demuxed batches non-blockingly into local packet queues
        loop {
            match batch_rx.try_recv() {
                Ok(batch) => {
                    stream_meta = Some((
                        batch.width,
                        batch.height,
                        batch.fps,
                        batch.audio_sample_rate,
                        batch.audio_channels,
                    ));
                    if batch.reset_decoder && starfish.is_some() {
                        logger::log_line(
                            "INFO",
                            "player",
                            "Discontinuity / init change — cleanly reopening Starfish & waiting for IDR",
                        );
                        v_queue.clear();
                        a_queue.clear();
                        starfish = None;
                        clock_ns = 0;
                        wait_for_idr = true;
                    }
                    for s in batch.samples {
                        match s.kind {
                            EsKind::VideoH264 => {
                                if wait_for_idr {
                                    if !s.is_keyframe {
                                        continue;
                                    }
                                    wait_for_idr = false;
                                }
                                if v_queue.len() < 600 {
                                    v_queue.push_back(s);
                                }
                            }
                            EsKind::AudioAac => {
                                if !wait_for_idr && a_queue.len() < 1200 {
                                    a_queue.push_back(s);
                                }
                            }
                        }
                    }
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    drop(starfish);
                    return;
                }
            }
        }

        if is_paused {
            if let Some(sf) = starfish.as_mut() {
                sf.poll_display();
            }
            thread::sleep(Duration::from_millis(25));
            continue;
        }

        // 4. Open Starfish once an IDR keyframe is queued, using ACTUAL stream resolution + area
        if starfish.is_none() && !wait_for_idr && !v_queue.is_empty() {
            if let Some((w, h, fps, sr, ch)) = stream_meta {
                let area = video_area
                    .lock()
                    .map(|g| *g)
                    .unwrap_or((0, 0, 1280, 720));
                if let Ok(mut sf) = StarfishSession::open(
                    "org.rusttwitch.app",
                    w,
                    h,
                    fps,
                    sr,
                    ch,
                    area,
                ) {
                    let v = volume_pct.load(Ordering::Acquire);
                    if v < 100 {
                        let _ = sf.set_volume(v);
                    }
                    starfish = Some(sf);
                    last_play_retry = Instant::now();
                }
            }
        }

        // 5. Continuous 8ms Starfish feed tick: poll_display + audio-first drain + video drain
        let mut need_reopen = false;
        if let Some(sf) = starfish.as_mut() {
            sf.poll_display();
            if sf.error_count() > 0 {
                logger::log_line("WARN", "player", "Starfish decoder error — reopening session");
                need_reopen = true;
            } else {
                if !sf.is_playing() && last_play_retry.elapsed() > Duration::from_millis(250) {
                    sf.play();
                    last_play_retry = Instant::now();
                }
                // Update playback clock from Starfish SF_EVENT_FRAME_READY
                let hw_frame_ns = sf.last_frame_ns();
                let hw_started = hw_frame_ns >= 0;
                if hw_started {
                    clock_ns = hw_frame_ns;
                }
                // Tight sliding feed window (3.0s steady-state, 4.0s startup) + chronological A/V interleaving
                // prevents multi-second audio lead and Starfish ES buffer oscillation / micro-stutter.
                let feed_limit_ns = clock_ns.saturating_add(if hw_started {
                    3_000_000_000
                } else {
                    4_000_000_000
                });
                let mut a_full = false;
                let mut v_full = false;
                let mut fed = 0usize;
                while !(a_full && v_full) && fed < 64 {
                    let a_pts = if a_full {
                        None
                    } else {
                        a_queue
                            .front()
                            .filter(|p| p.pts_ns <= feed_limit_ns)
                            .map(|p| p.pts_ns)
                    };
                    let v_pts = if v_full {
                        None
                    } else {
                        v_queue
                            .front()
                            .filter(|p| p.pts_ns <= feed_limit_ns)
                            .map(|p| p.pts_ns)
                    };
                    let pick_audio = match (a_pts, v_pts) {
                        (Some(ap), Some(vp)) => ap <= vp,
                        (Some(_), None) => true,
                        (None, Some(_)) => false,
                        (None, None) => break,
                    };
                    if pick_audio {
                        let front = a_queue.front().unwrap();
                        match sf.feed_packet(&front.data, front.pts_ns, false) {
                            Ok(true) => {
                                a_queue.pop_front();
                                fed += 1;
                            }
                            Ok(false) => a_full = true,
                            Err(_) => {
                                need_reopen = true;
                                break;
                            }
                        }
                    } else {
                        let front = v_queue.front().unwrap();
                        match sf.feed_packet(&front.data, front.pts_ns, true) {
                            Ok(true) => {
                                v_queue.pop_front();
                                fed += 1;
                            }
                            Ok(false) => v_full = true,
                            Err(_) => {
                                need_reopen = true;
                                break;
                            }
                        }
                    }
                }
            }
        }

        if need_reopen {
            v_queue.clear();
            a_queue.clear();
            starfish = None;
            clock_ns = 0;
            wait_for_idr = true;
        }

        thread::sleep(Duration::from_millis(8));
    }

    drop(starfish);
}

fn run_live_irc_worker(
    http: Arc<dyn HttpClient>,
    channel_login: String,
    broadcaster_id: String,
    seventv_enabled: bool,
    stop: Arc<AtomicBool>,
    tx: mpsc::Sender<AsyncMsg>,
) {
    // Load 7TV global + channel emotes in parallel background thread so IRC connects in <0.5s!
    let seventv = Arc::new(RwLock::new(SevenTvEmoteSet::default()));
    let seventv_bg = if seventv_enabled {
        let stv = Arc::clone(&seventv);
        let http_7tv = Arc::clone(&http);
        let tx_7tv = tx.clone();
        let stop_7tv = Arc::clone(&stop);
        let ch_id = broadcaster_id;
        Some(thread::spawn(move || {
            let mut set = SevenTvEmoteSet::fetch_global(http_7tv.as_ref());
            if stop_7tv.load(Ordering::Relaxed) {
                return;
            }
            let global_cnt = set.emotes.len();
            if global_cnt > 0 {
                if let Ok(mut g) = stv.write() {
                    *g = set.clone();
                }
                let _ = tx_7tv.send(AsyncMsg::SevenTvLoaded(global_cnt));
            }
            set.fetch_channel(http_7tv.as_ref(), &ch_id);
            if !stop_7tv.load(Ordering::Relaxed) && set.emotes.len() > global_cnt {
                let total = set.emotes.len();
                if let Ok(mut g) = stv.write() {
                    *g = set;
                }
                let _ = tx_7tv.send(AsyncMsg::SevenTvLoaded(total));
            }
        }))
    } else {
        None
    };

    let mut msg_count = 0usize;
    let mut backoff_ms = 2_000u64;
    while !stop.load(Ordering::Relaxed) {
        let mut ws = match TwitchWsClient::connect(
            Duration::from_secs(6),
            Some(Duration::from_millis(300)),
        ) {
            Ok(s) => {
                backoff_ms = 2_000;
                s
            }
            Err(e) => {
                logger::log_line("WARN", "irc", &format!("IRC WSS connect failed: {e}"));
                for _ in 0..(backoff_ms / 250) {
                    if stop.load(Ordering::Relaxed) {
                        break;
                    }
                    thread::sleep(Duration::from_millis(250));
                }
                backoff_ms = (backoff_ms * 2).min(8_000);
                continue;
            }
        };

        let mut handshake_ok = true;
        for line in anon_handshake_lines(&channel_login) {
            if ws.send_text(line.trim_end_matches(['\r', '\n'])).is_err() {
                handshake_ok = false;
                break;
            }
        }
        if !handshake_ok {
            continue;
        }
        let _ = tx.send(AsyncMsg::ChatConnected);
        logger::log_line("INFO", "irc", &format!("Connected to Twitch IRC WSS #{channel_login}"));

        while !stop.load(Ordering::Relaxed) {
            match ws.read_text() {
                Ok(Some(payload)) => {
                    for raw_line in payload.split("\r\n") {
                        if raw_line.is_empty() {
                            continue;
                        }
                        match parse_irc_line(raw_line) {
                            IrcEvent::Ping(tok) => {
                                let _ = ws.send_text(&format!("PONG :{tok}"));
                            }
                            IrcEvent::Message(mut msg) => {
                                if seventv_enabled {
                                    if let Ok(g) = seventv.read() {
                                        msg.spans = g.apply_to_spans(&msg.spans, &msg.text);
                                    }
                                }
                                msg_count += 1;
                                if msg_count == 1 {
                                    logger::log_line(
                                        "INFO",
                                        "irc",
                                        &format!("First live chat msg from {}: {}", msg.author, msg.text),
                                    );
                                }
                                let _ = tx.send(AsyncMsg::ChatMessage(msg));
                            }
                            IrcEvent::Connected => {
                                let _ = tx.send(AsyncMsg::ChatConnected);
                            }
                            _ => {}
                        }
                    }
                }
                Ok(None) => {
                    logger::log_line("INFO", "irc", "IRC WSS closed — reconnecting");
                    break;
                }
                Err(e)
                    if e.kind() == std::io::ErrorKind::WouldBlock
                        || e.kind() == std::io::ErrorKind::TimedOut =>
                {
                    continue;
                }
                Err(e) => {
                    logger::log_line("WARN", "irc", &format!("IRC WSS error: {e} — reconnecting"));
                    break;
                }
            }
        }
        if !stop.load(Ordering::Relaxed) {
            for _ in 0..(backoff_ms / 250) {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                thread::sleep(Duration::from_millis(250));
            }
            backoff_ms = (backoff_ms * 2).min(8_000);
        }
    }

    if let Some(h) = seventv_bg {
        let _ = h.join();
    }
}
