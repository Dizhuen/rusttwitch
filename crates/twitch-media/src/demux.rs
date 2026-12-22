//! HLS Media Playlist parser & pure-Rust MPEG-TS (H.264 + AAC) elementary stream demuxer.
//!
//! Zero external crate dependencies — designed for LG webOS 3.5 Starfish `BUFFERSTREAM` hardware
//! decode (`feed()` expects Annex-B H.264 / ADTS AAC with 90 kHz -> nanosecond PTS/DTS).

use std::collections::HashMap;

pub const TS_PACKET_SIZE: usize = 188;
pub const TS_SYNC_BYTE: u8 = 0x47;
pub const STREAM_TYPE_H264: u8 = 0x1B;
pub const STREAM_TYPE_AAC_ADTS: u8 = 0x0F;

#[derive(Clone, Debug, PartialEq)]
pub struct HlsSegment {
    pub sequence: u64,
    pub duration_secs: f32,
    pub uri: String,
    pub discontinuity: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MediaPlaylist {
    pub media_sequence: u64,
    pub target_duration_secs: f32,
    pub end_list: bool,
    pub segments: Vec<HlsSegment>,
}

/// Resolves a relative HLS URI against its playlist `base_url`.
pub fn resolve_hls_uri(base_url: &str, uri: &str) -> String {
    let trimmed = uri.trim();
    if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
        return trimmed.to_owned();
    }
    let no_query = base_url.split(['?', '#']).next().unwrap_or(base_url);
    if trimmed.starts_with('/') {
        if let Some(scheme_end) = no_query.find("://") {
            let after_scheme = &no_query[scheme_end + 3..];
            let host_end = after_scheme
                .find('/')
                .map(|i| scheme_end + 3 + i)
                .unwrap_or(no_query.len());
            return format!("{}{}", &no_query[..host_end], trimmed);
        }
        return trimmed.to_owned();
    }
    match no_query.rfind('/') {
        Some(slash) => format!("{}{}", &no_query[..=slash], trimmed),
        None => trimmed.to_owned(),
    }
}

