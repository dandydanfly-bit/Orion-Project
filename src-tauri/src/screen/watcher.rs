//! Smart Screen Awareness Engine (`docs/ARCHITECTURE.md` §3).
//! - Zero disk persistence: frames live strictly in RAM (`ScreenFrame` single-slot buffer).
//! - Pixel diff on 320px grayscale thumbnails (< 3% change discarded).
//! - Smart debounce (default 1.8s) so continuous typing triggers only 1 clean capture.
//! - Respects Snooze, Screen Awareness toggle, and Auto-Privacy Window Guard.

use std::io::Cursor;
use std::time::{Duration, Instant};

use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, GrayImage, RgbaImage};
use tauri::AppHandle;
use xcap::Monitor;

use crate::privacy::window_guard::{current_active_window, evaluate_window_privacy};
use crate::state::{AppState, BlurZone, CoreState, OrionStatus, PrivacyLevel, ScreenFrame};

const DIFF_THUMB_WIDTH: u32 = 320;
const DIFF_THRESHOLD: f32 = 0.03; // >= 3% pixels noticeably changed
const PIXEL_DELTA_CUTOFF: u8 = 18; // ignore minor anti-aliasing/compression jitter
const MAX_SEND_WIDTH: u32 = 1280;
const JPEG_QUALITY: u8 = 75;
const WATCH_TICK_MS: u64 = 800;

/// Captures the primary monitor into an RGBA image purely in RAM.
fn capture_primary_rgba() -> Result<RgbaImage, String> {
    let monitors = Monitor::all().map_err(|e| format!("xcap monitors error: {e}"))?;
    let mut iter = monitors.into_iter();
    let first = iter
        .next()
        .ok_or_else(|| "Tidak ada monitor terdeteksi.".to_string())?;
    let monitor = if first.is_primary().unwrap_or(false) {
        first
    } else {
        iter.find(|m| m.is_primary().unwrap_or(false))
            .unwrap_or(first)
    };
    let img = monitor
        .capture_image()
        .map_err(|e| format!("xcap capture error: {e}"))?;
    Ok(img)
}

fn to_diff_thumbnail(rgba: &RgbaImage) -> GrayImage {
    let dyn_img = DynamicImage::ImageRgba8(rgba.clone());
    let aspect = (rgba.height() as f32 / rgba.width().max(1) as f32).max(0.1);
    let thumb_h = ((DIFF_THUMB_WIDTH as f32) * aspect).round().max(1.0) as u32;
    dyn_img
        .resize_exact(DIFF_THUMB_WIDTH, thumb_h, FilterType::Nearest)
        .to_luma8()
}

/// Computes the fraction (0.0..=1.0) of pixels differing by more than `PIXEL_DELTA_CUTOFF`.
pub fn compute_pixel_diff(prev: &GrayImage, curr: &GrayImage) -> f32 {
    if prev.dimensions() != curr.dimensions() {
        return 1.0;
    }
    let a = prev.as_raw();
    let b = curr.as_raw();
    if a.is_empty() {
        return 0.0;
    }
    let changed = a
        .iter()
        .zip(b.iter())
        .filter(|(&pa, &pb)| pa.abs_diff(pb) > PIXEL_DELTA_CUTOFF)
        .count();
    changed as f32 / a.len() as f32
}

/// Resizes image to width <= 1280px and encodes as JPEG quality 75 purely in RAM (~60-120 KB).
pub fn downscale_and_encode_jpeg(rgba: &RgbaImage) -> Result<Vec<u8>, String> {
    let dyn_img = DynamicImage::ImageRgba8(rgba.clone());
    let resized = if rgba.width() > MAX_SEND_WIDTH {
        let ratio = MAX_SEND_WIDTH as f32 / rgba.width() as f32;
        let new_h = ((rgba.height() as f32) * ratio).round().max(1.0) as u32;
        dyn_img.resize(MAX_SEND_WIDTH, new_h, FilterType::Triangle)
    } else {
        dyn_img
    };

    let rgb = resized.to_rgb8();
    let mut out = Vec::with_capacity(64 * 1024);
    let mut cursor = Cursor::new(&mut out);
    let mut encoder = JpegEncoder::new_with_quality(&mut cursor, JPEG_QUALITY);
    encoder
        .encode(
            rgb.as_raw(),
            rgb.width(),
            rgb.height(),
            image::ExtendedColorType::Rgb8,
        )
        .map_err(|e| format!("JPEG encode error: {e}"))?;
    Ok(out)
}

