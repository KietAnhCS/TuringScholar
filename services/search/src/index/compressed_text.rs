//! Body text compression.

use std::io::{Read, Write};

use flate2::{Compression, read::ZlibDecoder, write::ZlibEncoder};

/// zlib (RFC 1950), level 6. Empty text gives an empty array.
pub fn compress(text: &str) -> Vec<u8> {
    if text.is_empty() {
        return Vec::new();
    }
    let mut encoder = ZlibEncoder::new(Vec::with_capacity(text.len() / 3), Compression::new(6));
    encoder
        .write_all(text.as_bytes())
        .and_then(|()| encoder.finish())
        .expect("writing to memory cannot fail")
}

/// Empty or corrupt input gives "".
pub fn decompress(data: &[u8]) -> String {
    let mut bytes = Vec::new();
    if data.is_empty() || ZlibDecoder::new(data).read_to_end(&mut bytes).is_err() {
        return String::new();
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_bad_input() {
        let text = "Máy tính xách tay cấu hình mạnh phù hợp cho sinh viên.";
        let data = compress(text);
        assert_eq!(data[0], 0x78);
        assert_eq!(decompress(&data), text);
        assert!(compress("").is_empty());
        assert_eq!(decompress(&[]), "");
        assert_eq!(decompress(b"not zlib"), "");
        assert_eq!(decompress(&data[..data.len() / 2]), "");
    }

    #[test]
    fn repetitive_text_shrinks_at_least_fourfold() {
        let text = "Công nghệ thông tin đang thay đổi cách con người làm việc và học tập mỗi ngày. ".repeat(40);
        assert!(compress(&text).len() * 4 < text.len());
    }
}
