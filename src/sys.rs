//! 메모리·CPU·시각·레지스트리 같은 Windows 쪽 작은 도우미.

use std::path::{Path, PathBuf};
use windows::core::{w, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, FILETIME, HWND};
use windows::Win32::System::Registry::*;
use windows::Win32::System::SystemInformation::{GetLocalTime, GetTickCount, GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::{
    GetCurrentThread, GetSystemTimes, OpenProcess, QueryFullProcessImageNameW, SetThreadPriority, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, THREAD_MODE_BACKGROUND_BEGIN,
};
use windows::Win32::System::WindowsProgramming::QueryUnbiasedInterruptTime;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;

#[derive(Clone, Copy, Default)]
pub struct Memory {
    pub percent: f64,
    pub used: u64,
    pub total: u64,
}

pub fn memory() -> Memory {
    if let Some(percent) = crate::hooks::memory() {
        return Memory { percent, used: (percent * 0.32 * (1u64 << 30) as f64) as u64, total: 32 << 30 };
    }
    let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    if unsafe { GlobalMemoryStatusEx(&mut m) }.is_err() || m.ullTotalPhys == 0 {
        return Memory::default();
    }
    let used = m.ullTotalPhys - m.ullAvailPhys;
    Memory { percent: used as f64 * 100.0 / m.ullTotalPhys as f64, used, total: m.ullTotalPhys }
}

/// CPU 사용률. 앞서 물어본 때부터 지금까지의 평균을 낸다.
#[derive(Default)]
pub struct Cpu {
    at: u64,
    idle: u64,
    all: u64,
    pub percent: Option<f64>,
}

impl Cpu {
    /// 앞서 잰 때부터 `every`ms가 지났으면 다시 잰다. 너무 짧게 재면 값이 크게 튄다.
    pub fn measure(&mut self, every: u64) {
        let now = awake_ms();
        let passed = now - self.at;
        if passed < every {
            return;
        }
        let mut t = [FILETIME::default(); 3];
        let [idle, kernel, user] = &mut t;
        if unsafe { GetSystemTimes(Some(idle), Some(kernel), Some(user)) }.is_err() {
            return;
        }
        let [idle, kernel, user] = t.map(|t| (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64);
        let all = kernel + user; // 쉬는 시간은 kernel 에 들어 있다
        let (rest, whole) = (idle.saturating_sub(self.idle) as f64, all.saturating_sub(self.all) as f64);
        // 창을 닫아 두었다가 열면 오래전 값과 비교하게 되므로 새로 재기 시작한다
        let known = passed < 5_000 && whole > 0.0;
        self.percent = known.then(|| (100.0 - rest * 100.0 / whole).clamp(0.0, 100.0));
        if let Some(fake) = crate::hooks::cpu() {
            self.percent = Some(fake);
        }
        (self.at, self.idle, self.all) = (now, idle, all);
    }
}

/// 임시 파일이 차지하는 용량. 파일이 수십만 개일 수 있어서 다른 일을 방해하지 않게 뒤에서 천천히 센다.
pub fn temp_size() -> u64 {
    let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN) };
    folder_size(&std::env::temp_dir())
}

fn folder_size(root: &Path) -> u64 {
    let (mut size, mut left) = (0, vec![root.to_path_buf()]);
    while let Some(folder) = left.pop() {
        for f in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            // 다른 곳을 가리키는 바로 가기 폴더는 파일도 폴더도 아니어서 따라가지 않는다
            match (f.file_type(), f.metadata()) {
                (Ok(t), _) if t.is_dir() => left.push(f.path()),
                (Ok(t), Ok(m)) if t.is_file() => size += m.len(),
                _ => {}
            }
        }
    }
    size
}

/// PC 가 깨어 있던 시간(ms). 절전 시간은 들어가지 않는다.
pub fn awake_ms() -> u64 {
    let mut t = 0u64;
    let _ = unsafe { QueryUnbiasedInterruptTime(&mut t) };
    t / 10_000
}

/// 키보드나 마우스에 손을 대지 않은 시간
pub fn input_idle_ms() -> u32 {
    let mut i = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    unsafe {
        if !GetLastInputInfo(&mut i).as_bool() {
            return u32::MAX;
        }
        GetTickCount().wrapping_sub(i.dwTime)
    }
}

/// 년, 월, 일
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Date(pub u16, pub u16, pub u16);

impl Date {
    /// 1970년 1월 1일부터 센 날수
    pub fn number(self) -> i64 {
        let (y, m, d) = (self.0 as i64 - (self.1 <= 2) as i64, self.1 as i64, self.2 as i64);
        // 3월부터 세면 윤일이 맨 끝에 온다
        let days = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
        y * 365 + y / 4 - y / 100 + y / 400 + days - 719_468
    }
}

/// 오늘 날짜와 지금 시각. 자정에 어긋나지 않게 한 번에 읽는다.
pub fn date_time() -> (Date, String) {
    let t = unsafe { GetLocalTime() };
    let date = crate::hooks::today().unwrap_or(Date(t.wYear, t.wMonth, t.wDay));
    (date, format!("{:02}:{:02}", t.wHour, t.wMinute))
}

