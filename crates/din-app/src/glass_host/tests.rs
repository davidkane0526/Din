use super::canvas::{copy_into, round_corners, Pixels};
use super::child::repaints_itself;
use super::{shift_mouse_y, shrink_size_height, EM_SETSEL};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    WM_CHAR, WM_IME_COMPOSITION, WM_MOUSEMOVE, WM_NCPAINT, WM_PAINT, WM_PRINT, WM_PRINTCLIENT,
};
#[test]
fn edit_repaint_messages_are_tracked() {
    let none = WPARAM(0);
    assert!(repaints_itself(WM_PAINT, none));
    assert!(repaints_itself(WM_NCPAINT, none));
    assert!(repaints_itself(WM_CHAR, none));
    assert!(repaints_itself(EM_SETSEL, none));
    assert!(repaints_itself(WM_IME_COMPOSITION, none));
    assert!(!repaints_itself(0x0400, none));
    assert!(!repaints_itself(WM_MOUSEMOVE, none));
    assert!(repaints_itself(WM_MOUSEMOVE, WPARAM(1)));
    // 合成时发给子控件的 WM_PRINT 不能再触发重新合成。
    assert!(!repaints_itself(WM_PRINT, none));
    assert!(!repaints_itself(WM_PRINTCLIENT, none));
}

#[test]
fn client_messages_are_translated_to_content_coordinates() {
    let pack = |x: i32, y: i32| LPARAM(((x as u16 as u32) | ((y as u16 as u32) << 16)) as isize);
    assert_eq!(shift_mouse_y(pack(120, 100), 36), pack(120, 64));
    // 拖选时鼠标移到标题栏或窗口左侧之外，坐标为负也不能串位。
    assert_eq!(shift_mouse_y(pack(-5, 10), 36), pack(-5, -26));
    assert_eq!(shrink_size_height(pack(900, 600), 54), pack(900, 546));
    assert_eq!(shrink_size_height(pack(0, 0), 36), pack(0, 0));
}

#[test]
fn copy_into_clips_and_forces_opaque() {
    let mut dst = vec![0u8; 4 * 4 * 4];
    let data = vec![9u8; 2 * 2 * 4];
    let src = Pixels {
        data: &data,
        width: 2,
        height: 2,
    };
    copy_into(&mut dst, 4, 4, &src, (3, 3), (0, 0, 4, 4), true);
    // 只有 (3,3) 落在目标内。
    let i = (3 * 4 + 3) * 4;
    assert_eq!(&dst[i..i + 4], &[9, 9, 9, 255]);
    assert_eq!(dst.iter().filter(|&&b| b != 0).count(), 4);
}

#[test]
fn round_corners_clears_outer_corner_only() {
    let (w, h) = (20, 20);
    let mut px = vec![200u8; (w * h * 4) as usize];
    round_corners(&mut px, w, h, 6);
    assert_eq!(px[3], 0, "左上角最外侧像素应被裁掉");
    let mid = ((10 * w + 10) * 4) as usize;
    assert_eq!(px[mid + 3], 200, "中间像素保持不变");
    let edge = ((10 * w) * 4) as usize;
    assert_eq!(px[edge + 3], 200, "左边中部不受圆角影响");
}
