//! 자동 부스트: 메모리 사용률이 기준을 넘으면 알아서 정리하는 트레이 프로그램.
//! 실행 파일은 둘이다. `app` 은 프로그램 본체이고, `uninstall` 은 이 PC 에서 본체를 지우는 창이다.

mod apps;
mod boost;
mod gfx;
mod hooks;
mod pet;
mod picture;
mod record;
mod remove;
mod rules;
mod settings;
mod signature;
mod sys;
mod tray;
mod ui;
mod update;

use windows::core::w;
use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, LPARAM, WPARAM};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, FindWindowW, PostMessageW};

pub fn uninstall() -> windows::core::Result<()> {
    remove::window::run()
}

pub fn app() -> windows::core::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // Windows 와 함께 시작할 때는 창 없이 트레이에만 뜬다
    let in_tray = args.iter().any(|a| a == "--tray");
    let updated = args.iter().any(|a| a == update::JUST_UPDATED);
    let stopped_at = args.iter().find_map(|a| a.strip_prefix(update::STOPPED_AT)).map(String::from);
    unsafe {
        let _only_one = CreateMutexW(None, false, w!("Local\\AutoBoost.OnlyOne"))?;
        if GetLastError() == ERROR_ALREADY_EXISTS && !updated && !hooks::many() {
            // 이미 떠 있으면 그 창을 보여주고 끝낸다
            if let (false, Ok(h)) = (in_tray, FindWindowW(ui::CLASS, None)) {
                let _ = AllowSetForegroundWindow(sys::window_pid(h));
                let _ = PostMessageW(Some(h), ui::WM_APP_SHOW, WPARAM(0), LPARAM(0));
            }
            return Ok(());
        }
    }
    if updated {
        std::thread::spawn(update::clean);
    }
    ui::run(in_tray, stopped_at)
}
