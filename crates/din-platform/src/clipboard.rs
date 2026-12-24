use std::mem::size_of;
use std::ptr::copy_nonoverlapping;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use din_core::{CapturedFrame, LazyPng, PhysicalRect};
use windows::core::w;
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BITMAPINFOHEADER, BITMAPV5HEADER, BI_BITFIELDS, BI_RGB, LCS_GM_IMAGES,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardOwner,
    IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    WM_DESTROYCLIPBOARD, WM_RENDERALLFORMATS, WM_RENDERFORMAT,
};

use crate::error::PlatformError;

const CF_DIB: u32 = 8;
const CF_UNICODETEXT: u32 = 13;
const CF_DIBV5: u32 = 17;
const LCS_SRGB: u32 = 0x7352_4742;

#[derive(Debug, Clone)]
pub enum ClipboardContent {
    Image(CapturedFrame),
    Text(String),
}

/// 写剪贴板时登记的所有者窗口（0 表示还没设置）。
static CLIPBOARD_OWNER: AtomicIsize = AtomicIsize::new(0);

/// 设置剪贴板所有者窗口，剪贴板管理器靠它认出内容来自 Din。
///
/// 用空窗口打开剪贴板时，`EmptyClipboard` 会把所有者清空，别的程序只能显示「来源未知」。
/// 窗口要活到进程退出，并由一直在跑消息循环的线程创建：别的程序清空剪贴板时，
/// 系统会同步给它发 `WM_DESTROYCLIPBOARD`。
pub fn set_clipboard_owner(hwnd: HWND) {
    CLIPBOARD_OWNER.store(hwnd.0 as isize, Ordering::Relaxed);
}

fn clipboard_owner() -> HWND {
    HWND(CLIPBOARD_OWNER.load(Ordering::Relaxed) as *mut _)
}

struct ClipboardGuard;

impl ClipboardGuard {
    fn open() -> Result<Self, PlatformError> {
        unsafe {
            OpenClipboard(clipboard_owner())
                .map_err(|e| PlatformError::Clipboard(format!("OpenClipboard: {e}")))?;
        }
        Ok(Self)
    }
}

impl Drop for ClipboardGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

/// 单次剪贴板事务同时写入 CF_DIBV5（兼容传统软件）与 PNG（保留透明通道）。
pub fn write_image_to_clipboard(frame: &CapturedFrame) -> Result<(), PlatformError> {
    let dibv5 = build_dibv5_bytes(frame);
    let png_bytes = frame.encode_png()?;
    let png_format = unsafe { RegisterClipboardFormatW(w!("PNG")) };

    let _guard = ClipboardGuard::open()?;
    unsafe {
        EmptyClipboard().map_err(|e| PlatformError::Clipboard(format!("EmptyClipboard: {e}")))?;
    }

    set_clipboard_bytes(CF_DIBV5, &dibv5)?;
    if png_format != 0 {
        set_clipboard_bytes(png_format, &png_bytes)?;
    }

    Ok(())
}

/// 剪贴板里登记过、还没交出去的 PNG。
static PROMISED_PNG: Mutex<Option<Arc<LazyPng>>> = Mutex::new(None);

fn promised_png() -> MutexGuard<'static, Option<Arc<LazyPng>>> {
    PROMISED_PNG.lock().unwrap_or_else(|e| e.into_inner())
}

/// 已经排好、可以直接写进剪贴板的位图。
pub struct ClipboardBitmap(Vec<u8>);

impl ClipboardBitmap {
    pub fn new(frame: &CapturedFrame) -> Self {
        Self(build_dibv5_bytes(frame))
    }
}

