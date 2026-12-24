use super::guide::compute_shortcut_guide_rect;
use din_core::{PhysicalPoint, PhysicalRect};
#[test]
fn shortcut_guide_defaults_bottom_left_and_dodges_upward() {
    let pw = 320;
    let ph = 340;
    // 鼠标在屏幕中央时默认位于左下角
    let default_rc =
        compute_shortcut_guide_rect(1920, 1080, PhysicalPoint::new(960, 540), &[], pw, ph, 1.0)
            .unwrap();
    assert_eq!(default_rc.x, 18);
    assert_eq!(default_rc.y, 1080 - 18 - ph);

    // 鼠标靠近/进入左下角区域时自动移至左上角
    let dodged_up =
        compute_shortcut_guide_rect(1920, 1080, PhysicalPoint::new(120, 900), &[], pw, ph, 1.0)
            .unwrap();
    assert_eq!(dodged_up.x, 18);
    assert_eq!(dodged_up.y, 18);

    // 左侧上下均被选区占据时自动避让至右下角
    let left_half = PhysicalRect::new(0, 0, 500, 1080);
    let dodged_right = compute_shortcut_guide_rect(
        1920,
        1080,
        PhysicalPoint::new(400, 400),
        &[left_half],
        pw,
        ph,
        1.0,
    )
    .unwrap();
    assert_eq!(dodged_right.x, 1920 - 18 - pw);
    assert_eq!(dodged_right.y, 1080 - 18 - ph);
}
