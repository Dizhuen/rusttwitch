use serde_json::json;

/// LG webOS 3.5 Back button scancode (RFD 0001 C5 & RFD 0003 P3-C5).
pub const WEBOS_SCANCODE_BACK: i32 = 482;

/// Strict SDL2 `dlopen` search order: system webOS SDL2 first.
pub fn sdl2_candidate_paths() -> [&'static str; 2] {
    ["/usr/lib/libSDL2-2.0.so.0", "./lib/libSDL2-2.0.so.0"]
}

/// Builds Starfish `BUFFERSTREAM` load JSON manifest for hardware H.264/AAC decode (RFD 0001 C4).
pub fn build_starfish_load_json(width: u32, height: u32, sample_rate: u32) -> String {
    json!({
        "mediaTransportType": "BUFFERSTREAM",
        "option": {
            "appId": "org.rusttwitch.app",
            "windowId": "_Window_Id_1",
            "externalStreamingInfo": {
                "contents": {
                    "codec": {
                        "video": "H264",
                        "audio": "AAC"
                    },
                    "esInfo": {
                        "videoWidth": width,
                        "videoHeight": height,
                        "audioSampleRate": sample_rate
                    }
                }
            }
        }
    })
    .to_string()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemoteKey {
    Up,
    Down,
    Left,
    Right,
    Ok,
    Back,
    PlayPause,
    Red,
    Green,
    Yellow,
    Blue,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starfish_load_json_contains_app_id_and_bufferstream() {
        let s = build_starfish_load_json(1920, 1080, 48_000);
        assert!(s.contains("org.rusttwitch.app"));
        assert!(s.contains("BUFFERSTREAM"));
        assert!(s.contains("1920"));
    }

    #[test]
    fn system_sdl2_is_first_candidate() {
        assert_eq!(sdl2_candidate_paths()[0], "/usr/lib/libSDL2-2.0.so.0");
    }
}
