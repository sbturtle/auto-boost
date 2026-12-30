//! 비오리: 메모리 사용률이 기준을 넘으면 알아서 정리하는 트레이 프로그램.
//! 실행 파일은 둘이다. `app` 은 프로그램 본체이고, `uninstall` 은 이 PC 에서 본체를 지우는 창이다.

// Windows 함수를 직접 부르는 일은 아래에서 허락한 파일에서만 한다. 다른 파일에 `unsafe` 를 쓰면 빌드되지 않는다.
#![deny(unsafe_code)]

mod apps;
#[allow(unsafe_code)]
mod boost;
mod clean;
#[allow(unsafe_code)]
mod gfx;
#[allow(unsafe_code)]
mod hooks;
mod i18n;
mod icon;
#[allow(unsafe_code)]
mod net;
mod pet;
#[allow(unsafe_code)]
mod picture;
#[allow(unsafe_code)]
mod process;
mod record;
mod remove;
mod rules;
mod servers;
mod settings;
#[allow(unsafe_code)]
mod signature;
#[allow(unsafe_code)]
mod sys;
mod tray;
mod ui;
mod update;
#[allow(unsafe_code)]
mod win;

pub fn uninstall() -> windows::core::Result<()> {
    remove::window::run()
}

pub fn app() -> windows::core::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // Windows 와 함께 시작할 때는 창 없이 트레이에만 뜬다
    let in_tray = args.iter().any(|a| a == "--tray");
    let updated = args.iter().any(|a| a == update::JUST_UPDATED);
    let stopped_at = args.iter().find_map(|a| a.strip_prefix(update::STOPPED_AT)).map(String::from);
    let first = win::first("Local\\AutoBoost.OnlyOne")?;
    if !first && !updated && !hooks::many() {
        // 이미 떠 있으면 그 창을 보여주고 끝낸다
        if !in_tray {
            win::call(ui::CLASS, ui::WM_APP_SHOW);
        }
        return Ok(());
    }
    if updated {
        std::thread::spawn(update::clean);
    }
    ui::run(in_tray, stopped_at)
}
