//! Windows-only. Flips the real taskbar auto-hide and puts it back. If the CI machine has no
//! taskbar window (headless), the test says so and passes without checking - see the printed note.
#![cfg(windows)]

use winux_core::{ShellTaskbar, TaskbarAutoHide, TaskbarStore};

#[test]
fn auto_hide_on_then_revert_restores_the_real_state() {
    if ShellTaskbar.auto_hide().is_err() {
        println!("SKIPPED: no taskbar window on this machine");
        return;
    }
    let original = ShellTaskbar.auto_hide().unwrap();
    let dir = std::env::temp_dir().join(format!("winux-tb-test-{}", std::process::id()));
    let mut t = TaskbarAutoHide::new(ShellTaskbar, dir.join("b.json"));

    t.apply(!original).expect("apply");
    assert_eq!(ShellTaskbar.auto_hide().unwrap(), !original);
    t.revert().expect("revert");
    assert_eq!(ShellTaskbar.auto_hide().unwrap(), original);
    let _ = std::fs::remove_dir_all(dir);
}
