//! Zero-keylogging `;;` trigger hook, caret screen anchor locator, and in-place sentence
//! selection & replacement engine for Windows 10 & 11.
//!
//! Security & Privacy Invariant:
//! `SemicolonDetector` stores ZERO typed characters in memory or on disk. Its entire state is a
//! 1-byte counter (`count: 0 | 1`) and a monotonic timestamp (`first_at_ms: u64`) for unshifted
//! `VK_OEM_1` (`;`). Every other keystroke immediately resets `count = 0` and passes straight
//! through to Windows untouched without ever decoding or buffering characters.

use crate::config::SelectionScope;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::thread;
use std::time::{Duration, Instant};

/// Tag stamped on Phrasebar's own synthetic `SendInput` events so `WH_KEYBOARD_LL` ignores them.
pub const PHRASEBAR_TAG: usize = 0x5048_5242; // "PHRB"
pub const VK_SEMICOLON_US: u16 = 0xBA; // VK_OEM_1 (`;:` key)

static HOOK_ENABLED: AtomicBool = AtomicBool::new(true);
static HOOK_WINDOW_MS: AtomicU64 = AtomicU64::new(650);
static SKIP_PASSWORDS: AtomicBool = AtomicBool::new(true);
static LIVE_STREAK: AtomicU8 = AtomicU8::new(0);
static REPHRASE_BUSY: AtomicBool = AtomicBool::new(false);
static CANCEL_REQUESTED: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Debug)]
pub struct TriggerSignal {
    pub fg_hwnd: isize,
    pub anchor_x: i32,
    pub anchor_y: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HookDecision {
    PassThrough,
    TriggerAndSwallowSecondSemicolon,
    CancelActiveRephrase,
}

/// Provably buffer-free 2-semicolon finite-state detector (`size_of::<SemicolonDetector>() == 16`).
#[derive(Clone, Copy, Debug, Default)]
pub struct SemicolonDetector {
    pub count: u8,
    pub first_at_ms: u64,
}

impl SemicolonDetector {
    pub fn reset(&mut self) {
        self.count = 0;
        self.first_at_ms = 0;
    }