/// 立即写入位图，PNG 只登记不压缩：有程序来取时系统会给所有者窗口发 `WM_RENDERFORMAT`，
/// 届时由 [`handle_clipboard_message`] 交出。大图因此不用等压缩完就能粘贴。
pub fn write_bitmap_with_lazy_png(
    bitmap: &ClipboardBitmap,
    png: Arc<LazyPng>,
) -> Result<(), PlatformError> {
    let png_format = unsafe { RegisterClipboardFormatW(w!("PNG")) };
    let has_owner = !clipboard_owner().0.is_null();

    let _guard = ClipboardGuard::open()?;
    // 清空时系统会给上一个所有者发 `WM_DESTROYCLIPBOARD`，那也可能是我们自己，
    // 所以要先清空再登记新的 PNG。
    unsafe {
        EmptyClipboard().map_err(|e| PlatformError::Clipboard(format!("EmptyClipboard: {e}")))?;
    }
    set_clipboard_bytes(CF_DIBV5, &bitmap.0)?;
    if png_format == 0 {
        return Ok(());
    }
    if has_owner {
        *promised_png() = Some(png);
        // 传空句柄表示延迟提供；返回值本来就是空的，不能当作失败。
        unsafe {
            let _ = SetClipboardData(png_format, HANDLE::default());
        }
    } else if let Some(bytes) = png.bytes() {
        // 没有窗口能接收取数据的请求，只能现在就写。
        set_clipboard_bytes(png_format, bytes)?;
    }
    Ok(())
}

/// 处理剪贴板发给所有者窗口的消息，返回是否已处理。退出时窗口销毁前也会收到。
pub fn handle_clipboard_message(hwnd: HWND, msg: u32, wparam: WPARAM) -> bool {
    match msg {
        // 有程序来取 PNG。此时剪贴板由对方打开着，不能再打开一次。
        WM_RENDERFORMAT => {
            render_png(wparam.0 as u32);
            true
        }
        // 所有者就要没了，把还没交出的内容补进去，退出后仍能粘贴 PNG。
        WM_RENDERALLFORMATS => {
            if let Ok(_guard) = ClipboardGuard::open() {
                if unsafe { GetClipboardOwner() }.is_ok_and(|owner| owner == hwnd) {
                    render_png(unsafe { RegisterClipboardFormatW(w!("PNG")) });
                }
            }
            true
        }
        WM_DESTROYCLIPBOARD => {
            promised_png().take();
            true
        }
        _ => false,
    }
}

fn render_png(format: u32) {
    if format == 0 || format != unsafe { RegisterClipboardFormatW(w!("PNG")) } {
        return;
    }
    let png = promised_png().clone();
    if let Some(bytes) = png.as_ref().and_then(|p| p.bytes()) {
        // 交出后系统自己留了一份，这边不用再占内存。
        if set_clipboard_bytes(format, bytes).is_ok() {
            promised_png().take();
        }
    }
}

pub fn write_text_to_clipboard(text: &str) -> Result<(), PlatformError> {
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    wide.push(0);
    let bytes = unsafe { std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2) };

    let _guard = ClipboardGuard::open()?;
    unsafe {
        EmptyClipboard().map_err(|e| PlatformError::Clipboard(format!("EmptyClipboard: {e}")))?;
    }
    set_clipboard_bytes(CF_UNICODETEXT, bytes)
}

/// 读取剪贴板内容（优先位图，其次 Unicode 文本），用于一键贴图。
pub fn read_clipboard_content() -> Result<Option<ClipboardContent>, PlatformError> {
    let _guard = ClipboardGuard::open()?;

    if unsafe { IsClipboardFormatAvailable(CF_DIBV5) }.is_ok() {
        // 别的程序写的第四个字节常常是乱的，只有自己写的才当透明度用。
        let owner = clipboard_owner();
        let ours = !owner.0.is_null() && unsafe { GetClipboardOwner() }.is_ok_and(|o| o == owner);
        if let Some(frame) = read_dib_format(CF_DIBV5, ours) {
            return Ok(Some(ClipboardContent::Image(frame)));
        }
    }
    if unsafe { IsClipboardFormatAvailable(CF_DIB) }.is_ok() {
        if let Some(frame) = read_dib_format(CF_DIB, false) {
            return Ok(Some(ClipboardContent::Image(frame)));
        }
    }
    if unsafe { IsClipboardFormatAvailable(CF_UNICODETEXT) }.is_ok() {
        if let Some(text) = read_unicode_text() {
            if !text.trim().is_empty() {
                return Ok(Some(ClipboardContent::Text(text)));
            }
        }
    }

    Ok(None)
}