/// Applies fast local mosaic pixel-blur directly on normalized `BlurZone` rectangles
/// purely in RAM BEFORE JPEG encoding so sensitive balances/OTP/chat never leave the device.
pub fn apply_local_blur_zones(rgba: &mut RgbaImage, zones: &[BlurZone]) {
    if zones.is_empty() {
        return;
    }
    let (img_w, img_h) = rgba.dimensions();
    if img_w == 0 || img_h == 0 {
        return;
    }
    let block: u32 = 16;
    for z in zones {
        let x0 = ((z.x.clamp(0.0, 1.0)) * img_w as f32).round() as u32;
        let y0 = ((z.y.clamp(0.0, 1.0)) * img_h as f32).round() as u32;
        let x1 = (((z.x + z.w).clamp(0.0, 1.0)) * img_w as f32).round() as u32;
        let y1 = (((z.y + z.h).clamp(0.0, 1.0)) * img_h as f32).round() as u32;
        if x1 <= x0 || y1 <= y0 {
            continue;
        }
        let mut by = y0;
        while by < y1 {
            let by_end = (by + block).min(y1);
            let mut bx = x0;
            while bx < x1 {
                let bx_end = (bx + block).min(x1);
                let (mut sr, mut sg, mut sb, mut cnt) = (0u64, 0u64, 0u64, 0u64);
                for py in by..by_end {
                    for px in bx..bx_end {
                        let p = rgba.get_pixel(px, py);
                        sr += p[0] as u64;
                        sg += p[1] as u64;
                        sb += p[2] as u64;
                        cnt += 1;
                    }
                }
                if let (Some(ar), Some(ag), Some(ab)) =
                    (sr.checked_div(cnt), sg.checked_div(cnt), sb.checked_div(cnt))
                {
                    let avg = image::Rgba([ar as u8, ag as u8, ab as u8, 255]);
                    for py in by..by_end {
                        for px in bx..bx_end {
                            rgba.put_pixel(px, py, avg);
                        }
                    }
                }
                bx += block;
            }
            by += block;
        }
    }
}

/// Performs an immediate one-shot RAM capture honoring 3-level Auto-Privacy Guard & Smart Blur
/// (including real Windows UIA automatic password-box blurring in `SmartBlur` mode).
pub fn capture_clean_frame_now(
    custom_sensitive_apps: &[String],
    privacy_level: PrivacyLevel,
    blur_zones: &[BlurZone],
) -> Result<ScreenFrame, String> {
    capture_clean_frame_with_stats(custom_sensitive_apps, privacy_level, blur_zones)
        .map(|(frame, _, _)| frame)
}

/// Same pipeline as `capture_clean_frame_now`, plus counts of manual zones & auto-detected
/// password fields blurred locally — powers the real "Lihat yang akan dikirim ke AI" preview.
pub fn capture_clean_frame_with_stats(
    custom_sensitive_apps: &[String],
    privacy_level: PrivacyLevel,
    blur_zones: &[BlurZone],
) -> Result<(ScreenFrame, usize, usize), String> {
    if privacy_level == PrivacyLevel::Strict {
        if let Some(win) = current_active_window() {
            let verdict = evaluate_window_privacy(&win, custom_sensitive_apps);
            if verdict.is_sensitive {
                return Err(verdict
                    .matched_reason
                    .unwrap_or_else(|| "Jendela aktif bersifat sensitif.".to_string()));
            }
        }
    }

    let mut rgba = capture_primary_rgba()?;
    let mut manual_count = 0usize;
    let mut auto_pw_count = 0usize;
    if privacy_level == PrivacyLevel::SmartBlur {
        let mut all_zones: Vec<BlurZone> = blur_zones.to_vec();
        manual_count = all_zones.len();
        let pw_zones = crate::agent::uia::detect_password_field_rects_os(rgba.width(), rgba.height());
        auto_pw_count = pw_zones.len();
        all_zones.extend(pw_zones);
        apply_local_blur_zones(&mut rgba, &all_zones);
    }
    let bytes = downscale_and_encode_jpeg(&rgba)?;
    Ok((
        ScreenFrame {
            mime_type: "image/jpeg".to_string(),
            bytes,
            captured_at_unix: CoreState::now_unix(),
        },
        manual_count,
        auto_pw_count,
    ))
}

