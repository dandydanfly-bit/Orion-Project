//! Upgraded Windows UI Automation engine (`v3.0.0`).
//! - Set-of-Mark Numbered UI Element Map (`uia_inspect_window_os` + `uia_act_by_index_os`):
//!   caches interactive elements (`#1..#N`) so the AI simply selects element `#3` instead of
//!   guessing raw screen pixel coordinates!
//! - Automatically targets the current foreground (non-Orion) window when `window_title` is empty.
//! - Matches by exact `AutomationId` -> exact `Name` -> substring `Name`.
//! - Supports `InvokePattern`, `SelectionItemPattern`, `TogglePattern`, `ExpandCollapsePattern`,
//!   `ValuePattern`, `RangeValuePattern`, and optional `BoundingRectangle` coordinate fallback.
//! - Also provides `detect_password_field_rects_os()` so `SmartBlur` blurs real Windows password
//!   boxes locally in RAM before any screenshot leaves the device.

use std::sync::{LazyLock, Mutex};

use serde::Deserialize;

use crate::state::BlurZone;

#[derive(Debug, Clone, Deserialize)]
pub struct UiaElementRef {
    pub index: usize,
    pub control_type: String,
    pub name: String,
    pub automation_id: String,
    pub cx: i32,
    pub cy: i32,
    pub patterns: Vec<String>,
}

#[derive(Debug, Clone)]
struct UiaSnapshot {
    window_title: String,
    elements: Vec<UiaElementRef>,
}

static UIA_CACHE: LazyLock<Mutex<Option<UiaSnapshot>>> = LazyLock::new(|| Mutex::new(None));

#[cfg(target_os = "windows")]
fn run_ps_with_timeout(
    script: &str,
    envs: &[(&str, &str)],
    timeout_secs: u64,
) -> Result<String, String> {
    use std::io::Read;
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut cmd = Command::new("powershell");
    cmd.creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .args(["-NoProfile", "-NonInteractive", "-Command", script]);
    for &(k, v) in envs {
        cmd.env(k, v);
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Gagal menjalankan Windows UI Automation: {e}"))?;
    let deadline = Instant::now() + Duration::from_secs(timeout_secs);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let mut stdout_buf = String::new();
                let mut stderr_buf = String::new();
                if let Some(mut so) = child.stdout.take() {
                    let _ = so.read_to_string(&mut stdout_buf);
                }
                if let Some(mut se) = child.stderr.take() {
                    let _ = se.read_to_string(&mut stderr_buf);
                }
                let so = stdout_buf.trim().to_string();
                let se = stderr_buf.trim().to_string();
                return if status.success() {
                    Ok(so)
                } else {
                    Err(if se.is_empty() {
                        format!("UI Automation gagal (exit {:?}).", status.code())
                    } else {
                        se
                    })
                };
            }
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    return Err(format!(
                        "Windows UI Automation timeout setelah {timeout_secs} detik."
                    ));
                }
                std::thread::sleep(Duration::from_millis(40));
            }
            Err(e) => {
                let _ = child.kill();
                return Err(format!("Error menunggu UI Automation: {e}"));
            }
        }
    }
}

