//! Background HLS stream playback worker (Starfish hardware on webOS 3.5 + live decoded GLES2
//! RGBA video preview on Linux desktop) and live Twitch IRCv3 chat worker.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use twitch_chat_7tv::{IrcChatMessage, IrcEvent, anon_handshake_lines, parse_irc_line};
use twitch_media::{
    EsTrack, TsDemuxer, parse_master_m3u8, parse_media_m3u8, resolve_hls_uri, select_webos_variant,
};
use twitch_net::{HttpsClient, build_tls_client_config};
use twitch_webos::StarfishPlayer;

pub const PREVIEW_VIDEO_W: i32 = 640;
pub const PREVIEW_VIDEO_H: i32 = 360;

pub enum PlayerCmd {
    Play {
        channel: String,
        playlist_uri: String,
        width: u32,
        height: u32,
    },
    Stop,
    Shutdown,
}

pub enum PlayerEvent {
    Telemetry {
        video_frames: u64,
        audio_frames: u64,
        bytes_fed: u64,
        segments_loaded: u64,
    },
    VideoFrame {
        width: i32,
        height: i32,
        rgba: Vec<u8>,
    },
    ChatMessage(IrcChatMessage),
    StreamNotice(String),
}

struct DesktopFfmpegDecoder {
    child: Child,
    stdin: Option<std::process::ChildStdin>,
}

