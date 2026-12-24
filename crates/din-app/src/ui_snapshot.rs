//! 界面快照：仅供 CI 做视觉核对。
//!
//! 只在开启 `ui-snapshots` 功能时编译，正式版不含这些代码。
//!
//! 设置环境变量 `DIN_UI_SNAPSHOT_DIR` 启动 Din 后：
//! - 每个窗口每次上屏时，把最终画面（含文字）按"当前场景名 + 窗口类名"另存为 PNG；
//!   半透明窗口会先叠到一张固定的彩色"桌面"背景上，便于看出透明度与层次；
//! - 主控窗口按固定节奏依次打开设置各页、托盘菜单、屏幕画笔、截图等界面（见 `main.rs` 里的脚本）。
//!
//! 未设置该环境变量时所有入口都是空操作。

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::GetClassNameW;

static DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
static SCENE: Mutex<String> = Mutex::new(String::new());
/// 核对过宽度的文字段数，用来确认检查真的跑过。
static CHECKED: AtomicUsize = AtomicUsize::new(0);

fn dir() -> Option<&'static PathBuf> {
    DIR.get_or_init(|| {
        let raw = std::env::var_os("DIN_UI_SNAPSHOT_DIR")?;
        let path = PathBuf::from(raw);
        let _ = std::fs::create_dir_all(&path);
        Some(path)
    })
    .as_ref()
}

/// 是否处于快照模式。
pub fn enabled() -> bool {
    dir().is_some()
}

/// 切换当前场景；之后上屏的画面都归到这个场景名下。空字符串表示暂停保存。
pub fn set_scene(name: &str) {
    if let Ok(mut s) = SCENE.lock() {
        *s = name.to_string();
    }
}

fn class_label(hwnd: HWND) -> String {
    let mut buf = [0u16; 128];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) };
    let name = String::from_utf16_lossy(&buf[..n.max(0) as usize]);
    let cleaned: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    if cleaned.is_empty() {
        "window".into()
    } else {
        cleaned
    }
}

/// "桌面"背景：对角渐变 + 几个浅色圆斑，模拟壁纸，用来观察半透明效果。
fn backdrop(x: usize, y: usize, w: usize, h: usize) -> [f32; 3] {
    let t =
        ((x as f32 / w.max(1) as f32) * 0.6 + (y as f32 / h.max(1) as f32) * 0.4).clamp(0.0, 1.0);
    let a = [0x3A as f32, 0x6E as f32, 0xE8 as f32];
    let b = [0xF0 as f32, 0x8C as f32, 0xB4 as f32];
    let mut c = [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ];
    let spots = [
        (0.25f32, 0.3f32, 0.18f32),
        (0.7, 0.65, 0.22),
        (0.85, 0.2, 0.1),
    ];
    for (sx, sy, sr) in spots {
        let dx = x as f32 / w.max(1) as f32 - sx;
        let dy = y as f32 / h.max(1) as f32 - sy;
        let d = (dx * dx + dy * dy).sqrt();
        if d < sr {
            let k = (1.0 - d / sr) * 0.45;
            for ch in &mut c {
                *ch += (255.0 - *ch) * k;
            }
        }
    }
    c
}

/// 保存一帧。`bgra` 为自顶向下 BGRA；`premultiplied` 为 true 时按预乘 Alpha 叠到背景上，
/// 否则视为不透明画面直接保存。
pub fn dump(hwnd: HWND, width: i32, height: i32, bgra: &[u8], premultiplied: bool) {
    let Some(dir) = dir() else {
        return;
    };
    let scene = match SCENE.lock() {
        Ok(s) if !s.is_empty() => s.clone(),
        _ => return,
    };
    if hwnd.0.is_null() || width <= 0 || height <= 0 {
        return;
    }
    let (w, h) = (width as usize, height as usize);
    if bgra.len() < w * h * 4 {
        return;
    }
    let mut rgb = vec![0u8; w * h * 3];
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) * 4;
            let (b, g, r, a) = (bgra[i], bgra[i + 1], bgra[i + 2], bgra[i + 3]);
            let o = (y * w + x) * 3;
            if premultiplied {
                let bg = backdrop(x, y, w, h);
                let inv = 1.0 - a as f32 / 255.0;
                rgb[o] = (r as f32 + bg[0] * inv).round().min(255.0) as u8;
                rgb[o + 1] = (g as f32 + bg[1] * inv).round().min(255.0) as u8;
                rgb[o + 2] = (b as f32 + bg[2] * inv).round().min(255.0) as u8;
            } else {
                rgb[o] = r;
                rgb[o + 1] = g;
                rgb[o + 2] = b;
            }
        }
    }
    let path = dir.join(format!("{scene}__{}.png", class_label(hwnd)));
    let Ok(file) = std::fs::File::create(&path) else {
        return;
    };
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w as u32, h as u32);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    if let Ok(mut writer) = enc.write_header() {
        let _ = writer.write_image_data(&rgb);
    }
}

