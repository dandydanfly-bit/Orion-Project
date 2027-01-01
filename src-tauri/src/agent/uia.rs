//! Upgraded Windows UI Automation engine (`v2.2.0`).
//! - Runs PowerShell `UIAutomationClient` + `UIAutomationTypes` with a hard timeout so frozen apps
//!   cannot hang Orion.
//! - Supports full UI tree inspection (`uia_inspect_window_os`) for ReAct reasoning.
//! - Matches by exact `AutomationId` first, then exact `Name`, then substring `Name`.
//! - Supports `InvokePattern`, `SelectionItemPattern`, `TogglePattern`, `ExpandCollapsePattern`,
//!   `ValuePattern`, `RangeValuePattern`, and optional `BoundingRectangle` coordinate fallback
//!   in `Takeover` mode.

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

/// Inspects interactive UI elements inside a target window (returns ControlType, Name,
/// AutomationId, center coordinates, and supported patterns).
#[cfg(target_os = "windows")]
pub fn uia_inspect_window_os(window_title: &str, max_elements: usize) -> Result<String, String> {
    let cap = max_elements.clamp(5, 80).to_string();
    let script = r#"
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$winNeedle = $env:ORION_UIA_WIN.ToLower()
$maxEls = [int]$env:ORION_UIA_MAX
$root = [System.Windows.Automation.AutomationElement]::RootElement
$wins = $root.FindAll([System.Windows.Automation.TreeScope]::Children, [System.Windows.Automation.Condition]::TrueCondition)
$target = $null
foreach ($w in $wins) {
  $t = $w.Current.Name
  if ($t -and $t.ToLower().Contains($winNeedle)) { $target = $w; break }
}
if (-not $target) { throw "Jendela '$($env:ORION_UIA_WIN)' tidak ditemukan via UI Automation." }
$els = $target.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
$lines = New-Object System.Collections.Generic.List[string]
foreach ($el in $els) {
  if ($lines.Count -ge $maxEls) { break }
  $c = $el.Current
  $ct = $c.ControlType.ProgrammaticName -replace '^ControlType\.', ''
  $name = $c.Name
  $aid = $c.AutomationId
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
  $cx = [int]($r.Left + $r.Width / 2)
  $cy = [int]($r.Top + $r.Height / 2)
  $shortName = if ($name.Length -gt 52) { $name.Substring(0, 52) + '...' } else { $name }
  $patStr = $pats -join ','
  $lines.Add("[$ct] `"$shortName`" id=`"$aid`" ($cx,$cy) [$patStr]")
}
if ($lines.Count -eq 0) {
  Write-Output "Tidak ada elemen UI interaktif terdeteksi di '$($target.Current.Name)'."
} else {
  Write-Output ("Jendela: " + $target.Current.Name + "`n" + ($lines -join "`n"))
}
"#;
    run_ps_with_timeout(
        script,
        &[("ORION_UIA_WIN", window_title.trim()), ("ORION_UIA_MAX", &cap)],
        12,
    )
}

#[cfg(not(target_os = "windows"))]
pub fn uia_inspect_window_os(_window_title: &str, _max_elements: usize) -> Result<String, String> {
    Err("Windows UI Automation hanya tersedia pada Windows.".to_string())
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
