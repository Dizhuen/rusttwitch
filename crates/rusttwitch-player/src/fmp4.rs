//! Zero-dependency CMAF / fragmented MP4 (fMP4) live demuxer for Twitch Usher HLS v6.
//!
//! Twitch Usher serves `#EXT-X-MAP` (`ftyp` + `moov`) init segments followed by
//! muxed video+audio media segments (`emsg` + `moof` + `mdat`). This demuxer extracts:
//! - H.264 Annex-B elementary stream frames (length-prefixed AVCC -> `00 00 00 01`,
//!   with cached `avcC` SPS/PPS prepended before IDR keyframes)
//! - AAC ADTS frames (7-byte ADTS header prepended using `mp4a`/`esds` config)
//! - Monotonic 64-bit `pts_ns` ready for LG webOS 3.5 `StarfishSession::feed_packet`.

use crate::demux::{EsKind, EsSample};

#[derive(Debug, Clone)]
struct TrackMeta {
    track_id: u32,
    is_video: bool,
    is_audio: bool,
    timescale: u32,
    default_sample_duration: u32,
    default_sample_size: u32,
    nal_length_size: usize,
    sps_pps_annex_b: Vec<u8>,
    audio_sample_rate: u32,
    audio_channels: u32,
    audio_object_type: u8,
}

impl Default for TrackMeta {
    fn default() -> Self {
        Self {
            track_id: 0,
            is_video: false,
            is_audio: false,
            timescale: 90_000,
            default_sample_duration: 0,
            default_sample_size: 0,
            nal_length_size: 4,
            sps_pps_annex_b: Vec::new(),
            audio_sample_rate: 48_000,
            audio_channels: 2,
            audio_object_type: 2, // AAC-LC
        }
    }
}

/// Stateful CMAF fMP4 demuxer for Twitch live HLS v6 streams.
pub struct LiveFmp4Demuxer {
    tracks: Vec<TrackMeta>,
    base_pts_ns: Option<i64>,
    pts_offset_ns: i64,
    last_pts_ns: i64,
    pub audio_sample_rate: u32,
    pub audio_channels: u32,
}

impl Default for LiveFmp4Demuxer {
    fn default() -> Self {
        Self::new()
    }
}

impl LiveFmp4Demuxer {
    pub fn new() -> Self {
        Self {
            tracks: Vec::new(),
            base_pts_ns: None,
            pts_offset_ns: 0,
            last_pts_ns: 0,
            audio_sample_rate: 48_000,
            audio_channels: 2,
        }
    }

    pub fn is_initialized(&self) -> bool {
        !self.tracks.is_empty()
    }

    /// Resets timeline state when switching init segments (`#EXT-X-MAP`) or reopening Starfish.
    pub fn reset_timeline(&mut self) {
        self.base_pts_ns = None;
        self.pts_offset_ns = 0;
        self.last_pts_ns = 0;
    }

    /// Rebases PTS monotonically across an in-session `#EXT-X-DISCONTINUITY`.
    pub fn on_discontinuity(&mut self) {
        self.base_pts_ns = None;
        self.pts_offset_ns = self.last_pts_ns.saturating_add(16_666_667);
    }

    /// Parses an `#EXT-X-MAP` initialization segment (`ftyp` + `moov`).
    pub fn parse_init(&mut self, data: &[u8]) -> bool {
        self.tracks.clear();
        for (btype, payload) in iter_boxes(data) {
            if &btype == b"moov" {
                self.parse_moov(payload);
            }
        }
        for t in &self.tracks {
            if t.is_audio {
                self.audio_sample_rate = t.audio_sample_rate;
                self.audio_channels = t.audio_channels;
            }
        }
        !self.tracks.is_empty()
    }