/// Inspects interactive UI elements inside a target window (or the active non-Orion window when
/// `window_title` is empty/`"active"`), caches the numbered map `[1..N]`, and returns a crisp summary.
#[cfg(target_os = "windows")]
pub fn uia_inspect_window_os(window_title: &str, max_elements: usize) -> Result<String, String> {
    let cap = max_elements.clamp(5, 80).to_string();
    let script = r#"
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$winNeedle = $env:ORION_UIA_WIN.Trim().ToLower()
$maxEls = [int]$env:ORION_UIA_MAX
$root = [System.Windows.Automation.AutomationElement]::RootElement
$wins = $root.FindAll([System.Windows.Automation.TreeScope]::Children, [System.Windows.Automation.Condition]::TrueCondition)
$target = $null
if (-not $winNeedle -or $winNeedle -eq 'active' -or $winNeedle -eq 'aktif') {
  foreach ($w in $wins) {
    $t = $w.Current.Name
    if ($t -and -not $t.StartsWith('Orion') -and -not $w.Current.IsOffscreen) {
      $target = $w
      break
    }
  }
} else {
  foreach ($w in $wins) {
    $t = $w.Current.Name
    if ($t -and $t.ToLower().Contains($winNeedle)) { $target = $w; break }
  }
}
if (-not $target) { throw "Jendela '$($env:ORION_UIA_WIN)' tidak ditemukan via UI Automation." }
$els = $target.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
$items = New-Object System.Collections.Generic.List[object]
$idx = 0
foreach ($el in $els) {
  if ($items.Count -ge $maxEls) { break }
  $c = $el.Current
  if ($c.IsOffscreen) { continue }
  $ct = $c.ControlType.ProgrammaticName -replace '^ControlType\.', ''
  $name = if ($c.Name) { $c.Name.Trim() } else { '' }
  $aid = if ($c.AutomationId) { $c.AutomationId.Trim() } else { '' }
  if (-not $name -and -not $aid) { continue }
  $pats = @()
  $p = $null
  if ($el.TryGetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern, [ref]$p)) { $pats += 'Invoke' }
  if ($el.TryGetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern, [ref]$p)) { $pats += 'Value' }
  if ($el.TryGetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern, [ref]$p)) { $pats += 'Toggle' }
  if ($el.TryGetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern, [ref]$p)) { $pats += 'Select' }
  if ($el.TryGetCurrentPattern([System.Windows.Automation.ExpandCollapsePattern]::Pattern, [ref]$p)) { $pats += 'Expand' }
  if ($pats.Count -eq 0 -and $ct -notin @('Button','Edit','ComboBox','CheckBox','RadioButton','MenuItem','TabItem','Hyperlink','Document','ListItem')) { continue }
  $r = $c.BoundingRectangle
  if ([double]::IsInfinity($r.Left) -or [double]::IsInfinity($r.Top) -or $r.Width -le 0 -or $r.Height -le 0) { continue }
  $idx++
  $cx = [int]($r.Left + $r.Width / 2)
  $cy = [int]($r.Top + $r.Height / 2)
  $shortName = if ($name.Length -gt 64) { $name.Substring(0, 64) + '...' } else { $name }
  $items.Add([PSCustomObject]@{
    index = $idx
    control_type = $ct
    name = $shortName
    automation_id = $aid
    cx = $cx
    cy = $cy
    patterns = @($pats)
  })
}
[PSCustomObject]@{
  window_title = $target.Current.Name
  elements = @($items)
} | ConvertTo-Json -Depth 4 -Compress
"#;

    let raw = run_ps_with_timeout(
        script,
        &[("ORION_UIA_WIN", window_title.trim()), ("ORION_UIA_MAX", &cap)],
        12,
    )?;

    #[derive(Deserialize)]
    struct InspectPayload {
        window_title: String,
        #[serde(default)]
        elements: Vec<UiaElementRef>,
    }

    let parsed: InspectPayload = serde_json::from_str(&raw)
        .map_err(|e| format!("Gagal parse hasil UI Automation: {e}"))?;

    let win_name = parsed.window_title.clone();
    let els = parsed.elements;

    if let Ok(mut cache) = UIA_CACHE.lock() {
        *cache = Some(UiaSnapshot {
            window_title: win_name.clone(),
            elements: els.clone(),
        });
    }

    if els.is_empty() {
        return Ok(format!(
            "Tidak ada elemen UI interaktif terdeteksi di '{win_name}'."
        ));
    }

    let mut lines = vec![format!(
        "Jendela: {win_name} ({} elemen bernomor — pakai interact_ui_element(index) untuk klik/ketik):",
        els.len()
    )];
    for el in &els {
        let pats = el.patterns.join(",");
        let aid_part = if el.automation_id.is_empty() {
            String::new()
        } else {
            format!(" id=\"{}\"", el.automation_id)
        };
        lines.push(format!(
            "[{}] {} \"{}\"{aid_part} ({},{}) [{pats}]",
            el.index, el.control_type, el.name, el.cx, el.cy
        ));
    }
    Ok(lines.join("\n"))
}

#[cfg(not(target_os = "windows"))]
pub fn uia_inspect_window_os(_window_title: &str, _max_elements: usize) -> Result<String, String> {
    Err("Windows UI Automation hanya tersedia pada Windows.".to_string())
}

