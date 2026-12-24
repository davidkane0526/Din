use super::system::is_exclude_from_capture_supported;
#[test]
fn exclude_from_capture_requires_win10_2004_or_newer() {
    assert!(!is_exclude_from_capture_supported(10, 17763)); // Win10 1809 / LTSC 2019
    assert!(!is_exclude_from_capture_supported(10, 18363)); // Win10 1909
    assert!(is_exclude_from_capture_supported(10, 19041)); // Win10 2004
    assert!(is_exclude_from_capture_supported(10, 19045)); // Win10 22H2
    assert!(is_exclude_from_capture_supported(10, 22621)); // Win11
    assert!(is_exclude_from_capture_supported(11, 0));
}