impl DesktopFfmpegDecoder {
    fn spawn(ev_tx: mpsc::Sender<PlayerEvent>) -> Option<Self> {
        let mut child = Command::new("ffmpeg")
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "mpegts",
                "-i",
                "pipe:0",
                "-vf",
                &format!("scale={PREVIEW_VIDEO_W}:{PREVIEW_VIDEO_H},fps=15"),
                "-pix_fmt",
                "rgba",
                "-f",
                "rawvideo",
                "pipe:1",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;

        let stdin = child.stdin.take();
        let mut stdout = child.stdout.take()?;
        let frame_bytes = (PREVIEW_VIDEO_W as usize) * (PREVIEW_VIDEO_H as usize) * 4;

        let _ = std::thread::Builder::new()
            .name("rusttwitch-vdec".into())
            .spawn(move || {
                let mut buf = vec![0u8; frame_bytes];
                let frame_interval = Duration::from_millis(66);
                let mut next_frame_at = Instant::now();
                while stdout.read_exact(&mut buf).is_ok() {
                    let now = Instant::now();
                    if now < next_frame_at {
                        std::thread::sleep(next_frame_at - now);
                    }
                    next_frame_at = Instant::now() + frame_interval;
                    if ev_tx
                        .send(PlayerEvent::VideoFrame {
                            width: PREVIEW_VIDEO_W,
                            height: PREVIEW_VIDEO_H,
                            rgba: buf.clone(),
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            });

        Some(Self { child, stdin })
    }

    fn feed_ts(&mut self, data: &[u8]) {
        if let Some(ref mut stdin) = self.stdin
            && stdin.write_all(data).is_err()
        {
            self.stdin = None;
        }
    }
}

impl Drop for DesktopFfmpegDecoder {
    fn drop(&mut self) {
        self.stdin = None;
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub fn spawn_player_worker(
    is_webos: bool,
) -> (mpsc::Sender<PlayerCmd>, mpsc::Receiver<PlayerEvent>) {
    let (cmd_tx, cmd_rx) = mpsc::channel::<PlayerCmd>();
    let (ev_tx, ev_rx) = mpsc::channel::<PlayerEvent>();

    std::thread::Builder::new()
        .name("rusttwitch-hls".into())
        .spawn(move || {
            let http = HttpsClient::new().with_timeout(Duration::from_secs(8));
            let mut starfish = StarfishPlayer::open(is_webos);
            let mut active_media_uri: Option<String> = None;
            let mut last_seq: Option<u64> = None;
            let mut segments_loaded: u64 = 0;
            let mut demux = TsDemuxer::new();
            let mut desktop_dec: Option<DesktopFfmpegDecoder> = None;
            let mut irc_stop: Option<Arc<AtomicBool>> = None;
            let mut next_poll = Instant::now();

            loop {
                while let Ok(cmd) = cmd_rx.try_recv() {
                    match cmd {
                        PlayerCmd::Shutdown => {
                            if let Some(flag) = irc_stop.take() {
                                flag.store(true, Ordering::Relaxed);
                            }
                            drop(desktop_dec);
                            starfish.unload();
                            return;
                        }
                        PlayerCmd::Stop => {
                            if let Some(flag) = irc_stop.take() {
                                flag.store(true, Ordering::Relaxed);
                            }
                            active_media_uri = None;
                            desktop_dec = None;
                            starfish.unload();
                        }
                        PlayerCmd::Play {
                            channel,
                            playlist_uri,
                            width,
                            height,
                        } => {
                            if let Some(flag) = irc_stop.take() {
                                flag.store(true, Ordering::Relaxed);
                            }
                            desktop_dec = None;
                            starfish.unload();
                            demux = TsDemuxer::new();
                            last_seq = None;
                            segments_loaded = 0;

                            if let Err(e) = starfish.load(width, height, 48_000) {
                                twitch_core::rtw_warn!("starfish", "Starfish load error: {e}");
                            }
                            if !is_webos {
                                desktop_dec = DesktopFfmpegDecoder::spawn(ev_tx.clone());
                            }

                            let media_uri = resolve_media_playlist_uri(&http, &playlist_uri);
                            twitch_core::rtw_info!(
                                "hls",
                                "Starting live HLS playback for '{channel}' ({media_uri})"
                            );
                            active_media_uri = Some(media_uri);
                            next_poll = Instant::now();

                            let flag = Arc::new(AtomicBool::new(false));
                            spawn_irc_reader(channel, Arc::clone(&flag), ev_tx.clone());
                            irc_stop = Some(flag);
                        }
                    }
                }

                if let Some(ref uri) = active_media_uri {
                    if Instant::now() >= next_poll {
                        match http.get_any(uri, &[]) {
                            Ok(resp) if resp.status == 200 => {
                                let pl = parse_media_m3u8(&resp.body_text(), uri);
                                let mut fetched_any = false;
                                for seg in &pl.segments {
                                    if last_seq.is_some_and(|prev| seg.sequence <= prev) {
                                        continue;
                                    }
                                    if let Ok(seg_resp) = http.get_any(&seg.uri, &[])
                                        && seg_resp.status == 200
                                    {
                                        if let Some(ref mut dec) = desktop_dec {
                                            dec.feed_ts(&seg_resp.body);
                                        }
                                        let samples = demux.push_bytes(&seg_resp.body);
                                        for s in &samples {
                                            starfish.feed_es(
                                                &s.data,
                                                s.pts_ns,
                                                s.track == EsTrack::VideoH264,
                                            );
                                        }
                                        last_seq = Some(seg.sequence);
                                        segments_loaded += 1;
                                        fetched_any = true;

                                        let tel = starfish.telemetry();
                                        let _ = ev_tx.send(PlayerEvent::Telemetry {
                                            video_frames: tel.video_frames_fed,
                                            audio_frames: tel.audio_frames_fed,
                                            bytes_fed: tel.bytes_fed,
                                            segments_loaded,
                                        });
                                    }
                                }
                                let wait_ms = if fetched_any {
                                    400
                                } else {
                                    ((pl.target_duration_secs * 500.0) as u64).clamp(500, 2000)
                                };
                                next_poll = Instant::now() + Duration::from_millis(wait_ms);
                            }
                            Ok(resp) => {
                                let _ = ev_tx.send(PlayerEvent::StreamNotice(format!(
                                    "HLS HTTP {}",
                                    resp.status
                                )));
                                next_poll = Instant::now() + Duration::from_secs(2);
                            }
                            Err(e) => {
                                twitch_core::rtw_warn!("hls", "Playlist fetch error: {e}");
                                next_poll = Instant::now() + Duration::from_secs(2);
                            }
                        }
                    }
                    std::thread::sleep(Duration::from_millis(25));
                } else {
                    match cmd_rx.recv_timeout(Duration::from_millis(100)) {
                        Ok(PlayerCmd::Shutdown) => return,
                        Ok(PlayerCmd::Play {
                            channel,
                            playlist_uri,
                            width,
                            height,
                        }) => {
                            if let Some(flag) = irc_stop.take() {
                                flag.store(true, Ordering::Relaxed);
                            }
                            desktop_dec = None;
                            starfish.unload();
                            demux = TsDemuxer::new();
                            last_seq = None;
                            segments_loaded = 0;
                            let _ = starfish.load(width, height, 48_000);
                            if !is_webos {
                                desktop_dec = DesktopFfmpegDecoder::spawn(ev_tx.clone());
                            }
                            let media_uri = resolve_media_playlist_uri(&http, &playlist_uri);
                            twitch_core::rtw_info!(
                                "hls",
                                "Starting live HLS playback for '{channel}' ({media_uri})"
                            );
                            active_media_uri = Some(media_uri);
                            next_poll = Instant::now();
                            let flag = Arc::new(AtomicBool::new(false));
                            spawn_irc_reader(channel, Arc::clone(&flag), ev_tx.clone());
                            irc_stop = Some(flag);
                        }
                        Ok(PlayerCmd::Stop) | Err(_) => {}
                    }
                }
            }
        })
        .expect("spawn hls player worker");

    (cmd_tx, ev_rx)
}

fn resolve_media_playlist_uri(http: &HttpsClient, url: &str) -> String {
    if let Ok(resp) = http.get_any(url, &[])
        && resp.status == 200
    {
        let text = resp.body_text();
        if text.contains("#EXT-X-STREAM-INF:") {
            let variants = parse_master_m3u8(&text);
            if let Some(best) = select_webos_variant(&variants, 10_000_000) {
                return resolve_hls_uri(url, &best.uri);
            }
        }
    }
    url.to_owned()
}

fn spawn_irc_reader(channel: String, stop: Arc<AtomicBool>, ev_tx: mpsc::Sender<PlayerEvent>) {
    let _ = std::thread::Builder::new()
        .name("rusttwitch-irc".into())
        .spawn(move || {
            let seed = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.subsec_nanos())
                .unwrap_or(1337);
            let handshake = anon_handshake_lines(&channel, seed);

            if let Ok(addr) = std::env::var("RUSTTWITCH_IRC_ADDR")
                && !addr.trim().is_empty()
            {
                if let Ok(mut tcp) = TcpStream::connect(addr.trim()) {
                    let _ = tcp.set_read_timeout(Some(Duration::from_millis(300)));
                    for line in &handshake {
                        let _ = tcp.write_all(line.as_bytes());
                    }
                    let _ = tcp.flush();
                    read_irc_stream(&mut tcp, &stop, &ev_tx);
                }
                return;
            }

            let Ok(tcp) = TcpStream::connect("irc.chat.twitch.tv:6697") else {
                return;
            };
            let _ = tcp.set_read_timeout(Some(Duration::from_millis(300)));
            let tls_cfg = build_tls_client_config();
            let Ok(sni) = rustls::pki_types::ServerName::try_from("irc.chat.twitch.tv".to_owned())
            else {
                return;
            };
            let Ok(conn) = rustls::ClientConnection::new(tls_cfg, sni) else {
                return;
            };
            let mut stream = rustls::StreamOwned::new(conn, tcp);
            for line in &handshake {
                if stream.write_all(line.as_bytes()).is_err() {
                    return;
                }
            }
            let _ = stream.flush();
            read_irc_stream(&mut stream, &stop, &ev_tx);
        });
}

fn read_irc_stream<S: Read + Write>(
    stream: &mut S,
    stop: &AtomicBool,
    ev_tx: &mpsc::Sender<PlayerEvent>,
) {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    while !stop.load(Ordering::Relaxed) {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => match parse_irc_line(&line) {
                Some(IrcEvent::Ping(token)) => {
                    let pong = format!("PONG :{token}\r\n");
                    let _ = reader.get_mut().write_all(pong.as_bytes());
                    let _ = reader.get_mut().flush();
                }
                Some(IrcEvent::Chat(msg)) => {
                    if ev_tx.send(PlayerEvent::ChatMessage(msg)).is_err() {
                        break;
                    }
                }
                _ => {}
            },
            Err(ref e)
                if e.kind() == std::io::ErrorKind::WouldBlock
                    || e.kind() == std::io::ErrorKind::TimedOut => {}
            Err(_) => break,
        }
    }
}