/// Interacts with a cached Set-of-Mark numbered UI element (`#1..#N`) returned by `inspect_window_ui`.
/// If `text` is provided, fills the field via `ValuePattern` (or clicks+types in Takeover);
/// otherwise invokes/selects/toggles/clicks the element cleanly.
pub fn uia_act_by_index_os(
    index: usize,
    text: Option<&str>,
    allow_coord_fallback: bool,
) -> Result<String, String> {
    let (win_title, elem) = {
        let guard = UIA_CACHE
            .lock()
            .map_err(|_| "UIA cache mutex error.".to_string())?;
        let snap = guard.as_ref().ok_or_else(|| {
            "Belum ada peta elemen UI. Panggil `inspect_window_ui` terlebih dahulu.".to_string()
        })?;
        let found = snap
            .elements
            .iter()
            .find(|e| e.index == index)
            .cloned()
            .ok_or_else(|| {
                format!(
                    "Elemen #{index} tidak ditemukan (tersedia 1..{} pada '{}').",
                    snap.elements.len(),
                    snap.window_title
                )
            })?;
        (snap.window_title.clone(), found)
    };

    let aid_opt = if elem.automation_id.is_empty() {
        None
    } else {
        Some(elem.automation_id.as_str())
    };

    if let Some(val) = text {
        match uia_set_text_os(&win_title, &elem.name, val, aid_opt) {
            Ok(msg) => Ok(format!("[#{index}] {msg}")),
            Err(_) if allow_coord_fallback => {
                super::mouse_click_os(Some(elem.cx), Some(elem.cy), "left", false)?;
                std::thread::sleep(std::time::Duration::from_millis(80));
                super::type_unicode_os(val)?;
                Ok(format!(
                    "[#{index}] Klik ({},{}) & ketik \"{}\" pada \"{}\".",
                    elem.cx, elem.cy, val, elem.name
                ))
            }
            Err(err) => Err(err),
        }
    } else {
        match uia_click_os(&win_title, &elem.name, aid_opt, allow_coord_fallback) {
            Ok(msg) => Ok(format!("[#{index}] {msg}")),
            Err(_) if allow_coord_fallback => {
                super::mouse_click_os(Some(elem.cx), Some(elem.cy), "left", false)?;
                Ok(format!(
                    "[#{index}] Klik koordinat ({},{}) pada \"{}\".",
                    elem.cx, elem.cy, elem.name
                ))
            }
            Err(err) => Err(err),
        }
    }
}

/// Upgraded UIA click: matches exact `AutomationId` -> exact `Name` -> substring `Name`.
/// Supports Invoke, SelectionItem, Toggle, ExpandCollapse, and optional BoundingRectangle fallback.
#[cfg(target_os = "windows")]
pub fn uia_click_os(
    window_title: &str,
    name: &str,
    automation_id: Option<&str>,
    allow_coord_fallback: bool,
) -> Result<String, String> {
    let aid = automation_id.unwrap_or("").trim();
    let script = r#"
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$winNeedle = $env:ORION_UIA_WIN.ToLower()
$elNeedle = $env:ORION_UIA_NAME.ToLower()
$aidNeedle = $env:ORION_UIA_AID.ToLower()
$root = [System.Windows.Automation.AutomationElement]::RootElement
$wins = $root.FindAll([System.Windows.Automation.TreeScope]::Children, [System.Windows.Automation.Condition]::TrueCondition)
$targetWin = $null
foreach ($w in $wins) {
  $t = $w.Current.Name
  if ($t -and $t.ToLower().Contains($winNeedle)) { $targetWin = $w; break }
}
if (-not $targetWin) { throw "Jendela '$($env:ORION_UIA_WIN)' tidak ditemukan via UI Automation." }
$els = $targetWin.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
$exactAid = $null
$exactName = $null
$subName = $null
foreach ($el in $els) {
  $c = $el.Current
  $n = if ($c.Name) { $c.Name.ToLower() } else { '' }
  $id = if ($c.AutomationId) { $c.AutomationId.ToLower() } else { '' }
  if ($aidNeedle -and $id -eq $aidNeedle) { $exactAid = $el; break }
  if ($elNeedle -and $n -eq $elNeedle -and -not $exactName) { $exactName = $el }
  if ($elNeedle -and $n.Contains($elNeedle) -and -not $subName) { $subName = $el }
}
$chosen = if ($exactAid) { $exactAid } elseif ($exactName) { $exactName } else { $subName }
if (-not $chosen) { throw "Elemen UI '$($env:ORION_UIA_NAME)' (id='$aidNeedle') tidak ditemukan." }
$pat = $null
if ($chosen.TryGetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern, [ref]$pat)) {
  $pat.Invoke()
  Write-Output "OK:Invoke:$($chosen.Current.Name)"
  exit 0
}
if ($chosen.TryGetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern, [ref]$pat)) {
  $pat.Select()
  Write-Output "OK:Select:$($chosen.Current.Name)"
  exit 0
}
if ($chosen.TryGetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern, [ref]$pat)) {
  $pat.Toggle()
  Write-Output "OK:Toggle:$($chosen.Current.Name)"
  exit 0
}
if ($chosen.TryGetCurrentPattern([System.Windows.Automation.ExpandCollapsePattern]::Pattern, [ref]$pat)) {
  if ($pat.Current.ExpandCollapseState -eq [System.Windows.Automation.ExpandCollapseState]::Collapsed) {
    $pat.Expand()
  } else {
    $pat.Collapse()
  }
  Write-Output "OK:ExpandCollapse:$($chosen.Current.Name)"
  exit 0
}
$r = $chosen.Current.BoundingRectangle
if ($r.Width -gt 0 -and $r.Height -gt 0) {
  $cx = [int]($r.Left + $r.Width / 2)
  $cy = [int]($r.Top + $r.Height / 2)
  Write-Output "FALLBACK_RECT:$cx,$cy:$($chosen.Current.Name)"
  exit 0
}
throw "Elemen UI ditemukan tapi tidak mendukung pattern klik maupun koordinat valid."
"#;
    let out = run_ps_with_timeout(
        script,
        &[
            ("ORION_UIA_WIN", window_title.trim()),
            ("ORION_UIA_NAME", name.trim()),
            ("ORION_UIA_AID", aid),
        ],
        10,
    )?;

    if let Some(rest) = out.strip_prefix("FALLBACK_RECT:") {
        let mut parts = rest.splitn(2, ':');
        let coords = parts.next().unwrap_or("");
        let label = parts.next().unwrap_or(name);
        if allow_coord_fallback {
            let mut xy = coords.split(',');
            if let (Some(Ok(x)), Some(Ok(y))) = (
                xy.next().map(str::parse::<i32>),
                xy.next().map(str::parse::<i32>),
            ) {
                super::mouse_click_os(Some(x), Some(y), "left", false)?;
                return Ok(format!("UIA fallback klik \"{label}\" di ({x}, {y})."));
            }
        }
        return Err(format!(
            "Elemen \"{label}\" ditemukan di ({coords}) tetapi tidak punya InvokePattern; aktifkan Takeover untuk klik koordinat otomatis."
        ));
    }
    Ok(if out.is_empty() {
        format!("UIA klik \"{name}\" selesai.")
    } else {
        out.replacen("OK:", "UIA ", 1)
    })
}

