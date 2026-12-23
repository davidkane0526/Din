param([string]$Exe, [string]$Name, [string]$Kind, [int]$Cmd, [string]$Class, [int]$Runs = 15)
$ErrorActionPreference = 'Stop'
if (-not ('Probe' -as [type])) { Add-Type -Path "$PSScriptRoot/probe.cs" -ReferencedAssemblies System.Collections, System.Runtime.InteropServices, System.Threading, System.Threading.Thread, System.Runtime, System.Diagnostics.Process, System.Runtime.Extensions }
Add-Type -AssemblyName System.Drawing
[Probe]::Init()
function Save($px, $file) {
  $b = New-Object Drawing.Bitmap 1024, 768, ([Drawing.Imaging.PixelFormat]::Format32bppRgb)
  $l = $b.LockBits((New-Object Drawing.Rectangle 0, 0, 1024, 768), 'WriteOnly', $b.PixelFormat)
  [Runtime.InteropServices.Marshal]::Copy($px, 0, $l.Scan0, $px.Length); $b.UnlockBits($l); $b.Save($file); $b.Dispose()
}
Get-Process din, old -ErrorAction SilentlyContinue | Stop-Process -Force
$cfg = Join-Path $env:APPDATA 'Din'; Remove-Item $cfg -Recurse -Force -ErrorAction SilentlyContinue; New-Item -ItemType Directory $cfg | Out-Null
"material_kind = `"$Kind`"`ndark_material_kind = `"$Kind`"`nshow_floating_dock = false`nauto_check_update = false" | Set-Content "$cfg/config.toml"
$p = Start-Process $Exe -PassThru; Start-Sleep 8
$ctl = [Probe]::FindWindowW('Din.ControllerWindow', [NullString]::Value)
[void][Probe]::SetCursorPos(1000, 700)
$bad = 0; $sum = 0; $first = @(); $lines = @()
for ($i = 0; $i -lt $Runs; $i++) {
  $before = [Probe]::Grab()
  $film = [Probe]::Film($ctl, $Cmd, 1200)
  $w = [Probe]::FindWindowW($Class, [NullString]::Value)
  $r = New-Object RC; [void][Probe]::GetWindowRect($w, [ref]$r)
  $last = $film[$film.Count - 1].Px; $mid = @(); $shown = $null
  for ($k = 0; $k -lt $film.Count; $k++) {
    $f = $film[$k]
    if ([Probe]::Diff($f.Px, $before, $r) -le 5) { continue }
    if ($null -eq $shown) { $shown = $f.Ms }
    $d = [Probe]::Diff($f.Px, $last, $r)
    if ($d -gt 20) { $mid += "$($f.Ms):$d"; if ($i -in 0, 1, 7) { Save $f.Px "shots/open_${Name}_run${i}_$('{0:d4}' -f [int]$f.Ms)ms_mid.png" } }
  }
  if ($i -in 0, 7) { Save $last "shots/open_${Name}_run${i}_final.png" }
  if ($mid.Count) { $bad++ }; $sum += $mid.Count; $first += $shown
  $fg = [Probe]::GetForegroundWindow() -eq $w
  $lines += "  run $i shown=${shown}ms frames=$($film.Count) unfinished=[$($mid -join ' ')] foreground=$fg"
  [void][Probe]::PostMessageW($w, 0x10, [IntPtr]::Zero, [IntPtr]::Zero); Start-Sleep -Milliseconds 700
}
$mem = [math]::Round((Get-Process -Id $p.Id).PrivateMemorySize64 / 1MB, 1)
"== $Name kind=$Kind cmd=$Cmd : openings with an unfinished frame $bad/$Runs, unfinished frames $sum, shown avg $([int](($first | Measure-Object -Average).Average))ms, private ${mem}MB, exited=$($p.HasExited)" | Add-Content shots/open.txt
$lines | Add-Content shots/open.txt
[void][Probe]::PostMessageW($ctl, 0x111, [IntPtr]1002, [IntPtr]::Zero); if (-not $p.WaitForExit(8000)) { Stop-Process -Id $p.Id -Force }
"  exit $($p.ExitCode)" | Add-Content shots/open.txt
