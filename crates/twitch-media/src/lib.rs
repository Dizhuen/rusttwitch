#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HlsVariant {
    pub bandwidth: u64,
    pub width: u32,
    pub height: u32,
    pub frame_rate_x100: u32,
    pub codecs: String,
    pub uri: String,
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
            for part in attrs.split(',') {
                if let Some(v) = part.strip_prefix("BANDWIDTH=") {
                    bw = v.parse().unwrap_or(0);
                } else if let Some(v) = part.strip_prefix("RESOLUTION=") {
                    if let Some((rw, rh)) = v.split_once('x') {
                        w = rw.parse().unwrap_or(0);
                        h = rh.parse().unwrap_or(0);
                    }
                } else if let Some(v) = part.strip_prefix("FRAME-RATE=") {
                    fps = (v.parse::<f32>().unwrap_or(30.0) * 100.0).round() as u32;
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

/// Selects the best H.264 variant capped at 1080p60 for LG webOS 3.5 Starfish hardware decode.
pub fn select_webos_variant(variants: &[HlsVariant], max_bandwidth: u64) -> Option<&HlsVariant> {
    variants
        .iter()
        .filter(|v| v.height <= 1080 && v.bandwidth <= max_bandwidth)
        .max_by_key(|v| (v.height, v.frame_rate_x100, v.bandwidth))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_selects_webos_hls_variant() {
        let m3u8 = "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=6500000,RESOLUTION=1920x1080,FRAME-RATE=60.0,CODECS=\"avc1.64002a\"\nhttps://example.com/1080p60.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=2500000,RESOLUTION=1280x720,FRAME-RATE=30.0,CODECS=\"avc1.4d401f\"\nhttps://example.com/720p30.m3u8\n";
        let vars = parse_master_m3u8(m3u8);
        assert_eq!(vars.len(), 2);
        let best = select_webos_variant(&vars, 8_000_000).expect("variant");
        assert_eq!(best.height, 1080);
        let capped = select_webos_variant(&vars, 3_000_000).expect("variant");
        assert_eq!(capped.height, 720);
    }
}
