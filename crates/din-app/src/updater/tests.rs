use super::install::sibling_path;
use std::path::{Path, PathBuf};
#[test]
fn sibling_paths_follow_exe_name() {
    let exe = Path::new(r"D:\Tools\Din\din.exe");
    assert_eq!(
        sibling_path(exe, "new").unwrap(),
        PathBuf::from(r"D:\Tools\Din\din.new.exe")
    );
    assert_eq!(
        sibling_path(exe, "old").unwrap(),
        PathBuf::from(r"D:\Tools\Din\din.old.exe")
    );
}