    pub fn feed_key(
        &mut self,
        vk: u16,
        is_key_down: bool,
        shift_down: bool,
        ctrl_alt_win_down: bool,
        injected: bool,
        rephrase_busy: bool,
        now_ms: u64,
        window_ms: u64,
    ) -> HookDecision {
        if injected {
            return HookDecision::PassThrough;
        }
        if !is_key_down {
            return HookDecision::PassThrough;
        }
        // Allow pressing Escape while rephrasing is in progress to cancel and keep original text
        if rephrase_busy {
            self.reset();
            if vk == 0x1B {
                return HookDecision::CancelActiveRephrase;
            }
            return HookDecision::PassThrough;
        }

        // Ignore bare modifier presses themselves, but any modified combo resets the streak
        let is_modifier_vk = matches!(
            vk,
            0x10 | 0x11 | 0x12 | 0xA0 | 0xA1 | 0xA2 | 0xA3 | 0xA4 | 0xA5 | 0x5B | 0x5C
        );
        if is_modifier_vk {
            return HookDecision::PassThrough;
        }

        if ctrl_alt_win_down || shift_down || vk != VK_SEMICOLON_US {
            // Shift + `;` is `:`, and any other letter/number/symbol immediately resets to 0!
            self.reset();
            return HookDecision::PassThrough;
        }

        // Unshifted `;` key-down!
        if self.count == 1 && now_ms.saturating_sub(self.first_at_ms) <= window_ms {
            self.reset();
            HookDecision::TriggerAndSwallowSecondSemicolon
        } else {
            self.count = 1;
            self.first_at_ms = now_ms;
            HookDecision::PassThrough
        }
    }
}

pub fn sync_hook_settings(enabled: bool, double_tap_ms: u64, skip_passwords: bool) {
    HOOK_ENABLED.store(enabled, Ordering::Release);
    HOOK_WINDOW_MS.store(double_tap_ms.clamp(250, 1500), Ordering::Release);
    SKIP_PASSWORDS.store(skip_passwords, Ordering::Release);
    if !enabled {
        LIVE_STREAK.store(0, Ordering::Release);
    }
}

pub fn current_semicolon_streak() -> u8 {
    LIVE_STREAK.load(Ordering::Relaxed)
}

pub fn set_rephrase_busy(busy: bool) {
    if busy {
        CANCEL_REQUESTED.store(false, Ordering::Release);
    }
    REPHRASE_BUSY.store(busy, Ordering::Release);
}

pub fn is_cancel_requested() -> bool {
    CANCEL_REQUESTED.load(Ordering::Acquire)
}

/// Abbreviation- and decimal-safe trailing sentence splitter.
/// Given the text before `;;`, returns `(untouched_prefix, sentence_to_rephrase)`.
pub fn extract_target_sentence(paragraph: &str, scope: SelectionScope) -> Option<(String, String)> {
    let clean = paragraph.strip_suffix(';').unwrap_or(paragraph);
    let trimmed_end = clean.trim_end();
    if trimmed_end.trim().is_empty() {
        return None;
    }

    if scope == SelectionScope::WholeParagraph {
        let leading_ws_len = trimmed_end.len() - trimmed_end.trim_start().len();
        let prefix = clean[..leading_ws_len].to_string();
        let target = trimmed_end[leading_ws_len..].to_string();
        return (!target.is_empty()).then_some((prefix, target));
    }

    // Trailing Sentence mode: scan for the last real sentence boundary (`.`, `!`, `?`, or `\n`)
    // followed by whitespace and a new sentence.
    let chars: Vec<(usize, char)> = trimmed_end.char_indices().collect();
    let mut split_byte: Option<usize> = None;

    for i in 0..chars.len() {
        let (b_idx, ch) = chars[i];
        if ch == '\n' {
            let next_b = b_idx + ch.len_utf8();
            if !trimmed_end[next_b..].trim().is_empty() {
                split_byte = Some(next_b);
            }
            continue;
        }
        if !matches!(ch, '.' | '!' | '?') {
            continue;
        }
        // Must be followed by at least one whitespace character and non-empty trailing text
        let Some(&(after_punct_b, next_ch)) = chars.get(i + 1) else {
            continue;
        };
        if !next_ch.is_whitespace() {
            // Inside `v0.7.3`, `3.14`, `example.com`, etc. -> NOT a sentence end!
            continue;
        }

        if ch == '.' && is_common_abbreviation(&trimmed_end[..b_idx]) {
            continue;
        }

        // Advance past whitespace after `.` / `!` / `?`
        let rest = &trimmed_end[after_punct_b..];
        let ws_bytes = rest.len() - rest.trim_start().len();
        let candidate_start = after_punct_b + ws_bytes;
        if !trimmed_end[candidate_start..].trim().is_empty() {
            split_byte = Some(candidate_start);
        }
    }

    match split_byte {
        Some(idx) => {
            let prefix = clean[..idx].to_string();
            let target = trimmed_end[idx..].to_string();
            (!target.trim().is_empty()).then_some((prefix, target))
        }
        None => {
            let leading_ws_len = trimmed_end.len() - trimmed_end.trim_start().len();
            let prefix = clean[..leading_ws_len].to_string();
            let target = trimmed_end[leading_ws_len..].to_string();
            (!target.is_empty()).then_some((prefix, target))
        }
    }
}

fn is_common_abbreviation(before_dot: &str) -> bool {
    let word = before_dot
        .rsplit(|c: char| c.is_whitespace() || c == '(' || c == '[')
        .next()
        .unwrap_or("");
    let lower = word.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "mr" | "mrs"
            | "ms"
            | "dr"
            | "prof"
            | "sr"
            | "jr"
            | "vs"
            | "etc"
            | "e.g"
            | "eg"
            | "i.e"
            | "ie"
            | "approx"
            | "dept"
            | "est"
            | "min"
            | "max"
            | "fig"
            | "no"
            | "st"
    ) || (word.chars().count() == 1 && word.chars().all(|c| c.is_alphabetic()))
}