/// 检查一段文字放不放得下：比绘制区域宽的记进 `text-overflow.txt`，截断和溢出不用只靠肉眼找。
pub fn check_text_fit(text: &str, width: i32, needed: f32) {
    CHECKED.fetch_add(1, Ordering::Relaxed);
    if needed <= width as f32 + 0.5 {
        return;
    }
    let Some(dir) = dir() else {
        return;
    };
    let scene = match SCENE.lock() {
        Ok(s) if !s.is_empty() => s.clone(),
        _ => return,
    };
    let line = format!("{scene}\t{needed:.0} > {width}\t{text}\n");
    let path = dir.join("text-overflow.txt");
    let known = std::fs::read_to_string(&path).unwrap_or_default();
    if !known.contains(&line) {
        let _ = std::fs::write(&path, known + &line);
    }
}

/// 脚本走完时记下核对过多少段文字；没有这个文件说明中途超时或退出了。
pub fn write_summary() {
    if let Some(dir) = dir() {
        let _ = std::fs::write(
            dir.join("text-checked.txt"),
            CHECKED.load(Ordering::Relaxed).to_string(),
        );
    }
}

/// 抓一张真实屏幕（含分层窗口），用来核对窗口是不是真的出现在屏幕上、在不在最前面。
pub fn dump_screen(name: &str) {
    use windows::Win32::Graphics::Gdi::{
        BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC,
        SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CAPTUREBLT, DIB_RGB_COLORS, SRCCOPY,
    };
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};
    let Some(dir) = dir() else {
        return;
    };
    unsafe {
        let w = GetSystemMetrics(SM_CXSCREEN);
        let h = GetSystemMetrics(SM_CYSCREEN);
        if w <= 0 || h <= 0 {
            return;
        }
        let screen = GetDC(None);
        let mem = CreateCompatibleDC(screen);
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let Ok(bmp) = CreateDIBSection(mem, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else {
            let _ = DeleteDC(mem);
            ReleaseDC(None, screen);
            return;
        };
        let old = SelectObject(mem, bmp);
        let _ = BitBlt(mem, 0, 0, w, h, screen, 0, 0, SRCCOPY | CAPTUREBLT);
        let len = (w * h * 4) as usize;
        let data = std::slice::from_raw_parts(bits as *const u8, len);
        let mut rgb = vec![0u8; (w * h * 3) as usize];
        for i in 0..(w * h) as usize {
            rgb[i * 3] = data[i * 4 + 2];
            rgb[i * 3 + 1] = data[i * 4 + 1];
            rgb[i * 3 + 2] = data[i * 4];
        }
        SelectObject(mem, old);
        let _ = DeleteObject(bmp);
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        let path = dir.join(format!("{name}__screen.png"));
        if let Ok(file) = std::fs::File::create(&path) {
            let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w as u32, h as u32);
            enc.set_color(png::ColorType::Rgb);
            enc.set_depth(png::BitDepth::Eight);
            if let Ok(mut writer) = enc.write_header() {
                let _ = writer.write_image_data(&rgb);
            }
        }
    }
}

/// 认物体和描边每一步的结果，记进 `smart.txt` 供 CI 检查。
pub fn record_smart(line: &str) {
    let Some(dir) = dir() else {
        return;
    };
    let path = dir.join("smart.txt");
    let known = std::fs::read_to_string(&path).unwrap_or_default();
    let _ = std::fs::write(&path, format!("{known}{line}\n"));
}

/// 量屏幕上一块区域里文字与底色的对比度（WCAG 算法），记进 `contrast.txt` 供 CI 检查。
///
/// 底色取出现最多的颜色；文字取与它对比最强的千分之二像素里最弱的一个，不受个别杂点影响。
pub fn record_contrast(name: &str, rect: din_core::PhysicalRect) {
    let Some(dir) = dir() else {
        return;
    };
    let Ok(frame) = din_capture::gdi::capture_gdi(rect) else {
        return;
    };
    let pixels = frame.bgra.as_chunks::<4>().0;
    let mut counts = std::collections::HashMap::new();
    for p in pixels {
        *counts.entry([p[2], p[1], p[0]]).or_insert(0usize) += 1;
    }
    let Some((&ground, _)) = counts.iter().max_by_key(|(_, n)| **n) else {
        return;
    };
    let luminance = |c: [u8; 3]| {
        let [r, g, b] = c.map(|v| {
            let v = f64::from(v) / 255.0;
            if v <= 0.040_45 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        });
        0.2126 * r + 0.7152 * g + 0.0722 * b
    };
    let base = luminance(ground);
    let mut ratios: Vec<(f64, usize)> = counts
        .iter()
        .map(|(c, n)| {
            let l = luminance(*c);
            ((base.max(l) + 0.05) / (base.min(l) + 0.05), *n)
        })
        .collect();
    ratios.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut left = pixels.len() / 500;
    let ratio = ratios
        .iter()
        .find(|(_, n)| {
            let done = left < *n;
            left = left.saturating_sub(*n);
            done
        })
        .map_or(1.0, |r| r.0);
    let path = dir.join("contrast.txt");
    let known = std::fs::read_to_string(&path).unwrap_or_default();
    let _ = std::fs::write(&path, format!("{known}{name}\t{ratio:.2}\n"));
}
