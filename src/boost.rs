//! 메모리 정리. 두 가지 방법이 있다.
//!
//! - `Quiet`: 다른 프로그램들이 당장 쓰지 않는 메모리를 직접 내려놓게 한다. 창이 뜨지 않는다.
//! - `PcManager`: Microsoft PC Manager 의 「부스트」 버튼을 대신 누른다. 버튼을 누르는 순간
//!   PC Manager 가 앞으로 나오려 하므로, 쓰던 창으로 바로 되돌린다.

use crate::{hooks, process, sys, win};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use windows::core::{w, BOOL, BSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, TRUE};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::System::ProcessStatus::{
    K32EmptyWorkingSet, K32EnumProcesses, K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_QUOTA,
};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{SendInput, INPUT, INPUT_MOUSE};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Method {
    Quiet,
    PcManager,
}

pub struct Outcome {
    pub before: f64,
    pub after: f64,
    pub error: Option<BoostError>,
}

/// 언어를 바꿔도 마지막 부스트 결과를 새 언어로 보여 줄 수 있게 원인만 보관한다.
#[derive(Clone, Copy)]
pub enum BoostError {
    Open,
    Find,
    Click,
    Timeout,
    Test(&'static str),
}

impl BoostError {
    pub fn message(self, lang: crate::i18n::Lang) -> &'static str {
        match self {
            Self::Open => lang.manager_missing(),
            Self::Find => lang.button_missing(),
            Self::Click => lang.click_failed(),
            Self::Timeout => lang.boost_timeout(),
            Self::Test(text) => text,
        }
    }
}

/// 끝날 때까지 기다리므로 별도 스레드에서 부른다.
/// `gentle` 이면 사용자가 타이핑을 잠시 멈출 때까지 기다렸다가 버튼을 누른다.
pub fn run(method: Method, gentle: bool) -> Outcome {
    let before = sys::memory().percent;
    hooks::log("boost");
    if let Some((time, error)) = hooks::boost() {
        thread::sleep(time);
        return Outcome { before, after: sys::memory().percent, error: error.map(BoostError::Test) };
    }
    let error = match method {
        Method::Quiet => {
            trim();
            None
        }
        Method::PcManager => unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let r = press(gentle).err();
            CoUninitialize();
            r
        },
    };
    // 내려놓은 메모리가 실제로 비는 데 몇 초 걸린다
    if error.is_none() {
        thread::sleep(Duration::from_secs(5));
    }
    Outcome { before, after: sys::memory().percent, error }
}

// ---------------------------------------------------------------- 직접 정리

/// 이보다 작은 프로세스는 비워도 얻는 게 없어서 건너뛴다
const MIN_WORKING_SET: usize = 10 << 20;

fn trim() {
    unsafe {
        let me = GetCurrentProcessId();
        // 지금 쓰고 있는 프로그램은 버벅이지 않게 그대로 둔다(같은 실행 파일의 프로세스 전부)
        let front = process::image_path(win::pid_of(win::front()));
        for pid in processes() {
            if pid == 0 || pid == me {
                continue;
            }
            let Ok(h) = OpenProcess(PROCESS_SET_QUOTA | PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
                continue;
            };
            if working_set(h) >= MIN_WORKING_SET && (front.is_none() || process::image_path(pid) != front) {
                let _ = K32EmptyWorkingSet(h);
            }
            let _ = CloseHandle(h);
        }
    }
}

/// 이 프로그램 자신이 쓰던 메모리도 내려놓는다(창을 닫을 때)
pub fn trim_self() {
    let _ = unsafe { K32EmptyWorkingSet(GetCurrentProcess()) };
}

fn processes() -> Vec<u32> {
    let mut ids = vec![0u32; 2048];
    loop {
        let (size, mut got) = ((ids.len() * 4) as u32, 0u32);
        if !unsafe { K32EnumProcesses(ids.as_mut_ptr(), size, &mut got) }.as_bool() {
            return vec![];
        }
        if got < size {
            ids.truncate(got as usize / 4);
            return ids;
        }
        ids.resize(ids.len() * 2, 0);
    }
}

fn working_set(h: HANDLE) -> usize {
    let mut c = PROCESS_MEMORY_COUNTERS::default();
    let ok = unsafe { K32GetProcessMemoryInfo(h, &mut c, size_of::<PROCESS_MEMORY_COUNTERS>() as u32) };
    if ok.as_bool() {
        c.WorkingSetSize
    } else {
        0
    }
}

// ---------------------------------------------------------------- PC Manager

const READY: [&str; 2] = ["부스트", "Boost"];
const DONE: [&str; 3] = ["성능 향상됨", "Boosted", "Performance boosted"];
const HOME: [&str; 2] = ["홈", "Home"];

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// 조건이 맞을 때까지 되풀이해서 확인한다
fn wait<T>(limit: Duration, every: Duration, mut f: impl FnMut() -> Option<T>) -> Option<T> {
    let t = Instant::now();
    loop {
        if let Some(v) = f() {
            return Some(v);
        }
        if t.elapsed() >= limit {
            return None;
        }
        thread::sleep(every);
    }
}