fn read_unicode_text() -> Option<String> {
    unsafe {
        let handle = GetClipboardData(CF_UNICODETEXT).ok()?;
        let hmem = HGLOBAL(handle.0);
        let size = GlobalSize(hmem);
        if size < 2 {
            return None;
        }
        let ptr = GlobalLock(hmem) as *const u16;
        if ptr.is_null() {
            return None;
        }
        let slice = std::slice::from_raw_parts(ptr, size / 2);
        let len = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
        let text = String::from_utf16_lossy(&slice[..len]);
        let _ = GlobalUnlock(hmem);
        Some(text)
    }
}

fn read_dib_format(format: u32, with_alpha: bool) -> Option<CapturedFrame> {
    unsafe {
        let handle = GetClipboardData(format).ok()?;
        let hmem = HGLOBAL(handle.0);
        let total_size = GlobalSize(hmem);
        if total_size < size_of::<BITMAPINFOHEADER>() {
            return None;
        }
        let ptr = GlobalLock(hmem) as *const u8;
        if ptr.is_null() {
            return None;
        }
        let result = parse_dib_bytes(std::slice::from_raw_parts(ptr, total_size), with_alpha);
        let _ = GlobalUnlock(hmem);
        result
    }
}

/// `with_alpha` 表示位图是 [`build_dibv5_bytes`] 写的，第四个字节是真的透明度。
fn parse_dib_bytes(bytes: &[u8], with_alpha: bool) -> Option<CapturedFrame> {
    if bytes.len() < size_of::<BITMAPINFOHEADER>() {
        return None;
    }
    let header = unsafe { std::ptr::read_unaligned(bytes.as_ptr() as *const BITMAPINFOHEADER) };
    let width = header.biWidth;
    let height = header.biHeight.unsigned_abs() as usize;
    if width <= 0 || height == 0 || width > 16384 || height > 16384 {
        return None;
    }
    let width = width as usize;
    let bpp = header.biBitCount;
    if bpp != 24 && bpp != 32 {
        return None;
    }
    let top_down = header.biHeight < 0;

    let mut pixel_offset = header.biSize as usize;
    if header.biCompression == BI_BITFIELDS.0
        && header.biSize as usize == size_of::<BITMAPINFOHEADER>()
    {
        pixel_offset += 12;
    }
    if header.biCompression != BI_RGB.0 && header.biCompression != BI_BITFIELDS.0 {
        return None;
    }

    let src_stride = (width * bpp as usize).div_ceil(32) * 4;
    if pixel_offset + src_stride * height > bytes.len() {
        return None;
    }
    let pixels = &bytes[pixel_offset..];
    let mut bgra = vec![0u8; width * height * 4];
    let mut transparent = false;

    for y in 0..height {
        let src_row = if top_down { y } else { height - 1 - y };
        let src = &pixels[src_row * src_stride..src_row * src_stride + width * (bpp as usize / 8)];
        let dst = &mut bgra[y * width * 4..(y + 1) * width * 4];

        if bpp == 32 {
            for (&[b, g, r, a], d) in src
                .as_chunks::<4>()
                .0
                .iter()
                .zip(dst.as_chunks_mut::<4>().0.iter_mut())
            {
                *d = [b, g, r, 255];
                if with_alpha && a < 255 {
                    // 写的时候垫了白底，这里还原成原来的颜色。
                    let lift = 255 - a as u32;
                    let color = |c: u8| match a {
                        0 => 255,
                        _ => ((c as u32).saturating_sub(lift) * 255 / a as u32).min(255) as u8,
                    };
                    *d = [color(b), color(g), color(r), a];
                    transparent = true;
                }
            }
        } else {
            for (s, d) in src
                .as_chunks::<3>()
                .0
                .iter()
                .zip(dst.as_chunks_mut::<4>().0.iter_mut())
            {
                *d = [s[0], s[1], s[2], 255];
            }
        }
    }

    let bounds = PhysicalRect::new(0, 0, width as u32, height as u32);
    let mut frame = CapturedFrame::new(bounds, bgra).ok()?;
    frame.transparent = transparent;
    Some(frame)
}