#[cfg(windows)]
pub fn enable_per_monitor_dpi_awareness() {
    use windows_sys::Win32::UI::HiDpi::{
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
    };
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

#[cfg(not(windows))]
pub fn enable_per_monitor_dpi_awareness() {}

#[cfg(windows)]
pub fn start_semicolon_hook(tx: Sender<TriggerSignal>) -> Result<(), String> {
    use std::cell::RefCell;
    use std::ptr::null_mut;
    use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId,
        KBDLLHOOKSTRUCT, LLKHF_INJECTED, MSG, SetWindowsHookExW, UnhookWindowsHookEx,
        WH_KEYBOARD_LL, WM_KEYDOWN, WM_SYSKEYDOWN,
    };

    thread_local! {
        static DETECTOR: RefCell<SemicolonDetector> = RefCell::new(SemicolonDetector::default());
        static BOOT_INSTANT: Instant = Instant::now();
        static SIGNAL_TX: RefCell<Option<Sender<TriggerSignal>>> = const { RefCell::new(None) };
    }

    unsafe extern "system" fn hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        unsafe {
            if code < 0 || !HOOK_ENABLED.load(Ordering::Relaxed) {
                return CallNextHookEx(null_mut(), code, wparam, lparam);
            }
            let kb = &*(lparam as *const KBDLLHOOKSTRUCT);
            let injected =
                (kb.flags & LLKHF_INJECTED) != 0 || kb.dwExtraInfo == PHRASEBAR_TAG;
            let is_down = wparam as u32 == WM_KEYDOWN || wparam as u32 == WM_SYSKEYDOWN;
            let shift = (GetAsyncKeyState(VK_SHIFT as i32) as u16 & 0x8000) != 0;
            let ctrl = (GetAsyncKeyState(VK_CONTROL as i32) as u16 & 0x8000) != 0;
            let alt = (GetAsyncKeyState(VK_MENU as i32) as u16 & 0x8000) != 0;
            let win = (GetAsyncKeyState(VK_LWIN as i32) as u16 & 0x8000) != 0
                || (GetAsyncKeyState(VK_RWIN as i32) as u16 & 0x8000) != 0;

            let now_ms = BOOT_INSTANT.with(|t0| t0.elapsed().as_millis() as u64);
            let window_ms = HOOK_WINDOW_MS.load(Ordering::Relaxed);
            let busy = REPHRASE_BUSY.load(Ordering::Acquire);

            let decision = DETECTOR.with(|det| {
                let mut d = det.borrow_mut();
                let res = d.feed_key(
                    kb.vkCode as u16,
                    is_down,
                    shift,
                    ctrl || alt || win,
                    injected,
                    busy,
                    now_ms,
                    window_ms,
                );
                LIVE_STREAK.store(d.count, Ordering::Relaxed);
                res
            });

            match decision {
                HookDecision::PassThrough => CallNextHookEx(null_mut(), code, wparam, lparam),
                HookDecision::CancelActiveRephrase => {
                    CANCEL_REQUESTED.store(true, Ordering::Release);
                    CallNextHookEx(null_mut(), code, wparam, lparam)
                }
                HookDecision::TriggerAndSwallowSecondSemicolon => {
                    let fg = GetForegroundWindow();
                    if fg.is_null() {
                        return CallNextHookEx(null_mut(), code, wparam, lparam);
                    }
                    // Skip Phrasebar's own window (except allow testing everywhere else) or password fields
                    let mut pid: u32 = 0;
                    GetWindowThreadProcessId(fg, &mut pid);
                    if pid == std::process::id() {
                        return CallNextHookEx(null_mut(), code, wparam, lparam);
                    }
                    if SKIP_PASSWORDS.load(Ordering::Relaxed)
                        && is_focused_password_field(fg as isize)
                    {
                        return CallNextHookEx(null_mut(), code, wparam, lparam);
                    }

                    let (ax, ay) = locate_caret_anchor(fg as isize);
                    SIGNAL_TX.with(|slot| {
                        if let Some(sender) = slot.borrow().as_ref() {
                            let _ = sender.send(TriggerSignal {
                                fg_hwnd: fg as isize,
                                anchor_x: ax,
                                anchor_y: ay,
                            });
                        }
                    });
                    // Swallow the 2nd `;` so only the 1st `;` needs a single Backspace!
                    1
                }
            }
        }
    }

    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<(), String>>();
    thread::Builder::new()
        .name("phrasebar-semicolon-hook".into())
        .spawn(move || unsafe {
            SIGNAL_TX.with(|slot| *slot.borrow_mut() = Some(tx));
            let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), null_mut(), 0);
            if hook.is_null() {
                let err = std::io::Error::last_os_error();
                let _ = ready_tx.send(Err(format!("Failed to install ;; keyboard hook: {err}")));
                return;
            }
            let _ = ready_tx.send(Ok(()));
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {}
            UnhookWindowsHookEx(hook);
        })
        .map_err(|e| format!("Could not spawn ;; listener thread: {e}"))?;

    ready_rx
        .recv()
        .unwrap_or_else(|_| Err(";; listener thread exited unexpectedly".into()))
}

