//! Zero-keylogging `;;` & `Ctrl+;` trigger hook, Windows UI Automation (`IUIAutomation`) focused
//! field inspector, caret/control anchor locator, and atomic zero-cursor-counting selection engine.
//!
//! Security & Privacy Invariant:
//! `SemicolonDetector` stores ZERO typed characters in memory or on disk (`size_of <= 16` bytes).
//! Windows UI Automation (`inspect_focused_field_uia`) runs ONLY at the instant `;;` or `Ctrl+;`
//! triggers to check `CurrentIsPassword()`, position the floating orb above the input box, and
//! decide cleanly between **Entire Field (`Ctrl+Shift+Home` / `Ctrl+A`)** vs. **Current Paragraph
//! (`Ctrl+Shift+Up`)** — with ZERO `Shift + Left` character-counting loops!

use crate::config::SelectionScope;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::thread;
use std::time::{Duration, Instant};

/// Tag stamped on Phrasebar's own synthetic `SendInput` events so `WH_KEYBOARD_LL` ignores them.
pub const PHRASEBAR_TAG: usize = 0x5048_5242; // "PHRB"
pub const VK_SEMICOLON_US: u16 = 0xBA; // VK_OEM_1 (`;:` key)

/// Threshold for `SelectionScope::SmartAuto`:
/// - `<= 600` chars and `<= 2` non-empty paragraphs -> Chat / short input box -> `Ctrl+Shift+Home` / `Ctrl+A`
/// - `> 600` chars or `3+` paragraphs -> Long email / document / editor -> `Ctrl+Shift+Up` (current paragraph only)
pub const SMART_FIELD_CHAR_LIMIT: usize = 600;
pub const SMART_FIELD_MAX_PARAGRAPHS: usize = 2;

static HOOK_ENABLED: AtomicBool = AtomicBool::new(true);
static HOOK_WINDOW_MS: AtomicU64 = AtomicU64::new(650);
static SKIP_PASSWORDS: AtomicBool = AtomicBool::new(true);
static LIVE_STREAK: AtomicU8 = AtomicU8::new(0);
static REPHRASE_BUSY: AtomicBool = AtomicBool::new(false);
static CANCEL_REQUESTED: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TriggerKind {
    /// Two consecutive unshifted `;` presses (`;;`): erases 1st `;` and auto-selects field or paragraph.
    DoubleSemicolon,
    /// `Ctrl + ;` while text is manually highlighted: rephrases exact manual highlight with zero Backspace.
    ManualSelectionHotkey,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeSelectPlan {
    /// Chat / short input field: `Ctrl + Shift + Home` (with `Ctrl + A` fallback).
    EntireFieldToCursor,
    /// Long multi-paragraph document / email: `Ctrl + Shift + Up` (with `Ctrl + Shift + Home` fallback).
    CurrentParagraphOnly,
    /// Explicit `Ctrl + ;`: user already highlighted the exact slice they want rephrased.
    ManualHighlightOnly,
}

impl NativeSelectPlan {
    pub fn badge_label(self) -> &'static str {
        match self {
            NativeSelectPlan::EntireFieldToCursor => "Whole Field",
            NativeSelectPlan::CurrentParagraphOnly => "Paragraph",
            NativeSelectPlan::ManualHighlightOnly => "Selection",
        }
    }
}

#[derive(Clone, Debug)]
pub struct TriggerSignal {
    pub fg_hwnd: isize,
    pub kind: TriggerKind,
    pub anchor_x: i32,
    pub anchor_y: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HookDecision {
    PassThrough,
    SwallowKeyUp,
    TriggerDoubleSemicolon,
    TriggerManualHighlight,
    CancelActiveRephrase,
}

/// Provably buffer-free 2-semicolon + `Ctrl+;` finite-state detector (`size_of <= 16` bytes).
#[derive(Clone, Copy, Debug, Default)]
pub struct SemicolonDetector {
    pub count: u8,
    pub swallow_keyup: bool,
    pub first_at_ms: u64,
}

impl SemicolonDetector {
    pub fn reset(&mut self) {
        self.count = 0;
        self.first_at_ms = 0;
    }

