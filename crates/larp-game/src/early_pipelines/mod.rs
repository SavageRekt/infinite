//! Early pipeline keys recorded from the loading screen into the world.

/// Returns the newline-separated early pipeline keys for `blake3_hex`, if any.
pub fn keys(blake3_hex: &str) -> &'static str {
    if blake3_hex.starts_with("b99f876b74d4a77f") {
        include_str!("b99f876b74d4a77f.txt")
    } else {
        ""
    }
}
