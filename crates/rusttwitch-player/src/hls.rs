//! Twitch Usher HLS master & media playlist parser.

#[derive(Debug, Clone, PartialEq)]
pub struct HlsVariant {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub fps: f32,
    pub bandwidth: u64,
    pub codecs: String,
    pub url: String,
    pub is_audio_only: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct HlsSegment {
    pub seq: u64,
    pub duration_secs: f64,
    pub url: String,
    pub discontinuity: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MediaPlaylist {
    pub target_duration_secs: f64,
    pub media_sequence: u64,
    pub segments: Vec<HlsSegment>,
    pub ad_break_active: bool,
    pub map_uri: Option<String>,
}

/// Parses a Twitch Usher master M3U8 playlist into selectable quality variants.
pub fn parse_master_playlist(m3u8: &str, base_url: &str) -> Vec<HlsVariant> {
    let mut variants = Vec::new();
    let mut group_names: Vec<(String, String)> = Vec::new();
    let mut pending_inf: Option<String> = None;

    for raw_line in m3u8.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("#EXT-X-MEDIA:") {
            let group_id = extract_attr(rest, "GROUP-ID").unwrap_or_default();
            let name = extract_attr(rest, "NAME").unwrap_or_default();
            if !group_id.is_empty() && !name.is_empty() {
                group_names.push((group_id, name));
            }
        } else if let Some(rest) = line.strip_prefix("#EXT-X-STREAM-INF:") {
            pending_inf = Some(rest.to_string());
        } else if !line.starts_with('#') {
            if let Some(inf) = pending_inf.take() {
                let bandwidth = extract_attr(&inf, "BANDWIDTH")
                    .and_then(|s| s.parse::<u64>().ok())
                    .unwrap_or(0);
                let codecs = extract_attr(&inf, "CODECS").unwrap_or_default();
                let video_group = extract_attr(&inf, "VIDEO").unwrap_or_default();
                let fps = extract_attr(&inf, "FRAME-RATE")
                    .and_then(|s| s.parse::<f32>().ok())
                    .unwrap_or_else(|| {
                        if video_group.contains("p60") || video_group.contains("60") {
                            60.0
                        } else {
                            30.0
                        }
                    });
                let (width, height) = extract_attr(&inf, "RESOLUTION")
                    .and_then(|r| {
                        let (w, h) = r.split_once('x')?;
                        Some((w.parse::<u32>().ok()?, h.parse::<u32>().ok()?))
                    })
                    .unwrap_or((0, 0));

                let is_audio_only = video_group.eq_ignore_ascii_case("audio_only")
                    || (width == 0 && height == 0 && !codecs.contains("avc1"));

                let mut name = group_names
                    .iter()
                    .find(|(g, _)| g == &video_group)
                    .map(|(_, n)| n.clone())
                    .unwrap_or_default();
                if name.is_empty() {
                    if is_audio_only {
                        name = "Audio Only".to_string();
                    } else if height > 0 {
                        if fps >= 50.0 {
                            name = format!("{height}p60");
                        } else {
                            name = format!("{height}p");
                        }
                    } else {
                        name = "Source".to_string();
                    }
                }

                variants.push(HlsVariant {
                    name,
                    width,
                    height,
                    fps,
                    bandwidth,
                    codecs,
                    url: resolve_url(base_url, line),
                    is_audio_only,
                });
            }
        }
    }

    // Sort highest resolution/bandwidth first, audio-only last.
    variants.sort_by(|a, b| {
        a.is_audio_only
            .cmp(&b.is_audio_only)
            .then_with(|| b.height.cmp(&a.height))
            .then_with(|| b.bandwidth.cmp(&a.bandwidth))
    });
    variants
}

/// Selects the best variant matching `preferred` (e.g. `"auto"`, `"720p60"`, `"1080p60"`).
/// On LG webOS 3.5, prefers H.264 (`avc1`) variants and caps `"auto"` at <= 1080p60.
pub fn select_variant<'a>(
    variants: &'a [HlsVariant],
    preferred: &str,
    prefer_60fps: bool,
) -> Option<&'a HlsVariant> {
    if variants.is_empty() {
        return None;
    }
    let pref = preferred.trim().to_ascii_lowercase();
    if !pref.is_empty() && pref != "auto" && pref != "source" {
        if let Some(v) = variants
            .iter()
            .find(|v| v.name.to_ascii_lowercase().contains(&pref))
        {
            return Some(v);
        }
    }

    // When 60 FPS is disabled, prefer <= 35 fps avc1 variants <= 1080p first.
    if !prefer_60fps {
        if let Some(v) = variants.iter().find(|v| {
            !v.is_audio_only
                && v.height <= 1080
                && v.fps <= 35.0
                && (v.codecs.is_empty() || v.codecs.contains("avc1"))
        }) {
            return Some(v);
        }
    }

    // Prefer non-audio-only avc1 variants <= 1080p for LG webOS 3.5 Starfish stability.
    if let Some(v) = variants.iter().find(|v| {
        !v.is_audio_only
            && v.height <= 1080
            && (v.codecs.is_empty() || v.codecs.contains("avc1"))
    }) {
        return Some(v);
    }
    variants
        .iter()
        .find(|v| !v.is_audio_only)
        .or_else(|| variants.first())
}

