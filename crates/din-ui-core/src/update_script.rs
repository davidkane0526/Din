//! 更新时替换程序文件的 PowerShell 脚本。
//!
//! 旧版退出后由它换上新版并启动，等新版报到（删掉 [`pending_path`] 这个标记文件）才删除旧版；
//! 新版打不开就换回旧版。这里只生成文本，方便在测试里直接运行真实脚本。

use std::path::{Path, PathBuf};

use crate::update::is_newer_version;

/// 换好新版后的启动参数。
pub const AFTER_UPDATE_ARG: &str = "--after-update";
/// 更新没成功、重新打开旧版时的启动参数。
pub const UPDATE_FAILED_ARG: &str = "--update-failed";

/// 比它新的版本（0.7.0 的测试版也算）启动后会报到。更早的版本不会，只能看它有没有退出。
const NOT_YET_REPORTING: &str = "0.7.0-beta.0";
/// 新版报到的时限，要让“换回旧版”在半分钟内完成。
const REPORT_SECONDS: u32 = 20;

/// 新版还没报到时存在的标记文件。
pub fn pending_path(exe: &Path) -> PathBuf {
    exe.with_extension("update-pending")
}

pub struct UpdatePlan<'a> {
    pub exe: &'a Path,
    pub staged: &'a Path,
    pub old: &'a Path,
    /// 新版文件应有的 SHA-256（十六进制）。
    pub sha256: &'a str,
    pub tag: &'a str,
    /// 要等它退出后才能替换文件的旧进程。
    pub parent_pid: u32,
}

impl UpdatePlan<'_> {
    pub fn script(&self) -> String {
        let quote = |p: &Path| p.to_string_lossy().replace('\'', "''");
        let reports = is_newer_version(NOT_YET_REPORTING, self.tag);
        TEMPLATE
            .replace("@EXE@", &quote(self.exe))
            .replace("@STAGED@", &quote(self.staged))
            .replace("@OLD@", &quote(self.old))
            .replace("@PENDING@", &quote(&pending_path(self.exe)))
            .replace("@SHA@", self.sha256)
            .replace("@PID@", &self.parent_pid.to_string())
            .replace("@SECONDS@", &REPORT_SECONDS.to_string())
            .replace("@REPORTS@", if reports { "$true" } else { "$false" })
            .replace("@OK_ARG@", AFTER_UPDATE_ARG)
            .replace("@FAILED_ARG@", UPDATE_FAILED_ARG)
    }
}

/// 校验值直接用 .NET 计算：从 PowerShell 7 里启动的 Din 会带着它的模块路径，
/// 这时 `Get-FileHash` 找不到，更新会全部失败。
const TEMPLATE: &str = r#"$ErrorActionPreference = 'Stop'
$exe = '@EXE@'
$staged = '@STAGED@'
$old = '@OLD@'
$pending = '@PENDING@'
function Start-Din($arg) {
  Start-Process -FilePath $exe -ArgumentList $arg -WorkingDirectory (Split-Path -Parent $exe) -WindowStyle Hidden -PassThru
}
function Get-Din {
  Get-Process -Name ([IO.Path]::GetFileNameWithoutExtension($exe)) -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exe }
}
try {
  $parent = Get-Process -Id @PID@ -ErrorAction SilentlyContinue
  if ($parent -and -not $parent.WaitForExit(30000)) { return }
  $swapped = $false
  $new = $null
  try {
    $hash = [Security.Cryptography.SHA256]::Create().ComputeHash([IO.File]::ReadAllBytes($staged))
    if ([BitConverter]::ToString($hash).Replace('-', '') -ne '@SHA@') { throw 'checksum' }
    Move-Item -LiteralPath $exe -Destination $old -Force
    $swapped = $true
    Move-Item -LiteralPath $staged -Destination $exe -Force
    [IO.File]::WriteAllText($pending, '')
    $new = Start-Din '@OK_ARG@'
    $limit = (Get-Date).AddSeconds(@SECONDS@)
    while (Test-Path -LiteralPath $pending) {
      if ($new.HasExited -and -not (Get-Din)) { throw 'exited' }
      if ((Get-Date) -gt $limit) {
        if (@REPORTS@) { throw 'no report' }
        break
      }
      Start-Sleep -Milliseconds 200
    }
    Remove-Item -LiteralPath $pending, $old -Force -ErrorAction SilentlyContinue
  } catch {
    if ($swapped) {
      if ($new -and -not $new.HasExited) { $new.Kill() }
      Get-Din | Stop-Process -Force -ErrorAction SilentlyContinue
      for ($i = 0; $i -lt 20; $i++) {
        try { Move-Item -LiteralPath $old -Destination $exe -Force; break } catch { Start-Sleep -Milliseconds 250 }
      }
      Remove-Item -LiteralPath $pending -Force -ErrorAction SilentlyContinue
    }
    [void](Start-Din '@FAILED_ARG@')
  }
} finally {
  Remove-Item -LiteralPath $staged, $PSCommandPath -Force -ErrorAction SilentlyContinue
}
"#;

#[cfg(test)]
mod tests {
    use super::*;

    fn script(tag: &str) -> String {
        UpdatePlan {
            exe: Path::new(r"D:\it's Din\din.exe"),
            staged: Path::new(r"D:\it's Din\din.new.exe"),
            old: Path::new(r"D:\it's Din\din.old.exe"),
            sha256: "abc123",
            tag,
            parent_pid: 4321,
        }
        .script()
    }

    #[test]
    fn every_placeholder_is_filled_and_quotes_are_escaped() {
        let text = script("v0.7.1");
        assert!(!text.contains('@'), "{text}");
        assert!(text.contains(r"$exe = 'D:\it''s Din\din.exe'"));
        assert!(text.contains(r"$pending = 'D:\it''s Din\din.update-pending'"));
        assert!(text.contains("-Id 4321 "));
        // 先核对校验值，再动任何文件。
        assert!(text.find("'abc123'").unwrap() < text.find("Move-Item").unwrap());
    }

    #[test]
    fn only_versions_that_report_are_required_to() {
        assert!(script("v0.7.0").contains("if ($true) { throw 'no report' }"));
        assert!(script("v1.0.0-beta.1").contains("if ($true)"));
        assert!(script("v0.7.0-beta.1").contains("if ($true)"));
        // 换回更早的版本时它不会报到，不能因此判为失败。
        assert!(script("v0.6.35").contains("if ($false)"));
    }
}