#[cfg(not(target_os = "windows"))]
pub fn uia_click_os(
    _window_title: &str,
    _name: &str,
    _automation_id: Option<&str>,
    _allow_coord_fallback: bool,
) -> Result<String, String> {
    Err("Windows UI Automation hanya tersedia pada Windows.".to_string())
}

/// Upgraded UIA text/value setter: exact `AutomationId` -> exact `Name` -> substring `Name`.
/// Supports `ValuePattern` and numeric `RangeValuePattern`.
#[cfg(target_os = "windows")]
pub fn uia_set_text_os(
    window_title: &str,
    name: &str,
    text: &str,
    automation_id: Option<&str>,
) -> Result<String, String> {
    let aid = automation_id.unwrap_or("").trim();
    let script = r#"
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$winNeedle = $env:ORION_UIA_WIN.ToLower()
$elNeedle = $env:ORION_UIA_NAME.ToLower()
$aidNeedle = $env:ORION_UIA_AID.ToLower()
$val = $env:ORION_UIA_TEXT
$root = [System.Windows.Automation.AutomationElement]::RootElement
$wins = $root.FindAll([System.Windows.Automation.TreeScope]::Children, [System.Windows.Automation.Condition]::TrueCondition)
$targetWin = $null
foreach ($w in $wins) {
  $t = $w.Current.Name
  if ($t -and $t.ToLower().Contains($winNeedle)) { $targetWin = $w; break }
}
if (-not $targetWin) { throw "Jendela '$($env:ORION_UIA_WIN)' tidak ditemukan via UI Automation." }
$els = $targetWin.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
$exactAid = $null
$exactName = $null
$subName = $null
foreach ($el in $els) {
  $c = $el.Current
  $n = if ($c.Name) { $c.Name.ToLower() } else { '' }
  $id = if ($c.AutomationId) { $c.AutomationId.ToLower() } else { '' }
  if ($aidNeedle -and $id -eq $aidNeedle) { $exactAid = $el; break }
  if ($elNeedle -and $n -eq $elNeedle -and -not $exactName) { $exactName = $el }
  if ($elNeedle -and $n.Contains($elNeedle) -and -not $subName) { $subName = $el }
}
$chosen = if ($exactAid) { $exactAid } elseif ($exactName) { $exactName } else { $subName }
if (-not $chosen) { throw "Field input '$($env:ORION_UIA_NAME)' (id='$aidNeedle') tidak ditemukan." }
$pat = $null
if ($chosen.TryGetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern, [ref]$pat)) {
  $pat.SetValue($val)
  Write-Output "UIA SetValue: $($chosen.Current.Name)"
  exit 0
}
if ($chosen.TryGetCurrentPattern([System.Windows.Automation.RangeValuePattern]::Pattern, [ref]$pat)) {
  $num = 0.0
  if ([double]::TryParse($val, [ref]$num)) {
    $pat.SetValue($num)
    Write-Output "UIA RangeValue: $($chosen.Current.Name) = $num"
    exit 0
  }
}
throw "Elemen '$($chosen.Current.Name)' tidak mendukung ValuePattern / RangeValuePattern."
"#;
    let out = run_ps_with_timeout(
        script,
        &[
            ("ORION_UIA_WIN", window_title.trim()),
            ("ORION_UIA_NAME", name.trim()),
            ("ORION_UIA_AID", aid),
            ("ORION_UIA_TEXT", text),
        ],
        10,
    )?;
    Ok(if out.is_empty() {
        format!("UIA isi \"{name}\" selesai.")
    } else {
        out
    })
}

