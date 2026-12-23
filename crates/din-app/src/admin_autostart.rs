//! 管理员开机自启动：最高权限计划任务的创建、删除与状态查询。
//!
//! 普通开机自启（HKCU `Run` 注册表项）拉起的进程只能是普通权限；
//! 若再靠「启动时以管理员身份运行」提权，每次开机都要弹一次 UAC。
//! 这里改用 Windows 计划任务：用户启用时一次性提权创建
//! `RunLevel=HighestAvailable` 的登录触发任务，之后每次登录由任务
//! 直接以管理员身份拉起 Din，不再弹窗。
//!
//! 创建/删除最高权限任务本身需要管理员权限，因此设置页切换开关时
//! 若当前进程未提权，会以 [`INSTALL_ARG`] / [`REMOVE_ARG`] 辅助模式
//! 提权运行自身一次（见 [`run_helper_if_requested`]），主进程等待其
//! 退出码并核对任务状态后再落盘配置；UAC 取消则保持原开关不变。

use din_core::tr;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};

/// 计划任务名（任务计划程序库根目录下）。
pub const TASK_NAME: &str = "DinAdminAutostart";
/// 提权辅助模式参数：创建管理员开机自启动任务后退出。
pub const INSTALL_ARG: &str = "--din-install-admin-autostart";
/// 提权辅助模式参数：删除管理员开机自启动任务后退出。
pub const REMOVE_ARG: &str = "--din-remove-admin-autostart";

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// 若当前进程是提权辅助模式，执行对应操作并返回退出码；
/// 普通启动返回 `None`，调用方继续正常流程。
pub fn run_helper_if_requested() -> Option<i32> {
    let mut args = std::env::args().skip(1);
    if args.any(|arg| arg == INSTALL_ARG) {
        return Some(match install_task() {
            Ok(()) => 0,
            Err(err) => {
                tracing::error!("failed to install admin autostart task: {err}");
                1
            }
        });
    }
    if std::env::args().skip(1).any(|arg| arg == REMOVE_ARG) {
        return Some(match remove_task() {
            Ok(()) => 0,
            Err(err) => {
                tracing::error!("failed to remove admin autostart task: {err}");
                1
            }
        });
    }
    None
}

/// 计划任务当前是否存在。
pub fn task_exists() -> bool {
    schtasks(&["/query", "/tn", TASK_NAME])
        .map(|status| status.success())
        .unwrap_or(false)
}

/// 创建（或覆盖更新）管理员开机自启动任务。需要管理员权限。
///
/// 每次调用都按当前 exe 路径重写任务，因此 Din 移动位置后只要以
/// 管理员身份运行过一次，任务指向就会自动修正。
pub fn install_task() -> std::io::Result<()> {
    let exe = std::env::current_exe()?;
    let user = current_user_id();
    let xml = task_xml(&exe, &user);
    let xml_path =
        std::env::temp_dir().join(format!("din-admin-autostart-{}.xml", std::process::id()));
    std::fs::write(&xml_path, encode_utf16le_bom(&xml))?;
    let result = schtasks(&[
        "/create",
        "/tn",
        TASK_NAME,
        "/xml",
        &xml_path.to_string_lossy(),
        "/f",
    ]);
    let _ = std::fs::remove_file(&xml_path);
    match result {
        Ok(status) if status.success() => Ok(()),
        Ok(status) => Err(std::io::Error::other(format!(
            "schtasks /create failed with status {status}"
        ))),
        Err(err) => Err(err),
    }
}

/// 删除管理员开机自启动任务。任务不存在时视为成功（幂等）。
pub fn remove_task() -> std::io::Result<()> {
    match schtasks(&["/delete", "/tn", TASK_NAME, "/f"]) {
        Ok(status) if status.success() => Ok(()),
        Ok(status) => {
            if task_exists() {
                Err(std::io::Error::other(format!(
                    "schtasks /delete failed with status {status}"
                )))
            } else {
                Ok(())
            }
        }
        Err(err) => Err(err),
    }
}