/// Parses an HLS media playlist (`.m3u8`) into ordered segments with resolved URIs.
pub fn parse_media_m3u8(m3u8: &str, base_url: &str) -> MediaPlaylist {
    let mut playlist = MediaPlaylist {
        target_duration_secs: 2.0,
        ..Default::default()
    };
    let mut next_seq = 0u64;
    let mut pending_dur: Option<f32> = None;
    let mut pending_disc = false;

    for raw in m3u8.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(val) = line.strip_prefix("#EXT-X-MEDIA-SEQUENCE:") {
            if let Ok(seq) = val.trim().parse::<u64>() {
                playlist.media_sequence = seq;
                next_seq = seq;
            }
        } else if let Some(val) = line.strip_prefix("#EXT-X-TARGETDURATION:") {
            if let Ok(d) = val.trim().parse::<f32>()
                && d.is_finite()
                && d > 0.0
            {
                playlist.target_duration_secs = d;
            }
        } else if line == "#EXT-X-DISCONTINUITY" {
            pending_disc = true;
        } else if line == "#EXT-X-ENDLIST" {
            playlist.end_list = true;
        } else if let Some(val) = line.strip_prefix("#EXTINF:") {
            let dur_str = val.split(',').next().unwrap_or("2.0").trim();
            let dur = dur_str
                .parse::<f32>()
                .ok()
                .filter(|d| d.is_finite() && *d > 0.0)
                .unwrap_or(2.0);
            pending_dur = Some(dur);
        } else if !line.starts_with('#') {
            let duration_secs = pending_dur.take().unwrap_or(playlist.target_duration_secs);
            let uri = resolve_hls_uri(base_url, line);
            playlist.segments.push(HlsSegment {
                sequence: next_seq,
                duration_secs,
                uri,
                discontinuity: pending_disc,
            });
            pending_disc = false;
            next_seq = next_seq.saturating_add(1);
        }
    }
    playlist
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EsTrack {
    VideoH264,
    AudioAac,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EsSample {
    pub track: EsTrack,
    pub pts_ns: u64,
    pub dts_ns: u64,
    pub is_keyframe: bool,
    pub data: Vec<u8>,
}

#[derive(Default)]
struct PesAccum {
    buf: Vec<u8>,
    active: bool,
}

/// Pure-Rust MPEG-TS demuxer extracting H.264 Annex-B video & AAC ADTS audio ES samples.
#[derive(Default)]
pub struct TsDemuxer {
    pmt_pid: Option<u16>,
    video_pid: Option<u16>,
    audio_pid: Option<u16>,
    pes: HashMap<u16, PesAccum>,
    remainder: Vec<u8>,
}

impl TsDemuxer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn video_pid(&self) -> Option<u16> {
        self.video_pid
    }

    pub fn audio_pid(&self) -> Option<u16> {
        self.audio_pid
    }

    /// Feeds raw MPEG-TS segment bytes and returns all completed H.264/AAC ES samples.
    pub fn push_bytes(&mut self, chunk: &[u8]) -> Vec<EsSample> {
        let mut out = Vec::new();
        self.remainder.extend_from_slice(chunk);

        let mut pos = 0usize;
        while pos + TS_PACKET_SIZE <= self.remainder.len() {
            if self.remainder[pos] != TS_SYNC_BYTE {
                pos += 1;
                continue;
            }
            let pkt = self.remainder[pos..pos + TS_PACKET_SIZE].to_vec();
            self.process_packet(&pkt, &mut out);
            pos += TS_PACKET_SIZE;
        }
        if pos > 0 {
            self.remainder.drain(..pos);
        }
        out
    }

    /// Flushes any buffered PES payloads at the end of a segment or stream.
    pub fn flush(&mut self) -> Vec<EsSample> {
        let mut out = Vec::new();
        let pids: Vec<u16> = self.pes.keys().copied().collect();
        for pid in pids {
            if let Some(sample) = self.emit_pes(pid) {
                out.push(sample);
            }
        }
        out
    }

    fn process_packet(&mut self, pkt: &[u8], out: &mut Vec<EsSample>) {
        let pusi = (pkt[1] & 0x40) != 0;
        let pid = ((u16::from(pkt[1] & 0x1F)) << 8) | u16::from(pkt[2]);
        let afc = (pkt[3] >> 4) & 0x03;

        if afc == 0 || afc == 2 {
            return;
        }
        let mut offset = 4usize;
        if afc == 3 {
            let af_len = usize::from(pkt[4]);
            offset = 5 + af_len;
        }
        if offset >= TS_PACKET_SIZE {
            return;
        }
        let payload = &pkt[offset..];

        if pid == 0x0000 {
            self.parse_pat(payload, pusi);
            return;
        }
        if Some(pid) == self.pmt_pid {
            self.parse_pmt(payload, pusi);
            return;
        }
        if Some(pid) == self.video_pid || Some(pid) == self.audio_pid {
            if pusi {
                if let Some(sample) = self.emit_pes(pid) {
                    out.push(sample);
                }
                let acc = self.pes.entry(pid).or_default();
                acc.buf.clear();
                acc.buf.extend_from_slice(payload);
                acc.active = true;
            } else if let Some(acc) = self.pes.get_mut(&pid)
                && acc.active
                && acc.buf.len() + payload.len() <= 4 * 1024 * 1024
            {
                acc.buf.extend_from_slice(payload);
            }
        }
    }

    fn parse_pat(&mut self, payload: &[u8], pusi: bool) {
        let start = if pusi {
            if payload.is_empty() {
                return;
            }
            1 + usize::from(payload[0])
        } else {
            0
        };
        if start + 8 > payload.len() {
            return;
        }
        let sec = &payload[start..];
        if sec[0] != 0x00 {
            return;
        }
        let sec_len = ((usize::from(sec[1] & 0x0F)) << 8) | usize::from(sec[2]);
        let end = (3 + sec_len).min(sec.len()).saturating_sub(4);
        let mut i = 8usize;
        while i + 4 <= end {
            let prog_num = (u16::from(sec[i]) << 8) | u16::from(sec[i + 1]);
            let pid = ((u16::from(sec[i + 2] & 0x1F)) << 8) | u16::from(sec[i + 3]);
            if prog_num != 0 {
                self.pmt_pid = Some(pid);
                break;
            }
            i += 4;
        }
    }

    fn parse_pmt(&mut self, payload: &[u8], pusi: bool) {
        let start = if pusi {
            if payload.is_empty() {
                return;
            }
            1 + usize::from(payload[0])
        } else {
            0
        };
        if start + 12 > payload.len() {
            return;
        }
        let sec = &payload[start..];
        if sec[0] != 0x02 {
            return;
        }
        let sec_len = ((usize::from(sec[1] & 0x0F)) << 8) | usize::from(sec[2]);
        let prog_info_len = ((usize::from(sec[10] & 0x0F)) << 8) | usize::from(sec[11]);
        let end = (3 + sec_len).min(sec.len()).saturating_sub(4);
        let mut i = 12 + prog_info_len;
        while i + 5 <= end {
            let stream_type = sec[i];
            let es_pid = ((u16::from(sec[i + 1] & 0x1F)) << 8) | u16::from(sec[i + 2]);
            let es_info_len = ((usize::from(sec[i + 3] & 0x0F)) << 8) | usize::from(sec[i + 4]);
            match stream_type {
                STREAM_TYPE_H264 => self.video_pid = Some(es_pid),
                STREAM_TYPE_AAC_ADTS => self.audio_pid = Some(es_pid),
                _ => {}
            }
            i += 5 + es_info_len;
        }
    }

    fn emit_pes(&mut self, pid: u16) -> Option<EsSample> {
        let acc = self.pes.get_mut(&pid)?;
        if !acc.active || acc.buf.len() < 9 {
            acc.buf.clear();
            acc.active = false;
            return None;
        }
        let raw = std::mem::take(&mut acc.buf);
        acc.active = false;

        if raw[0] != 0x00 || raw[1] != 0x00 || raw[2] != 0x01 {
            return None;
        }
        let pts_dts_flags = (raw[7] >> 6) & 0x03;
        let hdr_data_len = usize::from(raw[8]);
        let es_start = 9 + hdr_data_len;
        if es_start >= raw.len() {
            return None;
        }
        let pts_90k = if pts_dts_flags >= 2 && raw.len() >= 14 {
            parse_ts_33(&raw[9..14])
        } else {
            0
        };
        let dts_90k = if pts_dts_flags == 3 && raw.len() >= 19 {
            parse_ts_33(&raw[14..19])
        } else {
            pts_90k
        };
        let pts_ns = pts_90k.saturating_mul(1_000_000) / 90;
        let dts_ns = dts_90k.saturating_mul(1_000_000) / 90;
        let data = raw[es_start..].to_vec();

        let track = if Some(pid) == self.video_pid {
            EsTrack::VideoH264
        } else {
            EsTrack::AudioAac
        };
        let is_keyframe = match track {
            EsTrack::VideoH264 => has_h264_idr_or_sps(&data),
            EsTrack::AudioAac => true,
        };

        Some(EsSample {
            track,
            pts_ns,
            dts_ns,
            is_keyframe,
            data,
        })
    }
}

