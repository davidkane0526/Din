# 更新日志

## [v0.6.1] - 2026-12-18 — 修复材质不透光与截图浮层纯色

### 🐛 修复
- **面板真正透出 DKMaterial 材质**：设置中心、截图历史、OCR 翻译、录屏完成面板按 DKMaterial 宿主约定在挂载伴生毛玻璃 / 光学玻璃前切换为 `WS_EX_LAYERED` 透明叠加层，不再整块不透明地盖住材质；材质降级到 Mica / Accent 时自动切回普通窗口。
- **输入框与录屏预览不再被材质透穿**：系统 `EDIT` 控件与录屏预览黑边改为写入不透明 Alpha。
- **截图界面浮层接入材质**：截图工具栏、样式条、下拉菜单、放大镜、快捷键提示卡、尺寸胶囊、尺寸编辑条与取色器改为对下方截图做模糊 + 饱和 + 着色的软件亚克力，跟随「外观与材质」中的模式、模糊半径与背景不透明度；纯色模式保持原样。
- **材质设置对所有窗口生效**：材质配置改为进程级共享，后台线程创建的窗口也能读到用户设置。
- 调低半透明面板各层不透明度，避免卡片叠画布后几乎不透光。
- 修复 `scripts/publish_cnb_release.ps1` 文件头重复 UTF-8 BOM 导致发版流水线 CNB 发布步骤解析失败。

### 📦 下载与校验
- GitHub Releases：`https://github.com/davidkane0526/Din/releases/tag/v0.6.1`
- 产物清单：
  - `Din-Setup-v0.6.1-x64.exe` / `Din-Setup-v0.6.1-x64.exe.sha256`（Windows x64 安装版及校验文件）
  - `din.exe` / `din.exe.sha256`（Windows x64 单文件便携版及校验文件）

## [v0.6.0] - 2026-12-18 — DKMaterial 原生毛玻璃材质、新点阵图标与安装版发布

### ✨ 新特性与升级
- **静态集成 [DKMaterial](https://github.com/davidkane0526/DKMaterial) 原生背景材质引擎**：
  - 将 `DKMaterial` 作为子模块静态编入单文件 `din.exe`，保持便携分发与内置热更新能力。
  - 覆盖全部独立面板（设置中心、截图历史、OCR 翻译、录屏完成）与全部悬浮工具栏/气泡（屏幕画笔工具坞、长截图工具栏、录屏工具栏、桌面通知 Toast / 胶囊 Pill、`FloatingTooltip` 及弹出菜单）。
  - 在「设置 → 系统 → 外观与材质 (DKMaterial)」开放材质模式（桌面亚克力 / Mica / Mica Alt / 持久亚克力 / 光学液态玻璃 / Aero / 透明混合 / 纯色）、深浅色主题（浅色 / 深色 / 跟随系统）、模糊半径与背景不透明度设置，支持实时生效与引擎状态回读。
- **全新 Din 点阵大头针图标**：基于新版 SVG（`assets/icon.svg`）重新栅格化生成 `assets/icon.png`（256×256）及 7 档分辨率（16–256）`assets/icon.ico`。
- **新增 Windows 安装版（Inno Setup）**：
  - 新增 `installer/din.iss` 与 `scripts/build_installer.ps1`，在 CI 与发版流水线中同步构建 `Din-Setup-v0.6.0-x64.exe` 安装包。
  - 支持免管理员用户态安装（兼容内置热更新原子替换）、安装前自动关闭驻留进程、开始菜单/桌面快捷方式、可选开机自启及完整卸载清理。

### 📦 下载与校验
- GitHub Releases：`https://github.com/davidkane0526/Din/releases/tag/v0.6.0`
- 产物清单：
  - `Din-Setup-v0.6.0-x64.exe` / `Din-Setup-v0.6.0-x64.exe.sha256`（Windows x64 安装版及校验文件）
  - `din.exe` / `din.exe.sha256`（Windows x64 单文件便携版及校验文件）

## [v0.5.0] - 2026-12-17 — Din 品牌升级与 Epic Pen 风格桌面悬浮画笔

### ✨ 新特性与升级
- **Din 独立品牌升级**：完成全面品牌重塑，启用暗曜石玻璃 `D` 应用图标、托盘矢量图标，并重写 `README.md` 与「设置 → 关于」介绍页。
- **Epic Pen 风格桌面常驻悬浮画笔**：
  - 常驻可拖拽 `48×48` 暗色玻璃桌面悬浮图标（支持在「设置 → 系统」或系统托盘开关），收起态按需释放画布零负担。
  - **双方向展开布局**：支持**竖向工具坞**与**横向单排工具栏**一键互切，布局偏好自动持久化至 `config.toml` 并可在「设置 → 系统 → 悬浮画笔展开方向」中配置。
- **完整屏幕画笔能力**：
  - 支持画笔（`1`）、荧光笔（`2`）、激光渐隐笔（`3`）、**可切换多图形按钮**（`4`，默认直线，点击或按 `4` 循环切换 **直线 / 箭头 / 圆形 / 椭圆 / 矩形**，右键直选）、中文 IME 文字（`5`）、橡皮擦（`6`）。
  - 支持 3 档线宽、6 色快选、显隐标注（`H`）、多步撤销/重做（`Ctrl+Z` / `Ctrl+Y`）、清空（`C`）、**鼠标穿透**（`Tab` / `Shift+F1`）、**白板/黑板**（`B`）与**聚光灯**（`S`，滚轮调半径）。

### 📦 下载与校验
- GitHub Releases：`https://github.com/davidkane0526/Din/releases/tag/v0.5.0`
- 产物清单：`din.exe`（Windows x64 单文件便携版）与 `din.exe.sha256`（SHA-256 校验文件）

## [v0.4.1] - 2026-12-15 — 快捷键录制、长截图流畅度与图标细节修复

### 🚀 优化与性能
- **图像编辑器拖拽流畅度大幅提升**：引入持久化 GDI 双缓冲位图、`CanvasOnly` 增量重绘与视口滚动像素复用，消除长截图平移、条带裁切与框选裁剪拖动时的掉帧卡顿。
- **长截图悬浮工具栏拖动防卡顿**：拖动长截图悬浮工具栏期间自动暂停 80ms 同步 GDI 抓屏定时器，避免抓屏阻塞拖拽消息循环。

### 🐛 问题修复
- **支持录制 `PrintScreen` 快捷键**：修复 Windows 下 `PrintScreen`（`VK_SNAPSHOT`）仅触发 `WM_KEYUP` / `WM_SYSKEYUP` 导致设置页无法录制该按键的问题。
- **统一图像编辑器标题栏图标**：将图像编辑器左上角图标替换为真实的 Din 应用图标，与调色板及任务栏保持一致。

### 📦 下载与校验
- CNB 国内高速源：`https://cnb.cool/din.cnb/Din/-/releases/tag/v0.4.1`
- GitHub Releases：`https://github.com/davidkane0526/Din/releases/tag/v0.4.1`
- 产物清单：`din.exe`（Windows x64 单文件便携版）与 `din.exe.sha256`（SHA-256 校验文件）