#[cfg(not(windows))]
pub fn start_semicolon_hook(_tx: Sender<TriggerSignal>) -> Result<(), String> {
    Ok(())
}

/// Detect native Win32 password boxes (`ES_PASSWORD` = `0x0020` on `Edit` controls) so password
/// inputs are never touched even if a password happens to contain `;;`.
#[cfg(windows)]
pub fn is_focused_password_field(fg_hwnd: isize) -> bool {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GUITHREADINFO, GWL_STYLE, GetClassNameW, GetGUIThreadInfo, GetWindowLongW,
        GetWindowThreadProcessId,
    };
    const ES_PASSWORD: i32 = 0x0020;

    unsafe {
        let tid = GetWindowThreadProcessId(fg_hwnd as HWND, std::ptr::null_mut());
        if tid == 0 {
            return false;
        }
        let mut gti: GUITHREADINFO = std::mem::zeroed();
        gti.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
        if GetGUIThreadInfo(tid, &mut gti) == 0 || gti.hwndFocus.is_null() {
            return false;
        }
        let mut cls = [0u16; 64];
        let n = GetClassNameW(gti.hwndFocus, cls.as_mut_ptr(), cls.len() as i32);
        if n <= 0 {
            return false;
        }
        let name = String::from_utf16_lossy(&cls[..n as usize]).to_ascii_lowercase();
        if name.contains("edit") {
            let style = GetWindowLongW(gti.hwndFocus, GWL_STYLE);
            if (style & ES_PASSWORD) != 0 {
                return true;
            }
        }
        false
    }
}

#[cfg(not(windows))]
pub fn is_focused_password_field(_fg_hwnd: isize) -> bool {
    false
}

/// Locate the physical screen coordinates `(x, y)` right above the active text caret
/// (falling back smoothly to the mouse pointer or bottom-center of the active chat window).
#[cfg(windows)]
pub fn locate_caret_anchor(fg_hwnd: isize) -> (i32, i32) {
    use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::{
        ClientToScreen, GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GUITHREADINFO, GetCursorPos, GetGUIThreadInfo, GetWindowRect, GetWindowThreadProcessId,
    };

    unsafe {
        let mut pt = POINT { x: 400, y: 300 };
        let mut found_caret = false;

        let tid = GetWindowThreadProcessId(fg_hwnd as HWND, std::ptr::null_mut());
        if tid != 0 {
            let mut gti: GUITHREADINFO = std::mem::zeroed();
            gti.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
            if GetGUIThreadInfo(tid, &mut gti) != 0
                && !gti.hwndCaret.is_null()
                && (gti.rcCaret.right > gti.rcCaret.left || gti.rcCaret.bottom > gti.rcCaret.top)
            {
                let mut cp = POINT {
                    x: gti.rcCaret.right,
                    y: gti.rcCaret.top,
                };
                if ClientToScreen(gti.hwndCaret, &mut cp) != 0 && (cp.x != 0 || cp.y != 0) {
                    pt = cp;
                    found_caret = true;
                }
            }
        }

        if !found_caret {
            let mut cursor = POINT { x: 0, y: 0 };
            let mut wr = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            let has_cursor = GetCursorPos(&mut cursor) != 0;
            let has_win = GetWindowRect(fg_hwnd as HWND, &mut wr) != 0;
            if has_cursor
                && has_win
                && cursor.x >= wr.left
                && cursor.x <= wr.right
                && cursor.y >= wr.top
                && cursor.y <= wr.bottom
            {
                pt.x = cursor.x;
                pt.y = cursor.y;
            } else if has_win {
                pt.x = wr.left + (wr.right - wr.left) / 2;
                pt.y = (wr.bottom - 110).max(wr.top + 72);
            } else if has_cursor {
                pt = cursor;
            }
        }

        // Clamp inside the active monitor work area so the floating animated capsule never clips
        let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if !mon.is_null() && GetMonitorInfoW(mon, &mut mi) != 0 {
            let r = mi.rcWork;
            let x = pt.x.clamp(r.left + 170, (r.right - 170).max(r.left + 170));
            let y = if pt.y - 68 >= r.top + 12 {
                pt.y - 68
            } else {
                (pt.y + 28).min(r.bottom - 68)
            };
            return (x, y);
        }

        (pt.x, (pt.y - 64).max(24))
    }
}