    fn parse_moov(&mut self, moov: &[u8]) {
        let mut trex_defaults: Vec<(u32, u32, u32)> = Vec::new();
        for (btype, payload) in iter_boxes(moov) {
            match &btype {
                b"trak" => {
                    if let Some(meta) = parse_trak(payload) {
                        self.tracks.push(meta);
                    }
                }
                b"mvex" => {
                    for (sub, sp) in iter_boxes(payload) {
                        if &sub == b"trex" && sp.len() >= 24 {
                            let tid = be_u32(sp, 4);
                            let def_dur = be_u32(sp, 12);
                            let def_sz = be_u32(sp, 16);
                            trex_defaults.push((tid, def_dur, def_sz));
                        }
                    }
                }
                _ => {}
            }
        }
        for (tid, def_dur, def_sz) in trex_defaults {
            if let Some(t) = self.tracks.iter_mut().find(|t| t.track_id == tid) {
                if def_dur > 0 {
                    t.default_sample_duration = def_dur;
                }
                if def_sz > 0 {
                    t.default_sample_size = def_sz;
                }
            }
        }
    }

    /// Parses a CMAF media segment (`emsg`*, `moof`, `mdat` pairs) and emits `EsSample`s.
    pub fn parse_segment(&mut self, data: &[u8], out: &mut Vec<EsSample>) {
        if self.tracks.is_empty() {
            return;
        }
        let mut off = 0usize;
        let mut pending_moof: Option<(usize, &[u8])> = None;

        while off + 8 <= data.len() {
            let (box_start, box_end, btype, payload) = match read_box(data, off) {
                Some(v) => v,
                None => break,
            };
            match &btype {
                b"moof" => {
                    pending_moof = Some((box_start, payload));
                }
                b"mdat" => {
                    if let Some((moof_start, moof_payload)) = pending_moof.take() {
                        self.extract_moof_mdat(data, moof_start, moof_payload, payload, out);
                    }
                }
                _ => {}
            }
            off = box_end;
        }
    }

