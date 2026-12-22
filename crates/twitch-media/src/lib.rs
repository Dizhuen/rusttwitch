pub mod demux;
pub use demux::{
    EsSample, EsTrack, HlsSegment, MediaPlaylist, TsDemuxer, parse_media_m3u8, resolve_hls_uri,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HlsVariant {
    pub bandwidth: u64,
    pub width: u32,
    pub height: u32,
    pub frame_rate_x100: u32,
    pub codecs: String,
    pub uri: String,
}

/// Splits an `#EXT-X-STREAM-INF:` attribute list on top-level commas, respecting quoted values
/// like `CODECS="avc1.64002A,mp4a.40.2"`.
fn split_m3u8_attrs(attrs: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0usize;
    let mut in_quotes = false;
    for (i, b) in attrs.bytes().enumerate() {
        match b {
            b'"' => in_quotes = !in_quotes,
            b',' if !in_quotes => {
                parts.push(attrs[start..i].trim());
                start = i + 1;
            }
            _ => {}
        }
    }
    if start <= attrs.len() {
        let tail = attrs[start..].trim();
        if !tail.is_empty() {
            parts.push(tail);
        }
    }
    parts
}

/// Parses a Twitch Usher master M3U8 playlist into selectable ABR variants.
pub fn parse_master_m3u8(m3u8: &str) -> Vec<HlsVariant> {
    let mut variants = Vec::new();
    let mut pending: Option<(u64, u32, u32, u32, String)> = None;
    for raw in m3u8.lines() {
        let line = raw.trim();
        if let Some(attrs) = line.strip_prefix("#EXT-X-STREAM-INF:") {
            let mut bw = 0u64;
            let mut w = 0u32;
            let mut h = 0u32;
            let mut fps = 3000u32;
            let mut codecs = String::new();
            for part in split_m3u8_attrs(attrs) {
                if let Some(v) = part.strip_prefix("BANDWIDTH=") {
                    bw = v.parse().unwrap_or(0);
                } else if let Some(v) = part.strip_prefix("RESOLUTION=") {
                    if let Some((rw, rh)) = v.split_once('x') {
                        w = rw.parse().unwrap_or(0);
                        h = rh.parse().unwrap_or(0);
                    }
                } else if let Some(v) = part.strip_prefix("FRAME-RATE=") {
                    let parsed = v
                        .parse::<f32>()
                        .ok()
                        .filter(|f| f.is_finite() && *f > 0.0 && *f <= 240.0);
                    fps = (parsed.unwrap_or(30.0) * 100.0).round() as u32;
                } else if let Some(v) = part.strip_prefix("CODECS=") {
                    codecs = v.trim_matches('"').to_owned();
                }
            }
            pending = Some((bw, w, h, fps, codecs));
        } else if !line.is_empty()
            && !line.starts_with('#')
            && let Some((bandwidth, width, height, frame_rate_x100, codecs)) = pending.take()
        {
            variants.push(HlsVariant {
                bandwidth,
                width,
                height,
                frame_rate_x100,
                codecs,
                uri: line.to_owned(),
            });
        }
    }
    variants
}

fn is_webos_h264_codec(codecs: &str) -> bool {
    if codecs.trim().is_empty() {
        return true;
    }
    codecs.to_ascii_lowercase().contains("avc1")
}

/// Selects the best H.264 video variant capped at 1080p60 for LG webOS 3.5 Starfish hardware decode.
/// Rejects `audio_only` (`height == 0`) and unsupported codecs (HEVC/AV1).
pub fn select_webos_variant(variants: &[HlsVariant], max_bandwidth: u64) -> Option<&HlsVariant> {
    variants
        .iter()
        .filter(|v| {
            v.height > 0
                && v.height <= 1080
                && v.bandwidth <= max_bandwidth
                && is_webos_h264_codec(&v.codecs)
        })
        .max_by_key(|v| (v.height, v.frame_rate_x100, v.bandwidth))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_selects_webos_hls_variant() {
        let m3u8 = "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=6500000,RESOLUTION=1920x1080,FRAME-RATE=60.0,CODECS=\"avc1.64002a,mp4a.40.2\"\nhttps://example.com/1080p60.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=2500000,RESOLUTION=1280x720,FRAME-RATE=30.0,CODECS=\"avc1.4d401f,mp4a.40.2\"\nhttps://example.com/720p30.m3u8\n";
        let vars = parse_master_m3u8(m3u8);
        assert_eq!(vars.len(), 2);
        assert_eq!(vars[0].codecs, "avc1.64002a,mp4a.40.2");
        let best = select_webos_variant(&vars, 8_000_000).expect("variant");
        assert_eq!(best.height, 1080);
        let capped = select_webos_variant(&vars, 3_000_000).expect("variant");
        assert_eq!(capped.height, 720);
    }

    #[test]
    fn rejects_hevc_av1_audio_only_and_sanitizes_invalid_fps() {
        let m3u8 = "#EXTM3U\n\
#EXT-X-STREAM-INF:BANDWIDTH=128000,CODECS=\"mp4a.40.2\"\nhttps://example.com/audio_only.m3u8\n\
#EXT-X-STREAM-INF:BANDWIDTH=6000000,RESOLUTION=1920x1080,FRAME-RATE=NaN,CODECS=\"hvc1.1.6.L120.90,mp4a.40.2\"\nhttps://example.com/hevc.m3u8\n\
#EXT-X-STREAM-INF:BANDWIDTH=5500000,RESOLUTION=1920x1080,FRAME-RATE=inf,CODECS=\"av01.0.08M.08,mp4a.40.2\"\nhttps://example.com/av1.m3u8\n\
#EXT-X-STREAM-INF:BANDWIDTH=3200000,RESOLUTION=1280x720,FRAME-RATE=-5.0,CODECS=\"avc1.64001f,mp4a.40.2\"\nhttps://example.com/h264.m3u8\n";
        let vars = parse_master_m3u8(m3u8);
        assert_eq!(vars.len(), 4);
        assert_eq!(vars[1].frame_rate_x100, 3000);
        assert_eq!(vars[2].frame_rate_x100, 3000);
        assert_eq!(vars[3].frame_rate_x100, 3000);
        let best = select_webos_variant(&vars, 10_000_000).expect("h264 fallback");
        assert_eq!(best.uri, "https://example.com/h264.m3u8");
        assert_eq!(select_webos_variant(&vars[..3], 10_000_000), None);
    }
}
