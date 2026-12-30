//! 메모리·CPU·시각·레지스트리 같은 Windows 쪽 작은 도우미.

use std::ffi::OsString;
use std::path::{Component, Path, PathBuf, Prefix};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::FILETIME;
use windows::Win32::Globalization::GetUserDefaultUILanguage;
use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, MoveFileExW, MOVE_FILE_FLAGS};
use windows::Win32::System::ProcessStatus::{GetPerformanceInfo, PERFORMANCE_INFORMATION};
use windows::Win32::System::Registry::*;
use windows::Win32::System::SystemInformation::{GetLocalTime, GetTickCount, GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::{
    GetCurrentThread, GetSystemTimes, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN,
};
use windows::Win32::System::WindowsProgramming::{
    QueryUnbiasedInterruptTime, DRIVE_FIXED, DRIVE_RAMDISK, DRIVE_REMOVABLE,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};

/// 날짜·숫자 형식과 별개인 Windows 표시 언어(LANGID).
pub fn ui_language() -> u16 {
    unsafe { GetUserDefaultUILanguage() }
}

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

/// 지금 스레드가 하는 일을 뒤로 미룬다. 파일이 수십만 개여도 다른 일을 방해하지 않는다.
pub fn step_back() {
    let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN) };
}

/// 메모리가 모자랄 때 쓰는 자리(페이징 파일)
pub struct Paging {
    pub size: u64,
    /// 앱들이 쓰겠다고 맡아 둔 메모리가, RAM 과 페이징 파일을 합친 것의 몇 %인지
    pub promised: f64,
}

/// 알 수 없으면 None. 페이징 파일을 꺼 두었으면 크기가 0이다.
pub fn paging() -> Option<Paging> {
    let mut p = PERFORMANCE_INFORMATION::default();
    let size = size_of::<PERFORMANCE_INFORMATION>() as u32;
    if let Some((size, promised)) = crate::hooks::paging() {
        return Some(Paging { size, promised });
    }
    if unsafe { GetPerformanceInfo(&mut p, size) }.is_err() || p.CommitLimit == 0 {
        return None;
    }
    Some(Paging {
        size: (p.CommitLimit.saturating_sub(p.PhysicalTotal) * p.PageSize) as u64,
        promised: p.CommitTotal as f64 * 100.0 / p.CommitLimit as f64,
    })
}

/// Windows 가 설치된 드라이브와 거기 남은 용량
pub fn free_space() -> Option<(char, u64)> {
    let drive = std::env::var("SystemDrive").ok()?.chars().next()?;
    let mut free = 0;
    unsafe { GetDiskFreeSpaceExW(&HSTRING::from(format!(r"{drive}:\")), Some(&mut free), None, None) }.ok()?;
    Some((drive, crate::hooks::free_space().unwrap_or(free)))
}

/// 이름을 바꾼다. `fs::rename` 과 달리 `to` 에 이미 무엇이 있으면 덮어쓰지 않고 false.
pub fn rename_new(from: &Path, to: &Path) -> bool {
    // 260자가 넘는 경로는 앞에 표시를 붙여야 받아 준다. `fs` 의 함수들도 이렇게 한다.
    let long = |path: &Path| {
        let full = std::path::absolute(path).ok()?;
        let disk =
            matches!(full.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)));
        let mut name = OsString::from(if disk { r"\\?\" } else { "" });
        name.push(full);
        Some(HSTRING::from(name))
    };
    let (Some(from), Some(to)) = (long(from), long(to)) else { return false };
    unsafe { MoveFileExW(&from, &to, MOVE_FILE_FLAGS(0)) }.is_ok()
}

/// 이 PC 에 달린 드라이브의 경로인지. 네트워크에 있는 파일은 있는지 물어보는 것만으로 다른 PC 에 접속한다.
pub fn near(path: &Path) -> bool {
    let Some(Component::Prefix(drive)) = path.components().next() else { return false };
    let (Prefix::Disk(letter) | Prefix::VerbatimDisk(letter)) = drive.kind() else { return false };
    let kind = unsafe { GetDriveTypeW(&HSTRING::from(format!(r"{}:\", char::from(letter)))) };
    [DRIVE_FIXED, DRIVE_REMOVABLE, DRIVE_RAMDISK].contains(&kind)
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

impl std::fmt::Display for Date {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.0, self.1, self.2)
    }
}

impl Date {
    /// `2026-01-31` 처럼 적은 것을 읽는다
    pub fn parse(text: &str) -> Option<Self> {
        let n: Vec<u16> = text.split('-').map(|p| p.parse().ok()).collect::<Option<_>>()?;
        let [y, m, d] = n[..] else { return None };
        ((1..=12).contains(&m) && (1..=31).contains(&d)).then_some(Date(y, m, d))
    }

    /// 1970년 1월 1일부터 센 날수
    pub fn number(self) -> i64 {
        let (y, m, d) = (self.0 as i64 - (self.1 <= 2) as i64, self.1 as i64, self.2 as i64);
        // 3월부터 세면 윤일이 맨 끝에 온다
        let days = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
        y * 365 + y / 4 - y / 100 + y / 400 + days - 719_468
    }

    /// `days` 일 뒤의 날짜
    pub fn after(self, days: i64) -> Self {
        // `number` 를 거꾸로 센다. 400년마다 같은 달력이 되풀이된다.
        let all = self.number() + days + 719_468;
        let (ages, left) = (all.div_euclid(146_097), all.rem_euclid(146_097));
        let years = (left - left / 1460 + left / 36_524 - left / 146_096) / 365;
        let left = left - (365 * years + years / 4 - years / 100);
        let month = (5 * left + 2) / 153; // 3월이 0
        let (m, d) = (if month < 10 { month + 3 } else { month - 9 }, left - (153 * month + 2) / 5 + 1);
        Date((ages * 400 + years + (m <= 2) as i64) as u16, m as u16, d as u16)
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
    fn 이_컴퓨터의_드라이브만_가깝다고_본다() {
        assert!(near(Path::new(r"C:\work\a.js")) && near(Path::new(r"\\?\C:\work\a.js")));
        for far in [r"\\pc\share\a.js", r"\\?\UNC\pc\share\a.js", r"\\.\pipe\a", r"work\a.js", r"\work\a.js", ""] {
            assert!(!near(Path::new(far)), "{far}");
        }
    }

    #[test]
    fn 페이징_파일과_남은_용량을_읽는다() {
        let p = paging().unwrap();
        assert!(p.promised > 0.0 && p.promised <= 100.0, "{}", p.promised);
        assert!(free_space().is_some_and(|(drive, free)| drive.is_ascii_alphabetic() && free > 0));
    }
}
