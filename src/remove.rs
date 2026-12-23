//! 이 PC 에서 자동 부스트를 지운다. 남기는 것은 실행 파일, 시작 프로그램 등록, 설정과 앱 기록뿐이다.
//! 이름만 같은 다른 프로그램을 지우지 않도록, 실행 파일에 적힌 이름이 맞는 것만 지운다.

pub mod window;

use crate::{apps, hooks, record, settings, sys, ui, update};
use std::fs;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::Duration;
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, WAIT_OBJECT_0, WPARAM};
use windows::Win32::System::Threading::{
    OpenProcess, TerminateProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, PostMessageW, WM_DESTROY};

/// `build.rs` 가 실행 파일에 적는 이름
const PRODUCT: &str = "자동 부스트";

/// 이 PC 에 남아 있는 것
#[derive(Clone, Default, Debug)]
pub struct Found {
    pub files: Vec<PathBuf>,
    pub startup: bool,
    /// 설정이나 앱 기록이 있는지와, 앱 기록이 며칠 치인지
    pub data: Option<usize>,
}

impl Found {
    pub fn is_empty(&self) -> bool {
        self.files.is_empty() && !self.startup && self.data.is_none()
    }
}

pub fn find() -> Found {
    let running = windows().into_iter().map(|w| w.2);
    let beside = std::env::current_exe().ok().map(|me| me.with_file_name("AutoBoost.exe"));
    let startup = sys::startup_file().filter(|f| hooks::mine(f) && (!f.exists() || is_ours(f)));
    let mut files: Vec<PathBuf> = vec![];
    for f in running.chain(startup.clone()).chain(beside).chain(sys::tray_files()) {
        // 업데이트가 중간에 끊겼으면 이전 파일만 남아 있을 수 있다
        let [_, old, exe] = update::files_of(f);
        let known = files.iter().any(|k| k.as_os_str().eq_ignore_ascii_case(&exe));
        if !known && (is_ours(&exe) || is_ours(&old)) {
            files.push(exe);
        }
    }
    let days = record::days().len();
    let data = data_files().iter().any(|f| f.exists()) || days > 0;
    Found { files, startup: startup.is_some(), data: data.then_some(days) }
}

/// 떠 있는 프로그램을 끝내지 못해서 아무것도 지우지 않았다
pub struct StillRunning;

/// `found` 를 지운다. 지우지 못한 것이 있는지는 다시 찾아보면 안다.
pub fn remove(found: &Found) -> Result<(), StillRunning> {
    if !close_all() {
        return Err(StillRunning);
    }
    if found.startup {
        sys::forget_startup();
    }
    if found.data.is_some() {
        record::erase_all();
        data_files().iter().for_each(|f| wipe(f));
        // 비어 있을 때만 지워진다. 우리가 만들지 않은 파일이 있으면 그대로 둔다.
        for folder in [record::folder(), settings::path().and_then(|p| Some(p.parent()?.to_path_buf()))] {
            let _ = folder.map(fs::remove_dir);
        }
    }
    found.files.iter().cloned().flat_map(update::files_of).for_each(|f| wipe(&f));
    Ok(())
}

/// 앱 기록을 뺀 나머지 파일
fn data_files() -> Vec<PathBuf> {
    settings::path().filter(|p| hooks::mine(p)).map_or(vec![], |p| vec![p.with_extension("tmp"), p])
}

fn is_ours(exe: &Path) -> bool {
    hooks::mine(exe) && exe.to_str().and_then(apps::written).is_some_and(|name| name == PRODUCT)
}

fn wipe(f: &Path) {
    // 방금 끝난 프로그램의 파일은 백신이 잠깐 붙잡고 있을 수 있다
    if f.exists() && !update::patiently(|| fs::remove_file(f)) {
        hooks::log("not removed");
    }
}

// ---------------------------------------------------------------- 떠 있는 프로그램

/// 떠 있는 자동 부스트의 창, 프로세스 번호, 실행 파일
fn windows() -> Vec<(HWND, u32, PathBuf)> {
    let (mut all, mut last) = (vec![], HWND::default());
    while let Ok(h) = unsafe { FindWindowExW(None, last, ui::CLASS, None) } {
        last = h;
        let pid = sys::window_pid(h);
        if let Some(exe) = sys::image_file(pid).map(PathBuf::from).filter(|exe| is_ours(exe)) {
            all.push((h, pid, exe));
        }
    }
    all
}

/// 모두 끝낸다. 업데이트하는 중이면 새로 켜진 것이 뒤따라 나올 수 있어서 몇 번 살펴본다.
fn close_all() -> bool {
    for _ in 0..4 {
        for (h, pid, _) in windows() {
            close(h, pid);
        }
        sleep(Duration::from_millis(300));
        if windows().is_empty() {
            return true;
        }
    }
    false
}

fn close(h: HWND, pid: u32) {
    unsafe {
        let process = OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_TERMINATE, false, pid);
        // 닫기(WM_CLOSE)는 트레이로 숨기기만 한다. 이 메시지를 받으면 1.0.0 부터 모든 버전이 트레이 아이콘을 치우고 끝난다.
        let _ = PostMessageW(h, WM_DESTROY, WPARAM(0), LPARAM(0));
        let Ok(process) = process else { return sleep(Duration::from_secs(1)) };
        if WaitForSingleObject(process, 5_000) != WAIT_OBJECT_0 {
            let _ = TerminateProcess(process, 0);
            WaitForSingleObject(process, 2_000);
        }
        let _ = CloseHandle(process);
    }
}