#[cfg(not(windows))]
pub fn locate_caret_anchor(_fg_hwnd: isize) -> (i32, i32) {
    (640, 360)
}

#[cfg(windows)]
pub fn monitor_dpi_at(x: i32, y: i32) -> u32 {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromPoint};
    use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    unsafe {
        let mon = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        if mon.is_null() {
            return 96;
        }
        let mut dx: u32 = 96;
        let mut dy: u32 = 96;
        if GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) == 0 && dx > 0 {
            dx
        } else {
            96
        }
    }
}

#[cfg(not(windows))]
pub fn monitor_dpi_at(_x: i32, _y: i32) -> u32 {
    96
}

pub struct CapturedSelection {
    pub target_sentence: String,
    pub saved_clipboard_text: Option<String>,
}

#[cfg(windows)]
fn make_key(vk: u16, key_up: bool) -> windows_sys::Win32::UI::Input::KeyboardAndMouse::INPUT {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP,
        VK_END, VK_HOME, VK_LEFT, VK_RIGHT, VK_UP,
    };
    let mut flags = if key_up { KEYEVENTF_KEYUP } else { 0 };
    if matches!(vk, VK_HOME | VK_END | VK_LEFT | VK_RIGHT | VK_UP) {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: PHRASEBAR_TAG,
            },
        },
    }
}

#[cfg(windows)]
fn send_keys(seq: &[windows_sys::Win32::UI::Input::KeyboardAndMouse::INPUT]) {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{INPUT, SendInput};
    if seq.is_empty() {
        return;
    }
    unsafe {
        SendInput(
            seq.len() as u32,
            seq.as_ptr(),
            std::mem::size_of::<INPUT>() as i32,
        );
    }
}

