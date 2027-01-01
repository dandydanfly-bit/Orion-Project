//! Low-level `Double-tap Ctrl` detector (Windows `WH_KEYBOARD_LL`).
//! - Safely ignores `Ctrl+C / Ctrl+V / Ctrl+S / Ctrl+Space` combos and key auto-repeat.
//! - Passes every keystroke straight through via `CallNextHookEx` so typing is never blocked.
//! - Controlled dynamically via an `AtomicBool` flag synced with Settings.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const DOUBLE_TAP_WINDOW_MS: u64 = 380;
const DOUBLE_ESC_WINDOW_MS: u64 = 420;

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

/// Pure state machine for clean Double-tap `Esc` emergency stop detection.
/// Ignores auto-repeat and modifier combos (`Ctrl+Esc`, `Alt+Esc`, `Shift+Esc`, `Win+Esc`).
#[derive(Debug, Default)]
pub struct DoubleTapEscapeState {
    esc_down: bool,
    combo_used: bool,
    modifier_down: bool,
    last_clean_tap: Option<Instant>,
}

impl DoubleTapEscapeState {
    pub fn on_modifier(&mut self, down: bool) {
        self.modifier_down = down;
        if down {
            if self.esc_down {
                self.combo_used = true;
            }
            self.last_clean_tap = None;
        }
    }

    pub fn on_other_key(&mut self) {
        if self.esc_down {
            self.combo_used = true;
        } else {
            self.last_clean_tap = None;
        }
    }

    pub fn on_esc_down(&mut self) {
        if !self.esc_down {
            self.esc_down = true;
            self.combo_used = self.modifier_down;
        }
    }

    /// Returns `true` when two clean solo `Esc` taps occur within `DOUBLE_ESC_WINDOW_MS`.
    pub fn on_esc_up(&mut self, now: Instant) -> bool {
        if !self.esc_down {
            return false;
        }
        self.esc_down = false;

        if self.combo_used || self.modifier_down {
            self.combo_used = false;
            self.last_clean_tap = None;
            return false;
        }

        if let Some(prev) = self.last_clean_tap {
            if now.duration_since(prev) <= Duration::from_millis(DOUBLE_ESC_WINDOW_MS) {
                self.last_clean_tap = None;
                return true;
            }
        }

        self.last_clean_tap = Some(now);
        false
    }
}

/// Starts the low-level Double-tap Ctrl + Double-tap Esc emergency stop listener on Windows.
/// Both run on the single existing `WH_KEYBOARD_LL` hook thread (zero extra threads or RAM).
#[cfg(target_os = "windows")]
pub fn spawn_double_ctrl_and_esc_listener(
    double_ctrl_enabled: Arc<AtomicBool>,
    on_double_ctrl: impl Fn() + Send + Sync + 'static,
    on_double_esc: impl Fn() + Send + Sync + 'static,
) {
    use std::sync::{Mutex, OnceLock};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        VK_CONTROL, VK_ESCAPE, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MENU, VK_RCONTROL,
        VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, DispatchMessageW, GetMessageW, SetWindowsHookExW, TranslateMessage,
        UnhookWindowsHookEx, KBDLLHOOKSTRUCT, MSG, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP,
        WM_SYSKEYDOWN, WM_SYSKEYUP,
    };

    struct HookCtx {
        double_ctrl_enabled: Arc<AtomicBool>,
        ctrl_state: Mutex<DoubleTapState>,
        esc_state: Mutex<DoubleTapEscapeState>,
        on_double_ctrl: Box<dyn Fn() + Send + Sync>,
        on_double_esc: Box<dyn Fn() + Send + Sync>,
    }

    static CTX: OnceLock<HookCtx> = OnceLock::new();
    if CTX
        .set(HookCtx {
            double_ctrl_enabled,
            ctrl_state: Mutex::new(DoubleTapState::default()),
            esc_state: Mutex::new(DoubleTapEscapeState::default()),
            on_double_ctrl: Box::new(on_double_ctrl),
            on_double_esc: Box::new(on_double_esc),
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
                let kb = &*(l_param as *const KBDLLHOOKSTRUCT);
                let vk = kb.vkCode as u16;
                let msg = w_param as u32;
                let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
                let is_up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
                let is_ctrl = vk == VK_CONTROL || vk == VK_LCONTROL || vk == VK_RCONTROL;
                let is_esc = vk == VK_ESCAPE;
                let is_other_mod = vk == VK_MENU
                    || vk == VK_LMENU
                    || vk == VK_RMENU
                    || vk == VK_SHIFT
                    || vk == VK_LSHIFT
                    || vk == VK_RSHIFT
                    || vk == VK_LWIN
                    || vk == VK_RWIN;

                // Emergency Kill-Switch (`Esc 2x`): ALWAYS active, never gated by `double_ctrl_enabled`.
                let mut fire_esc = false;
                if let Ok(mut esc) = ctx.esc_state.lock() {
                    if is_ctrl || is_other_mod {
                        if is_down {
                            esc.on_modifier(true);
                        } else if is_up {
                            esc.on_modifier(false);
                        }
                    } else if is_esc {
                        if is_down {
                            esc.on_esc_down();
                        } else if is_up {
                            fire_esc = esc.on_esc_up(Instant::now());
                        }
                    } else if is_down {
                        esc.on_other_key();
                    }
                }
                if fire_esc {
                    (ctx.on_double_esc)();
                }

                // Double-tap Ctrl shortcut: only when enabled in Settings.
                if ctx.double_ctrl_enabled.load(Ordering::Relaxed) {
                    let mut fire_ctrl = false;
                    if let Ok(mut st) = ctx.ctrl_state.lock() {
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
                                    fire_ctrl = true;
                                }
                            }
                            _ => {}
                        }
                    }
                    if fire_ctrl {
                        (ctx.on_double_ctrl)();
                    }
                }
            }
        }
        CallNextHookEx(std::ptr::null_mut(), n_code, w_param, l_param)
    }

    let _ = std::thread::Builder::new()
        .name("orion-hotkey-hook".to_string())
        .spawn(move || unsafe {
            let hmod = GetModuleHandleW(std::ptr::null());
            let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(ll_keyboard_proc), hmod, 0);
            if hook.is_null() {
                eprintln!("[Orion] Gagal memasang WH_KEYBOARD_LL hook untuk Double-tap Ctrl / Esc 2x.");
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
pub fn spawn_double_ctrl_and_esc_listener(
    _double_ctrl_enabled: Arc<AtomicBool>,
    _on_double_ctrl: impl Fn() + Send + Sync + 'static,
    _on_double_esc: impl Fn() + Send + Sync + 'static,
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

    #[test]
    fn triggers_on_two_clean_esc_taps_and_ignores_combos() {
        let mut esc = DoubleTapEscapeState::default();
        let t0 = Instant::now();
        esc.on_esc_down();
        assert!(!esc.on_esc_up(t0));
        esc.on_esc_down();
        assert!(esc.on_esc_up(t0 + Duration::from_millis(210)));

        // Auto-repeat must not double-trigger.
        esc.on_esc_down();
        esc.on_esc_down();
        assert!(!esc.on_esc_up(t0 + Duration::from_millis(250)));

        // Modifier combo (`Ctrl+Esc`) must be ignored.
        esc.on_modifier(true);
        esc.on_esc_down();
        assert!(!esc.on_esc_up(t0 + Duration::from_millis(300)));
        esc.on_modifier(false);
        esc.on_esc_down();
        assert!(!esc.on_esc_up(t0 + Duration::from_millis(360)));
    }
}
