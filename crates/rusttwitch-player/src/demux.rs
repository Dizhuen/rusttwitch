//! Hardened MPEG-TS H.264 + AAC ADTS live demuxer for LG webOS 3.5 Starfish BUFFERSTREAM.
//!
//! Features:
//! - 33-bit 90 kHz PTS rollover handling + `#EXT-X-DISCONTINUITY` monotonic clock rebasing.
//! - H.264 Annex-B SPS/PPS caching + IDR keyframe gating (prepends SPS/PPS before IDR).
//! - AAC ADTS syncword verification + dynamic sample rate / channel count detection.
//! - Safe 4 MiB PES cap (drops corrupted oversized packets cleanly) + explicit `flush()`.

const TS_PACKET_SIZE: usize = 188;
const TS_SYNC_BYTE: u8 = 0x47;
const STREAM_TYPE_H264: u8 = 0x1B;
const STREAM_TYPE_AAC_ADTS: u8 = 0x0F;
const MAX_PES_BYTES: usize = 4 * 1024 * 1024;
const TS_90K_MOD: u64 = 1u64 << 33;
const TS_90K_HALF: u64 = TS_90K_MOD / 2;

const ADTS_SAMPLE_RATES: [u32; 13] = [
    96000, 88200, 64000, 48000, 44100, 32000, 24000, 22050, 16000, 12000, 11025, 8000, 7350,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EsKind {
    VideoH264,
    AudioAac,
}

#[derive(Debug, Clone)]
pub struct EsSample {
    pub kind: EsKind,
    pub pts_ns: i64,
    pub data: Vec<u8>,
    pub is_keyframe: bool,
}

#[derive(Default)]
struct PesAccum {
    active: bool,
    pts_90k: Option<u64>,
    buf: Vec<u8>,
}

/// Stateful live MPEG-TS demuxer producing monotonic nanosecond-PTS H.264 and AAC samples.
pub struct LiveTsDemuxer {
    pmt_pid: Option<u16>,
    video_pid: Option<u16>,
    audio_pid: Option<u16>,
    v_pes: PesAccum,
    a_pes: PesAccum,
    // 33-bit rollover + discontinuity clock state
    last_pts_90k: Option<u64>,
    clock_base_ns: i64,
    last_out_pts_ns: i64,
    // H.264 parameter set cache + keyframe gate
    cached_sps: Option<Vec<u8>>,
    cached_pps: Option<Vec<u8>>,
    awaiting_keyframe: bool,
    // Detected AAC stream parameters
    pub audio_sample_rate: u32,
    pub audio_channels: u32,
}

impl Default for LiveTsDemuxer {
    fn default() -> Self {
        Self::new()
    }
}

impl LiveTsDemuxer {
    pub fn new() -> Self {
        Self {
            pmt_pid: None,
            video_pid: None,
            audio_pid: None,
            v_pes: PesAccum::default(),
            a_pes: PesAccum::default(),
            last_pts_90k: None,
            clock_base_ns: 0,
            last_out_pts_ns: 0,
            cached_sps: None,
            cached_pps: None,
            awaiting_keyframe: true,
            audio_sample_rate: 48_000,
            audio_channels: 2,
        }
    }

    /// Call on `#EXT-X-DISCONTINUITY` (e.g. Twitch SSAI ad splice) to keep PTS monotonic
    /// and re-arm H.264 SPS/PPS + IDR gating.
    pub fn on_discontinuity(&mut self, out: &mut Vec<EsSample>) {
        self.flush(out);
        self.last_pts_90k = None;
        self.clock_base_ns = self.last_out_pts_ns.saturating_add(33_333_333);
        self.awaiting_keyframe = true;
    }

    /// Feeds raw MPEG-TS bytes (typically one `.ts` segment) and appends demuxed samples.
    pub fn push_ts(&mut self, data: &[u8], out: &mut Vec<EsSample>) {
        let mut i = 0;
        while i + TS_PACKET_SIZE <= data.len() {
            if data[i] != TS_SYNC_BYTE {
                i += 1;
                continue;
            }
            let pkt = &data[i..i + TS_PACKET_SIZE];
            self.process_packet(pkt, out);
            i += TS_PACKET_SIZE;
        }
    }

    /// Flushes any buffered PES packets at the end of a segment.
    pub fn flush(&mut self, out: &mut Vec<EsSample>) {
        self.emit_video(out);
        self.emit_audio(out);
    }

    fn process_packet(&mut self, pkt: &[u8], out: &mut Vec<EsSample>) {
        let tei = (pkt[1] & 0x80) != 0;
        if tei {
            return;
        }
        let pusi = (pkt[1] & 0x40) != 0;
        let pid = (((pkt[1] & 0x1F) as u16) << 8) | (pkt[2] as u16);
        let afc = (pkt[3] >> 4) & 0x03;
        if afc == 0 || afc == 2 {
            return;
        }

        let mut offset = 4usize;
        if afc == 3 {
            let af_len = pkt[4] as usize;
            offset = 5 + af_len;
        }
        if offset >= TS_PACKET_SIZE {
            return;
        }
        let payload = &pkt[offset..];

        if pid == 0 {
            self.parse_pat(payload, pusi);
        } else if Some(pid) == self.pmt_pid {
            self.parse_pmt(payload, pusi);
        } else if Some(pid) == self.video_pid {
            self.push_pes(true, pusi, payload, out);
        } else if Some(pid) == self.audio_pid {
            self.push_pes(false, pusi, payload, out);
        }
    }

    fn parse_pat(&mut self, payload: &[u8], pusi: bool) {
        let mut off = 0;
        if pusi {
            if payload.is_empty() {
                return;
            }
            off = 1 + payload[0] as usize;
        }
        if off + 8 > payload.len() || payload[off] != 0x00 {
            return;
        }
        let sec_len = (((payload[off + 1] & 0x0F) as usize) << 8) | (payload[off + 2] as usize);
        let end = (off + 3 + sec_len).min(payload.len()).saturating_sub(4);
        let mut pos = off + 8;
        while pos + 4 <= end {
            let prog_num = ((payload[pos] as u16) << 8) | (payload[pos + 1] as u16);
            let pmt_pid = (((payload[pos + 2] & 0x1F) as u16) << 8) | (payload[pos + 3] as u16);
            if prog_num != 0 {
                self.pmt_pid = Some(pmt_pid);
                break;
            }
            pos += 4;
        }
    }

    fn parse_pmt(&mut self, payload: &[u8], pusi: bool) {
        let mut off = 0;
        if pusi {
            if payload.is_empty() {
                return;
            }
            off = 1 + payload[0] as usize;
        }
        if off + 12 > payload.len() || payload[off] != 0x02 {
            return;
        }
        let sec_len = (((payload[off + 1] & 0x0F) as usize) << 8) | (payload[off + 2] as usize);
        let end = (off + 3 + sec_len).min(payload.len()).saturating_sub(4);
        let prog_info_len =
            (((payload[off + 10] & 0x0F) as usize) << 8) | (payload[off + 11] as usize);
        let mut pos = off + 12 + prog_info_len;
        while pos + 5 <= end {
            let stream_type = payload[pos];
            let es_pid = (((payload[pos + 1] & 0x1F) as u16) << 8) | (payload[pos + 2] as u16);
            let es_info_len =
                (((payload[pos + 3] & 0x0F) as usize) << 8) | (payload[pos + 4] as usize);
            match stream_type {
                STREAM_TYPE_H264 => self.video_pid = Some(es_pid),
                STREAM_TYPE_AAC_ADTS => self.audio_pid = Some(es_pid),
                _ => {}
            }
            pos += 5 + es_info_len;
        }
    }

    fn push_pes(&mut self, is_video: bool, pusi: bool, payload: &[u8], out: &mut Vec<EsSample>) {
        if pusi {
            if is_video {
                self.emit_video(out);
            } else {
                self.emit_audio(out);
            }
            if payload.len() < 9 || payload[0] != 0 || payload[1] != 0 || payload[2] != 1 {
                return;
            }
            let flags = payload[7];
            let hdr_len = payload[8] as usize;
            let data_start = 9 + hdr_len;
            if data_start > payload.len() {
                return;
            }
            let pts_90k = if (flags & 0x80) != 0 && payload.len() >= 14 {
                parse_pts_90k(&payload[9..14])
            } else {
                None
            };
            let acc = if is_video {
                &mut self.v_pes
            } else {
                &mut self.a_pes
            };
            acc.active = true;
            acc.pts_90k = pts_90k;
            acc.buf.clear();
            acc.buf.extend_from_slice(&payload[data_start..]);
        } else {
            let acc = if is_video {
                &mut self.v_pes
            } else {
                &mut self.a_pes
            };
            if !acc.active {
                return;
            }
            if acc.buf.len() + payload.len() > MAX_PES_BYTES {
                // Overflow safety: discard corrupted oversized PES cleanly.
                acc.buf.clear();
                acc.active = false;
                return;
            }
            acc.buf.extend_from_slice(payload);
        }
    }

    fn map_pts_ns(&mut self, pts_90k: Option<u64>) -> i64 {
        let raw = match pts_90k {
            Some(p) => p % TS_90K_MOD,
            None => return self.last_out_pts_ns,
        };
        let ns = match self.last_pts_90k {
            None => {
                self.last_pts_90k = Some(raw);
                self.clock_base_ns
            }
            Some(prev) => {
                let diff = (raw.wrapping_sub(prev)) & (TS_90K_MOD - 1);
                let signed_ticks: i64 = if diff < TS_90K_HALF {
                    diff as i64
                } else {
                    diff as i64 - TS_90K_MOD as i64
                };
                self.last_pts_90k = Some(raw);
                let delta_ns = (signed_ticks as i128 * 1_000_000_000i128 / 90_000i128) as i64;
                let candidate = self.last_out_pts_ns.saturating_add(delta_ns);
                if candidate < 0 {
                    0
                } else {
                    candidate
                }
            }
        };
        if ns > self.last_out_pts_ns {
            self.last_out_pts_ns = ns;
        }
        ns
    }

    fn emit_video(&mut self, out: &mut Vec<EsSample>) {
        if !self.v_pes.active || self.v_pes.buf.is_empty() {
            self.v_pes.active = false;
            return;
        }
        self.v_pes.active = false;
        let pts_90k = self.v_pes.pts_90k.take();
        let data = std::mem::take(&mut self.v_pes.buf);

        // Scan Annex-B NAL units (3-byte or 4-byte start codes) for SPS (7), PPS (8), IDR (5).
        let (has_sps, has_pps, has_idr) = self.inspect_h264_nals(&data);

        if self.awaiting_keyframe {
            if !has_idr {
                return;
            }
            self.awaiting_keyframe = false;
        }

        let pts_ns = self.map_pts_ns(pts_90k);

        let final_data = if has_idr && (!has_sps || !has_pps) {
            let mut merged = Vec::with_capacity(data.len() + 128);
            if !has_sps {
                if let Some(sps) = &self.cached_sps {
                    merged.extend_from_slice(&[0, 0, 0, 1]);
                    merged.extend_from_slice(sps);
                }
            }
            if !has_pps {
                if let Some(pps) = &self.cached_pps {
                    merged.extend_from_slice(&[0, 0, 0, 1]);
                    merged.extend_from_slice(pps);
                }
            }
            merged.extend_from_slice(&data);
            merged
        } else {
            data
        };

        out.push(EsSample {
            kind: EsKind::VideoH264,
            pts_ns,
            data: final_data,
            is_keyframe: has_idr,
        });
    }

    fn emit_audio(&mut self, out: &mut Vec<EsSample>) {
        if !self.a_pes.active || self.a_pes.buf.is_empty() {
            self.a_pes.active = false;
            return;
        }
        self.a_pes.active = false;
        let pts_90k = self.a_pes.pts_90k.take();
        let data = std::mem::take(&mut self.a_pes.buf);

        // Wait until video keyframe has armed the clock so A/V start aligned.
        if self.awaiting_keyframe && self.video_pid.is_some() {
            return;
        }

        // Verify ADTS syncword and parse sample rate / channels.
        if data.len() >= 7 && data[0] == 0xFF && (data[1] & 0xF0) == 0xF0 {
            let sr_idx = ((data[2] >> 2) & 0x0F) as usize;
            if sr_idx < ADTS_SAMPLE_RATES.len() {
                self.audio_sample_rate = ADTS_SAMPLE_RATES[sr_idx];
            }
            let ch = (((data[2] & 0x01) << 2) | (data[3] >> 6)) as u32;
            if (1..=6).contains(&ch) {
                self.audio_channels = ch;
            }
        }

        let pts_ns = self.map_pts_ns(pts_90k);
        out.push(EsSample {
            kind: EsKind::AudioAac,
            pts_ns,
            data,
            is_keyframe: false,
        });
    }

    fn inspect_h264_nals(&mut self, data: &[u8]) -> (bool, bool, bool) {
        let mut has_sps = false;
        let mut has_pps = false;
        let mut has_idr = false;
        let mut starts: Vec<(usize, usize)> = Vec::new();

        let mut i = 0;
        while i + 3 <= data.len() {
            if data[i] == 0 && data[i + 1] == 0 {
                if i + 4 <= data.len() && data[i + 2] == 0 && data[i + 3] == 1 {
                    starts.push((i, i + 4));
                    i += 4;
                    continue;
                } else if data[i + 2] == 1 {
                    starts.push((i, i + 3));
                    i += 3;
                    continue;
                }
            }
            i += 1;
        }

        for idx in 0..starts.len() {
            let nal_start = starts[idx].1;
            let nal_end = if idx + 1 < starts.len() {
                starts[idx + 1].0
            } else {
                data.len()
            };
            if nal_start >= nal_end {
                continue;
            }
            let nal_type = data[nal_start] & 0x1F;
            match nal_type {
                7 => {
                    has_sps = true;
                    self.cached_sps = Some(data[nal_start..nal_end].to_vec());
                }
                8 => {
                    has_pps = true;
                    self.cached_pps = Some(data[nal_start..nal_end].to_vec());
                }
                5 => has_idr = true,
                _ => {}
            }
        }
        (has_sps, has_pps, has_idr)
    }
}

fn parse_pts_90k(b: &[u8]) -> Option<u64> {
    if b.len() < 5 {
        return None;
    }
    let p0 = ((b[0] as u64 >> 1) & 0x07) << 30;
    let p1 = (b[1] as u64) << 22;
    let p2 = ((b[2] as u64 >> 1) & 0x7F) << 15;
    let p3 = (b[3] as u64) << 7;
    let p4 = (b[4] as u64 >> 1) & 0x7F;
    Some(p0 | p1 | p2 | p3 | p4)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handles_33bit_pts_rollover_and_discontinuity() {
        let mut d = LiveTsDemuxer::new();
        let near_wrap = TS_90K_MOD - 9_000; // 0.1s before 33-bit wrap
        let after_wrap = 9_000; // 0.1s after wrap => +0.2s delta
        let t0 = d.map_pts_ns(Some(near_wrap));
        let t1 = d.map_pts_ns(Some(after_wrap));
        assert_eq!(t0, 0);
        assert!((t1 - 200_000_000).abs() < 2_000_000, "t1={t1}");

        let mut out = Vec::new();
        d.on_discontinuity(&mut out);
        let t2 = d.map_pts_ns(Some(45_000)); // arbitrary new timeline after ad
        assert!(t2 > t1, "monotonic across discontinuity: {t2} > {t1}");
    }

    #[test]
    fn caches_sps_pps_and_gates_until_idr() {
        let mut d = LiveTsDemuxer::new();
        let mut out = Vec::new();

        // P-slice before IDR should be gated out
        d.v_pes.active = true;
        d.v_pes.pts_90k = Some(90_000);
        d.v_pes.buf = vec![0, 0, 0, 1, 0x67, 0x42, 0x00, 0x1E, 0, 0, 0, 1, 0x68, 0xCE, 0, 0, 1, 0x41, 0x9A];
        d.emit_video(&mut out);
        assert!(out.is_empty());
        assert!(d.cached_sps.is_some());
        assert!(d.cached_pps.is_some());

        // IDR without inline SPS/PPS should get cached SPS/PPS prepended
        d.v_pes.active = true;
        d.v_pes.pts_90k = Some(93_000);
        d.v_pes.buf = vec![0, 0, 0, 1, 0x65, 0x88, 0x84];
        d.emit_video(&mut out);
        assert_eq!(out.len(), 1);
        assert!(out[0].is_keyframe);
        assert!(out[0].data.len() > 7);
    }
}