/// Parses an HLS media playlist into segments with sequence numbers, discontinuity flags,
/// and Twitch SSAI ad-break detection.
pub fn parse_media_playlist(m3u8: &str, base_url: &str) -> MediaPlaylist {
    let mut target_duration_secs = 2.0;
    let mut media_sequence: u64 = 0;
    let mut seq_offset: u64 = 0;
    let mut pending_dur: Option<f64> = None;
    let mut pending_disc = false;
    let mut ad_break_active = false;
    let mut map_uri: Option<String> = None;
    let mut segments = Vec::new();

    for raw_line in m3u8.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("#EXT-X-TARGETDURATION:") {
            if let Ok(d) = rest.trim().parse::<f64>() {
                target_duration_secs = d.clamp(0.5, 15.0);
            }
        } else if let Some(rest) = line.strip_prefix("#EXT-X-MEDIA-SEQUENCE:") {
            if let Ok(s) = rest.trim().parse::<u64>() {
                media_sequence = s;
            }
        } else if let Some(rest) = line.strip_prefix("#EXT-X-MAP:") {
            if let Some(u) = extract_attr(rest, "URI") {
                map_uri = Some(resolve_url(base_url, &u));
            }
        } else if line.starts_with("#EXT-X-DISCONTINUITY") {
            pending_disc = true;
        } else if line.starts_with("#EXT-X-DATERANGE:") {
            if line.contains("twitch-stitched-ad") || line.contains("X-TV-TWITCH-AD-URL") {
                ad_break_active = true;
            }
        } else if let Some(rest) = line.strip_prefix("#EXTINF:") {
            let dur_str = rest.split(',').next().unwrap_or("2.0").trim();
            pending_dur = Some(dur_str.parse::<f64>().unwrap_or(2.0).clamp(0.1, 30.0));
        } else if !line.starts_with('#') {
            if let Some(dur) = pending_dur.take() {
                segments.push(HlsSegment {
                    seq: media_sequence.saturating_add(seq_offset),
                    duration_secs: dur,
                    url: resolve_url(base_url, line),
                    discontinuity: pending_disc,
                });
                pending_disc = false;
                seq_offset += 1;
            }
        }
    }

    MediaPlaylist {
        target_duration_secs,
        media_sequence,
        segments,
        ad_break_active,
        map_uri,
    }
}

