//! 돌고 있는 프로그램을 살펴보고 끝내는 Windows 함수를 안전하게 감싼 것.
//!
//! 번호(pid)로 찾는 함수는 찾지 못하면 None 을 돌려준다. 꺼진 프로그램의 번호는 다른 프로그램이 이어받을 수 있다.

use std::ffi::c_void;
use std::os::windows::io::AsRawHandle;
use std::process::Child;
use windows::core::{HSTRING, PCWSTR, PWSTR};
use windows::Wdk::System::SystemInformation::{
    NtQuerySystemInformation, SystemProcessInformation, SYSTEM_INFORMATION_CLASS,
};
use windows::Win32::Foundation::{CloseHandle, HANDLE, UNICODE_STRING, WAIT_OBJECT_0};
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, TerminateProcess, WaitForInputIdle, WaitForSingleObject,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
};

#[derive(Clone, Default)]
pub struct Process {
    pub pid: u32,
    pub parent: u32,
    /// 켜진 때. 번호(pid)는 다시 쓰이므로 둘을 함께 봐야 같은 프로그램인지 알 수 있다.
    pub born: i64,
    /// 지금까지 CPU 를 쓴 시간(초)
    pub cpu: f64,
    /// 혼자 쓰고 있는 실제 메모리
    pub memory: u64,
    /// 확장자를 뺀 파일 이름(소문자)
    pub file: String,
}

/// 이 계정으로 로그인한 화면에서 돌고 있는 프로그램들. 같은 PC 를 쓰는 다른 사람의 앱과 서비스는 뺀다.
/// 하나씩 열어 보지 않고 한 번에 받아서 수백 개라도 금방 끝난다.
pub fn processes() -> Vec<Process> {
    #[repr(C)]
    struct Entry {
        next: u32,
        threads: u32,
        memory: i64,
        faults: u32,
        most_threads: u32,
        cycles: u64,
        born: i64,
        user: i64,
        kernel: i64,
        name_bytes: u16,
        name_room: u16,
        name: *const u16,
        priority: i32,
        pid: usize,
        parent: usize,
        handles: u32,
        session: u32,
    }
    let mut mine = 0;
    if unsafe { ProcessIdToSessionId(std::process::id(), &mut mine) }.is_err() {
        return vec![];
    }
    let mut buf = vec![0u64; 1 << 16];
    loop {
        let mut need = 0u32;
        let size = (buf.len() * 8) as u32;
        let r = unsafe { NtQuerySystemInformation(SystemProcessInformation, buf.as_mut_ptr() as _, size, &mut need) };
        if r.is_ok() {
            break;
        }
        if need <= size || need > 1 << 28 {
            return vec![];
        }
        buf.resize(need as usize / 8 + (1 << 13), 0); // 다시 묻는 사이에 늘어날 수 있다
    }
    let mut all = vec![];
    let mut at = buf.as_ptr() as *const u8;
    loop {
        let e = unsafe { &*(at as *const Entry) };
        if e.pid != 0 && e.session == mine {
            let name = match e.name.is_null() {
                true => String::new(),
                false => {
                    let wide = unsafe { std::slice::from_raw_parts(e.name, e.name_bytes as usize / 2) };
                    String::from_utf16_lossy(wide).to_lowercase()
                }
            };
            all.push(Process {
                pid: e.pid as u32,
                parent: e.parent as u32,
                born: e.born,
                cpu: (e.user + e.kernel) as f64 / 1e7,
                memory: e.memory.max(0) as u64,
                file: name.strip_suffix(".exe").unwrap_or(&name).to_string(),
            });
        }
        if e.next == 0 {
            return all;
        }
        at = unsafe { at.add(e.next as usize) };
    }
}

/// 실행 파일의 경로(`\Device\HarddiskVolume3\…`). 백신처럼 보호된 프로그램은 열어 볼 수 없어서 번호로 묻는다.
pub fn path_of(pid: u32) -> Option<String> {
    #[repr(C)]
    struct Ask {
        pid: usize,
        name: UNICODE_STRING,
    }
    const PROCESS_PATH: SYSTEM_INFORMATION_CLASS = SYSTEM_INFORMATION_CLASS(88);
    let mut buf = [0u16; 1024];
    let name = UNICODE_STRING { Length: 0, MaximumLength: 2048, Buffer: windows::core::PWSTR(buf.as_mut_ptr()) };
    let mut ask = Ask { pid: pid as usize, name };
    let size = size_of::<Ask>() as u32;
    unsafe { NtQuerySystemInformation(PROCESS_PATH, &mut ask as *mut _ as _, size, &mut 0) }.ok().ok()?;
    // 메모리 압축처럼 Windows 가 속에서 돌리는 것은 경로 대신 이름만 있다
    Some(String::from_utf16_lossy(&buf[..ask.name.Length as usize / 2])).filter(|p| p.starts_with('\\'))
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

/// 실행 파일에 적혀 있는 이름(탐색기 속성의 「파일 설명」)
pub fn written(path: &str) -> Option<String> {
    let path = HSTRING::from(path);
    unsafe {
        let size = GetFileVersionInfoSizeW(&path, None);
        let mut data = vec![0u8; size as usize];
        if size == 0 {
            return None;
        }
        GetFileVersionInfoW(&path, None, size, data.as_mut_ptr() as _).ok()?;
        let query = |what: &str| {
            let (mut at, mut len) = (std::ptr::null_mut::<c_void>(), 0u32);
            let found = VerQueryValueW(data.as_ptr() as _, &HSTRING::from(what), &mut at, &mut len).as_bool();
            (found && len > 0 && !at.is_null()).then_some((at, len as usize))
        };
        let (at, len) = query(r"\VarFileInfo\Translation")?;
        let langs = std::slice::from_raw_parts(at as *const [u16; 2], len / 4);
        langs.iter().find_map(|[lang, page]| {
            ["FileDescription", "ProductName"].iter().find_map(|key| {
                let (at, _) = query(&format!(r"\StringFileInfo\{lang:04x}{page:04x}\{key}"))?;
                let text = PCWSTR(at as _).to_string().ok()?;
                Some(text.trim().to_string()).filter(|t| !t.is_empty())
            })
        })
    }
}

/// 켠 프로그램이 메시지를 기다리는 데까지 갔는지
pub fn ready(new: &Child, ms: u32) -> bool {
    unsafe { WaitForInputIdle(HANDLE(new.as_raw_handle()), ms) == 0 }
}

/// 끝낼 수 있게 열어 둔 프로그램. 쥐고 있는 동안에는 그 번호가 다른 프로그램에 돌아가지 않는다.
pub struct Running(HANDLE);

impl Running {
    pub fn open(pid: u32) -> Option<Self> {
        unsafe { OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_TERMINATE, false, pid) }.ok().map(Running)
    }
    pub fn ends_within(&self, ms: u32) -> bool {
        unsafe { WaitForSingleObject(self.0, ms) == WAIT_OBJECT_0 }
    }
    pub fn kill(&self) {
        let _ = unsafe { TerminateProcess(self.0, 0) };
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}
