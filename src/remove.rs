//! 이 PC에서 자동 부스트를 지운다. 자동 부스트가 PC에 만드는 것은 실행 파일, 시작 프로그램 등록, 설정과 앱 기록이 전부다.
//! 이름만 같은 다른 프로그램을 지우지 않도록, 실행 파일에 적힌 이름이 맞는 것만 지운다.

pub mod window;

use crate::{apps, hooks, picture, record, settings, sys, ui, update};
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

/// 이 PC에 남아 있는 것
#[derive(Clone, Default, Debug)]
pub struct Found {
    /// 실행 파일이 놓인 자리. 업데이트가 남긴 파일만 있을 수도 있다.
    pub programs: Vec<PathBuf>,
    pub startup: bool,
    pub settings: bool,
    /// 앱 기록이 있으면 며칠 치인지. 쓰다 만 파일만 있으면 0이다.
    pub records: Option<usize>,
    /// 우리 자리에 있지만 적힌 이름을 읽지 못한 파일. 남의 파일일 수도 있어서 지우지 않고 알려 주기만 한다.
    pub unsure: Vec<PathBuf>,
}

impl Found {
    pub fn is_empty(&self) -> bool {
        self.unsure.is_empty() && self.only_unsure()
    }

    /// 확실히 우리 것이라고 할 만한 것은 남지 않았는지
    pub fn only_unsure(&self) -> bool {
        self.programs.is_empty() && !self.startup && !self.has_data()
    }

    pub fn has_data(&self) -> bool {
        self.settings || self.records.is_some()
    }
}

/// `known`은 앞서 찾은 자리다. 프로그램을 끝내고 등록을 지운 뒤에는 이것 말고 단서가 없을 수 있다.
pub fn find(known: &[PathBuf]) -> Found {
    let running = windows().into_iter().map(|w| w.2);
    let beside = std::env::current_exe().ok().map(|me| me.with_file_name("AutoBoost.exe"));
    let startup = startup();
    let mut programs: Vec<PathBuf> = vec![];
    // 남의 프로그램 자리도 섞여 있다. 우리 파일이 하나라도 확인된 자리만 고른다.
    for exe in known.iter().cloned().chain(running).chain(startup.clone()).chain(beside).chain(sys::tray_files()) {
        let twice = programs.iter().any(|k| k.as_os_str().eq_ignore_ascii_case(&exe));
        let sure = known.contains(&exe);
        if !twice && !ours_at(&exe, sure).is_empty() {
            programs.push(exe);
        }
    }
    let mut unsure: Vec<PathBuf> = known.iter().chain(&programs).flat_map(|exe| unsure_at(exe)).collect();
    unsure.sort();
    unsure.dedup();
    let records = (!record::files().is_empty()).then(|| record::days().len());
    Found { programs, startup: startup.is_some(), settings: !setting_files().is_empty(), records, unsure }
}

/// `find`가 찾은 `programs`와 등록, 설정, 기록을 지운다. 떠 있는 프로그램을 끝내지 못하면 아무것도 지우지 않고 false.
/// 지우지 못한 것이 있는지는 다시 찾아보면 안다.
/// 떠 있던 프로그램은 끝나면서 설정을 저장하므로, 지울 파일은 모두 끝낸 뒤에 찾는다.
pub fn remove(programs: &[PathBuf]) -> bool {
    if !close_all() {
        return false;
    }
    if startup().is_some() {
        sys::forget_startup();
    }
    record::files().iter().chain(&setting_files()).for_each(|f| wipe(f));
    // 비어 있을 때만 지워진다. 우리가 만들지 않은 파일이 있으면 그대로 둔다.
    for folder in [record::folder(), settings::path().and_then(|p| Some(p.parent()?.to_path_buf()))] {
        let _ = folder.map(fs::remove_dir);
    }
    programs.iter().flat_map(|exe| ours_at(exe, true)).for_each(|f| wipe(&f));
    true
}

/// 시작 프로그램으로 등록된 실행 파일. 파일은 없고 등록만 남아 있을 수도 있다.
fn startup() -> Option<PathBuf> {
    sys::startup_file().filter(|f| hooks::mine(f) && (!f.exists() || is_ours(f)))
}

/// 설정과 위젯에 띄우려고 고른 그림
fn setting_files() -> Vec<PathBuf> {
    let both = settings::path().into_iter().chain(picture::path());
    both.flat_map(|p| [p.with_extension("tmp"), p]).filter(|f| f.exists()).collect()
}

/// `exe` 자리에 있는 우리 파일. 업데이트가 끊겼으면 새 파일이나 이전 파일이 옆에 남아 있다.
/// 이름이 비슷한 남의 파일일 수도 있어서 하나씩 따로 확인한다.
/// 빈 파일은 확인할 길이 없으므로, 우리 자리라고 이미 확인했을 때(`sure`)만 우리 것으로 본다.
fn ours_at(exe: &Path, sure: bool) -> Vec<PathBuf> {
    let ours = |f: &PathBuf| is_ours(f) || sure && is_blank(f);
    update::files_of(exe.to_path_buf()).into_iter().filter(ours).collect()
}

/// `exe` 자리에 있지만 받다가 끊겼거나 다른 프로그램이 붙잡고 있어서 누구 것인지 읽지 못한 파일
fn unsure_at(exe: &Path) -> Vec<PathBuf> {
    let unread = |f: &PathBuf| hooks::mine(f) && f.exists() && !is_blank(f) && written(f).is_none();
    update::files_of(exe.to_path_buf()).into_iter().filter(unread).collect()
}

/// 새 버전을 받기 전에 만들어 둔 빈 파일
fn is_blank(f: &Path) -> bool {
    let new = f.extension().is_some_and(|e| e == "new");
    new && hooks::mine(f) && fs::metadata(f).is_ok_and(|m| m.is_file() && m.len() == 0)
}

fn written(f: &Path) -> Option<String> {
    f.to_str().and_then(apps::written)
}

fn is_ours(exe: &Path) -> bool {
    hooks::mine(exe) && written(exe).is_some_and(|name| name == PRODUCT)
}

/// 방금 끝난 프로그램의 파일은 백신이 잠깐 붙잡고 있을 수 있어서 몇 번 해 본다
fn wipe(f: &Path) {
    if !update::patiently(|| fs::remove_file(f)) {
        hooks::log("not removed");
    }
}

// ---------------------------------------------------------------- 떠 있는 프로그램

/// 떠 있는 자동 부스트의 창, 프로세스 번호, 실행 파일
fn windows() -> Vec<(HWND, u32, PathBuf)> {
    let (mut all, mut last) = (vec![], HWND::default());
    while let Ok(h) = unsafe { FindWindowExW(None, Some(last), ui::CLASS, None) } {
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
        let _ = PostMessageW(Some(h), WM_DESTROY, WPARAM(0), LPARAM(0));
        let Ok(process) = process else { return sleep(Duration::from_secs(1)) };
        if WaitForSingleObject(process, 5_000) != WAIT_OBJECT_0 {
            let _ = TerminateProcess(process, 0);
            WaitForSingleObject(process, 2_000);
        }
        let _ = CloseHandle(process);
    }
}