fn parse_ts_33(b: &[u8]) -> u64 {
    let p0 = u64::from((b[0] >> 1) & 0x07) << 30;
    let p1 = u64::from(b[1]) << 22;
    let p2 = u64::from((b[2] >> 1) & 0x7F) << 15;
    let p3 = u64::from(b[3]) << 7;
    let p4 = u64::from((b[4] >> 1) & 0x7F);
    p0 | p1 | p2 | p3 | p4
}

fn has_h264_idr_or_sps(data: &[u8]) -> bool {
    let mut i = 0usize;
    while i + 4 < data.len() {
        if data[i] == 0 && data[i + 1] == 0 {
            let (nal_idx, step) = if data[i + 2] == 1 {
                (i + 3, 3)
            } else if data[i + 2] == 0 && data[i + 3] == 1 {
                (i + 4, 4)
            } else {
                i += 1;
                continue;
            };
            if nal_idx < data.len() {
                let nal_type = data[nal_idx] & 0x1F;
                if nal_type == 5 || nal_type == 7 {
                    return true;
                }
            }
            i += step;
        } else {
            i += 1;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_ts_pkt(pid: u16, pusi: bool, payload: &[u8]) -> [u8; TS_PACKET_SIZE] {
        let mut pkt = [0xFFu8; TS_PACKET_SIZE];
        pkt[0] = TS_SYNC_BYTE;
        pkt[1] = (if pusi { 0x40 } else { 0 }) | ((pid >> 8) as u8 & 0x1F);
        pkt[2] = (pid & 0xFF) as u8;
        pkt[3] = 0x10;
        let n = payload.len().min(TS_PACKET_SIZE - 4);
        pkt[4..4 + n].copy_from_slice(&payload[..n]);
        pkt
    }

    #[test]
    fn parses_media_m3u8_and_resolves_relative_uris() {
        let m3u8 = "#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-TARGETDURATION:2\n#EXT-X-MEDIA-SEQUENCE:42\n#EXTINF:2.000,\nseg_42.ts\n#EXT-X-DISCONTINUITY\n#EXTINF:1.950,\n/live/seg_43.ts\n";
        let pl = parse_media_m3u8(
            m3u8,
            "https://video-edge.ttvnw.net/v1/playlist/index.m3u8?a=1",
        );
        assert_eq!(pl.media_sequence, 42);
        assert_eq!(pl.segments.len(), 2);
        assert_eq!(
            pl.segments[0].uri,
            "https://video-edge.ttvnw.net/v1/playlist/seg_42.ts"
        );
        assert_eq!(pl.segments[0].sequence, 42);
        assert!(!pl.segments[0].discontinuity);
        assert_eq!(
            pl.segments[1].uri,
            "https://video-edge.ttvnw.net/live/seg_43.ts"
        );
        assert_eq!(pl.segments[1].sequence, 43);
        assert!(pl.segments[1].discontinuity);
    }

    #[test]
    fn demuxes_pat_pmt_and_h264_keyframe_with_pts() {
        let mut stream = Vec::new();
        let pat = [
            0x00, 0x00, 0xB0, 0x0D, 0x00, 0x01, 0xC1, 0x00, 0x00, 0x00, 0x01, 0xE1, 0x00, 0x00,
            0x00, 0x00, 0x00,
        ];
        stream.extend_from_slice(&make_ts_pkt(0x0000, true, &pat));

        let pmt = [
            0x00,
            0x02,
            0xB0,
            0x17,
            0x00,
            0x01,
            0xC1,
            0x00,
            0x00,
            0xE1,
            0x01,
            0xF0,
            0x00,
            STREAM_TYPE_H264,
            0xE1,
            0x01,
            0xF0,
            0x00,
            STREAM_TYPE_AAC_ADTS,
            0xE1,
            0x02,
            0xF0,
            0x00,
            0x00,
            0x00,
            0x00,
            0x00,
        ];
        stream.extend_from_slice(&make_ts_pkt(0x0100, true, &pmt));

        let mut pv = vec![0x00, 0x00, 0x01, 0xE0, 0x00, 0x00, 0x80, 0x80, 0x05];
        let pts: u64 = 90_000;
        pv.push(0x21 | ((((pts >> 30) & 0x07) as u8) << 1));
        pv.push(((pts >> 22) & 0xFF) as u8);
        pv.push(0x01 | ((((pts >> 15) & 0x7F) as u8) << 1));
        pv.push(((pts >> 7) & 0xFF) as u8);
        pv.push(0x01 | (((pts & 0x7F) as u8) << 1));
        pv.extend_from_slice(&[0x00, 0x00, 0x00, 0x01, 0x65, 0x88, 0x84]);
        stream.extend_from_slice(&make_ts_pkt(0x0101, true, &pv));

        let mut demux = TsDemuxer::new();
        let mut samples = demux.push_bytes(&stream);
        samples.extend(demux.flush());

        assert_eq!(demux.video_pid(), Some(0x0101));
        assert_eq!(demux.audio_pid(), Some(0x0102));
        assert_eq!(samples.len(), 1);
        assert_eq!(samples[0].track, EsTrack::VideoH264);
        assert_eq!(samples[0].pts_ns, 1_000_000_000);
        assert!(samples[0].is_keyframe);
    }
}