fn extract_attr(line: &str, key: &str) -> Option<String> {
    let needle = format!("{key}=");
    let mut idx = 0;
    while let Some(pos) = line[idx..].find(&needle) {
        let start = idx + pos;
        let boundary_ok = start == 0 || line.as_bytes()[start - 1] == b',';
        if boundary_ok {
            let val_start = start + needle.len();
            let rest = &line[val_start..];
            if let Some(after_quote) = rest.strip_prefix('"') {
                let end = after_quote.find('"').unwrap_or(after_quote.len());
                return Some(after_quote[..end].to_string());
            } else {
                let end = rest.find(',').unwrap_or(rest.len());
                return Some(rest[..end].trim().to_string());
            }
        }
        idx = start + needle.len();
    }
    None
}

pub fn resolve_url(base: &str, rel: &str) -> String {
    if rel.starts_with("http://") || rel.starts_with("https://") {
        return rel.to_string();
    }
    if rel.starts_with("//") {
        return format!("https:{rel}");
    }
    let clean_base = base.split('?').next().unwrap_or(base);
    if rel.starts_with('/') {
        if let Some(scheme_end) = clean_base.find("://") {
            let rest = &clean_base[scheme_end + 3..];
            if let Some(slash) = rest.find('/') {
                return format!("{}{}", &clean_base[..scheme_end + 3 + slash], rel);
            }
            return format!("{clean_base}{rel}");
        }
    }
    if let Some(last_slash) = clean_base.rfind('/') {
        format!("{}{}", &clean_base[..=last_slash], rel)
    } else {
        rel.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_usher_master_and_selects_avc1() {
        let m3u8 = "\
#EXTM3U
#EXT-X-MEDIA:TYPE=VIDEO,GROUP-ID=\"chunked\",NAME=\"1080p60 (source)\"
#EXT-X-STREAM-INF:BANDWIDTH=6200000,RESOLUTION=1920x1080,CODECS=\"avc1.64002A,mp4a.40.2\",VIDEO=\"chunked\",FRAME-RATE=60.000
https://video-weaver.example/1080.m3u8
#EXT-X-MEDIA:TYPE=VIDEO,GROUP-ID=\"720p60\",NAME=\"720p60\"
#EXT-X-STREAM-INF:BANDWIDTH=3100000,RESOLUTION=1280x720,CODECS=\"avc1.4D401F,mp4a.40.2\",VIDEO=\"720p60\",FRAME-RATE=60.000
https://video-weaver.example/720.m3u8
#EXT-X-MEDIA:TYPE=VIDEO,GROUP-ID=\"audio_only\",NAME=\"Audio Only\"
#EXT-X-STREAM-INF:BANDWIDTH=160000,CODECS=\"mp4a.40.2\",VIDEO=\"audio_only\"
https://video-weaver.example/audio.m3u8
";
        let vars = parse_master_playlist(m3u8, "https://usher.ttvnw.net/api/channel/hls/test.m3u8");
        assert_eq!(vars.len(), 3);
        assert_eq!(vars[0].height, 1080);
        assert!(vars[2].is_audio_only);
        assert_eq!(select_variant(&vars, "auto", true).unwrap().height, 1080);
        assert_eq!(select_variant(&vars, "720p60", true).unwrap().height, 720);
    }

    #[test]
    fn parses_media_playlist_with_discontinuity_and_ad() {
        let m3u8 = "\
#EXTM3U
#EXT-X-TARGETDURATION:2
#EXT-X-MEDIA-SEQUENCE:100
#EXT-X-DATERANGE:ID=\"ad1\",CLASS=\"twitch-stitched-ad\"
#EXTINF:2.000,
seg100.ts
#EXT-X-DISCONTINUITY
#EXTINF:2.002,
https://cdn.example/seg101.ts
";
        let pl = parse_media_playlist(m3u8, "https://cdn.example/live/index.m3u8");
        assert!(pl.ad_break_active);
        assert_eq!(pl.segments.len(), 2);
        assert_eq!(pl.segments[0].seq, 100);
        assert_eq!(pl.segments[0].url, "https://cdn.example/live/seg100.ts");
        assert!(!pl.segments[0].discontinuity);
        assert_eq!(pl.segments[1].seq, 101);
        assert!(pl.segments[1].discontinuity);
    }
}