/// Background Smart Screen Awareness loop (`xcap` + pixel diff + smart debounce).
pub fn spawn_screen_watcher(app: AppHandle, state: AppState) {
    tauri::async_runtime::spawn(async move {
        let mut prev_thumb: Option<GrayImage> = None;
        let mut pending_since: Option<Instant> = None;
        let mut idle_skip_ticks: u32 = 0;
        let mut interval = tokio::time::interval(Duration::from_millis(WATCH_TICK_MS));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        loop {
            interval.tick().await;

            // Adaptive battery/RAM throttling: when user is idle > 30s, sample only every ~18s.
            if crate::agent::user_idle_ms() > 30_000 {
                idle_skip_ticks = idle_skip_ticks.wrapping_add(1);
                if idle_skip_ticks % 22 != 0 {
                    continue;
                }
            } else {
                idle_skip_ticks = 0;
            }

            let (enabled, snoozed, privacy_on, privacy_level, blur_zones, allow_once, debounce_ms, custom_apps) = {
                let guard = state.inner.read().await;
                (
                    guard.preferences.screen_awareness_enabled,
                    guard.is_snoozed(),
                    guard.preferences.auto_privacy_protect,
                    guard.preferences.privacy_level,
                    guard.preferences.blur_zones.clone(),
                    guard.is_allow_once_active(),
                    guard.preferences.debounce_ms.clamp(500, 5000),
                    guard.preferences.sensitive_apps.clone(),
                )
            };

            if !enabled || snoozed {
                pending_since = None;
                // Purge any buffered screenshot from RAM immediately when disabled or snoozed.
                *state.last_screen_frame.lock().await = None;
                continue;
            }

            // Lapisan 1: Active Window Guard (lightweight title/process check before capture).
            let win_opt = tokio::task::spawn_blocking(current_active_window)
                .await
                .ok()
                .flatten();

            if let Some(ref win) = win_opt {
                {
                    let mut guard = state.inner.write().await;
                    guard.last_active_window = Some(win.clone());
                }

                let verdict = evaluate_window_privacy(win, &custom_apps);
                let paused = verdict.is_sensitive
                    && privacy_on
                    && privacy_level == PrivacyLevel::Strict
                    && !allow_once;
                let changed_privacy = {
                    let mut guard = state.inner.write().await;
                    if guard.privacy_guard_paused != paused {
                        guard.privacy_guard_paused = paused;
                        true
                    } else {
                        false
                    }
                };
                if changed_privacy {
                    state.emit_status(&app).await;
                }
                if paused {
                    pending_since = None;
                    // Purge any buffered screenshot from RAM immediately when entering a sensitive app.
                    *state.last_screen_frame.lock().await = None;
                    continue;
                }
            }

            // Capture downscaled thumbnail purely in RAM on blocking pool.
            let captured = tokio::task::spawn_blocking(|| {
                let rgba = capture_primary_rgba()?;
                let thumb = to_diff_thumbnail(&rgba);
                Ok::<(RgbaImage, GrayImage), String>((rgba, thumb))
            })
            .await
            .ok()
            .and_then(Result::ok);

            let Some((rgba, thumb)) = captured else {
                continue;
            };

            let diff = prev_thumb
                .as_ref()
                .map(|p| compute_pixel_diff(p, &thumb))
                .unwrap_or(1.0);
            prev_thumb = Some(thumb);

            if diff >= DIFF_THRESHOLD {
                // User is actively typing/scrolling — keep resetting debounce timer.
                pending_since = Some(Instant::now());
                continue;
            }

            if let Some(started) = pending_since {
                if started.elapsed() >= Duration::from_millis(debounce_ms) {
                    pending_since = None;
                    let apply_blur = privacy_on && privacy_level == PrivacyLevel::SmartBlur;
                    let zones_for_blur = blur_zones.clone();
                    if let Ok(bytes) = tokio::task::spawn_blocking(move || {
                        let mut frame_rgba = rgba;
                        if apply_blur {
                            apply_local_blur_zones(&mut frame_rgba, &zones_for_blur);
                        }
                        downscale_and_encode_jpeg(&frame_rgba)
                    })
                    .await
                    .unwrap_or_else(|e| Err(e.to_string()))
                    {
                        // Overwrite single-slot ring buffer in RAM (zero memory growth).
                        *state.last_screen_frame.lock().await = Some(ScreenFrame {
                            mime_type: "image/jpeg".to_string(),
                            bytes,
                            captured_at_unix: CoreState::now_unix(),
                        });

                        // Crisp white flash (~300ms) on Status Dot when not busy thinking/listening.
                        let was_idle = {
                            let guard = state.inner.read().await;
                            guard.active_activity.is_none()
                        };
                        if was_idle {
                            state
                                .set_activity(&app, Some(OrionStatus::Capturing), None)
                                .await;
                            tokio::time::sleep(Duration::from_millis(300)).await;
                            let still_capturing = {
                                let guard = state.inner.read().await;
                                guard.active_activity == Some(OrionStatus::Capturing)
                            };
                            if still_capturing {
                                state.set_activity(&app, None, None).await;
                            }
                        }
                    }
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Luma, Rgba};

    #[test]
    fn pixel_diff_ignores_identical_and_detects_major_change() {
        let img_a = GrayImage::from_pixel(320, 180, Luma([100]));
        let mut img_b = img_a.clone();
        assert_eq!(compute_pixel_diff(&img_a, &img_b), 0.0);

        // Small jitter (< cutoff 18) should stay 0%.
        img_b.put_pixel(10, 10, Luma([110]));
        assert_eq!(compute_pixel_diff(&img_a, &img_b), 0.0);

        // Change 10% of rows markedly (> 3% threshold).
        for y in 0..18 {
            for x in 0..320 {
                img_b.put_pixel(x, y, Luma([240]));
            }
        }
        let diff = compute_pixel_diff(&img_a, &img_b);
        assert!(diff > 0.09 && diff < 0.11);
    }

    #[test]
    fn downscales_and_encodes_jpeg_in_ram() {
        let rgba = RgbaImage::from_pixel(1920, 1080, Rgba([24, 28, 40, 255]));
        let jpeg = downscale_and_encode_jpeg(&rgba).expect("jpeg encode");
        assert!(!jpeg.is_empty());
        assert_eq!(&jpeg[0..2], &[0xFF, 0xD8]); // JPEG SOI marker
        assert!(jpeg.len() < 150_000);
    }

    #[test]
    fn smart_blur_obscures_configured_zone_locally() {
        let mut img = RgbaImage::from_pixel(160, 160, Rgba([20, 20, 20, 255]));
        // Draw high-contrast white stripe inside the zone (0..80, 0..80)
        for y in 0..80 {
            for x in (0..80).step_by(2) {
                img.put_pixel(x, y, Rgba([240, 240, 240, 255]));
            }
        }
        let zones = vec![BlurZone {
            id: "z1".into(),
            label: "Saldo".into(),
            x: 0.0,
            y: 0.0,
            w: 0.5,
            h: 0.5,
        }];
        apply_local_blur_zones(&mut img, &zones);
        // After mosaic blur, neighboring pixels inside the zone become uniform average (~130)
        assert_eq!(img.get_pixel(0, 0)[0], img.get_pixel(1, 0)[0]);
        assert!(img.get_pixel(0, 0)[0] > 100 && img.get_pixel(0, 0)[0] < 160);
    }
}
