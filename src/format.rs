//! Turning raw media values into text.

/// `h:mm:ss` or `m:ss`. Streams without an end have a non-finite duration.
pub fn duration(seconds: f64) -> String {
    if !seconds.is_finite() {
        return "Live".into();
    }
    let total = seconds.max(0.0).round() as u64;
    let (h, m, s) = (total / 3600, total / 60 % 60, total % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

pub fn bit_rate(bits_per_second: f32) -> String {
    if bits_per_second >= 1_000_000.0 {
        format!("{:.1} Mbit/s", bits_per_second / 1_000_000.0)
    } else {
        format!("{:.0} kbit/s", bits_per_second / 1000.0)
    }
}

/// `29.97 fps`, but `30 fps` rather than `30.00 fps`.
pub fn frame_rate(fps: f32) -> String {
    let text = format!("{fps:.2}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    format!("{text} fps")
}

/// A readable name for a Core Media format code, or the code itself if it isn't a known one.
pub fn codec(code: u32) -> String {
    let bytes = code.to_be_bytes();
    let name = match &bytes {
        b"avc1" | b"avc3" => "H.264",
        b"hvc1" | b"hev1" => "HEVC",
        b"dvh1" | b"dvhe" => "Dolby Vision",
        b"av01" => "AV1",
        b"vp09" => "VP9",
        b"mp4v" => "MPEG-4 Video",
        b"jpeg" => "Motion JPEG",
        b"apco" => "ProRes 422 Proxy",
        b"apcs" => "ProRes 422 LT",
        b"apcn" => "ProRes 422",
        b"apch" => "ProRes 422 HQ",
        b"ap4h" => "ProRes 4444",
        b"ap4x" => "ProRes 4444 XQ",
        b"aac " => "AAC",
        b"aach" | b"aacp" => "HE-AAC",
        b"alac" => "Apple Lossless",
        b"ac-3" => "Dolby Digital",
        b"ec-3" => "Dolby Digital Plus",
        b".mp3" => "MP3",
        b"lpcm" => "PCM",
        b"flac" => "FLAC",
        b"opus" => "Opus",
        _ => return String::from_utf8_lossy(&bytes).trim().to_owned(),
    };
    name.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations() {
        assert_eq!(duration(0.4), "0:00");
        assert_eq!(duration(65.0), "1:05");
        assert_eq!(duration(3661.0), "1:01:01");
        assert_eq!(duration(f64::NAN), "Live");
    }

    #[test]
    fn rates() {
        assert_eq!(bit_rate(5_250_000.0), "5.2 Mbit/s");
        assert_eq!(bit_rate(128_000.0), "128 kbit/s");
        assert_eq!(frame_rate(30.0), "30 fps");
        assert_eq!(frame_rate(29.97003), "29.97 fps");
    }

    #[test]
    fn codecs() {
        assert_eq!(codec(u32::from_be_bytes(*b"avc1")), "H.264");
        assert_eq!(codec(u32::from_be_bytes(*b"aac ")), "AAC");
        assert_eq!(codec(u32::from_be_bytes(*b"xyz ")), "xyz");
    }
}
