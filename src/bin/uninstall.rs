//! 자동 부스트를 지우는 프로그램. 하는 일은 `src/remove.rs` 에 있다.

#![windows_subsystem = "windows"]

fn main() -> windows::core::Result<()> {
    auto_boost::uninstall()
}
