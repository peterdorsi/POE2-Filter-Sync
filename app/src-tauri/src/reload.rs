//! The reload key: while PoE2 is the window in front, one press of the key types
//! `/reloaditemfilter` into the game's chat, so a synced filter loads without
//! reselecting it. One press sends one chat command, which GGG's macro rules allow;
//! nothing is ever sent without a key press. The key is only held while the game is
//! in front, so it stays free for every other program.

use crate::AppState;
use pfs_core::config::Config;
use std::time::Duration;
use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

pub const COMMAND: &str = "/reloaditemfilter";

/// Checks a key name such as "F9" or "Ctrl+Shift+R" ("" is off).
pub fn check_key(key: &str) -> Result<(), String> {
    let key = key.trim();
    if key.is_empty() {
        return Ok(());
    }
    key.parse::<Shortcut>().map(|_| ()).map_err(|e| format!("Reload key “{key}” is not a key PFS understands ({e})"))
}

/// Follows the foreground window and holds the reload key only while PoE2 is in front.
pub async fn watch(app: AppHandle) {
    let mut held: Option<Shortcut> = None;
    let mut key = String::new();
    for tick in 0u64.. {
        // The setting is re-read every few seconds, not on every check.
        // An unreadable file keeps the last key, so a typo can't turn on the default one.
        if tick % 10 == 0 {
            if let Ok(cfg) = Config::load(&app.state::<AppState>().paths) {
                key = cfg.reload_hotkey.trim().to_string();
            }
        }
        let want = if !key.is_empty() && game_in_front() { key.parse::<Shortcut>().ok() } else { None };
        if want != held {
            let gs = app.global_shortcut();
            if let Some(old) = held.take() {
                let _ = gs.unregister(old);
            }
            if let Some(s) = want {
                let ok = gs.on_shortcut(s, |_app, _s, ev| {
                    if ev.state == ShortcutState::Pressed {
                        std::thread::spawn(send);
                    }
                });
                // Another program may own the key; try again on the next change.
                if ok.is_ok() {
                    held = Some(s);
                }
            }
        }
        tokio::time::sleep(Duration::from_millis(400)).await;
    }
}

#[cfg(windows)]
fn game_in_front() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetForegroundWindow, GetWindowTextW};
    unsafe {
        let w = GetForegroundWindow();
        if w.is_null() {
            return false;
        }
        let mut buf = [0u16; 128];
        let n = GetClassNameW(w, buf.as_mut_ptr(), buf.len() as i32);
        if String::from_utf16_lossy(&buf[..n.max(0) as usize]) != "POEWindowClass" {
            return false;
        }
        let n = GetWindowTextW(w, buf.as_mut_ptr(), buf.len() as i32);
        // PoE1 uses the same window class, titled "Path of Exile".
        String::from_utf16_lossy(&buf[..n.max(0) as usize]).starts_with("Path of Exile 2")
    }
}

#[cfg(not(windows))]
fn game_in_front() -> bool {
    false
}

/// Opens chat, pastes the command over anything typed there, and sends it.
/// The clipboard is put back afterwards.
#[cfg(windows)]
fn send() {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VK_CONTROL, VK_LWIN,
        VK_MENU, VK_RETURN, VK_RWIN, VK_SHIFT,
    };
    const VK_A: u16 = 0x41;
    const VK_V: u16 = 0x56;

    // Let go of the key's own modifiers first, or Enter becomes Ctrl+Enter.
    let held = |vk: u16| unsafe { (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0 };
    for _ in 0..50 {
        if ![VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN].iter().any(|&k| held(k)) {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    if !game_in_front() {
        return;
    }
    let Ok(mut cb) = arboard::Clipboard::new() else { return };
    let previous = cb.get_text().ok();
    if cb.set_text(COMMAND).is_err() {
        return;
    }
    let key = |vk: u16, up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: if up { KEYEVENTF_KEYUP } else { 0 }, time: 0, dwExtraInfo: 0 },
        },
    };
    let keys = [
        key(VK_RETURN, false),
        key(VK_RETURN, true),
        key(VK_CONTROL, false),
        key(VK_A, false),
        key(VK_A, true),
        key(VK_V, false),
        key(VK_V, true),
        key(VK_CONTROL, true),
        key(VK_RETURN, false),
        key(VK_RETURN, true),
    ];
    unsafe { SendInput(keys.len() as u32, keys.as_ptr(), std::mem::size_of::<INPUT>() as i32) };
    // The game reads the clipboard on Ctrl+V; give it time before putting it back.
    std::thread::sleep(Duration::from_millis(400));
    if let Some(prev) = previous {
        if cb.get_text().ok().as_deref() == Some(COMMAND) {
            let _ = cb.set_text(prev);
        }
    }
}

#[cfg(not(windows))]
fn send() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_checked() {
        assert!(check_key("").is_ok());
        assert!(check_key("F9").is_ok());
        assert!(check_key("Ctrl+Shift+R").is_ok());
        assert!(check_key("Banana").is_err());
    }
}