fn schtasks(args: &[&str]) -> std::io::Result<std::process::ExitStatus> {
    Command::new("schtasks.exe")
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
}

/// 计划任务主体用户：优先 `DOMAIN\user`，拿不到域名时退回裸用户名。
fn current_user_id() -> String {
    let user = std::env::var("USERNAME").unwrap_or_default();
    match std::env::var("USERDOMAIN") {
        Ok(domain) if !domain.is_empty() && !user.is_empty() => format!("{domain}\\{user}"),
        _ => user,
    }
}

/// 生成计划任务 XML：登录触发（延迟 5 秒等桌面就绪）、最高权限、
/// 仅交互式登录会话、电池供电也启动、不设执行时限、多实例忽略新实例。
fn task_xml(exe: &Path, user_id: &str) -> String {
    let command = xml_escape(&exe.to_string_lossy());
    let working_dir = exe
        .parent()
        .map(|parent| xml_escape(&parent.to_string_lossy()))
        .unwrap_or_default();
    let user = xml_escape(user_id);
    let description = tr!(
        "Din 管理员开机自启动（由 Din 设置中心创建，关闭开关即可删除）",
        "Starts Din as administrator at sign-in (created in Din settings; turn the switch off to remove it)"
    );
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>{description}</Description>
  </RegistrationInfo>
  <Triggers>
    <LogonTrigger>
      <Enabled>true</Enabled>
      <Delay>PT5S</Delay>
      <UserId>{user}</UserId>
    </LogonTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <UserId>{user}</UserId>
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>HighestAvailable</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowHardTerminate>true</AllowHardTerminate>
    <StartWhenAvailable>true</StartWhenAvailable>
    <RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable>
    <IdleSettings>
      <StopOnIdleEnd>false</StopOnIdleEnd>
      <RestartOnIdle>false</RestartOnIdle>
    </IdleSettings>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <Enabled>true</Enabled>
    <Hidden>false</Hidden>
    <RunOnlyIfIdle>false</RunOnlyIfIdle>
    <WakeToRun>false</WakeToRun>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>7</Priority>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>{command}</Command>
      <WorkingDirectory>{working_dir}</WorkingDirectory>
    </Exec>
  </Actions>
</Task>
"#
    )
}

fn xml_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// `schtasks /xml` 对编码挑剔，按其导出格式写 UTF-16LE + BOM。
fn encode_utf16le_bom(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(2 + text.len() * 2);
    out.extend_from_slice(&[0xFF, 0xFE]);
    for unit in text.encode_utf16() {
        out.extend_from_slice(&unit.to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn task_xml_is_highest_privilege_logon_task() {
        let xml = task_xml(
            &PathBuf::from(r"C:\Users\Demo & Co\Din\din.exe"),
            r"DESKTOP-1\Demo",
        );
        assert!(xml.contains("<RunLevel>HighestAvailable</RunLevel>"));
        assert!(xml.contains("<LogonTrigger>"));
        assert!(xml.contains(r"<UserId>DESKTOP-1\Demo</UserId>"));
        // 路径里的 & 必须转义，否则 schtasks 解析 XML 失败。
        assert!(xml.contains(r"C:\Users\Demo &amp; Co\Din\din.exe"));
        assert!(xml.contains(r"<WorkingDirectory>C:\Users\Demo &amp; Co\Din</WorkingDirectory>"));
        assert!(xml.contains("<ExecutionTimeLimit>PT0S</ExecutionTimeLimit>"));
        assert!(xml.contains("<DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>"));
    }

    #[test]
    fn utf16le_bom_encoding() {
        let bytes = encode_utf16le_bom("A任");
        assert_eq!(&bytes[..2], &[0xFF, 0xFE]);
        assert_eq!(&bytes[2..4], &[b'A', 0]);
        assert_eq!(bytes.len(), 2 + 2 * 2);
    }
}