fn set_clipboard_bytes(format: u32, data: &[u8]) -> Result<(), PlatformError> {
    unsafe {
        let hmem: HGLOBAL = GlobalAlloc(GMEM_MOVEABLE, data.len())
            .map_err(|e| PlatformError::Clipboard(format!("GlobalAlloc: {e}")))?;
        let ptr = GlobalLock(hmem);
        if ptr.is_null() {
            let _ = GlobalFree(hmem);
            return Err(PlatformError::Clipboard("GlobalLock returned null".into()));
        }
        copy_nonoverlapping(data.as_ptr(), ptr as *mut u8, data.len());
        let _ = GlobalUnlock(hmem);

        // SetClipboardData 成功后内存所有权移交系统，仅失败时手动释放。
        if SetClipboardData(format, HANDLE(hmem.0)).is_err() {
            let _ = GlobalFree(hmem);
            return Err(PlatformError::Clipboard(format!(
                "SetClipboardData failed for format {format}"
            )));
        }
    }
    Ok(())
}

fn build_dibv5_bytes(frame: &CapturedFrame) -> Vec<u8> {
    let width = frame.width() as usize;
    let height = frame.height() as usize;
    let stride = width * 4;
    let pixel_bytes = stride * height;

    let header = BITMAPV5HEADER {
        bV5Size: size_of::<BITMAPV5HEADER>() as u32,
        bV5Width: frame.width() as i32,
        bV5Height: frame.height() as i32,
        bV5Planes: 1,
        bV5BitCount: 32,
        bV5Compression: BI_BITFIELDS,
        bV5SizeImage: pixel_bytes as u32,
        bV5RedMask: 0x00FF_0000,
        bV5GreenMask: 0x0000_FF00,
        bV5BlueMask: 0x0000_00FF,
        bV5AlphaMask: 0xFF00_0000,
        bV5CSType: LCS_SRGB,
        bV5Intent: LCS_GM_IMAGES as u32,
        ..Default::default()
    };

    let header_bytes = unsafe {
        std::slice::from_raw_parts(
            &header as *const BITMAPV5HEADER as *const u8,
            size_of::<BITMAPV5HEADER>(),
        )
    };

    let mut out = Vec::with_capacity(header_bytes.len() + pixel_bytes);
    out.extend_from_slice(header_bytes);

    // 采用自底向上行序，确保老版本 Win32 程序正确解析 DIBV5 位图。
    for row in (0..height).rev() {
        let start = row * stride;
        for &[b, g, r, a] in frame.bgra[start..start + stride].as_chunks::<4>().0 {
            // 透明图先垫白底再附上透明度：不认透明度的程序看到白底，认的照样透明。
            let a = if frame.transparent { a } else { 255 };
            let on_white = |c: u8| ((c as u32 * a as u32 + 127) / 255) as u8 + (255 - a);
            out.extend_from_slice(&[on_white(b), on_white(g), on_white(r), a]);
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::core::HSTRING;
    use windows::Win32::Foundation::{LPARAM, LRESULT};
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, PeekMessageW,
        RegisterClassW, MSG, PM_REMOVE, WINDOW_EX_STYLE, WNDCLASSW, WS_POPUP,
    };

    /// 剪贴板全系统只有一个，用到它的测试要排队。
    static CLIPBOARD: Mutex<()> = Mutex::new(());

    fn clipboard_turn() -> MutexGuard<'static, ()> {
        CLIPBOARD.lock().unwrap_or_else(|e| e.into_inner())
    }

    unsafe extern "system" fn owner_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if handle_clipboard_message(hwnd, msg, wparam) {
            return LRESULT(0);
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }

    fn owner_window() -> HWND {
        let class = HSTRING::from("Din.Test.ClipboardOwner");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(owner_proc),
            lpszClassName: windows::core::PCWSTR(class.as_ptr()),
            ..Default::default()
        };
        let style = WINDOW_EX_STYLE::default();
        unsafe {
            RegisterClassW(&wc);
            CreateWindowExW(
                style, &class, None, WS_POPUP, 0, 0, 0, 0, None, None, None, None,
            )
        }
        .unwrap()
    }

    /// 像别的程序那样取剪贴板里的 PNG。
    fn read_png() -> Option<Vec<u8>> {
        unsafe {
            OpenClipboard(None).ok()?;
            let format = RegisterClipboardFormatW(w!("PNG"));
            let data = GetClipboardData(format).ok().map(|handle| {
                let hmem = HGLOBAL(handle.0);
                let ptr = GlobalLock(hmem) as *const u8;
                let bytes = std::slice::from_raw_parts(ptr, GlobalSize(hmem)).to_vec();
                let _ = GlobalUnlock(hmem);
                bytes
            });
            let _ = CloseClipboard();
            data
        }
    }

    /// 在另一个线程取 PNG；所有者窗口在本线程，期间要照常处理消息。
    fn read_png_from_elsewhere() -> Option<Vec<u8>> {
        let reader = std::thread::spawn(read_png);
        while !reader.is_finished() {
            let mut msg = MSG::default();
            unsafe {
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&msg);
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        reader.join().unwrap()
    }

    fn frame(value: u8) -> CapturedFrame {
        let bounds = PhysicalRect::new(0, 0, 64, 48);
        CapturedFrame::new(bounds, vec![value; 64 * 48 * 4]).unwrap()
    }

    fn copy(value: u8) -> Arc<LazyPng> {
        let bitmap = ClipboardBitmap::new(&frame(value));
        let png = Arc::new(LazyPng::new(frame(value)));
        write_bitmap_with_lazy_png(&bitmap, Arc::clone(&png)).unwrap();
        png
    }

    #[test]
    fn transparency_survives_only_in_our_own_bitmaps() {
        let mut cut = frame(0);
        cut.transparent = true;
        for (i, p) in cut.bgra.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            *p = match i % 3 {
                0 => [30, 120, 210, 255],
                1 => [30, 120, 210, 128],
                _ => [255, 255, 255, 0],
            };
        }
        let dib = build_dibv5_bytes(&cut);
        let back = parse_dib_bytes(&dib, true).unwrap();
        assert!(back.transparent);
        for (a, b) in cut.bgra.iter().zip(&back.bgra) {
            assert!(a.abs_diff(*b) <= 2, "{a} {b}");
        }
        // 不认透明度的程序看到的是垫了白底的图。
        let plain = parse_dib_bytes(&dib, false).unwrap();
        assert!(!plain.transparent);
        assert_eq!(
            plain.bgra[..12],
            [30, 120, 210, 255, 142, 187, 232, 255, 255, 255, 255, 255]
        );
        // 普通截图的第四个字节是什么都不影响结果。
        let dib = build_dibv5_bytes(&frame(7));
        assert!(!parse_dib_bytes(&dib, true).unwrap().transparent);
        assert_eq!(dib[dib.len() - 4..], [7, 7, 7, 255]);
    }

    /// 系统分配的内存可能比写入的略大，只比较开头。
    fn same_png(read: Option<Vec<u8>>, png: &LazyPng) -> bool {
        read.is_some_and(|r| r.starts_with(png.bytes().unwrap()))
    }

    #[test]
    fn written_content_names_din_as_the_owner() {
        let _turn = clipboard_turn();
        let hwnd = owner_window();
        set_clipboard_owner(hwnd);

        write_image_to_clipboard(&frame(200)).unwrap();
        assert_eq!(unsafe { GetClipboardOwner() }.unwrap(), hwnd);
        copy(120);
        assert_eq!(unsafe { GetClipboardOwner() }.unwrap(), hwnd);
        write_text_to_clipboard("din").unwrap();
        assert_eq!(unsafe { GetClipboardOwner() }.unwrap(), hwnd);
        // 换成别的内容后，不再留着上一张图。
        assert!(promised_png().is_none());

        set_clipboard_owner(HWND::default());
        unsafe { DestroyWindow(hwnd).unwrap() };
    }

    #[test]
    fn png_is_handed_over_on_request_and_kept_after_exit() {
        let _turn = clipboard_turn();
        let hwnd = owner_window();
        set_clipboard_owner(hwnd);

        let png = copy(40);
        // 位图立即可用，不等 PNG。
        let Ok(Some(ClipboardContent::Image(bitmap))) = read_clipboard_content() else {
            panic!("剪贴板里没有位图");
        };
        assert_eq!(bitmap.bgra[..3], [40, 40, 40]);
        assert!(same_png(read_png_from_elsewhere(), &png));
        assert!(promised_png().is_none());

        // 没人取过 PNG 就退出：窗口销毁前补交，之后仍能粘贴。
        let png = copy(90);
        unsafe { DestroyWindow(hwnd).unwrap() };
        assert!(same_png(read_png(), &png));

        // 没有所有者窗口时直接写入。
        set_clipboard_owner(HWND::default());
        let png = copy(150);
        assert!(same_png(read_png(), &png));
    }
}
