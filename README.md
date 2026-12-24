<div align="center">

<img src="assets/icon.png" alt="Din Logo" width="104" />

# Din

**把屏幕上的灵感钉在眼前 — 面向 Windows 的原生单文件截图、置顶贴图、矢量标注、OCR 与录屏工具**

![Platform](https://img.shields.io/badge/Windows-10%20%2F%2011%20x64-0F172A?style=flat-square&logo=windows&logoColor=06B6D4)
![Language](https://img.shields.io/badge/Rust-Native%20Win32%20%2F%20DXGI-0F172A?style=flat-square&logo=rust&logoColor=06B6D4)
[![Portable](https://img.shields.io/badge/Portable-Single%20File%20EXE-06B6D4?style=flat-square&logoColor=FFFFFF)](https://github.com/davidkane0526/Din/releases)
[![License: MIT](https://img.shields.io/badge/License-MIT-0F172A?style=flat-square)](https://opensource.org/licenses/MIT)

</div>

---

## 核心能力一览

Din 基于纯 Rust 与 Windows 原生图形/系统接口构建，不捆绑 Electron、Qt 或 FFmpeg 运行时，双击单个 `din.exe` 即可常驻托盘并实现毫秒级唤醒。

| 模块 | 能力说明 |
| :--- | :--- |
| **智能截图与像素测距** | 支持多屏混合 DPI 1:1 对齐、`DXGI` + HDR ACES 色调映射与 `GDI` 无缝回退；内置 DWM + UIA 最小元素智能吸附（滚轮切换层级）、`M` 键屏幕像素标尺与 `11×11` 放大镜取色（自动记录最近 10 个色值）。 |
| **桌面置顶贴图（Pin）** | 一键将截图选区、长图结果或剪贴板中的图片 / 纯文本 / HEX 色值钉在屏幕最顶层；支持滚轮缩放、`Ctrl+滚轮` 调透明度、旋转镜像、鼠标穿透、误关恢复、重启后恢复与二次标注。 |
| **矢量标注与调色板** | 提供矩形 / 圆角矩形 / 椭圆（支持画布内实时圆角拖拽）、7 种箭头与折线、跟随输入法文本、平铺斜向水印、画笔、5 种序号、马赛克/高斯模糊与橡皮擦，支持多步撤销重做与自定义 SV 调色板。 |
| **屏幕画笔（Epic Pen 风格）** | 桌面常驻可拖拽 `48×48` 悬浮图标，点击或按 `Shift+F1` 展开（支持**竖向工具坞 / 横向工具栏**一键切换）：支持画笔、荧光笔、激光渐隐笔、可切换图形（**直线默认 / 箭头 / 圆形 / 椭圆 / 矩形**）、中文 IME 文字、3 档粗细与 6 色切换、橡皮擦、显隐墨迹（`H`）、撤销重做、**鼠标穿透（`Tab` / `Shift+F1`）**、**白板/黑板（`B`）**与**聚光灯（`S`）**。 |
| **多引擎 OCR 与按需翻译** | 统一 `OcrEngine` 抽象，支持 **本地 MMMojo OCR**、**Windows 系统原生 OCR**、**PP-OCR** 及 **AI 多模态（OpenAI / Ollama / Anthropic）**；识别失败可自动回退，对比窗默认仅展示原文并支持按需翻译。 |
| **横纵双向长截图** | 支持 **纵向（向下）** 与 **横向（向右）** 滚动拼接，自动剔除固定页眉页脚与滚动条，结合零偏移校验、4px 接缝羽化与实时缩略图，一键复制、保存或贴图。 |
| **原生交互界面（DKMaterial）** | 内置 `DKMaterial` 原生亚克力 / Mica / 液态玻璃背景材质与浅色、深色、跟随系统主题切换，全界面窗口与悬浮工具栏统一预乘透明合成并实时响应设置。 |
| **中英文界面** | 在「设置中心 → 系统 → 语言 / Language」切换中文、English 或跟随系统，已打开的窗口当场生效，不用重启；与 OCR 翻译的目标语言互不影响。 |
| **原生 MP4 & GIF 区域录屏** | 独立后台线程抓帧与编码：支持 Windows 原生 Media Foundation `H.264 + AAC` MP4（可选系统声音 / 麦克风 / 双轨混音）与零依赖 GIF89a，可选实时键鼠提示 HUD。 |

---

## 快速上手

### 获取与运行

1. 前往 [GitHub Releases](https://github.com/davidkane0526/Din/releases)（或 [Actions 构建产物](https://github.com/davidkane0526/Din/actions)）按需选择下载：
   - **安装版**：`Din-Setup-v0.6.36-x64.exe`（支持免管理员安装、桌面快捷方式、可选开机自启与标准卸载）；
   - **便携版**：`din.exe`（单文件绿色运行，无需安装，支持应用内一键热更新）。
   - **测试版**：标为 Pre-release，更早用上新功能，但可能不稳定；也可在「设置 → 关于 → 更新通道」选「测试版」后自动接收。
2. 启动后即可常驻系统托盘，双击图标或按下全局快捷键开始使用。
3. 右键托盘图标可打开 **设置中心**（7 大配置分页：系统、截图与贴图、标注、保存、文字识别、快捷键、关于）、**最近取色** 或 **截图历史**。

### 常用快捷键

#### 全局快捷键（可在设置中心自定义）
| 快捷键 | 动作 |
| :--- | :--- |
| `F1` | 唤起截图（也可双击系统托盘图标） |
| `Shift+F1` | 展开桌面悬浮画笔 / 在绘制与鼠标穿透间快速切换 |
| `F3` | 将剪贴板中的图片 / 文本 / HEX 色值直接贴图 |
| `Shift+F3` | 全局一键隐藏 / 恢复所有桌面贴图 |

#### 截图选区与标注
| 快捷键 | 动作 |
| :--- | :--- |
| `Enter` / `Ctrl+C` / 双击选区 | 复制选区图像到剪贴板（`CF_DIBV5 + PNG` 双格式） |
| `F2` | 将当前选区置顶贴图到桌面 |
| `Ctrl+S` | 另存为 PNG 文件 |
| `T` | 对选区执行 OCR 文字识别（可按需译文对比/覆盖） |
| `L` / `G` | 进入双向滚动长截图 / 进入区域录屏（MP4 / GIF） |
| `R` / `Shift+R` | 恢复上次截图选区 / 立即重复复制上次选区 |
| `M` / `,` / `.` | 开关像素标尺 / 打开截图历史中心 |
| `滚轮` / `Tab`（未框选时） | 切换父子 UI 元素吸附层级 / 切换「元素 / 仅窗口」吸附模式 |
| `Shift` / `C`（取色时） | 切换 `HEX / RGB` 格式 / 复制色值并加入色值历史 |
| `W / A / S / D`、`方向键` | 1px 移动光标；移动选区（`Shift` 调宽高、`Ctrl` 步进 10px） |
| `Ctrl+Z` / `Ctrl+Y` | 撤销 / 重做矢量标注 |
| `Esc` / 右键 | 结束折线、退出当前工具、清除选区或退出截图 |

#### 桌面贴图窗口
| 快捷键 / 操作 | 动作 |
| :--- | :--- |
| 滚轮 / `Ctrl+滚轮` / `0` | 缩放（20%–500%）/ 调节透明度 / 还原 100% 尺寸 |
| `E` / `T` | 进入二次矢量标注（按 `F2` 原位更新贴图）/ OCR 识别 |
| `R` / `Shift+R` / `H` / `V` | 顺/逆时针旋转 90° / 水平翻转 / 垂直翻转 |
| 双击 / `Esc` | 按设置关闭贴图或执行自定义双击动作 |

#### 屏幕画笔模式（展开悬浮面板后）
| 快捷键 / 操作 | 动作 |
| :--- | :--- |
| `1` / `2` / `3` | 切换 画笔 / 荧光笔 / 激光渐隐笔 |
| `4` / 右键图形按钮 | 激活或循环切换图形（**直线 → 箭头 → 圆形 → 椭圆 → 矩形**），右键直选 |
| `5` / `6` | 切换 中文 IME 文字 / 橡皮擦 |
| `Esc` / 光标按钮 | 回到光标（操作桌面），标注和工具栏都保留；正在输入文字时先确认文字 |
| 再按当前工具的数字键 | 同样回到光标，再按一次数字键或点任一工具继续绘制 |
| `Tab` / 右键画布 | 在光标和上一支笔之间来回切换 |
| `B` / `H` / `S` | 循环画板（透明 / 白板 / 黑板）/ 显隐标注 / 聚光灯（滚轮调半径） |
| `Ctrl+Z` / `Ctrl+Y` / `C` | 撤销 / 重做 / 清空 |
| 点 Din 图标 / 收起按钮 | 收起为 `32×32` 悬浮图标，标注保留 |
| 鼠标停在工具栏按钮上 | 稍停片刻弹出名称和快捷键，竖向工具坞时贴在按钮侧边 |

---

## OCR 与翻译配置

在 **设置中心 → 文字识别** 中按需选择识别方案：

1. **本地 OCR（默认）**：启动时自动在后台查找本机微信自带的 OCR 组件与运行库，无需手动填写路径；微信升级后旧路径失效会自动重新查找。也可点击「自动检测本地路径」手动填入。内置 MMMojo 直连通信，闲置 3 分钟后自动断开回收内存。
2. **Windows 原生 OCR**：直接调用 Windows 10/11 系统离线语言包，零配置即可使用。已安装中文识别包时优先用中文（同样能认英文）；小字自动放大后识别，超长截图分段识别，中文字之间不再夹空格。缺少语言包时，在「设置 → 时间和语言 → 语言和区域 → 中文（简体）→ 语言选项」里安装「光学字符识别」。
3. **PP-OCR 离线引擎**：支持指定外部 Worker 与本地模型目录进行离线识别。
4. **AI 多模态 OCR & 翻译**：兼容 `OpenAI (/chat/completions)`、`Ollama (/api/chat)` 与 `Anthropic (/v1/messages)` 三类协议，支持本地无 Key 模型或自定义接口，内置「测试 AI 连接」验证。
5. **自动回退**：首选引擎未配置、不可用、出错或一个字都没认出时，自动改用 Windows 原生 OCR 再识别一次。

---

## 源码构建与模块结构

### 构建环境

- Windows 10 / 11（x64）
- [Rust](https://rustup.rs/)（`x86_64-pc-windows-msvc` 工具链）
- Visual Studio 2022 或 Build Tools（安装「使用 C++ 的桌面开发」）

### 常用命令

```powershell
# 调试运行
cargo run -p din-app

# 单元测试、静态检查与格式化校验
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check

# 编译 Release 单文件（输出 target/release/din.exe）
cargo build --release

# 一键校验并打包便携 ZIP（输出 dist/Din-windows-x64.zip）
powershell -ExecutionPolicy Bypass -File scripts/package.ps1
```

> 若托盘中正在运行 `din.exe`，重新编译或覆盖二进制前请先右键托盘选择 **退出**。

### Workspace 架构

| Crate | 职责 |
| :--- | :--- |
| `din-core` | 物理像素几何、色彩与 HDR ACES 色调映射、帧缓冲及 PNG 编解码，共用数据类型，以及移植时要实现的截屏、快捷键、托盘、文字识别、网络请求与录像编码接口（无 Win32 依赖） |
| `din-ui-core` | 界面核心：9 图层增量渲染画布、截图会话状态机，以及配置和各窗口的状态、布局与绘制。与平台无关，文字在 Windows 用 DirectWrite，其他平台用内置实现 |
| `din-platform` | Windows 系统抽象：PerMonitorV2 DPI、单实例锁、多屏枚举、热键、托盘、剪贴板、注册表设置与内存修剪 |
| `din-capture` | 屏幕采集后端：DXGI Desktop Duplication 与可复用带光标 GDI 抓屏器 |
| `din-ocr` | 多引擎 OCR 抽象（Local MMMojo / Windows 原生 / PP-OCR / AI 三协议）、二维码解析与按需翻译 |
| `din-stitch` | 纵向 / 横向双向滚动长截图拼接算法（动态掩码、零偏移校验、羽化融合） |
| `din-recorder` | 区域录屏编码引擎：Media Foundation MP4 (`H.264 + AAC`)、WASAPI 音频采集与零依赖 GIF89a |
| `din-demo` | 无窗口的示例宿主：在非 Windows 平台走通截图、设置页与录屏，供移植参考和 CI 检查 |
| `din-app` | 主程序：窗口与消息循环、置顶贴图、7 分页设置中心、历史中心与在线更新 |

---

## 数据目录与使用说明

- **配置与日志路径**：配置文件 `config.toml`、截图历史及 Release 运行期异常日志 `error.log` 默认保存在 `%APPDATA%\Din\`（支持在设置中心迁移数据目录及一键导出/导入配置）。
- **单键热键保护**：为防止误拦截日常输入，单键全局热键仅允许 `F1~F12`、`PrintScreen`、`Insert`、`Pause`，其余按键需搭配 `Ctrl` / `Alt` / `Shift` 组合使用。
- **管理员授权（可选）**：Din 默认以普通权限运行。受 Windows UIPI 隔离机制限制，如需在管理员权限窗口中捕获录屏键鼠 HUD 提示，可右键托盘选择「以管理员身份重启 Din」；也可在设置中心开启「启动时以管理员身份运行」（每次启动请求一次 UAC，取消则以普通权限继续），或开启「管理员开机自启动」——启用时一次性授权创建最高权限计划任务，之后每次登录由任务以管理员身份拉起 Din，不再弹 UAC。
- **任务管理器盖不住截图遮罩**：任务管理器开启「始终置顶」时，Windows 会把它的窗口放在比普通置顶窗口更高的系统窗口带（`ZBID_SYSTEM_TOOLS`），截图黑色遮罩按系统设计无法盖住它，Din 以管理员身份运行也不改变窗口带；截图内容本身仍会正常包含任务管理器。若需要遮罩盖住它，请在任务管理器设置中关闭「始终置顶」。

---

## License

本项目基于 [MIT License](https://opensource.org/licenses/MIT) 开源。
