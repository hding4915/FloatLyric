//! Simplified → Traditional Chinese for display (spec #25, #33). Character-level, through Windows'
//! `LCMapStringEx`, so nothing is bundled.
// shortcut: character-level only (干 → 乾/幹 can be wrong); upgrade to an OpenCC-style phrase table if wrong characters show up often.

use windows::Win32::Globalization::{LCMAP_TRADITIONAL_CHINESE, LCMapStringEx};
use windows::Win32::Foundation::LPARAM;
use windows::core::w;

/// Hiragana, katakana (and their extensions, half-width katakana): Japanese text, whose kanji
/// like 国 or 気 must not be turned into Traditional characters.
pub fn has_kana(text: &str) -> bool {
    text.chars().any(|c| matches!(c, '\u{3041}'..='\u{309F}' | '\u{30A0}'..='\u{30FF}' | '\u{31F0}'..='\u{31FF}' | '\u{FF66}'..='\u{FF9D}'))
}

/// `text` with Simplified characters mapped to Traditional; unchanged if Windows can't map it.
pub fn to_traditional(text: &str) -> String {
    let src: Vec<u16> = text.encode_utf16().collect();
    if src.is_empty() {
        return String::new();
    }
    let mut out = vec![0u16; src.len()]; // one-to-one mapping: same length
    let n = unsafe { LCMapStringEx(w!("zh-CN"), LCMAP_TRADITIONAL_CHINESE, &src, Some(&mut out), None, None, LPARAM(0)) };
    if n <= 0 { text.to_string() } else { String::from_utf16_lossy(&out[..n as usize]) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kana_marks_japanese_text() {
        assert!(has_kana("君の名は"));
        assert!(has_kana("カタカナ"));
        assert!(has_kana("ｶﾀｶﾅ"));
        assert!(!has_kana("国境"), "kanji alone can't tell");
        assert!(!has_kana("风起时 谁在山外等"));
        assert!(!has_kana("Hello, world"));
    }

    #[test]
    fn simplified_line_becomes_traditional() {
        assert_eq!(to_traditional("风起时 谁在山外等"), "風起時 誰在山外等");
        assert_eq!(to_traditional("Hello 世界"), "Hello 世界");
        assert_eq!(to_traditional(""), "");
    }
}
