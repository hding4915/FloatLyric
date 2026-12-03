//! "Start with Windows": a `FloatLyric` value under the current user's `Run` key pointing at this exe.

use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW};
use windows::core::{PCWSTR, Result, w};

const RUN: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const NAME: PCWSTR = w!("FloatLyric");

pub fn enabled() -> bool {
    is_set(RUN)
}

pub fn set(on: bool) -> Result<()> {
    set_in(RUN, on)
}

fn is_set(key: PCWSTR) -> bool {
    unsafe { RegGetValueW(HKEY_CURRENT_USER, key, NAME, RRF_RT_REG_SZ, None, None, None) }.is_ok()
}

// shortcut: the value holds the exe path at the time it was turned on; moving the portable exe
// needs a toggle off and on. Rewrite it at startup if that bites.
fn set_in(key: PCWSTR, on: bool) -> Result<()> {
    let err = unsafe {
        if on {
            let exe = std::env::current_exe().map_err(|e| windows::core::Error::new(windows::core::HRESULT(-1), e.to_string()))?;
            let cmd: Vec<u16> = format!("\"{}\"", exe.display()).encode_utf16().chain([0]).collect();
            RegSetKeyValueW(HKEY_CURRENT_USER, key, NAME, REG_SZ.0, Some(cmd.as_ptr().cast()), (cmd.len() * 2) as u32)
        } else {
            match RegDeleteKeyValueW(HKEY_CURRENT_USER, key, NAME) {
                ERROR_FILE_NOT_FOUND => return Ok(()), // already off
                e => e,
            }
        }
    };
    err.ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Registry::RegDeleteTreeW;

    #[test]
    fn toggles_a_run_value() {
        let key = w!(r"Software\FloatLyricTest"); // not the real Run key: tests mustn't add a login item
        assert!(!is_set(key));
        set_in(key, true).unwrap();
        assert!(is_set(key));
        set_in(key, false).unwrap();
        assert!(!is_set(key));
        set_in(key, false).unwrap(); // already off is fine
        unsafe { let _ = RegDeleteTreeW(HKEY_CURRENT_USER, key); }
    }
}
