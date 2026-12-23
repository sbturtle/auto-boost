//! 메모리·시각·레지스트리 같은 Windows 쪽 작은 도우미.

use std::path::PathBuf;
use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND};
use windows::Win32::System::Registry::*;
use windows::Win32::System::SystemInformation::{GetLocalTime, GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::System::WindowsProgramming::QueryUnbiasedInterruptTime;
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

/// PC 가 깨어 있던 시간(ms). 절전 시간은 들어가지 않는다.
pub fn awake_ms() -> u64 {
    let mut t = 0u64;
    let _ = unsafe { QueryUnbiasedInterruptTime(&mut t) };
    t / 10_000
}

pub fn clock_hhmm() -> String {
    let t = unsafe { GetLocalTime() };
    format!("{:02}:{:02}", t.wHour, t.wMinute)
}

pub fn window_pid(hwnd: HWND) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    pid
}

/// 실행 파일 전체 경로(소문자)
pub fn image_path(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let r = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len);
        let _ = CloseHandle(h);
        r.ok()?;
        Some(String::from_utf16_lossy(&buf[..len as usize]).to_lowercase())
    }
}

fn reg_u32(key: PCWSTR, name: PCWSTR) -> Option<u32> {
    let (mut v, mut n) = (0u32, 4u32);
    let r = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, key, name, RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as _), Some(&mut n))
    };
    r.is_ok().then_some(v)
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

/// 이 실행 파일이 시작 프로그램으로 등록돼 있고, 작업 관리자에서 "사용 안 함"으로 바꾸지 않았는지
pub fn autostart() -> bool {
    let Some(raw) = reg_bytes(RUN, NAME, RRF_RT_REG_SZ) else {
        return false;
    };
    let wide: Vec<u16> =
        raw.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).take_while(|&c| c != 0).collect();
    let blocked = reg_bytes(APPROVED, NAME, RRF_RT_REG_BINARY).is_some_and(|b| b.first().is_some_and(|f| f & 1 == 1));
    !blocked && Some(String::from_utf16_lossy(&wide)) == run_command()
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