pub fn today() -> Date {
    date_time().0
}

pub fn clock_hhmm() -> String {
    date_time().1
}

pub fn window_pid(hwnd: HWND) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    pid
}

/// 실행 파일 전체 경로(소문자)
pub fn image_path(pid: u32) -> Option<String> {
    Some(image_file(pid)?.to_lowercase())
}

/// 실행 파일 전체 경로
pub fn image_file(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let r = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len);
        let _ = CloseHandle(h);
        r.ok()?;
        Some(String::from_utf16_lossy(&buf[..len as usize]))
    }
}

fn reg_u32(key: PCWSTR, name: PCWSTR) -> Option<u32> {
    let (mut v, mut n) = (0u32, 4u32);
    let r = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, key, name, RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as _), Some(&mut n))
    };
    r.is_ok().then_some(v)
}

fn reg_text(key: PCWSTR, name: PCWSTR) -> Option<String> {
    let raw = reg_bytes(key, name, RRF_RT_REG_SZ)?;
    let wide = raw.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).take_while(|&c| c != 0);
    Some(String::from_utf16_lossy(&wide.collect::<Vec<_>>()))
}

fn reg_bytes(key: PCWSTR, name: PCWSTR, kind: REG_ROUTINE_FLAGS) -> Option<Vec<u8>> {
    let mut buf = vec![0u8; 4096];
    let mut n = buf.len() as u32;
    let r =
        unsafe { RegGetValueW(HKEY_CURRENT_USER, key, name, kind, None, Some(buf.as_mut_ptr() as _), Some(&mut n)) };
    r.is_ok().then(|| {
        buf.truncate(n as usize);
        buf
    })
}

pub fn dark_mode() -> bool {
    if let Some(dark) = crate::hooks::dark() {
        return dark;
    }
    reg_u32(w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"), w!("AppsUseLightTheme")) == Some(0)
}

// --- Windows 시작할 때 함께 켜기 ---

const RUN: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const APPROVED: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run");
/// 시험용 빌드가 사용자의 등록을 건드리지 않게 이름을 나눈다
const NAME: PCWSTR = if cfg!(feature = "test-hooks") { w!("AutoBoost.Test") } else { w!("AutoBoost") };

fn run_command() -> Option<String> {
    let exe: PathBuf = std::env::current_exe().ok()?;
    Some(format!("\"{}\" --tray", exe.display()))
}

/// 시작 프로그램으로 등록된 실행 파일
pub fn startup_file() -> Option<PathBuf> {
    Some(reg_text(RUN, NAME)?.strip_prefix('"')?.strip_suffix("\" --tray")?.into())
}

/// 이 실행 파일이 시작 프로그램으로 등록돼 있고, 작업 관리자에서 "사용 안 함"으로 바꾸지 않았는지
pub fn autostart() -> bool {
    let blocked = reg_bytes(APPROVED, NAME, RRF_RT_REG_BINARY).is_some_and(|b| b.first().is_some_and(|f| f & 1 == 1));
    !blocked && reg_text(RUN, NAME).is_some_and(|c| Some(c) == run_command())
}

pub fn set_autostart(on: bool) {
    unsafe {
        if let (true, Some(cmd)) = (on, run_command()) {
            let wide: Vec<u16> = cmd.encode_utf16().chain([0]).collect();
            let _ = RegSetKeyValueW(
                HKEY_CURRENT_USER,
                RUN,
                NAME,
                REG_SZ.0,
                Some(wide.as_ptr() as _),
                wide.len() as u32 * 2,
            );
        } else {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NAME);
        }
        let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, APPROVED, NAME);
    }
}

/// 어느 실행 파일로 등록했든 지운다
pub fn forget_startup() {
    set_autostart(false);
}

/// 트레이에 아이콘을 띄운 적이 있는 실행 파일. Windows 11 이 아이콘 설정을 기억하려고 적어 둔다.
pub fn tray_files() -> Vec<PathBuf> {
    const SEEN: PCWSTR = w!(r"Control Panel\NotifyIconSettings");
    let (mut root, mut all) = (HKEY::default(), vec![]);
    unsafe {
        if RegOpenKeyExW(HKEY_CURRENT_USER, SEEN, None, KEY_READ, &mut root).is_err() {
            return all;
        }
        let mut name = [0u16; 256];
        while RegEnumKeyW(root, all.len() as u32, Some(&mut name)).is_ok() {
            let key = HSTRING::from(format!(r"{}\{}", SEEN.display(), PCWSTR(name.as_ptr()).display()));
            all.push(reg_text(PCWSTR(key.as_ptr()), w!("ExecutablePath")).unwrap_or_default().into());
        }
        let _ = RegCloseKey(root);
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 폴더_안까지_용량을_센다() {
        let root = std::env::temp_dir().join(format!("autoboost-test-{}", std::process::id()));
        std::fs::create_dir_all(root.join("a/b")).unwrap();
        std::fs::write(root.join("1"), [0; 1000]).unwrap();
        std::fs::write(root.join("a/b/2"), [0; 234]).unwrap();
        assert_eq!(folder_size(&root), 1234);
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(folder_size(&root), 0);
    }
}
