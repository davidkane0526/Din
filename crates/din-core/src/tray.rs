//! 托盘菜单的命令编号与显示所需的状态，各平台的菜单共用。

pub const CMD_CAPTURE: usize = 1001;

pub const CMD_EXIT: usize = 1002;

pub const CMD_PIN_CLIPBOARD: usize = 1003;

pub const CMD_RESTORE_PIN: usize = 1004;

pub const CMD_UNTHRU_PINS: usize = 1005;

pub const CMD_HISTORY: usize = 1006;

pub const CMD_SETTINGS: usize = 1007;

pub const CMD_TOGGLE_PINS: usize = 1008;

pub const CMD_UPDATE: usize = 1009;

pub const CMD_IGNORE_UPDATE: usize = 1010;

pub const CMD_DISABLE_UPDATE_NOTIFY: usize = 1011;

pub const CMD_SCREEN_DRAW: usize = 1012;

pub const CMD_RESTART_AS_ADMIN: usize = 1013;

pub const CMD_RECENT_COLOR_BASE: usize = 1100;

pub struct TrayMenuState<'a> {
    pub capture_hotkey: &'a str,
    pub screen_draw_hotkey: Option<&'a str>,
    pub screen_draw_active: bool,
    pub pin_hotkey: Option<&'a str>,
    pub toggle_pins_hotkey: Option<&'a str>,
    pub pins_hidden: bool,
    pub recent_colors: &'a [String],
    pub available_update: Option<&'a str>,
    /// 当前进程是否已以管理员身份运行（决定托盘提权项文案与可用状态）。
    pub is_elevated: bool,
}