    fn extract_moof_mdat(
        &mut self,
        full_seg: &[u8],
        moof_start: usize,
        moof_payload: &[u8],
        mdat_payload: &[u8],
        out: &mut Vec<EsSample>,
    ) {
        // Pre-scan all traf boxes on first segment so base_pts_ns anchors to min(video_dts, audio_dts)
        // and neither track clamps initial frames to 0.
        if self.base_pts_ns.is_none() {
            let mut min_dts_ns: Option<i64> = None;
            for (btype, traf) in iter_boxes(moof_payload) {
                if &btype != b"traf" {
                    continue;
                }
                let mut tid = 0u32;
                let mut bdt = 0u64;
                for (sub, sp) in iter_boxes(traf) {
                    if &sub == b"tfhd" && sp.len() >= 8 {
                        tid = u32::from_be_bytes([sp[4], sp[5], sp[6], sp[7]]);
                    } else if &sub == b"tfdt" && sp.len() >= 8 {
                        if sp[0] == 1 && sp.len() >= 12 {
                            bdt = u64::from_be_bytes([sp[4], sp[5], sp[6], sp[7], sp[8], sp[9], sp[10], sp[11]]);
                        } else {
                            bdt = u32::from_be_bytes([sp[4], sp[5], sp[6], sp[7]]) as u64;
                        }
                    }
                }
                if let Some(tr) = self.tracks.iter().find(|t| t.track_id == tid) {
                    let ts = tr.timescale.max(1) as i128;
                    let dts_ns = ((bdt as i128) * 1_000_000_000i128 / ts) as i64;
                    min_dts_ns = Some(match min_dts_ns {
                        Some(cur) => cur.min(dts_ns),
                        None => dts_ns,
                    });
                }
            }
            if let Some(m) = min_dts_ns {
                self.base_pts_ns = Some(m);
            }
        }
        let mut traf_cursor = 0usize;
        for (btype, traf) in iter_boxes(moof_payload) {
            if &btype != b"traf" {
                continue;
            }
            let mut track_id = 0u32;
            let mut tfhd_base_data_offset: Option<u64> = None;
            let mut tfhd_def_dur = 0u32;
            let mut tfhd_def_sz = 0u32;
            let mut base_decode_time = 0u64;
            let mut truns: Vec<&[u8]> = Vec::new();

            for (sub, sp) in iter_boxes(traf) {
                match &sub {
                    b"tfhd" if sp.len() >= 8 => {
                        let flags = be_u24(sp, 1);
                        track_id = be_u32(sp, 4);
                        let mut p = 8usize;
                        if (flags & 0x000001) != 0 && p + 8 <= sp.len() {
                            tfhd_base_data_offset = Some(be_u64(sp, p));
                            p += 8;
                        }
                        if (flags & 0x000002) != 0 {
                            p += 4; // sample_description_index
                        }
                        if (flags & 0x000008) != 0 && p + 4 <= sp.len() {
                            tfhd_def_dur = be_u32(sp, p);
                            p += 4;
                        }
                        if (flags & 0x000010) != 0 && p + 4 <= sp.len() {
                            tfhd_def_sz = be_u32(sp, p);
                        }
                    }
                    b"tfdt" if sp.len() >= 8 => {
                        let ver = sp[0];
                        if ver == 1 && sp.len() >= 12 {
                            base_decode_time = be_u64(sp, 4);
                        } else {
                            base_decode_time = be_u32(sp, 4) as u64;
                        }
                    }
                    b"trun" => {
                        truns.push(sp);
                    }
                    _ => {}
                }
            }

            let track = match self.tracks.iter().find(|t| t.track_id == track_id) {
                Some(t) => t.clone(),
                None => continue,
            };
            if !track.is_video && !track.is_audio {
                continue;
            }

            let def_dur = if tfhd_def_dur > 0 {
                tfhd_def_dur
            } else {
                track.default_sample_duration
            };
            let def_sz = if tfhd_def_sz > 0 {
                tfhd_def_sz
            } else {
                track.default_sample_size
            };
            let timescale = track.timescale.max(1) as u64;
            let mut cur_dts = base_decode_time;

            for trun in truns {
                if trun.len() < 8 {
                    continue;
                }
                let ver = trun[0];
                let flags = be_u24(trun, 1);
                let sample_count = be_u32(trun, 4) as usize;
                let mut p = 8usize;

                let data_offset = if (flags & 0x000001) != 0 {
                    if p + 4 > trun.len() {
                        continue;
                    }
                    let v = be_i32(trun, p);
                    p += 4;
                    Some(v)
                } else {
                    None
                };
                if (flags & 0x000004) != 0 {
                    p += 4; // first_sample_flags
                }

                let has_dur = (flags & 0x000100) != 0;
                let has_sz = (flags & 0x000200) != 0;
                let has_flags = (flags & 0x000400) != 0;
                let has_cto = (flags & 0x000800) != 0;

                // Resolve sample payload starting offset in full_seg (if data_offset present)
                // or sequential cursor inside mdat_payload.
                let base_off = tfhd_base_data_offset
                    .map(|v| v as isize)
                    .unwrap_or(moof_start as isize);
                let mut seg_cursor: Option<usize> = data_offset.and_then(|doff| {
                    let abs = base_off + doff as isize;
                    if abs >= 0 && (abs as usize) <= full_seg.len() {
                        Some(abs as usize)
                    } else {
                        None
                    }
                });

                for _ in 0..sample_count {
                    let dur = if has_dur {
                        if p + 4 > trun.len() {
                            break;
                        }
                        let v = be_u32(trun, p);
                        p += 4;
                        v
                    } else {
                        def_dur
                    };
                    let sz = if has_sz {
                        if p + 4 > trun.len() {
                            break;
                        }
                        let v = be_u32(trun, p) as usize;
                        p += 4;
                        v
                    } else {
                        def_sz as usize
                    };
                    if has_flags {
                        if p + 4 > trun.len() {
                            break;
                        }
                        p += 4;
                    }
                    let cto: i64 = if has_cto {
                        if p + 4 > trun.len() {
                            break;
                        }
                        let v = if ver == 0 {
                            be_u32(trun, p) as i64
                        } else {
                            be_i32(trun, p) as i64
                        };
                        p += 4;
                        v
                    } else {
                        0
                    };

                    let sample_slice: Option<&[u8]> = if let Some(ref mut c) = seg_cursor {
                        if *c + sz <= full_seg.len() {
                            let s = &full_seg[*c..*c + sz];
                            *c += sz;
                            Some(s)
                        } else {
                            None
                        }
                    } else if traf_cursor + sz <= mdat_payload.len() {
                        let s = &mdat_payload[traf_cursor..traf_cursor + sz];
                        traf_cursor += sz;
                        Some(s)
                    } else {
                        None
                    };

                    let raw_dts_ns =
                        ((cur_dts as i128) * 1_000_000_000i128 / timescale as i128) as i64;
                    let pts_ticks = (cur_dts as i64).saturating_add(cto);
                    let raw_pts_ns =
                        ((pts_ticks as i128) * 1_000_000_000i128 / timescale as i128) as i64;
                    // Anchor base timeline to DTS (not first sample's PTS with positive B-frame CTO)
                    // so subsequent B-frames never clamp to 0 and reorder smoothly at 60 FPS.
                    let base = *self.base_pts_ns.get_or_insert(raw_dts_ns);
                    let pts_ns = raw_pts_ns
                        .saturating_sub(base)
                        .saturating_add(self.pts_offset_ns)
                        .max(0);
                    if pts_ns > self.last_pts_ns {
                        self.last_pts_ns = pts_ns;
                    }
                    cur_dts = cur_dts.saturating_add(dur as u64);

                    if let Some(raw) = sample_slice {
                        if track.is_video {
                            if let Some((annex_b, is_idr)) = avcc_to_annex_b(
                                raw,
                                track.nal_length_size,
                                &track.sps_pps_annex_b,
                            ) {
                                out.push(EsSample {
                                    kind: EsKind::VideoH264,
                                    pts_ns,
                                    is_keyframe: is_idr,
                                    data: annex_b,
                                });
                            }
                        } else if track.is_audio && !raw.is_empty() {
                            let adts = wrap_adts(
                                raw,
                                track.audio_object_type,
                                track.audio_sample_rate,
                                track.audio_channels,
                            );
                            out.push(EsSample {
                                kind: EsKind::AudioAac,
                                pts_ns,
                                is_keyframe: true,
                                data: adts,
                            });
                        }
                    }
                }
            }
        }
    }
}