#[cfg(not(target_os = "windows"))]
pub fn uia_set_text_os(
    _window_title: &str,
    _name: &str,
    _text: &str,
    _automation_id: Option<&str>,
) -> Result<String, String> {
    Err("Windows UI Automation hanya tersedia pada Windows.".to_string())
}

/// Detects active Windows password boxes (`IsPassword == true`) via UI Automation and returns
/// normalized `(0..1)` screen rectangles for local `SmartBlur` before any upload.
#[cfg(target_os = "windows")]
pub fn detect_password_field_rects_os(screen_w: u32, screen_h: u32) -> Vec<BlurZone> {
    if screen_w == 0 || screen_h == 0 {
        return Vec::new();
    }
    let script = r#"
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$root = [System.Windows.Automation.AutomationElement]::RootElement
$cond = New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::IsPasswordProperty, $true)
$wins = $root.FindAll([System.Windows.Automation.TreeScope]::Children, [System.Windows.Automation.Condition]::TrueCondition)
$out = New-Object System.Collections.Generic.List[object]
foreach ($w in $wins) {
  if ($w.Current.IsOffscreen) { continue }
  $t = $w.Current.Name
  if ($t -and $t.StartsWith('Orion')) { continue }
  $pws = $w.FindAll([System.Windows.Automation.TreeScope]::Descendants, $cond)
  foreach ($pw in $pws) {
    $c = $pw.Current
    if ($c.IsOffscreen) { continue }
    $r = $c.BoundingRectangle
    if ([double]::IsInfinity($r.Left) -or $r.Width -le 0 -or $r.Height -le 0) { continue }
    $out.Add([PSCustomObject]@{ l=[double]$r.Left; t=[double]$r.Top; w=[double]$r.Width; h=[double]$r.Height })
    if ($out.Count -ge 8) { break }
  }
  if ($out.Count -ge 8) { break }
}
@($out) | ConvertTo-Json -Compress
"#;

    let Ok(raw) = run_ps_with_timeout(script, &[], 3) else {
        return Vec::new();
    };
    if raw.is_empty() || raw == "null" {
        return Vec::new();
    }

    #[derive(Deserialize)]
    struct PwRect {
        l: f64,
        t: f64,
        w: f64,
        h: f64,
    }

    let rects: Vec<PwRect> = if raw.starts_with('[') {
        serde_json::from_str(&raw).unwrap_or_default()
    } else {
        serde_json::from_str::<PwRect>(&raw).into_iter().collect()
    };

    let sw = screen_w as f64;
    let sh = screen_h as f64;
    rects
        .into_iter()
        .enumerate()
        .map(|(i, r)| {
            // Pad slightly (~8px) so masked bullets & cursor caret are completely obscured.
            let x = ((r.l - 8.0) / sw).clamp(0.0, 1.0) as f32;
            let y = ((r.t - 8.0) / sh).clamp(0.0, 1.0) as f32;
            let w = ((r.w + 16.0) / sw).clamp(0.01, 1.0) as f32;
            let h = ((r.h + 16.0) / sh).clamp(0.01, 1.0) as f32;
            BlurZone {
                id: format!("auto-pw-{i}"),
                label: "Auto Password Field".to_string(),
                x,
                y,
                w,
                h,
            }
        })
        .collect()
}

#[cfg(not(target_os = "windows"))]
pub fn detect_password_field_rects_os(_screen_w: u32, _screen_h: u32) -> Vec<BlurZone> {
    Vec::new()
}