/// 1. Erase the first `;` (the second `;` was swallowed by our hook).
/// 2. Select the preceding text in the focused chat/input field and read it via clipboard
///    (saving & preserving the user's prior clipboard).
/// 3. Narrow the visible blue selection to ONLY `target_sentence` so the user watches the
///    exact sentence highlight while Phrasebar's animated orb rephrases it!
#[cfg(windows)]
pub fn capture_and_highlight_sentence(
    fg_hwnd: isize,
    scope: SelectionScope,
) -> Result<CapturedSelection, String> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        VK_BACK, VK_C, VK_CONTROL, VK_HOME, VK_LEFT, VK_RIGHT, VK_SHIFT, VK_UP,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

    unsafe {
        if GetForegroundWindow() as isize != fg_hwnd {
            return Err("Focus changed before selection.".into());
        }
    }

    let mut cb = arboard::Clipboard::new().map_err(|e| format!("Clipboard unavailable: {e}"))?;
    let saved_clipboard_text = cb.get_text().ok();
    let sentinel = "__PHRASEBAR_EMPTY__";
    let _ = cb.set_text(sentinel);

    // Wait briefly for `;` key-up to settle, then delete the 1st `;`
    thread::sleep(Duration::from_millis(22));
    send_keys(&[make_key(VK_BACK, false), make_key(VK_BACK, true)]);
    thread::sleep(Duration::from_millis(24));

    // Attempt 1: `Ctrl + Shift + Up` selects from caret to start of current paragraph (even across wrapped lines!)
    send_keys(&[
        make_key(VK_CONTROL, false),
        make_key(VK_SHIFT, false),
        make_key(VK_UP, false),
        make_key(VK_UP, true),
        make_key(VK_SHIFT, true),
        make_key(VK_CONTROL, true),
    ]);
    thread::sleep(Duration::from_millis(26));
    send_keys(&[
        make_key(VK_CONTROL, false),
        make_key(VK_C, false),
        make_key(VK_C, true),
        make_key(VK_CONTROL, true),
    ]);

    let mut paragraph = wait_for_copied_text(&mut cb, sentinel, Duration::from_millis(110));

    // Fallback for single-line `<input type="text">` controls where `Ctrl+Shift+Up` is ignored: use `Shift + Home`
    if paragraph.is_none() {
        send_keys(&[
            make_key(VK_SHIFT, false),
            make_key(VK_HOME, false),
            make_key(VK_HOME, true),
            make_key(VK_SHIFT, true),
        ]);
        thread::sleep(Duration::from_millis(26));
        send_keys(&[
            make_key(VK_CONTROL, false),
            make_key(VK_C, false),
            make_key(VK_C, true),
            make_key(VK_CONTROL, true),
        ]);
        paragraph = wait_for_copied_text(&mut cb, sentinel, Duration::from_millis(120));
    }

    let Some(raw_para) = paragraph else {
        restore_clipboard(&mut cb, saved_clipboard_text.as_deref());
        return Err("No sentence found before ;; in the active input.".into());
    };

    // If a stray trailing `;` was still captured, erase it once before narrowing selection
    if raw_para.ends_with(';') {
        let cleaned = raw_para.trim_end_matches(';').to_string();
        if cleaned.trim().is_empty() {
            send_keys(&[make_key(VK_BACK, false), make_key(VK_BACK, true)]);
            restore_clipboard(&mut cb, saved_clipboard_text.as_deref());
            return Err("No sentence found before ;;.".into());
        }
        let _ = cb.set_text(&cleaned);
        send_keys(&[
            make_key(VK_CONTROL, false),
            make_key(VK_HOME - VK_HOME + 0x56, false), // VK_V
            make_key(0x56, true),
            make_key(VK_CONTROL, true),
        ]);
        thread::sleep(Duration::from_millis(24));
        // Re-select cleaned paragraph
        let char_count = cleaned.chars().count().min(1200);
        let mut reselect = Vec::with_capacity(2 + char_count * 2);
        reselect.push(make_key(VK_SHIFT, false));
        for _ in 0..char_count {
            reselect.push(make_key(VK_LEFT, false));
            reselect.push(make_key(VK_LEFT, true));
        }
        reselect.push(make_key(VK_SHIFT, true));
        send_keys(&reselect);
    }

    let Some((prefix, target_sentence)) = extract_target_sentence(&raw_para, scope) else {
        send_keys(&[make_key(VK_RIGHT, false), make_key(VK_RIGHT, true)]);
        restore_clipboard(&mut cb, saved_clipboard_text.as_deref());
        return Err("Nothing to rephrase before ;;.".into());
    };

    // If there are earlier sentences in the same paragraph (`!prefix.is_empty()`), collapse to the
    // right end and highlight ONLY `target_sentence` (`Shift + Left` x N) so earlier text is safe!
    if !prefix.is_empty() {
        send_keys(&[make_key(VK_RIGHT, false), make_key(VK_RIGHT, true)]);
        thread::sleep(Duration::from_millis(14));
        let count = target_sentence.chars().count().min(1500);
        let mut seq = Vec::with_capacity(2 + count * 2);
        seq.push(make_key(VK_SHIFT, false));
        for _ in 0..count {
            seq.push(make_key(VK_LEFT, false));
            seq.push(make_key(VK_LEFT, true));
        }
        seq.push(make_key(VK_SHIFT, true));
        send_keys(&seq);
        thread::sleep(Duration::from_millis(16));
    }

    Ok(CapturedSelection {
        target_sentence,
        saved_clipboard_text,
    })
}

#[cfg(not(windows))]
pub fn capture_and_highlight_sentence(
    _fg_hwnd: isize,
    _scope: SelectionScope,
) -> Result<CapturedSelection, String> {
    Err("Windows required".into())
}

