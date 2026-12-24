use super::{SizeEditorState, SizeField};
use din_core::PhysicalRect;
#[test]
fn size_editor_parses_clamps_and_handles_negative_multimonitor_coords() {
    let desktop = PhysicalRect::new(-1920, 0, 3840, 1080);
    let sel = PhysicalRect::new(100, 120, 400, 300);
    let mut ed = SizeEditorState::open(
        sel,
        PhysicalRect::new(100, 84, 86, 26),
        PhysicalRect::new(0, 0, 1920, 1080),
        1.0,
    );

    // 默认聚焦 Width 且全选，键入数字直接替换
    assert_eq!(ed.focus, SizeField::Width);
    assert_eq!(ed.selection_range(), (0, 3));
    assert!(ed.push_char('8'));
    assert!(ed.push_char('0'));
    assert!(ed.push_char('0'));
    assert_eq!(ed.w_text, "800");
    assert!(!ed.has_selection());

    // Width 不接受负号
    assert!(!ed.push_char('-'));

    // Tab 切换到 Height 并步进 +10（自动保持全选）
    ed.cycle_focus(false);
    assert_eq!(ed.focus, SizeField::Height);
    assert_eq!(ed.selection_range(), (0, 3));
    assert!(ed.step_focused(10));
    assert_eq!(ed.h_text, "310");
    assert_eq!(ed.selection_range(), (0, 3));

    // Tab 切换到 X 轴，支持输入副屏负坐标
    ed.cycle_focus(false);
    assert_eq!(ed.focus, SizeField::X);
    assert!(ed.push_char('-'));
    assert!(ed.push_char('5'));
    assert!(ed.push_char('0'));
    assert!(ed.push_char('0'));
    assert_eq!(ed.x_text, "-500");

    // Tab 切换到 Y 轴并故意输入越界值，验证自动夹紧到桌面底边内
    ed.cycle_focus(false);
    assert_eq!(ed.focus, SizeField::Y);
    assert!(ed.push_char('2'));
    assert!(ed.push_char('0'));
    assert!(ed.push_char('0'));
    assert!(ed.push_char('0'));

    let resolved = ed.resolve_rect(sel, desktop);
    assert_eq!(resolved, PhysicalRect::new(-500, 1080 - 310, 800, 310));
}

#[test]
fn size_editor_supports_caret_navigation_selection_and_smart_paste() {
    let sel = PhysicalRect::new(100, 120, 400, 300);
    let mut ed = SizeEditorState::open(
        sel,
        PhysicalRect::new(100, 84, 86, 26),
        PhysicalRect::new(0, 0, 1920, 1080),
        1.0,
    );

    // 右键折叠全选至末尾，左键回退 1 位并 Shift+Left 选中中间字符
    assert!(ed.move_caret_right(false));
    assert_eq!(ed.selection_range(), (3, 3));
    assert!(ed.move_caret_left(false));
    assert!(ed.move_caret_left(true));
    assert_eq!(ed.copy_text(), "0");
    assert!(ed.push_char('5'));
    assert_eq!(ed.w_text, "450");

    // Home + Delete 删除首位
    assert!(ed.move_caret_home(false));
    assert!(ed.delete());
    assert_eq!(ed.w_text, "50");

    // Ctrl+A 全选并智能粘贴 `1920x1080`
    ed.select_all();
    assert_eq!(ed.copy_text(), "50");
    assert!(ed.paste_text("1920×1080"));
    assert_eq!(ed.w_text, "1920");
    assert_eq!(ed.h_text, "1080");
    assert_eq!(ed.selection_range(), (0, 4));
}
