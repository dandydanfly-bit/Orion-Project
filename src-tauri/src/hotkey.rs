//! Low-level `Double-tap Ctrl` detector (Windows `WH_KEYBOARD_LL`).
//! - Safely ignores `Ctrl+C / Ctrl+V / Ctrl+S / Ctrl+Space` combos and key auto-repeat.
//! - Passes every keystroke straight through via `CallNextHookEx` so typing is never blocked.
//! - Controlled dynamically via an `AtomicBool` flag synced with Settings.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const DOUBLE_TAP_WINDOW_MS: u64 = 380;

/// Pure state machine for clean Double-tap Ctrl detection (unit-testable without OS hooks).
#[derive(Debug, Default)]
pub struct DoubleTapState {
    ctrl_down: bool,
    combo_used: bool,
    last_clean_tap: Option<Instant>,
}

impl DoubleTapState {
    pub fn on_ctrl_down(&mut self) {
        if !self.ctrl_down {
            self.ctrl_down = true;
            self.combo_used = false;
        }
    }

    pub fn on_other_key(&mut self) {
        if self.ctrl_down {
            self.combo_used = true;
        } else {
            self.last_clean_tap = None;
        }
    }

    /// Returns `true` when two clean solo Ctrl taps occur within `DOUBLE_TAP_WINDOW_MS`.
    pub fn on_ctrl_up(&mut self, now: Instant) -> bool {
        if !self.ctrl_down {
            return false;
        }
        self.ctrl_down = false;

        if self.combo_used {
            self.combo_used = false;
            self.last_clean_tap = None;
            return false;
        }

        if let Some(prev) = self.last_clean_tap {
            if now.duration_since(prev) <= Duration::from_millis(DOUBLE_TAP_WINDOW_MS) {
                self.last_clean_tap = None;
                return true;
            }
        }

        self.last_clean_tap = Some(now);
        false
    }
}

/// Starts the low-level Double-tap Ctrl listener on Windows; no-op on other platforms.
#[cfg(target_os = "windows")]
pub fn spawn_double_ctrl_listener(enabled: Arc<AtomicBool>, on_trigger: impl Fn() + Send + Sync + 'static) {
    use std::sync::{Mutex, OnceLock};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_CONTROL, VK_LCONTROL, VK_RCONTROL};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, DispatchMessageW, GetMessageW, SetWindowsHookExW, TranslateMessage,
        UnhookWindowsHookEx, KBDLLHOOKSTRUCT, MSG, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP,
        WM_SYSKEYDOWN, WM_SYSKEYUP,
    };

    struct HookCtx {
        enabled: Arc<AtomicBool>,
        state: Mutex<DoubleTapState>,
        on_trigger: Box<dyn Fn() + Send + Sync>,
    }

    static CTX: OnceLock<HookCtx> = OnceLock::new();
    if CTX
        .set(HookCtx {
            enabled,
            state: Mutex::new(DoubleTapState::default()),
            on_trigger: Box::new(on_trigger),
        })
        .is_err()
    {
        return; // Already installed once for process lifetime.
    }

    unsafe extern "system" fn ll_keyboard_proc(
        n_code: i32,
        w_param: usize,
        l_param: isize,
    ) -> isize {
        if n_code >= 0 {
            if let Some(ctx) = CTX.get() {
                if ctx.enabled.load(Ordering::Relaxed) {
                    let kb = &*(l_param as *const KBDLLHOOKSTRUCT);
                    let vk = kb.vkCode as u16;
                    let is_ctrl = vk == VK_CONTROL || vk == VK_LCONTROL || vk == VK_RCONTROL;
                    let msg = w_param as u32;

                    if let Ok(mut st) = ctx.state.lock() {
                        match msg {
                            WM_KEYDOWN | WM_SYSKEYDOWN => {
                                if is_ctrl {
                                    st.on_ctrl_down();
                                } else {
                                    st.on_other_key();
                                }
                            }
                            WM_KEYUP | WM_SYSKEYUP => {
                                if is_ctrl && st.on_ctrl_up(Instant::now()) {
                                    drop(st);
                                    (ctx.on_trigger)();
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
        CallNextHookEx(std::ptr::null_mut(), n_code, w_param, l_param)
    }

    let _ = std::thread::Builder::new()
        .name("orion-double-ctrl-hook".to_string())
        .spawn(move || unsafe {
            let hmod = GetModuleHandleW(std::ptr::null());
            let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(ll_keyboard_proc), hmod, 0);
            if hook.is_null() {
                eprintln!("[Orion] Gagal memasang WH_KEYBOARD_LL hook untuk Double-tap Ctrl.");
                return;
            }
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            UnhookWindowsHookEx(hook);
        });
}

#[cfg(not(target_os = "windows"))]
pub fn spawn_double_ctrl_listener(
    _enabled: Arc<AtomicBool>,
    _on_trigger: impl Fn() + Send + Sync + 'static,
) {
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn triggers_on_two_clean_ctrl_taps() {
        let mut st = DoubleTapState::default();
        let t0 = Instant::now();
        st.on_ctrl_down();
        assert!(!st.on_ctrl_up(t0));
        st.on_ctrl_down();
        assert!(st.on_ctrl_up(t0 + Duration::from_millis(200)));
    }

    #[test]
    fn ignores_ctrl_c_combos_and_slow_taps() {
        let mut st = DoubleTapState::default();
        let t0 = Instant::now();

        // Ctrl+C must never count as a tap.
        st.on_ctrl_down();
        st.on_other_key();
        assert!(!st.on_ctrl_up(t0));
        st.on_ctrl_down();
        assert!(!st.on_ctrl_up(t0 + Duration::from_millis(120)));

        // Slow double-tap (> 380ms) must reset instead of triggering.
        st.on_ctrl_down();
        assert!(!st.on_ctrl_up(t0 + Duration::from_millis(800)));
    }
}