unsafe fn press(gentle: bool) -> Result<(), BoostError> {
    if gentle {
        // 타이핑 중에 포커스가 넘어가면 글자가 빠지므로 손이 멈출 때를 기다린다. 1분이 넘으면 그냥 진행한다.
        wait(Duration::from_secs(60), ms(200), || (sys::input_idle_ms() > 1_500).then_some(()));
    }
    let uia: IUIAutomation =
        CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).map_err(|_| BoostError::Find)?;
    let _guard = FocusGuard::start(GetForegroundWindow());

    let win = match manager_window() {
        Some(w) if IsWindowVisible(w).as_bool() => w,
        // 닫혀 있으면 버튼이 아예 보이지 않는다. 연 뒤 바로 최소화해 두면 다음부터는 창이 뜨지 않는다.
        _ => {
            ShellExecuteW(
                None,
                w!("open"),
                w!(r"shell:AppsFolder\Microsoft.MicrosoftPCManager_8wekyb3d8bbwe!App"),
                None,
                None,
                SW_SHOWNORMAL,
            );
            let w =
                wait(Duration::from_secs(15), ms(20), || manager_window().filter(|&w| IsWindowVisible(w).as_bool()))
                    .ok_or(BoostError::Open)?;
            thread::sleep(ms(60));
            let _ = ShowWindow(w, SW_SHOWMINNOACTIVE);
            w
        }
    };

    let button = |names: &[&str]| find(&uia, win, UIA_ButtonControlTypeId, names);
    let mut went_home = false;
    let ready = wait(Duration::from_secs(10), ms(150), || {
        let b = button(&READY);
        if b.is_none() && !went_home {
            // 다른 탭을 보고 있었다면 홈으로 옮긴다
            if let Some(p) = find(&uia, win, UIA_TabItemControlTypeId, &HOME).and_then(|t| {
                t.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId).ok()
            }) {
                went_home = p.Select().is_ok();
            }
        }
        b
    })
    .ok_or(BoostError::Find)?;

    ready
        .GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
        .and_then(|p| p.Invoke())
        .map_err(|_| BoostError::Click)?;
    wait(Duration::from_secs(25), ms(200), || button(&DONE)).map(|_| ()).ok_or(BoostError::Timeout)
}

unsafe fn find(
    uia: &IUIAutomation,
    win: HWND,
    kind: UIA_CONTROLTYPE_ID,
    names: &[&str],
) -> Option<IUIAutomationElement> {
    let cond = uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(kind.0)).ok()?;
    let all = uia.ElementFromHandle(win).ok()?.FindAll(TreeScope_Descendants, &cond).ok()?;
    (0..all.Length().ok()?).filter_map(|i| all.GetElement(i).ok()).find(|e| {
        let name: BSTR = e.CurrentName().unwrap_or_default();
        names.iter().any(|n| name == *n) && e.CurrentIsEnabled().is_ok_and(|b| b.as_bool())
    })
}

/// PC Manager 의 본 창. 닫아도 숨겨진 채 남아 있다.
fn manager_window() -> Option<HWND> {
    unsafe extern "system" fn each(h: HWND, out: LPARAM) -> BOOL {
        // 보조 창이 여러 개라서, 작업 표시줄에 나타나는 창만 고른다
        let main = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_APPWINDOW.0 != 0;
        if main && is_image(h, &[r"\mspcmanager.exe"]) {
            *(out.0 as *mut Option<HWND>) = Some(h);
            return BOOL(0);
        }
        TRUE
    }
    let mut found = None;
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&mut found as *mut _ as isize)) };
    found
}

fn is_image(h: HWND, names: &[&str]) -> bool {
    process::image_path(win::pid_of(h)).is_some_and(|p| names.iter().any(|n| p.ends_with(n)))
}

/// 살아 있는 동안 PC Manager 가 앞으로 나오면 쓰던 창으로 곧바로 되돌린다.
struct FocusGuard {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl FocusGuard {
    fn start(front: HWND) -> Self {
        const THIEVES: [&str; 2] = [r"\mspcmanager.exe", r"\msedgewebview2.exe"];
        let stop = Arc::new(AtomicBool::new(false));
        // PC Manager 를 직접 보고 있었다면 되돌릴 곳이 없다
        if front.is_invalid() || is_image(front, &THIEVES) {
            return FocusGuard { stop, thread: None };
        }
        let (flag, front) = (stop.clone(), front.0 as isize);
        let thread = thread::spawn(move || unsafe {
            let mut front = HWND(front as _);
            let (mut seen, mut thief) = (front, false);
            while !flag.load(Ordering::Relaxed) {
                let now = GetForegroundWindow();
                if now != seen && !now.is_invalid() {
                    seen = now;
                    thief = is_image(now, &THIEVES);
                    if !thief {
                        front = now; // 그 사이 사용자가 직접 다른 창으로 옮겼다
                    }
                }
                if thief && now == seen {
                    give_back(front);
                }
                thread::sleep(ms(4));
            }
        });
        FocusGuard { stop, thread: Some(thread) }
    }
}

impl Drop for FocusGuard {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// 뒤에 있는 프로그램은 원래 앞 창을 바꿀 수 없다. 방금 입력을 보낸 프로그램에는 허용되므로,
/// 아무 움직임도 없는 마우스 입력을 하나 보낸 뒤 바꾼다(PowerToys 와 같은 방법).
///
/// PC Manager 의 입력 스레드에 붙는 방법(AttachThreadInput)은 쓰지 않는다. 부스트하는 동안
/// 그 스레드가 멈춰 있어서 이쪽도 몇 초씩 같이 멈춘다.
unsafe fn give_back(to: HWND) {
    // 자리를 비운 PC 에서는 보내지 않는다. 입력으로 계산돼 화면 잠금·절전이 미뤄질 수 있다.
    if sys::input_idle_ms() < 60_000 {
        SendInput(&[INPUT { r#type: INPUT_MOUSE, ..Default::default() }], size_of::<INPUT>() as i32);
    }
    let _ = SetForegroundWindow(to);
}