    #[allow(clippy::too_many_arguments)]
    pub fn feed_key(
        &mut self,
        vk: u16,
        is_key_down: bool,
        shift_down: bool,
        ctrl_down: bool,
        alt_or_win_down: bool,
        injected: bool,
        rephrase_busy: bool,
        now_ms: u64,
        window_ms: u64,
    ) -> HookDecision {
        if injected {
            return HookDecision::PassThrough;
        }
        if !is_key_down {
            if vk == VK_SEMICOLON_US && self.swallow_keyup {
                self.swallow_keyup = false;
                return HookDecision::SwallowKeyUp;
            }
            return HookDecision::PassThrough;
        }

        if rephrase_busy {
            self.reset();
            if vk == 0x1B {
                return HookDecision::CancelActiveRephrase;
            }
            return HookDecision::PassThrough;
        }

        let is_modifier_vk = matches!(
            vk,
            0x10 | 0x11 | 0x12 | 0xA0 | 0xA1 | 0xA2 | 0xA3 | 0xA4 | 0xA5 | 0x5B | 0x5C
        );
        if is_modifier_vk {
            return HookDecision::PassThrough;
        }

        // `Ctrl + ;` (without Shift/Alt/Win): explicit manual highlight rephrase!
        if ctrl_down && !shift_down && !alt_or_win_down && vk == VK_SEMICOLON_US {
            self.reset();
            self.swallow_keyup = true;
            return HookDecision::TriggerManualHighlight;
        }

        if ctrl_down || alt_or_win_down || shift_down || vk != VK_SEMICOLON_US {
            self.reset();
            return HookDecision::PassThrough;
        }

        // Unshifted `;` key-down
        if self.count == 1 && now_ms.saturating_sub(self.first_at_ms) <= window_ms {
            self.reset();
            self.swallow_keyup = true;
            HookDecision::TriggerDoubleSemicolon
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

/// Pure, deterministic decision rule for how far back `;;` selects — ZERO character counting!
pub fn decide_native_selection(
    scope: SelectionScope,
    kind: TriggerKind,
    uia_field_text: Option<&str>,
) -> NativeSelectPlan {
    if kind == TriggerKind::ManualSelectionHotkey {
        return NativeSelectPlan::ManualHighlightOnly;
    }
    match scope {
        SelectionScope::EntireField => NativeSelectPlan::EntireFieldToCursor,
        SelectionScope::CurrentParagraph => NativeSelectPlan::CurrentParagraphOnly,
        SelectionScope::SmartAuto => {
            let Some(raw) = uia_field_text else {
                // Without UIA text inspection, `Ctrl+Shift+Up` safely selects the entire wrapped
                // single-paragraph chat box (and falls back to `Ctrl+Shift+Home` on single-line inputs)
                // without ever risking wiping a long multi-page document!
                return NativeSelectPlan::CurrentParagraphOnly;
            };
            let cleaned = raw.trim().trim_end_matches(';').trim();
            let char_count = cleaned.chars().count();
            let non_empty_paragraphs = cleaned
                .split('\n')
                .filter(|line| !line.trim().is_empty())
                .count();

            if char_count <= SMART_FIELD_CHAR_LIMIT
                && non_empty_paragraphs <= SMART_FIELD_MAX_PARAGRAPHS
            {
                NativeSelectPlan::EntireFieldToCursor
            } else {
                NativeSelectPlan::CurrentParagraphOnly
            }
        }
    }
}

#[cfg(windows)]
#[derive(Clone, Debug, Default)]
pub struct UiaFieldInfo {
    pub is_password: bool,
    pub field_text: Option<String>,
    pub bounds: Option<(i32, i32, i32, i32)>,
}

/// Inspect ONLY the currently focused UI element via Windows UI Automation (`IUIAutomation`)
/// at the exact moment `;;` or `Ctrl+;` fires.
#[cfg(windows)]
pub fn inspect_focused_field_uia() -> UiaFieldInfo {
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    };
    use windows::Win32::UI::Accessibility::{
        CUIAutomation, IUIAutomation, IUIAutomationTextPattern, IUIAutomationValuePattern,
        UIA_TextPatternId, UIA_ValuePatternId,
    };

    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let Ok(uia) = CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
        else {
            return UiaFieldInfo::default();
        };
        let Ok(elem) = uia.GetFocusedElement() else {
            return UiaFieldInfo::default();
        };

        let is_password = elem.CurrentIsPassword().map(|b| b.as_bool()).unwrap_or(false);
        let bounds = elem.CurrentBoundingRectangle().ok().and_then(|r| {
            let w = r.right - r.left;
            let h = r.bottom - r.top;
            (w > 8 && h > 8 && (r.left != 0 || r.top != 0)).then_some((r.left, r.top, r.right, r.bottom))
        });

        let mut field_text = None;
        if !is_password {
            if let Ok(tpat) = elem.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)
                && let Ok(doc) = tpat.DocumentRange()
                && let Ok(bstr) = doc.GetText(2048)
            {
                let s = bstr.to_string();
                if !s.trim().is_empty() {
                    field_text = Some(s);
                }
            }
            if field_text.is_none()
                && let Ok(vpat) =
                    elem.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                && let Ok(bstr) = vpat.CurrentValue()
            {
                let s = bstr.to_string();
                if !s.trim().is_empty() {
                    field_text = Some(s);
                }
            }
        }

        UiaFieldInfo {
            is_password,
            field_text,
            bounds,
        }
    }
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
                    ctrl,
                    alt || win,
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
                HookDecision::SwallowKeyUp => 1,
                HookDecision::CancelActiveRephrase => {
                    CANCEL_REQUESTED.store(true, Ordering::Release);
                    CallNextHookEx(null_mut(), code, wparam, lparam)
                }
                HookDecision::TriggerDoubleSemicolon | HookDecision::TriggerManualHighlight => {
                    let fg = GetForegroundWindow();
                    if fg.is_null() {
                        return CallNextHookEx(null_mut(), code, wparam, lparam);
                    }
                    let mut pid: u32 = 0;
                    GetWindowThreadProcessId(fg, &mut pid);
                    if pid == std::process::id() {
                        return CallNextHookEx(null_mut(), code, wparam, lparam);
                    }
                    if SKIP_PASSWORDS.load(Ordering::Relaxed)
                        && is_focused_win32_password_field(fg as isize)
                    {
                        return CallNextHookEx(null_mut(), code, wparam, lparam);
                    }

                    let kind = if decision == HookDecision::TriggerManualHighlight {
                        TriggerKind::ManualSelectionHotkey
                    } else {
                        TriggerKind::DoubleSemicolon
                    };
                    let (ax, ay) = locate_caret_anchor(fg as isize, None);
                    SIGNAL_TX.with(|slot| {
                        if let Some(sender) = slot.borrow().as_ref() {
                            let _ = sender.send(TriggerSignal {
                                fg_hwnd: fg as isize,
                                kind,
                                anchor_x: ax,
                                anchor_y: ay,
                            });
                        }
                    });
                    // Swallow the trigger `;` keystroke so it never lands in the focused text box!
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

#[cfg(target_os = "macos")]
mod macos_cg {
    use super::*;
    use std::cell::RefCell;
    use std::ffi::c_void;
    use std::ptr::{null, null_mut};

    type CFMachPortRef = *mut c_void;
    type CFRunLoopSourceRef = *mut c_void;
    type CFRunLoopRef = *mut c_void;
    type CFStringRef = *const c_void;
    type CGEventTapProxy = *mut c_void;
    type CGEventRef = *mut c_void;
    type CGEventSourceRef = *mut c_void;

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct CGPoint {
        pub x: f64,
        pub y: f64,
    }

    const K_CG_SESSION_EVENT_TAP: u32 = 1;
    const K_CG_HEAD_INSERT_EVENT_TAP: u32 = 0;
    const K_CG_EVENT_TAP_OPTION_DEFAULT: u32 = 0;
    const K_CG_EVENT_KEY_DOWN: u32 = 10;
    const K_CG_EVENT_KEY_UP: u32 = 11;
    const K_CG_EVENT_TAP_DISABLED_BY_TIMEOUT: u32 = 0xFFFF_FFFE;
    const K_CG_EVENT_TAP_DISABLED_BY_USER_INPUT: u32 = 0xFFFF_FFFF;

    const K_CG_KEYBOARD_EVENT_AUTOREPEAT: u32 = 8;
    const K_CG_KEYBOARD_EVENT_KEYCODE: u32 = 9;
    const K_CG_EVENT_SOURCE_USER_DATA: u32 = 42;

    pub const FLAG_SHIFT: u64 = 0x0002_0000;
    pub const FLAG_CONTROL: u64 = 0x0004_0000;
    pub const FLAG_ALTERNATE: u64 = 0x0008_0000;
    pub const FLAG_COMMAND: u64 = 0x0010_0000;

    pub const KVK_ANSI_A: u16 = 0x00;
    pub const KVK_ANSI_C: u16 = 0x08;
    pub const KVK_ANSI_V: u16 = 0x09;
    pub const KVK_ANSI_SEMICOLON: u16 = 0x29;
    pub const KVK_DELETE: u16 = 0x33;
    pub const KVK_ESCAPE: u16 = 0x35;
    pub const KVK_RIGHT_ARROW: u16 = 0x7C;
    pub const KVK_UP_ARROW: u16 = 0x7E;

    #[link(name = "ApplicationServices", kind = "framework")]
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        static kCFRunLoopCommonModes: CFStringRef;

        fn CGEventTapCreate(
            tap: u32,
            place: u32,
            options: u32,
            events_of_interest: u64,
            callback: unsafe extern "C" fn(
                CGEventTapProxy,
                u32,
                CGEventRef,
                *mut c_void,
            ) -> CGEventRef,
            user_info: *mut c_void,
        ) -> CFMachPortRef;
        fn CGEventTapEnable(tap: CFMachPortRef, enable: bool);
        fn CFMachPortCreateRunLoopSource(
            allocator: *const c_void,
            port: CFMachPortRef,
            order: isize,
        ) -> CFRunLoopSourceRef;
        fn CFRunLoopGetCurrent() -> CFRunLoopRef;
        fn CFRunLoopAddSource(rl: CFRunLoopRef, source: CFRunLoopSourceRef, mode: CFStringRef);
        fn CFRunLoopRun();
        fn CFRelease(cf: *const c_void);

        fn CGEventGetIntegerValueField(event: CGEventRef, field: u32) -> i64;
        fn CGEventSetIntegerValueField(event: CGEventRef, field: u32, value: i64);
        fn CGEventGetFlags(event: CGEventRef) -> u64;
        fn CGEventSetFlags(event: CGEventRef, flags: u64);
        fn CGEventCreate(source: CGEventSourceRef) -> CGEventRef;
        fn CGEventGetLocation(event: CGEventRef) -> CGPoint;
        fn CGEventCreateKeyboardEvent(
            source: CGEventSourceRef,
            virtual_key: u16,
            key_down: bool,
        ) -> CGEventRef;
        fn CGEventPost(tap: u32, event: CGEventRef);
    }

    thread_local! {
        static MAC_DETECTOR: RefCell<SemicolonDetector> = RefCell::new(SemicolonDetector::default());
        static MAC_BOOT: Instant = Instant::now();
        static MAC_TAP: RefCell<CFMachPortRef> = const { RefCell::new(null_mut()) };
        static MAC_TX: RefCell<Option<Sender<TriggerSignal>>> = const { RefCell::new(None) };
    }

    pub fn mouse_anchor() -> (i32, i32) {
        unsafe {
            let ev = CGEventCreate(null_mut());
            if ev.is_null() {
                return (640, 320);
            }
            let pt = CGEventGetLocation(ev);
            CFRelease(ev);
            (pt.x.round() as i32, (pt.y.round() as i32 - 64).max(28))
        }
    }

    pub fn post_key_chord(keycode: u16, flags: u64) {
        unsafe {
            for down in [true, false] {
                let ev = CGEventCreateKeyboardEvent(null_mut(), keycode, down);
                if !ev.is_null() {
                    CGEventSetFlags(ev, flags);
                    CGEventSetIntegerValueField(
                        ev,
                        K_CG_EVENT_SOURCE_USER_DATA,
                        PHRASEBAR_TAG as i64,
                    );
                    CGEventPost(K_CG_SESSION_EVENT_TAP, ev);
                    CFRelease(ev);
                }
            }
        }
    }

    unsafe extern "C" fn tap_callback(
        _proxy: CGEventTapProxy,
        event_type: u32,
        event: CGEventRef,
        _user_info: *mut c_void,
    ) -> CGEventRef {
        unsafe {
            if event_type == K_CG_EVENT_TAP_DISABLED_BY_TIMEOUT
                || event_type == K_CG_EVENT_TAP_DISABLED_BY_USER_INPUT
            {
                MAC_TAP.with(|t| {
                    let ptr = *t.borrow();
                    if !ptr.is_null() {
                        CGEventTapEnable(ptr, true);
                    }
                });
                return event;
            }
            if !HOOK_ENABLED.load(Ordering::Relaxed) || event.is_null() {
                return event;
            }
            let is_down = event_type == K_CG_EVENT_KEY_DOWN;
            let is_up = event_type == K_CG_EVENT_KEY_UP;
            if !is_down && !is_up {
                return event;
            }

            let injected =
                CGEventGetIntegerValueField(event, K_CG_EVENT_SOURCE_USER_DATA) == PHRASEBAR_TAG as i64;
            if !injected
                && is_down
                && CGEventGetIntegerValueField(event, K_CG_KEYBOARD_EVENT_AUTOREPEAT) != 0
            {
                return event;
            }

            let mac_kc = CGEventGetIntegerValueField(event, K_CG_KEYBOARD_EVENT_KEYCODE) as u16;
            let flags = CGEventGetFlags(event);
            let shift = (flags & FLAG_SHIFT) != 0;
            // Support BOTH Cmd+; and Ctrl+; on macOS for manual highlight rephrasing!
            let cmd_or_ctrl = (flags & (FLAG_COMMAND | FLAG_CONTROL)) != 0;
            let opt = (flags & FLAG_ALTERNATE) != 0;

            let mapped_vk = match mac_kc {
                KVK_ANSI_SEMICOLON => VK_SEMICOLON_US,
                KVK_ESCAPE => 0x1B,
                0x36..=0x3F => 0x10,
                _ => 0x41,
            };

            let now_ms = MAC_BOOT.with(|t0| t0.elapsed().as_millis() as u64);
            let window_ms = HOOK_WINDOW_MS.load(Ordering::Relaxed);
            let busy = REPHRASE_BUSY.load(Ordering::Acquire);

            let decision = MAC_DETECTOR.with(|det| {
                let mut d = det.borrow_mut();
                let res = d.feed_key(
                    mapped_vk,
                    is_down,
                    shift,
                    cmd_or_ctrl,
                    opt,
                    injected,
                    busy,
                    now_ms,
                    window_ms,
                );
                LIVE_STREAK.store(d.count, Ordering::Relaxed);
                res
            });

            match decision {
                HookDecision::PassThrough => event,
                HookDecision::SwallowKeyUp => null_mut(),
                HookDecision::CancelActiveRephrase => {
                    CANCEL_REQUESTED.store(true, Ordering::Release);
                    event
                }
                HookDecision::TriggerDoubleSemicolon | HookDecision::TriggerManualHighlight => {
                    let kind = if decision == HookDecision::TriggerManualHighlight {
                        TriggerKind::ManualSelectionHotkey
                    } else {
                        TriggerKind::DoubleSemicolon
                    };
                    let (ax, ay) = mouse_anchor();
                    MAC_TX.with(|slot| {
                        if let Some(tx) = slot.borrow().as_ref() {
                            let _ = tx.send(TriggerSignal {
                                fg_hwnd: 1,
                                kind,
                                anchor_x: ax,
                                anchor_y: ay,
                            });
                        }
                    });
                    null_mut()
                }
            }
        }
    }

    pub fn spawn_tap(tx: Sender<TriggerSignal>) -> Result<(), String> {
        let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<(), String>>();
        thread::Builder::new()
            .name("phrasebar-macos-tap".into())
            .spawn(move || unsafe {
                MAC_TX.with(|s| *s.borrow_mut() = Some(tx));
                let mask = (1u64 << K_CG_EVENT_KEY_DOWN) | (1u64 << K_CG_EVENT_KEY_UP);
                let tap = CGEventTapCreate(
                    K_CG_SESSION_EVENT_TAP,
                    K_CG_HEAD_INSERT_EVENT_TAP,
                    K_CG_EVENT_TAP_OPTION_DEFAULT,
                    mask,
                    tap_callback,
                    null_mut(),
                );
                if tap.is_null() {
                    let _ = ready_tx.send(Err(
                        "Grant Accessibility permission to Phrasebar in System Settings -> Privacy & Security -> Accessibility to enable ;; and Cmd+;".into(),
                    ));
                    return;
                }
                MAC_TAP.with(|t| *t.borrow_mut() = tap);
                let src = CFMachPortCreateRunLoopSource(null(), tap, 0);
                let rl = CFRunLoopGetCurrent();
                CFRunLoopAddSource(rl, src, kCFRunLoopCommonModes);
                CGEventTapEnable(tap, true);
                let _ = ready_tx.send(Ok(()));
                CFRunLoopRun();
            })
            .map_err(|e| format!("Failed to start macOS ;; tap thread: {e}"))?;

        ready_rx
            .recv()
            .unwrap_or_else(|_| Err("macOS ;; tap thread exited unexpectedly".into()))
    }
}

#[cfg(target_os = "macos")]
pub fn start_semicolon_hook(tx: Sender<TriggerSignal>) -> Result<(), String> {
    macos_cg::spawn_tap(tx)
}

#[cfg(all(unix, not(target_os = "macos")))]
mod linux_x11 {
    use super::*;
    use std::ffi::c_void;
    use std::ptr::null;