fn parse_trak(trak: &[u8]) -> Option<TrackMeta> {
    let mut meta = TrackMeta::default();
    for (btype, payload) in iter_boxes(trak) {
        match &btype {
            b"tkhd" if payload.len() >= 24 => {
                let ver = payload[0];
                meta.track_id = if ver == 1 && payload.len() >= 28 {
                    be_u32(payload, 20)
                } else {
                    be_u32(payload, 12)
                };
            }
            b"mdia" => {
                for (sub, sp) in iter_boxes(payload) {
                    match &sub {
                        b"mdhd" if sp.len() >= 20 => {
                            let ver = sp[0];
                            meta.timescale = if ver == 1 && sp.len() >= 24 {
                                be_u32(sp, 20)
                            } else {
                                be_u32(sp, 12)
                            };
                        }
                        b"hdlr" if sp.len() >= 12 => {
                            let htype = &sp[8..12];
                            if htype == b"vide" {
                                meta.is_video = true;
                            } else if htype == b"soun" {
                                meta.is_audio = true;
                            }
                        }
                        b"minf" => {
                            parse_minf(sp, &mut meta);
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    if meta.track_id > 0 && (meta.is_video || meta.is_audio) {
        Some(meta)
    } else {
        None
    }
}

fn parse_minf(minf: &[u8], meta: &mut TrackMeta) {
    for (btype, payload) in iter_boxes(minf) {
        if &btype != b"stbl" {
            continue;
        }
        for (sub, sp) in iter_boxes(payload) {
            if &sub != b"stsd" || sp.len() < 8 {
                continue;
            }
            let entries = &sp[8..];
            for (etype, ep) in iter_boxes(entries) {
                if (&etype == b"avc1" || &etype == b"avc3") && ep.len() > 78 {
                    for (cb, cp) in iter_boxes(&ep[78..]) {
                        if &cb == b"avcC" {
                            parse_avcc(cp, meta);
                        }
                    }
                } else if &etype == b"mp4a" && ep.len() > 28 {
                    let ch = be_u16(ep, 16) as u32;
                    let sr = be_u32(ep, 24) >> 16;
                    if ch > 0 {
                        meta.audio_channels = ch;
                    }
                    if sr >= 8000 {
                        meta.audio_sample_rate = sr;
                    }
                    for (cb, cp) in iter_boxes(&ep[28..]) {
                        if &cb == b"esds" {
                            parse_esds_aac(cp, meta);
                        }
                    }
                }
            }
        }
    }
}


fn parse_esds_aac(esds: &[u8], meta: &mut TrackMeta) {
    // FullBox header (4 bytes), then ISO 14496-1 ES_Descriptor -> DecoderConfigDescriptor -> DecoderSpecificInfo (tag 0x05).
    if esds.len() < 10 {
        return;
    }
    let b = &esds[4..];
    for i in 0..b.len().saturating_sub(4) {
        if b[i] == 0x05 {
            // Skip expandable length (1..4 bytes with MSB continuation bit)
            let mut p = i + 1;
            let mut len = 0usize;
            for _ in 0..4 {
                if p >= b.len() {
                    return;
                }
                let byte = b[p];
                p += 1;
                len = (len << 7) | (byte & 0x7F) as usize;
                if (byte & 0x80) == 0 {
                    break;
                }
            }
            if len >= 2 && p + 2 <= b.len() {
                let asc0 = b[p];
                let asc1 = b[p + 1];
                let aot = (asc0 >> 3) & 0x1F;
                let freq_idx = ((asc0 & 0x07) << 1) | ((asc1 >> 7) & 0x01);
                let ch = (asc1 >> 3) & 0x0F;
                const SR: [u32; 13] = [
                    96_000, 88_200, 64_000, 48_000, 44_100, 32_000, 24_000, 22_050, 16_000,
                    12_000, 11_025, 8_000, 7_350,
                ];
                if (1..=4).contains(&aot) {
                    meta.audio_object_type = aot;
                }
                if (freq_idx as usize) < SR.len() {
                    meta.audio_sample_rate = SR[freq_idx as usize];
                }
                if (1..=7).contains(&ch) {
                    meta.audio_channels = ch as u32;
                }
                return;
            }
        }
    }
}

fn parse_avcc(avcc: &[u8], meta: &mut TrackMeta) {
    if avcc.len() < 7 {
        return;
    }
    meta.nal_length_size = ((avcc[4] & 0x03) + 1) as usize;
    let num_sps = (avcc[5] & 0x1F) as usize;
    let mut p = 6usize;
    meta.sps_pps_annex_b.clear();
    for _ in 0..num_sps {
        if p + 2 > avcc.len() {
            return;
        }
        let len = be_u16(avcc, p) as usize;
        p += 2;
        if p + len > avcc.len() {
            return;
        }
        meta.sps_pps_annex_b.extend_from_slice(&[0, 0, 0, 1]);
        meta.sps_pps_annex_b.extend_from_slice(&avcc[p..p + len]);
        p += len;
    }
    if p >= avcc.len() {
        return;
    }
    let num_pps = avcc[p] as usize;
    p += 1;
    for _ in 0..num_pps {
        if p + 2 > avcc.len() {
            return;
        }
        let len = be_u16(avcc, p) as usize;
        p += 2;
        if p + len > avcc.len() {
            return;
        }
        meta.sps_pps_annex_b.extend_from_slice(&[0, 0, 0, 1]);
        meta.sps_pps_annex_b.extend_from_slice(&avcc[p..p + len]);
        p += len;
    }
}

fn avcc_to_annex_b(
    sample: &[u8],
    nal_len_size: usize,
    sps_pps: &[u8],
) -> Option<(Vec<u8>, bool)> {
    let nls = nal_len_size.clamp(1, 4);
    let mut p = 0usize;
    let mut is_idr = false;
    let mut has_sps = false;
    let mut has_pps = false;
    let mut body = Vec::with_capacity(sample.len() + 32);

    while p + nls <= sample.len() {
        let mut len = 0usize;
        for &b in &sample[p..p + nls] {
            len = (len << 8) | b as usize;
        }
        p += nls;
        if len == 0 || p + len > sample.len() {
            break;
        }
        let nal = &sample[p..p + len];
        let ntype = nal[0] & 0x1F;
        if ntype == 5 {
            is_idr = true;
        } else if ntype == 7 {
            has_sps = true;
        } else if ntype == 8 {
            has_pps = true;
        }
        body.extend_from_slice(&[0, 0, 0, 1]);
        body.extend_from_slice(nal);
        p += len;
    }
    if body.is_empty() {
        return None;
    }
    if is_idr && !(has_sps && has_pps) && !sps_pps.is_empty() {
        let mut full = Vec::with_capacity(sps_pps.len() + body.len());
        full.extend_from_slice(sps_pps);
        full.extend_from_slice(&body);
        Some((full, true))
    } else {
        Some((body, is_idr))
    }
}

fn wrap_adts(raw_aac: &[u8], audio_object_type: u8, sample_rate: u32, channels: u32) -> Vec<u8> {
    let profile = audio_object_type.saturating_sub(1) & 0x03;
    let freq_idx: u8 = match sample_rate {
        96_000 => 0,
        88_200 => 1,
        64_000 => 2,
        48_000 => 3,
        44_100 => 4,
        32_000 => 5,
        24_000 => 6,
        22_050 => 7,
        16_000 => 8,
        12_000 => 9,
        11_025 => 10,
        8_000 => 11,
        _ => 3,
    };
    let ch = (channels.clamp(1, 7)) as u8;
    let frame_len = raw_aac.len() + 7;
    let mut out = Vec::with_capacity(frame_len);
    out.push(0xFF);
    out.push(0xF1);
    out.push((profile << 6) | (freq_idx << 2) | ((ch >> 2) & 0x01));
    out.push(((ch & 0x03) << 6) | (((frame_len >> 11) & 0x03) as u8));
    out.push(((frame_len >> 3) & 0xFF) as u8);
    out.push((((frame_len & 0x07) << 5) as u8) | 0x1F);
    out.push(0xFC);
    out.extend_from_slice(raw_aac);
    out
}

fn read_box(data: &[u8], off: usize) -> Option<(usize, usize, [u8; 4], &[u8])> {
    if off + 8 > data.len() {
        return None;
    }
    let sz32 = be_u32(data, off) as u64;
    let btype = [data[off + 4], data[off + 5], data[off + 6], data[off + 7]];
    let (hdr_len, total_len) = if sz32 == 1 {
        if off + 16 > data.len() {
            return None;
        }
        (16usize, be_u64(data, off + 8) as usize)
    } else if sz32 == 0 {
        (8usize, data.len() - off)
    } else {
        (8usize, sz32 as usize)
    };
    if total_len < hdr_len || off + total_len > data.len() {
        return None;
    }
    Some((off, off + total_len, btype, &data[off + hdr_len..off + total_len]))
}

fn iter_boxes(data: &[u8]) -> Vec<([u8; 4], &[u8])> {
    let mut out = Vec::new();
    let mut off = 0usize;
    while off + 8 <= data.len() {
        match read_box(data, off) {
            Some((_, end, btype, payload)) => {
                out.push((btype, payload));
                off = end;
            }
            None => break,
        }
    }
    out
}

fn be_u16(b: &[u8], o: usize) -> u16 {
    u16::from_be_bytes([b[o], b[o + 1]])
}
fn be_u24(b: &[u8], o: usize) -> u32 {
    ((b[o] as u32) << 16) | ((b[o + 1] as u32) << 8) | (b[o + 2] as u32)
}
fn be_u32(b: &[u8], o: usize) -> u32 {
    u32::from_be_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}
fn be_i32(b: &[u8], o: usize) -> i32 {
    i32::from_be_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}
fn be_u64(b: &[u8], o: usize) -> u64 {
    u64::from_be_bytes([
        b[o], b[o + 1], b[o + 2], b[o + 3], b[o + 4], b[o + 5], b[o + 6], b[o + 7],
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_avcc_idr_with_sps_pps_to_annex_b() {
        let sps_pps = vec![0, 0, 0, 1, 0x67, 0x42, 0, 0, 0, 1, 0x68, 0xCE];
        // 4-byte length prefix (3 bytes) + IDR NAL (0x65)
        let sample = vec![0, 0, 0, 3, 0x65, 0x88, 0x84];
        let (out, is_idr) = avcc_to_annex_b(&sample, 4, &sps_pps).unwrap();
        assert!(is_idr);
        assert!(out.starts_with(&sps_pps));
        assert!(out.ends_with(&[0, 0, 0, 1, 0x65, 0x88, 0x84]));
    }

    #[test]
    fn wraps_aac_in_valid_adts_header() {
        let raw = vec![0x21, 0x10, 0x04];
        let adts = wrap_adts(&raw, 2, 48_000, 2);
        assert_eq!(adts.len(), 10);
        assert_eq!(adts[0], 0xFF);
        assert_eq!(adts[1], 0xF1);
        assert_eq!(&adts[7..], &raw[..]);
    }
}
