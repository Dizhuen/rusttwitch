//! Background workers: 2-worker ThumbnailLoader, Live HLS+Starfish/Desktop player, and IRCv3+7TV chat.

use std::collections::{HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use rusttwitch_core::cache::DiskLruCache;
use rusttwitch_core::http::{HttpClient, HttpRequest};
use rusttwitch_core::irc::{anon_handshake_lines, parse_irc_line, IrcEvent, TwitchWsClient};
use rusttwitch_core::jpeg::{decode_image_rgba, RgbaImage};
use rusttwitch_core::logger;
use rusttwitch_core::models::{CategoryInfo, ChatMessage, StreamInfo};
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
        let mut workers = Vec::with_capacity(2);

        for worker_idx in 0..2 {
            let q = Arc::clone(&queue);
            let inf = Arc::clone(&in_flight);
            let st = Arc::clone(&stop);
            let http_c = Arc::clone(&http);
            let tx_c = tx.clone();
            let dir_c = cache_dir.clone();

            workers.push(thread::spawn(move || {
                let mut disk = if worker_idx == 0 {
                    Some(DiskLruCache::open(dir_c.join("thumbs"), 24 * 1024 * 1024))
                } else {
                    None
                };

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
                        let bytes = if let Some(d) = disk.as_mut() {
                            d.get(&u)
                        } else {
                            None
                        };
                        let raw = match bytes {
                            Some(b) => Some(b),
                            None => http_c
                                .execute(&HttpRequest::get(u.clone()).with_timeout_ms(6_000))
                                .ok()
                                .filter(|r| r.status == 200)
                                .map(|r| {
                                    if let Some(d) = disk.as_mut() {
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

/// Active live stream session (HLS fetcher + Starfish/Desktop decoder + IRCv3 + 7TV).
pub struct ActivePlayback {
    stop: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    hls_handle: Option<JoinHandle<()>>,
    irc_handle: Option<JoinHandle<()>>,
}

impl ActivePlayback {
    pub fn start(
        http: Arc<dyn HttpClient>,
        stream: StreamInfo,
        preferred_quality: String,
        tx: mpsc::Sender<AsyncMsg>,
    ) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let paused = Arc::new(AtomicBool::new(false));

        // 1. Spawn live HLS + Starfish (webOS) / DesktopFfmpegDecoder (host) thread
        let stop_hls = Arc::clone(&stop);
        let paused_hls = Arc::clone(&paused);
        let http_hls = Arc::clone(&http);
        let tx_hls = tx.clone();
        let login = stream.login.clone();
        let hls_handle = thread::spawn(move || {
            run_live_hls_worker(
                http_hls,
                login,
                preferred_quality,
                stop_hls,
                paused_hls,
                tx_hls,
            );
        });

        // 2. Spawn live IRCv3 + 7TV thread (using zero-ring TlsTcpStream)
        let stop_irc = Arc::clone(&stop);
        let http_irc = Arc::clone(&http);
        let tx_irc = tx;
        let ch_login = stream.login.clone();
        let ch_id = stream.broadcaster_id.clone();
        let irc_handle = thread::spawn(move || {
            run_live_irc_worker(http_irc, ch_login, ch_id, stop_irc, tx_irc);
        });

        Self {
            stop,
            paused,
            hls_handle: Some(hls_handle),
            irc_handle: Some(irc_handle),
        }
    }

    pub fn set_paused(&self, p: bool) {
        self.paused.store(p, Ordering::Relaxed);
    }
}

impl Drop for ActivePlayback {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.hls_handle.take() {
            let _ = h.join();
        }
        if let Some(h) = self.irc_handle.take() {
            let _ = h.join();
        }
    }
}

fn run_live_hls_worker(
    http: Arc<dyn HttpClient>,
    login: String,
    preferred_quality: String,
    stop: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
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
    let selected = match select_variant(&variants, &preferred_quality) {
        Some(v) => v.clone(),
        None => {
            let _ = tx.send(AsyncMsg::PlayerStatus("Нет доступных потоков HLS".into()));
            return;
        }
    };

    let names: Vec<String> = variants.iter().map(|v| v.name.clone()).collect();
    let _ = tx.send(AsyncMsg::PlayerQualities(names, selected.name.clone()));
    let _ = tx.send(AsyncMsg::PlayerStatus(format!("LIVE • {}", selected.name)));
    logger::log_line(
        "INFO",
        "player",
        &format!(
            "Selected variant {} ({}x{}@{:.0}) for {}",
            selected.name, selected.width, selected.height, selected.fps, login
        ),
    );

    let use_starfish = StarfishSession::is_available();
    let mut starfish: Option<StarfishSession> = None;
    logger::log_line("INFO", "player", &format!("use_starfish={use_starfish}"));
    let desktop_dec = if !use_starfish {
        DesktopFfmpegDecoder::spawn()
    } else {
        None
    };

    let mut demux = LiveTsDemuxer::new();
    let mut fmp4_demux = LiveFmp4Demuxer::new();
    let mut loaded_map_uri: Option<String> = None;
    let mut samples: Vec<EsSample> = Vec::new();
    let mut v_queue: VecDeque<EsSample> = VecDeque::new();
    let mut a_queue: VecDeque<EsSample> = VecDeque::new();
    let mut wait_for_idr = true;
    let mut last_seq: Option<u64> = None;
    let mut last_play_retry = Instant::now();
    let mut last_paused = false;
    let mut logged_first_frame = false;

    while !stop.load(Ordering::Relaxed) {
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
        if is_paused {
            thread::sleep(Duration::from_millis(25));
            continue;
        }

        let media_resp =
            match http.execute(&HttpRequest::get(selected.url.clone()).with_timeout_ms(8_000)) {
                Ok(r) if r.status == 200 => r,
                Ok(r) => {
                    if r.status == 403 || r.status == 410 {
                        http.reset_connections();
                    }
                    thread::sleep(Duration::from_millis(800));
                    continue;
                }
                Err(_) => {
                    thread::sleep(Duration::from_millis(800));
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
                if let Ok(resp) =
                    http.execute(&HttpRequest::get(map_url.clone()).with_timeout_ms(8_000))
                {
                    if resp.status == 200 && !resp.body.is_empty() {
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
                            // Ad -> live (or mid-roll) init segment change: drop old Starfish
                            // session and rebase PTS so new SPS/PPS & timescale decode cleanly.
                            v_queue.clear();
                            a_queue.clear();
                            fmp4_demux.reset_timeline();
                            starfish = None;
                            wait_for_idr = true;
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
            thread::sleep(Duration::from_millis(500));
            continue;
        }

        // Start near live edge on first join (last 2 segments) for low latency.
        let start_idx = if last_seq.is_none() {
            pl.segments.len().saturating_sub(2)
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
            last_seq = Some(seg.seq);
            fetched_any = true;

            let seg_bytes =
                match http.execute(&HttpRequest::get(seg.url.clone()).with_timeout_ms(8_000)) {
                    Ok(r) if r.status == 200 => r.body,
                    _ => continue,
                };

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
                samples.clear();
                let is_ts = seg_bytes.first().copied() == Some(0x47);
                if seg.discontinuity && starfish.is_some() {
                    logger::log_line(
                        "INFO",
                        "player",
                        "HLS #EXT-X-DISCONTINUITY — resetting Starfish session & waiting for IDR",
                    );
                    v_queue.clear();
                    a_queue.clear();
                    starfish = None;
                    wait_for_idr = true;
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

                for s in samples.drain(..) {
                    match s.kind {
                        EsKind::VideoH264 => {
                            if wait_for_idr {
                                if !s.is_keyframe {
                                    continue;
                                }
                                wait_for_idr = false;
                            }
                            if v_queue.len() < 480 {
                                v_queue.push_back(s);
                            }
                        }
                        EsKind::AudioAac => {
                            if !wait_for_idr && a_queue.len() < 900 {
                                a_queue.push_back(s);
                            }
                        }
                    }
                }

                let (sr, ch) = if is_ts {
                    (demux.audio_sample_rate, demux.audio_channels)
                } else {
                    (fmp4_demux.audio_sample_rate, fmp4_demux.audio_channels)
                };

                // Open Starfish ONLY once we have an IDR video frame ready, and ALWAYS lock
                // AcbAPI display window to 1920x1080 fullscreen so quality switches never shrink/shift.
                if starfish.is_none() && !wait_for_idr && !v_queue.is_empty() {
                    if let Ok(sf) = StarfishSession::open(
                        "org.rusttwitch.app",
                        selected.width.max(1280),
                        selected.height.max(720),
                        selected.fps.max(30.0),
                        sr,
                        ch,
                        1920,
                        1080,
                    ) {
                        starfish = Some(sf);
                    }
                }

                // Drain queues into Starfish with BufferFull backpressure & error recovery
                let mut need_reopen = false;
                if let Some(sf) = starfish.as_mut() {
                    let drain_deadline = Instant::now() + Duration::from_millis(1200);
                    while (!v_queue.is_empty() || !a_queue.is_empty())
                        && !stop.load(Ordering::Relaxed)
                        && Instant::now() < drain_deadline
                    {
                        sf.poll_display();
                        if sf.error_count() > 0 {
                            logger::log_line(
                                "WARN",
                                "player",
                                "Starfish decoder reported error — scheduling clean reopen",
                            );
                            need_reopen = true;
                            break;
                        }
                        if !sf.is_playing()
                            && last_play_retry.elapsed() > Duration::from_millis(250)
                        {
                            sf.play();
                            last_play_retry = Instant::now();
                        }
                        let mut made_progress = false;
                        if let Some(front) = v_queue.front() {
                            if let Ok(true) = sf.feed_packet(&front.data, front.pts_ns, true) {
                                v_queue.pop_front();
                                made_progress = true;
                            }
                        }
                        if let Some(front) = a_queue.front() {
                            if let Ok(true) = sf.feed_packet(&front.data, front.pts_ns, false) {
                                a_queue.pop_front();
                                made_progress = true;
                            }
                        }
                        if !made_progress {
                            thread::sleep(Duration::from_millis(8));
                        }
                    }
                }
                if need_reopen {
                    v_queue.clear();
                    a_queue.clear();
                    fmp4_demux.reset_timeline();
                    starfish = None;
                    wait_for_idr = true;
                }
            }
        }

        // Poll decoded desktop frames while waiting for next playlist tick
        let sleep_ms = if fetched_any { 350 } else { 700 };
        let steps = sleep_ms / 50;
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
            thread::sleep(Duration::from_millis(50));
        }
    }

    drop(starfish);
    drop(desktop_dec);
}

fn run_live_irc_worker(
    http: Arc<dyn HttpClient>,
    channel_login: String,
    broadcaster_id: String,
    stop: Arc<AtomicBool>,
    tx: mpsc::Sender<AsyncMsg>,
) {
    // Load 7TV global + channel emote sets in background
    let mut seventv = SevenTvEmoteSet::fetch_global(http.as_ref());
    seventv.fetch_channel(http.as_ref(), &broadcaster_id);
    if !seventv.emotes.is_empty() {
        let _ = tx.send(AsyncMsg::SevenTvLoaded(seventv.emotes.len()));
    }

    let mut ws = match TwitchWsClient::connect(
        Duration::from_secs(6),
        Some(Duration::from_millis(300)),
    ) {
        Ok(s) => s,
        Err(e) => {
            logger::log_line("WARN", "irc", &format!("IRC WSS connect failed: {e}"));
            return;
        }
    };

    for line in anon_handshake_lines(&channel_login) {
        if ws.send_text(line.trim_end_matches(['\r', '\n'])).is_err() {
            return;
        }
    }
    let _ = tx.send(AsyncMsg::ChatConnected);
    logger::log_line("INFO", "irc", &format!("Connected to Twitch IRC WSS #{channel_login}"));

    let mut msg_count = 0usize;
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
                            // Merge Twitch native emotes with 7TV global + channel emotes
                            msg.spans = seventv.apply_to_spans(&msg.spans, &msg.text);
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
                logger::log_line("INFO", "irc", "IRC WSS closed");
                break;
            }
            Err(e)
                if e.kind() == std::io::ErrorKind::WouldBlock
                    || e.kind() == std::io::ErrorKind::TimedOut =>
            {
                continue;
            }
            Err(e) => {
                logger::log_line("WARN", "irc", &format!("IRC WSS error: {e}"));
                break;
            }
        }
    }
}