    #[link(name = "X11")]
    unsafe extern "C" {
        fn XOpenDisplay(display_name: *const i8) -> *mut c_void;
        fn XCloseDisplay(display: *mut c_void) -> i32;
        fn XKeysymToKeycode(display: *mut c_void, keysym: u64) -> u8;
        fn XQueryKeymap(display: *mut c_void, keys_return: *mut u8) -> i32;
    }

    fn bit_on(map: &[u8; 32], kc: u8) -> bool {
        if kc == 0 {
            return false;
        }
        let idx = (kc / 8) as usize;
        idx < 32 && (map[idx] & (1u8 << (kc % 8))) != 0
    }

    pub fn spawn_linux_listeners(tx: Sender<TriggerSignal>) -> Result<(), String> {
        // 1. Register global `Ctrl + ;` hotkey via `global-hotkey`
        {
            use global_hotkey::hotkey::{Code, HotKey, Modifiers};
            use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
            if let Ok(manager) = GlobalHotKeyManager::new() {
                let hk = HotKey::new(Some(Modifiers::CONTROL), Code::Semicolon);
                let hk_id = hk.id();
                if manager.register(hk).is_ok() {
                    let tx_hk = tx.clone();
                    GlobalHotKeyEvent::set_event_handler(Some(move |ev: GlobalHotKeyEvent| {
                        if ev.id == hk_id
                            && ev.state == HotKeyState::Pressed
                            && HOOK_ENABLED.load(Ordering::Relaxed)
                            && !REPHRASE_BUSY.load(Ordering::Acquire)
                        {
                            let _ = tx_hk.send(TriggerSignal {
                                fg_hwnd: 1,
                                kind: TriggerKind::ManualSelectionHotkey,
                                anchor_x: 640,
                                anchor_y: 120,
                            });
                        }
                    }));
                    Box::leak(Box::new(manager));
                }
            }
        }

        // 2. Zero-keylogging X11 `;;` semicolon-bit watcher (stores 0 characters!)
        let _ = thread::Builder::new()
            .name("phrasebar-x11-semicolon".into())
            .spawn(move || unsafe {
                let dpy = XOpenDisplay(null());
                if dpy.is_null() {
                    return;
                }
                let kc_semi = XKeysymToKeycode(dpy, 0x003b);
                let kc_esc = XKeysymToKeycode(dpy, 0xff1b);
                let kc_sh_l = XKeysymToKeycode(dpy, 0xffe1);
                let kc_sh_r = XKeysymToKeycode(dpy, 0xffe2);
                let kc_ct_l = XKeysymToKeycode(dpy, 0xffe3);
                let kc_ct_r = XKeysymToKeycode(dpy, 0xffe4);
                let kc_al_l = XKeysymToKeycode(dpy, 0xffe9);
                let kc_al_r = XKeysymToKeycode(dpy, 0xffea);

                if kc_semi == 0 {
                    XCloseDisplay(dpy);
                    return;
                }

                let mut prev = [0u8; 32];
                let mut cur = [0u8; 32];
                let mut det = SemicolonDetector::default();
                let t0 = Instant::now();
                let _ = XQueryKeymap(dpy, prev.as_mut_ptr());

                loop {
                    thread::sleep(Duration::from_millis(10));
                    if !HOOK_ENABLED.load(Ordering::Relaxed) {
                        continue;
                    }
                    let _ = XQueryKeymap(dpy, cur.as_mut_ptr());
                    if cur == prev {
                        continue;
                    }

                    let shift = bit_on(&cur, kc_sh_l) || bit_on(&cur, kc_sh_r);
                    let ctrl = bit_on(&cur, kc_ct_l) || bit_on(&cur, kc_ct_r);
                    let alt = bit_on(&cur, kc_al_l) || bit_on(&cur, kc_al_r);
                    let semi_pressed = bit_on(&cur, kc_semi) && !bit_on(&prev, kc_semi);
                    let esc_pressed = bit_on(&cur, kc_esc) && !bit_on(&prev, kc_esc);

                    let mut other_pressed = false;
                    for byte_i in 0..32 {
                        let newly = cur[byte_i] & !prev[byte_i];
                        if newly == 0 {
                            continue;
                        }
                        for bit_i in 0..8u8 {
                            if (newly & (1u8 << bit_i)) != 0 {
                                let kc = (byte_i as u8) * 8 + bit_i;
                                if kc != kc_semi
                                    && kc != kc_sh_l
                                    && kc != kc_sh_r
                                    && kc != kc_ct_l
                                    && kc != kc_ct_r
                                    && kc != kc_al_l
                                    && kc != kc_al_r
                                {
                                    other_pressed = true;
                                }
                            }
                        }
                    }
                    prev = cur;

                    let now_ms = t0.elapsed().as_millis() as u64;
                    let win_ms = HOOK_WINDOW_MS.load(Ordering::Relaxed);
                    let busy = REPHRASE_BUSY.load(Ordering::Acquire);

                    if esc_pressed && busy {
                        CANCEL_REQUESTED.store(true, Ordering::Release);
                        continue;
                    }
                    if other_pressed {
                        det.reset();
                        LIVE_STREAK.store(0, Ordering::Relaxed);
                        continue;
                    }
                    if semi_pressed {
                        let res = det.feed_key(
                            VK_SEMICOLON_US,
                            true,
                            shift,
                            ctrl,
                            alt,
                            false,
                            busy,
                            now_ms,
                            win_ms,
                        );
                        LIVE_STREAK.store(det.count, Ordering::Relaxed);
                        if res == HookDecision::TriggerDoubleSemicolon {
                            let _ = tx.send(TriggerSignal {
                                fg_hwnd: 1,
                                kind: TriggerKind::DoubleSemicolon,
                                anchor_x: 640,
                                anchor_y: 120,
                            });
                        }
                    }
                }
            });

        Ok(())
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn start_semicolon_hook(tx: Sender<TriggerSignal>) -> Result<(), String> {
    linux_x11::spawn_linux_listeners(tx)
}

#[cfg(windows)]
pub fn is_focused_win32_password_field(fg_hwnd: isize) -> bool {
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

/// Locate the physical screen coordinates `(x, y)` right above the active text caret or UIA
/// focused chat input box (so the floating Constellation Orb lands right above where you're typing
/// even in Slack, Chrome, Teams, WhatsApp, and VS Code when the mouse pointer is parked away!).
#[cfg(windows)]
pub fn locate_caret_anchor(
    fg_hwnd: isize,
    uia_bounds: Option<(i32, i32, i32, i32)>,
) -> (i32, i32) {
    use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::{
        ClientToScreen, GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GUITHREADINFO, GetCursorPos, GetGUIThreadInfo, GetWindowRect, GetWindowThreadProcessId,
    };

    unsafe {
        let mut pt = POINT { x: 640, y: 360 };
        let mut anchored = false;

        // 1. Exact Win32 Caret (Notepad, RichEdit, native Win32/WPF inputs)
        if fg_hwnd != 0 {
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
                        anchored = true;
                    }
                }
            }
        }

        // 2. UI Automation focused control bounds (Chrome, Edge, Slack, Teams, WhatsApp, VS Code)
        if !anchored
            && let Some((left, top, right, bottom)) = uia_bounds
        {
            let h = bottom - top;
            pt.x = left + ((right - left) / 2).min(240);
            pt.y = if h <= 220 { top } else { bottom - 80 };
            anchored = true;
        }

        // 3. Mouse cursor / active window fallback
        if !anchored {
            let mut cursor = POINT { x: 0, y: 0 };
            let mut wr = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            let has_cursor = GetCursorPos(&mut cursor) != 0;
            let has_win = fg_hwnd != 0 && GetWindowRect(fg_hwnd as HWND, &mut wr) != 0;
            if has_cursor
                && has_win
                && cursor.x >= wr.left
                && cursor.x <= wr.right
                && cursor.y >= wr.top
                && cursor.y <= wr.bottom
            {
                pt = cursor;
            } else if has_win {
                pt.x = wr.left + (wr.right - wr.left) / 2;
                pt.y = (wr.bottom - 110).max(wr.top + 72);
            } else if has_cursor {
                pt = cursor;
            }
        }

        let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if !mon.is_null() && GetMonitorInfoW(mon, &mut mi) != 0 {
            let r = mi.rcWork;
            let x = pt.x.clamp(r.left + 184, (r.right - 184).max(r.left + 184));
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

#[cfg(target_os = "macos")]
pub fn locate_caret_anchor(
    _fg_hwnd: isize,
    _uia_bounds: Option<(i32, i32, i32, i32)>,
) -> (i32, i32) {
    macos_cg::mouse_anchor()
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn locate_caret_anchor(
    _fg_hwnd: isize,
    _uia_bounds: Option<(i32, i32, i32, i32)>,
) -> (i32, i32) {
    (640, 110)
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
    pub target_text: String,
    pub plan_used: NativeSelectPlan,
    pub anchor: (i32, i32),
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

#[cfg(windows)]
fn wait_for_physical_modifiers_released(max_wait_ms: u64) {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, VK_CONTROL, VK_MENU, VK_SHIFT,
    };
    let deadline = Instant::now() + Duration::from_millis(max_wait_ms);
    while Instant::now() < deadline {
        unsafe {
            let ctrl = (GetAsyncKeyState(VK_CONTROL as i32) as u16 & 0x8000) != 0;
            let shift = (GetAsyncKeyState(VK_SHIFT as i32) as u16 & 0x8000) != 0;
            let alt = (GetAsyncKeyState(VK_MENU as i32) as u16 & 0x8000) != 0;
            if !ctrl && !shift && !alt {
                break;
            }
        }
        thread::sleep(Duration::from_millis(12));
    }
}

#[cfg(windows)]
fn copy_current_selection(cb: &mut arboard::Clipboard, sentinel: &str) -> Option<String> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_C, VK_CONTROL};
    send_keys(&[
        make_key(VK_CONTROL, false),
        make_key(VK_C, false),
        make_key(VK_C, true),
        make_key(VK_CONTROL, true),
    ]);
    wait_for_copied_text(cb, sentinel, Duration::from_millis(170))
}

/// Atomic, zero-cursor-counting capture & visual highlight engine (`v0.1.1`):
/// - Queries `inspect_focused_field_uia()` ONCE right now to check `is_password` (including browser
///   `<input type="password">`), anchor the Constellation Pill above the input box, and pick
///   `EntireFieldToCursor` (`Ctrl+Shift+Home` / `Ctrl+A`) vs. `CurrentParagraphOnly` (`Ctrl+Shift+Up`).
/// - Sends ZERO `Shift + Left` loops, eliminating wrapped-line, emoji, `@mention`, and Electron drift.
#[cfg(windows)]
pub fn capture_and_highlight_sentence(
    fg_hwnd: isize,
    scope: SelectionScope,
    kind: TriggerKind,
    skip_passwords: bool,
) -> Result<CapturedSelection, String> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        VK_A, VK_BACK, VK_CONTROL, VK_HOME, VK_RIGHT, VK_SHIFT, VK_UP,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

    unsafe {
        if GetForegroundWindow() as isize != fg_hwnd {
            return Err("Focus changed before selection.".into());
        }
    }

    let uia = inspect_focused_field_uia();
    if skip_passwords && uia.is_password {
        return Err("Skipped password field.".into());
    }
    let anchor = locate_caret_anchor(fg_hwnd, uia.bounds);
    let plan = decide_native_selection(scope, kind, uia.field_text.as_deref());

    let mut cb = arboard::Clipboard::new().map_err(|e| format!("Clipboard unavailable: {e}"))?;
    let saved_clipboard_text = cb.get_text().ok();
    let sentinel = "__PHRASEBAR_EMPTY_V011__";
    let _ = cb.set_text(sentinel);

    match plan {
        NativeSelectPlan::ManualHighlightOnly => {
            // Wait briefly for the user's physical `Ctrl` release after `Ctrl + ;`
            wait_for_physical_modifiers_released(280);
            let Some(selected) = copy_current_selection(&mut cb, sentinel) else {
                restore_clipboard(&mut cb, saved_clipboard_text.as_deref());
                return Err("Highlight text first, then press Ctrl+;".into());
            };
            let cleaned = selected.trim().to_string();
            if cleaned.is_empty() {
                restore_clipboard(&mut cb, saved_clipboard_text.as_deref());
                return Err("Highlighted text is empty.".into());
            }
            Ok(CapturedSelection {
                target_text: cleaned,
                plan_used: plan,
                anchor,
                saved_clipboard_text,
            })
        }
        NativeSelectPlan::EntireFieldToCursor => {
            // Let `;` #1 commit cleanly in Electron/Chrome, then delete `;` #1 with one Backspace
            thread::sleep(Duration::from_millis(42));
            send_keys(&[make_key(VK_BACK, false), make_key(VK_BACK, true)]);
            thread::sleep(Duration::from_millis(52));

            // 1. `Ctrl + Shift + Home`: selects from cursor all the way to start of this input field
            send_keys(&[
                make_key(VK_CONTROL, false),
                make_key(VK_SHIFT, false),
                make_key(VK_HOME, false),
                make_key(VK_HOME, true),
                make_key(VK_SHIFT, true),
                make_key(VK_CONTROL, true),
            ]);
            thread::sleep(Duration::from_millis(42));
            let mut captured = copy_current_selection(&mut cb, sentinel);

            // 2. Fallback to `Ctrl + A` if a custom control ignores `Ctrl + Shift + Home`
            if captured.is_none() {
                send_keys(&[
                    make_key(VK_CONTROL, false),
                    make_key(VK_A, false),
                    make_key(VK_A, true),
                    make_key(VK_CONTROL, true),
                ]);
                thread::sleep(Duration::from_millis(42));
                captured = copy_current_selection(&mut cb, sentinel);
            }

            let Some(raw) = captured else {
                restore_clipboard(&mut cb, saved_clipboard_text.as_deref());
                return Err("No text found before ;; in this field.".into());
            };
            let cleaned = raw.trim_end_matches(';').trim().to_string();
            if cleaned.is_empty() {
                send_keys(&[make_key(VK_RIGHT, false), make_key(VK_RIGHT, true)]);
                restore_clipboard(&mut cb, saved_clipboard_text.as_deref());
                return Err("Nothing to rephrase before ;;.".into());
            }

            Ok(CapturedSelection {
                target_text: cleaned,
                plan_used: plan,
                anchor,
                saved_clipboard_text,
            })
        }
        NativeSelectPlan::CurrentParagraphOnly => {
            thread::sleep(Duration::from_millis(42));
            send_keys(&[make_key(VK_BACK, false), make_key(VK_BACK, true)]);
            thread::sleep(Duration::from_millis(52));

            // 1. `Ctrl + Shift + Up`: selects current paragraph back to previous newline across all wrapped lines
            send_keys(&[
                make_key(VK_CONTROL, false),
                make_key(VK_SHIFT, false),
                make_key(VK_UP, false),
                make_key(VK_UP, true),
                make_key(VK_SHIFT, true),
                make_key(VK_CONTROL, true),
            ]);
            thread::sleep(Duration::from_millis(42));
            let mut captured = copy_current_selection(&mut cb, sentinel);

            // 2. Fallback for single-line `<input>` fields that ignore `Up`: `Ctrl + Shift + Home`
            let mut actual_plan = plan;
            if captured.is_none() {
                send_keys(&[
                    make_key(VK_CONTROL, false),
                    make_key(VK_SHIFT, false),
                    make_key(VK_HOME, false),
                    make_key(VK_HOME, true),
                    make_key(VK_SHIFT, true),
                    make_key(VK_CONTROL, true),
                ]);
                thread::sleep(Duration::from_millis(42));
                captured = copy_current_selection(&mut cb, sentinel);
                actual_plan = NativeSelectPlan::EntireFieldToCursor;
            }

            let Some(raw) = captured else {
                restore_clipboard(&mut cb, saved_clipboard_text.as_deref());
                return Err("No paragraph found before ;;.".into());
            };
            let cleaned = raw.trim_end_matches(';').trim().to_string();
            if cleaned.is_empty() {
                send_keys(&[make_key(VK_RIGHT, false), make_key(VK_RIGHT, true)]);
                restore_clipboard(&mut cb, saved_clipboard_text.as_deref());
                return Err("Nothing to rephrase before ;;.".into());
            }

            Ok(CapturedSelection {
                target_text: cleaned,
                plan_used: actual_plan,
                anchor,
                saved_clipboard_text,
            })
        }
    }
}

#[cfg(target_os = "macos")]
pub fn capture_and_highlight_sentence(
    _fg_hwnd: isize,
    scope: SelectionScope,
    kind: TriggerKind,
    _skip_passwords: bool,
) -> Result<CapturedSelection, String> {
    let anchor = macos_cg::mouse_anchor();
    let plan = match decide_native_selection(scope, kind, None) {
        NativeSelectPlan::ManualHighlightOnly => NativeSelectPlan::ManualHighlightOnly,
        // In SmartAuto on macOS, Cmd+Shift+Up selects from cursor to start of the focused input box cleanly
        _ if scope == SelectionScope::SmartAuto => NativeSelectPlan::EntireFieldToCursor,
        other => other,
    };

    let mut cb = arboard::Clipboard::new().map_err(|e| format!("Clipboard unavailable: {e}"))?;
    let saved_clipboard_text = cb.get_text().ok();
    let sentinel = "__PHRASEBAR_EMPTY_MAC__";
    let _ = cb.set_text(sentinel);

    let copy_mac = |cb: &mut arboard::Clipboard| -> Option<String> {
        macos_cg::post_key_chord(macos_cg::KVK_ANSI_C, macos_cg::FLAG_COMMAND);
        wait_for_copied_text(cb, sentinel, Duration::from_millis(190))
    };

    match plan {
        NativeSelectPlan::ManualHighlightOnly => {
            thread::sleep(Duration::from_millis(70));
            let Some(sel) = copy_mac(&mut cb) else {
                restore_clipboard(&mut cb, saved_clipboard_text.as_deref());
                return Err("Highlight text first, then press Cmd+;".into());
            };
            let cleaned = sel.trim().to_string();
            if cleaned.is_empty() {
                restore_clipboard(&mut cb, saved_clipboard_text.as_deref());
                return Err("Highlighted text is empty.".into());
            }
            Ok(CapturedSelection {
                target_text: cleaned,
                plan_used: plan,
                anchor,
                saved_clipboard_text,
            })
        }
        NativeSelectPlan::EntireFieldToCursor | NativeSelectPlan::CurrentParagraphOnly => {
            thread::sleep(Duration::from_millis(45));
            macos_cg::post_key_chord(macos_cg::KVK_DELETE, 0);
            thread::sleep(Duration::from_millis(55));

            let primary_flags = if plan == NativeSelectPlan::CurrentParagraphOnly {
                macos_cg::FLAG_ALTERNATE | macos_cg::FLAG_SHIFT
            } else {
                macos_cg::FLAG_COMMAND | macos_cg::FLAG_SHIFT
            };
            macos_cg::post_key_chord(macos_cg::KVK_UP_ARROW, primary_flags);
            thread::sleep(Duration::from_millis(45));
            let mut captured = copy_mac(&mut cb);

            if captured.is_none() {
                macos_cg::post_key_chord(macos_cg::KVK_ANSI_A, macos_cg::FLAG_COMMAND);
                thread::sleep(Duration::from_millis(45));
                captured = copy_mac(&mut cb);
            }

            let Some(raw) = captured else {
                restore_clipboard(&mut cb, saved_clipboard_text.as_deref());
                return Err("No text found before ;;.".into());
            };
            let cleaned = raw.trim_end_matches(';').trim().to_string();
            if cleaned.is_empty() {
                macos_cg::post_key_chord(macos_cg::KVK_RIGHT_ARROW, 0);
                restore_clipboard(&mut cb, saved_clipboard_text.as_deref());
                return Err("Nothing to rephrase before ;;.".into());
            }
            Ok(CapturedSelection {
                target_text: cleaned,
                plan_used: plan,
                anchor,
                saved_clipboard_text,
            })
        }
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
fn linux_send_shortcut(xdotool_combo: &str, wtype_args: &[&str]) {
    let wayland = std::env::var("WAYLAND_DISPLAY").is_ok_and(|v| !v.is_empty());
    if wayland
        && std::process::Command::new("wtype")
            .args(wtype_args)
            .status()
            .is_ok_and(|s| s.success())
    {
        return;
    }
    let _ = std::process::Command::new("xdotool")
        .args(["key", "--clearmodifiers", xdotool_combo])
        .status();
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn capture_and_highlight_sentence(
    _fg_hwnd: isize,
    scope: SelectionScope,
    kind: TriggerKind,
    _skip_passwords: bool,
) -> Result<CapturedSelection, String> {
    let anchor = (640, 110);
    let mut cb = arboard::Clipboard::new().map_err(|e| format!("Clipboard unavailable: {e}"))?;
    let saved_clipboard_text = cb.get_text().ok();
    let sentinel = "__PHRASEBAR_EMPTY_LINUX__";
    let _ = cb.set_text(sentinel);

    let copy_linux = |cb: &mut arboard::Clipboard| -> Option<String> {
        linux_send_shortcut("ctrl+c", &["-M", "ctrl", "-k", "c", "-m", "ctrl"]);
        wait_for_copied_text(cb, sentinel, Duration::from_millis(190))
    };

    if kind == TriggerKind::ManualSelectionHotkey {
        thread::sleep(Duration::from_millis(80));
        if let Some(sel) = copy_linux(&mut cb) {
            let cleaned = sel.trim().to_string();
            if !cleaned.is_empty() {
                return Ok(CapturedSelection {
                    target_text: cleaned,
                    plan_used: NativeSelectPlan::ManualHighlightOnly,
                    anchor,
                    saved_clipboard_text,
                });
            }
        }
        // On Wayland/Linux, if nothing was manually highlighted on `Ctrl+;`, auto-select paragraph/field!
    } else {
        // X11 passive keymap saw two `;` presses: erase both `;` characters cleanly
        thread::sleep(Duration::from_millis(45));
        linux_send_shortcut("BackSpace", &["-k", "BackSpace"]);
        thread::sleep(Duration::from_millis(25));
        linux_send_shortcut("BackSpace", &["-k", "BackSpace"]);
        thread::sleep(Duration::from_millis(45));
    }

    let plan = match decide_native_selection(scope, TriggerKind::DoubleSemicolon, None) {
        NativeSelectPlan::EntireFieldToCursor => NativeSelectPlan::EntireFieldToCursor,
        _ => NativeSelectPlan::CurrentParagraphOnly,
    };

    if plan == NativeSelectPlan::EntireFieldToCursor {
        linux_send_shortcut(
            "ctrl+shift+Home",
            &["-M", "ctrl", "-M", "shift", "-k", "Home", "-m", "shift", "-m", "ctrl"],
        );
    } else {
        linux_send_shortcut(
            "ctrl+shift+Up",
            &["-M", "ctrl", "-M", "shift", "-k", "Up", "-m", "shift", "-m", "ctrl"],
        );
    }
    thread::sleep(Duration::from_millis(45));
    let mut captured = copy_linux(&mut cb);

    if captured.is_none() {
        linux_send_shortcut("ctrl+a", &["-M", "ctrl", "-k", "a", "-m", "ctrl"]);
        thread::sleep(Duration::from_millis(45));
        captured = copy_linux(&mut cb);
    }

    let Some(raw) = captured else {
        restore_clipboard(&mut cb, saved_clipboard_text.as_deref());
        return Err("No text found (install xdotool on X11 or wtype on Wayland).".into());
    };
    let cleaned = raw.trim_end_matches(';').trim().to_string();
    if cleaned.is_empty() {
        linux_send_shortcut("Right", &["-k", "Right"]);
        restore_clipboard(&mut cb, saved_clipboard_text.as_deref());
        return Err("Nothing to rephrase.".into());
    }

    Ok(CapturedSelection {
        target_text: cleaned,
        plan_used: plan,
        anchor,
        saved_clipboard_text,
    })
}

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

/// Paste `rephrased` over the currently highlighted field/paragraph/selection in `fg_hwnd`,
/// then restore the user's prior clipboard untouched.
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
            return Err(
                "Target chat window lost focus — skipped paste to protect other windows.".into(),
            );
        }
    }

    wait_for_physical_modifiers_released(220);

    let mut cb = arboard::Clipboard::new().map_err(|e| format!("Clipboard error: {e}"))?;
    cb.set_text(rephrased)
        .map_err(|e| format!("Failed writing rephrased text to clipboard: {e}"))?;

    thread::sleep(Duration::from_millis(22));
    send_keys(&[
        make_key(VK_CONTROL, false),
        make_key(VK_V, false),
        make_key(VK_V, true),
        make_key(VK_CONTROL, true),
    ]);

    thread::sleep(Duration::from_millis(170));
    restore_clipboard(&mut cb, saved_clipboard);
    Ok(())
}

#[cfg(target_os = "macos")]
pub fn replace_highlighted_sentence(
    _fg_hwnd: isize,
    rephrased: &str,
    saved_clipboard: Option<&str>,
) -> Result<(), String> {
    let mut cb = arboard::Clipboard::new().map_err(|e| format!("Clipboard error: {e}"))?;
    cb.set_text(rephrased)
        .map_err(|e| format!("Failed writing rephrased text to clipboard: {e}"))?;
    thread::sleep(Duration::from_millis(25));
    macos_cg::post_key_chord(macos_cg::KVK_ANSI_V, macos_cg::FLAG_COMMAND);
    thread::sleep(Duration::from_millis(180));
    restore_clipboard(&mut cb, saved_clipboard);
    Ok(())
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn replace_highlighted_sentence(
    _fg_hwnd: isize,
    rephrased: &str,
    saved_clipboard: Option<&str>,
) -> Result<(), String> {
    let mut cb = arboard::Clipboard::new().map_err(|e| format!("Clipboard error: {e}"))?;
    cb.set_text(rephrased)
        .map_err(|e| format!("Failed writing rephrased text to clipboard: {e}"))?;
    thread::sleep(Duration::from_millis(30));
    linux_send_shortcut("ctrl+v", &["-M", "ctrl", "-k", "v", "-m", "ctrl"]);
    thread::sleep(Duration::from_millis(180));
    restore_clipboard(&mut cb, saved_clipboard);
    Ok(())
}

/// Collapse the active selection back to the right edge without modifying any text.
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

#[cfg(target_os = "macos")]
pub fn collapse_selection_keep_original(_fg_hwnd: isize, saved_clipboard: Option<&str>) {
    macos_cg::post_key_chord(macos_cg::KVK_RIGHT_ARROW, 0);
    if let Ok(mut cb) = arboard::Clipboard::new() {
        restore_clipboard(&mut cb, saved_clipboard);
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn collapse_selection_keep_original(_fg_hwnd: isize, saved_clipboard: Option<&str>) {
    linux_send_shortcut("Right", &["-k", "Right"]);
    if let Ok(mut cb) = arboard::Clipboard::new() {
        restore_clipboard(&mut cb, saved_clipboard);
    }
}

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
    fn detector_stores_zero_characters_and_handles_double_semicolon_and_ctrl_semicolon() {
        assert!(std::mem::size_of::<SemicolonDetector>() <= 16);
        let mut d = SemicolonDetector::default();

        // Normal password/chat typing never increments count
        for (idx, vk) in [0x48u16, 0x45, 0x4C, 0x4C, 0x4F, 0x31, 0x32].iter().enumerate() {
            assert_eq!(
                d.feed_key(
                    *vk,
                    true,
                    false,
                    false,
                    false,
                    false,
                    false,
                    idx as u64 * 40,
                    650
                ),
                HookDecision::PassThrough
            );
            assert_eq!(d.count, 0);
        }

        // Colon (`Shift + ;`) never triggers
        assert_eq!(
            d.feed_key(VK_SEMICOLON_US, true, true, false, false, false, false, 500, 650),
            HookDecision::PassThrough
        );
        assert_eq!(d.count, 0);

        // `Ctrl + ;` triggers manual highlight mode immediately and swallows its key-up
        assert_eq!(
            d.feed_key(VK_SEMICOLON_US, true, false, true, false, false, false, 700, 650),
            HookDecision::TriggerManualHighlight
        );
        assert_eq!(
            d.feed_key(VK_SEMICOLON_US, false, false, true, false, false, false, 730, 650),
            HookDecision::SwallowKeyUp
        );

        // Rapid `;;` within 650 ms triggers double-semicolon mode and swallows 2nd `;` key-up
        assert_eq!(
            d.feed_key(VK_SEMICOLON_US, true, false, false, false, false, false, 1000, 650),
            HookDecision::PassThrough
        );
        assert_eq!(d.count, 1);
        assert_eq!(
            d.feed_key(VK_SEMICOLON_US, true, false, false, false, false, false, 1180, 650),
            HookDecision::TriggerDoubleSemicolon
        );
        assert_eq!(d.count, 0);
        assert_eq!(
            d.feed_key(VK_SEMICOLON_US, false, false, false, false, false, false, 1210, 650),
            HookDecision::SwallowKeyUp
        );
    }

    #[test]
    fn smart_auto_picks_entire_field_for_chats_and_current_paragraph_for_long_docs() {
        // 1. Multi-sentence Slack / WhatsApp chat draft (<= 600 chars, <= 2 paragraphs) -> EntireFieldToCursor!
        let chat_draft =
            "hey team deploy failed on staging. webhook secret expired yesterday. rerunning now;";
        assert_eq!(
            decide_native_selection(
                SelectionScope::SmartAuto,
                TriggerKind::DoubleSemicolon,
                Some(chat_draft),
            ),
            NativeSelectPlan::EntireFieldToCursor
        );

        // 2. Multi-paragraph email / document (3+ paragraphs) -> CurrentParagraphOnly!
        let email_body = "Hi Rahul,\n\nThanks for the update earlier.\n\ni checked the logs and we need to rotate the token;";
        assert_eq!(
            decide_native_selection(
                SelectionScope::SmartAuto,
                TriggerKind::DoubleSemicolon,
                Some(email_body),
            ),
            NativeSelectPlan::CurrentParagraphOnly
        );

        // 3. Long single-block document (> 600 chars) -> CurrentParagraphOnly!
        let long_doc = "a".repeat(650);
        assert_eq!(
            decide_native_selection(
                SelectionScope::SmartAuto,
                TriggerKind::DoubleSemicolon,
                Some(&long_doc),
            ),
            NativeSelectPlan::CurrentParagraphOnly
        );

        // 4. Explicit `Ctrl + ;` always uses ManualHighlightOnly regardless of scope!
        assert_eq!(
            decide_native_selection(
                SelectionScope::EntireField,
                TriggerKind::ManualSelectionHotkey,
                Some(&long_doc),
            ),
            NativeSelectPlan::ManualHighlightOnly
        );
    }
}