#[cfg(windows)]
fn wait_for_copied_text(
    cb: &mut arboard::Clipboard,
    sentinel: &str,
    timeout: Duration,
) -> Option<String> {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if let Ok(txt) = cb.get_text()
            && txt != sentinel
            && !txt.trim().is_empty()
        {
            return Some(txt);
        }
        thread::sleep(Duration::from_millis(14));
    }
    None
}

fn restore_clipboard(cb: &mut arboard::Clipboard, saved: Option<&str>) {
    match saved {
        Some(prev) => {
            let _ = cb.set_text(prev);
        }
        None => {
            let _ = cb.clear();
        }
    }
}

/// Paste `rephrased` over the currently highlighted sentence in `fg_hwnd`, then restore the user's
/// prior clipboard cleanly so `;;` leaves zero clipboard trace.
#[cfg(windows)]
pub fn replace_highlighted_sentence(
    fg_hwnd: isize,
    rephrased: &str,
    saved_clipboard: Option<&str>,
) -> Result<(), String> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_CONTROL, VK_V};
    use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

    unsafe {
        if GetForegroundWindow() as isize != fg_hwnd {
            return Err("Target chat window lost focus — skipped paste to protect other windows.".into());
        }
    }

    let mut cb = arboard::Clipboard::new().map_err(|e| format!("Clipboard error: {e}"))?;
    cb.set_text(rephrased)
        .map_err(|e| format!("Failed writing rephrased text to clipboard: {e}"))?;

    thread::sleep(Duration::from_millis(18));
    send_keys(&[
        make_key(VK_CONTROL, false),
        make_key(VK_V, false),
        make_key(VK_V, true),
        make_key(VK_CONTROL, true),
    ]);

    thread::sleep(Duration::from_millis(160));
    restore_clipboard(&mut cb, saved_clipboard);
    Ok(())
}

#[cfg(not(windows))]
pub fn replace_highlighted_sentence(
    _fg_hwnd: isize,
    _rephrased: &str,
    _saved_clipboard: Option<&str>,
) -> Result<(), String> {
    Ok(())
}

/// Collapse the active selection back to the end of the original sentence without changing any text.
#[cfg(windows)]
pub fn collapse_selection_keep_original(fg_hwnd: isize, saved_clipboard: Option<&str>) {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_RIGHT;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

    unsafe {
        if GetForegroundWindow() as isize == fg_hwnd {
            send_keys(&[make_key(VK_RIGHT, false), make_key(VK_RIGHT, true)]);
        }
    }
    if let Ok(mut cb) = arboard::Clipboard::new() {
        restore_clipboard(&mut cb, saved_clipboard);
    }
}

#[cfg(not(windows))]
pub fn collapse_selection_keep_original(_fg_hwnd: isize, _saved_clipboard: Option<&str>) {}

/// Configure frameless floating GPUI `WindowKind::PopUp` HWNDs on Windows 11 DWM so they never
/// steal focus, never activate on show, and have zero 1px OS border ring.
#[cfg(windows)]
pub fn style_floating_popup_hwnds(target_pos: Option<(i32, i32)>) {
    use std::ffi::c_void;
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GWL_EXSTYLE, GWL_STYLE, GetWindowLongPtrW, GetWindowThreadProcessId,
        IsWindowVisible, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW,
        SetWindowLongPtrW, SetWindowPos, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    };

    const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
    const DWMWA_BORDER_COLOR: u32 = 34;
    const DWMWCP_DONOTROUND: u32 = 1;
    const DWMWA_COLOR_NONE: u32 = 0xFFFF_FFFE;
    const HWND_TOPMOST: HWND = -1isize as HWND;
    const WS_POPUP_VISIBLE: isize = (0x8000_0000u32 | 0x1000_0000u32) as isize;

    #[repr(C)]
    struct Ctx {
        pid: u32,
        pos: Option<(i32, i32)>,
    }

    unsafe extern "system" fn cb(hwnd: HWND, lparam: LPARAM) -> i32 {
        unsafe {
            if IsWindowVisible(hwnd) == 0 {
                return 1;
            }
            let ctx = &*(lparam as *const Ctx);
            let mut pid: u32 = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid != ctx.pid {
                return 1;
            }
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            if (ex & WS_EX_TOOLWINDOW) == 0 {
                return 1;
            }
            SetWindowLongPtrW(hwnd, GWL_STYLE, WS_POPUP_VISIBLE);
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, (ex | WS_EX_NOACTIVATE) as isize);

            let no_border = DWMWA_COLOR_NONE;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_BORDER_COLOR,
                &no_border as *const u32 as *const c_void,
                4,
            );
            let no_round = DWMWCP_DONOTROUND;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &no_round as *const u32 as *const c_void,
                4,
            );

            if let Some((x, y)) = ctx.pos {
                SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    x,
                    y,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_SHOWWINDOW,
                );
            } else {
                SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_SHOWWINDOW,
                );
            }
            1
        }
    }

    let ctx = Ctx {
        pid: std::process::id(),
        pos: target_pos,
    };
    unsafe {
        EnumWindows(Some(cb), &ctx as *const Ctx as LPARAM);
    }
}

#[cfg(not(windows))]
pub fn style_floating_popup_hwnds(_target_pos: Option<(i32, i32)>) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detector_stores_zero_characters_and_only_fires_on_consecutive_unshifted_semicolons() {
        assert!(std::mem::size_of::<SemicolonDetector>() <= 16);
        let mut d = SemicolonDetector::default();

        // Normal password/chat typing never increments count
        for (idx, vk) in [0x48u16, 0x45, 0x4C, 0x4C, 0x4F, 0x31, 0x32].iter().enumerate() {
            assert_eq!(
                d.feed_key(*vk, true, false, false, false, false, idx as u64 * 40, 650),
                HookDecision::PassThrough
            );
            assert_eq!(d.count, 0);
        }

        // Colon (`Shift + ;`) never increments count
        assert_eq!(
            d.feed_key(VK_SEMICOLON_US, true, true, false, false, false, 500, 650),
            HookDecision::PassThrough
        );
        assert_eq!(d.count, 0);

        // Single `;` sets count=1, then a space resets count=0
        assert_eq!(
            d.feed_key(VK_SEMICOLON_US, true, false, false, false, false, 1000, 650),
            HookDecision::PassThrough
        );
        assert_eq!(d.count, 1);
        assert_eq!(
            d.feed_key(0x20, true, false, false, false, false, 1120, 650),
            HookDecision::PassThrough
        );
        assert_eq!(d.count, 0);

        // Expired single `;` (> 650 ms gap) starts a new streak instead of triggering
        assert_eq!(
            d.feed_key(VK_SEMICOLON_US, true, false, false, false, false, 2000, 650),
            HookDecision::PassThrough
        );
        assert_eq!(
            d.feed_key(VK_SEMICOLON_US, true, false, false, false, false, 2900, 650),
            HookDecision::PassThrough
        );
        assert_eq!(d.count, 1);

        // Rapid second `;` within 650 ms triggers and swallows the second `;`!
        assert_eq!(
            d.feed_key(VK_SEMICOLON_US, true, false, false, false, false, 3100, 650),
            HookDecision::TriggerAndSwallowSecondSemicolon
        );
        assert_eq!(d.count, 0);
    }

    #[test]
    fn extracts_only_trailing_sentence_without_breaking_on_versions_or_abbreviations() {
        let (p1, s1) = extract_target_sentence(
            "Hi Rahul, builds are green. can u check why v0.7.3 failed e.g. on staging",
            SelectionScope::LastSentence,
        )
        .expect("split multi-sentence");
        assert_eq!(p1, "Hi Rahul, builds are green. ");
        assert_eq!(s1, "can u check why v0.7.3 failed e.g. on staging");

        let (p2, s2) = extract_target_sentence(
            "hey pls send the deck before 5pm;",
            SelectionScope::LastSentence,
        )
        .expect("single sentence with first semicolon");
        assert_eq!(p2, "");
        assert_eq!(s2, "hey pls send the deck before 5pm");

        let (p3, s3) = extract_target_sentence(
            "First sentence. Second rough sentence",
            SelectionScope::WholeParagraph,
        )
        .expect("whole paragraph");
        assert_eq!(p3, "");
        assert_eq!(s3, "First sentence. Second rough sentence");
    }
}
