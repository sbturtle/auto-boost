//! 돌고 있는 프로그램을 살펴보고 끝내는 Windows 함수를 안전하게 감싼 것.
//!
//! 번호(pid)로 찾는 함수는 찾지 못하면 None 을 돌려준다. 꺼진 프로그램의 번호는 다른 프로그램이 이어받을 수 있다.

use std::ffi::c_void;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::os::windows::io::AsRawHandle;
use std::process::Child;
use windows::core::{HSTRING, PCWSTR, PWSTR};
use windows::Wdk::System::SystemInformation::{
    NtQuerySystemInformation, SystemProcessInformation, SYSTEM_INFORMATION_CLASS,
};
use windows::Wdk::System::Threading::{
    NtQueryInformationProcess, ProcessBasicInformation, ProcessCommandLineInformation,
};
use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, UNICODE_STRING, WAIT_OBJECT_0};
use windows::Win32::NetworkManagement::IpHelper::{
    GetExtendedTcpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCPROW_OWNER_PID, TCP_TABLE_OWNER_PID_LISTENER,
};
use windows::Win32::Networking::WinSock::{AF_INET, AF_INET6};
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, TerminateProcess, WaitForInputIdle, WaitForSingleObject,
    PROCESS_ACCESS_RIGHTS, PROCESS_BASIC_INFORMATION, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, PROCESS_VM_READ,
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
    pub place: Place,
}

/// 어디에서 돌고 있는지
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Place {
    /// 이 계정으로 로그인한 화면
    #[default]
    Mine,
    /// 로그인과 상관없이 Windows 가 켜 두는 서비스
    Service,
    /// 같은 PC 를 쓰는 다른 사람의 화면
    Other,
}

/// 이 계정으로 로그인한 화면에서 돌고 있는 프로그램들. 같은 PC 를 쓰는 다른 사람의 앱과 서비스는 뺀다.
pub fn processes() -> Vec<Process> {
    let mut all = everyone();
    all.retain(|p| p.place == Place::Mine);
    all
}

/// 이 PC 에서 돌고 있는 모든 프로그램. 하나씩 열어 보지 않고 한 번에 받아서 수백 개라도 금방 끝난다.
pub fn everyone() -> Vec<Process> {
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
        if e.pid != 0 {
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
                place: match e.session {
                    s if s == mine => Place::Mine,
                    0 => Place::Service,
                    _ => Place::Other,
                },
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
    let p = Opened::new(pid, PROCESS_QUERY_LIMITED_INFORMATION)?;
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    unsafe { QueryFullProcessImageNameW(p.0, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len) }.ok()?;
    Some(String::from_utf16_lossy(&buf[..len as usize]))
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

/// 다른 프로그램이 접속하기를 기다리는 자리
pub struct Port {
    pub number: u16,
    pub pid: u32,
    /// 어느 주소로 오는 접속을 받는지
    pub at: IpAddr,
}

/// 이 PC 에서 열려 있는 모든 TCP 포트
pub fn ports() -> Vec<Port> {
    let port = |raw: u32| u16::from_be(raw as u16);
    let four = listeners::<MIB_TCPROW_OWNER_PID>(AF_INET.0).into_iter().map(|r| Port {
        number: port(r.dwLocalPort),
        pid: r.dwOwningPid,
        at: Ipv4Addr::from(r.dwLocalAddr.to_ne_bytes()).into(),
    });
    let six = listeners::<MIB_TCP6ROW_OWNER_PID>(AF_INET6.0).into_iter().map(|r| Port {
        number: port(r.dwLocalPort),
        pid: r.dwOwningPid,
        at: Ipv6Addr::from(r.ucLocalAddr).into(),
    });
    four.chain(six).collect()
}

/// `Row` 는 주소 종류(`family`)에 맞는 줄이어야 한다
fn listeners<Row: Copy>(family: u16) -> Vec<Row> {
    let mut buf = vec![0u32; 1 << 12];
    for _ in 0..8 {
        let mut size = (buf.len() * 4) as u32;
        let at = Some(buf.as_mut_ptr() as *mut c_void);
        let r = unsafe { GetExtendedTcpTable(at, &mut size, false, family as u32, TCP_TABLE_OWNER_PID_LISTENER, 0) };
        if r == 0 {
            // 줄의 개수 다음에 줄이 이어진다. 두 가지 줄 모두 4바이트에 맞춰 놓인다.
            let room = (buf.len() * 4 - 4) / size_of::<Row>();
            let count = (buf[0] as usize).min(room);
            let first = buf[1..].as_ptr() as *const Row;
            return (0..count).map(|i| unsafe { first.add(i).read_unaligned() }).collect();
        }
        buf.resize(size as usize / 4 + 256, 0); // 다시 묻는 사이에 늘어날 수 있다
    }
    vec![]
}

/// 프로그램을 켤 때 쓴 명령. 비밀번호가 들어 있을 수 있으므로 어디에도 보이거나 남기지 않고, 종류를 알아보는 데만 쓴다.
pub fn command(pid: u32) -> Option<String> {
    let p = Opened::new(pid, PROCESS_QUERY_LIMITED_INFORMATION)?;
    let mut buf = vec![0u64; 1 << 13]; // 명령은 32,767자까지다
    let size = (buf.len() * 8) as u32;
    unsafe {
        let r = NtQueryInformationProcess(p.0, ProcessCommandLineInformation, buf.as_mut_ptr() as _, size, &mut 0);
        r.ok().ok()?;
        let text = &*(buf.as_ptr() as *const UNICODE_STRING);
        if text.Buffer.is_null() {
            return None;
        }
        Some(String::from_utf16_lossy(std::slice::from_raw_parts(text.Buffer.0, text.Length as usize / 2)))
    }
}

/// 프로그램이 일하고 있는 폴더. Windows 가 알려 주는 함수가 없어서 그 프로그램의 메모리에 적힌 것을 읽는다.
pub fn folder(pid: u32) -> Option<String> {
    let p = Opened::new(pid, PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ)?;
    // 켤 때 받은 값들의 0x38 에 지금 폴더의 길이와 자리가 있다(64비트 Windows)
    let [length, at] = p.read::<2>(p.settings()? + 0x38)?;
    let wide = p.text(at, (length as u16 as usize / 2).min(1024))?;
    Some(String::from_utf16_lossy(&wide).trim_end_matches('\\').to_string()).filter(|f| !f.is_empty())
}

/// 프로그램이 물려받은 환경 변수가 `marks` 가운데 무엇으로 시작하는지. 앞에 있는 것부터 찾는다.
/// 환경 변수에는 비밀번호가 들어 있을 수 있으므로, 맞는지만 알려 주고 읽은 것은 바로 지운다.
pub fn marked(pid: u32, marks: &[&str]) -> Option<usize> {
    let p = Opened::new(pid, PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ)?;
    let settings = p.settings()?;
    // 0x80 에 환경 변수의 자리가, 0x3F0 에 그 크기가 있다
    let ([at], [size]) = (p.read::<1>(settings + 0x80)?, p.read::<1>(settings + 0x3F0)?);
    let mut all = p.text(at, (size as usize / 2).min(1 << 19))?;
    let is = |one: &[u16], mark: &str| {
        one.len() >= mark.len()
            && one.iter().zip(mark.bytes()).all(|(c, m)| u8::try_from(*c).is_ok_and(|c| c.eq_ignore_ascii_case(&m)))
    };
    let found = marks.iter().position(|m| all.split(|c| *c == 0).any(|one| is(one, m)));
    all.fill(0);
    std::hint::black_box(&all); // 다시 쓰지 않는 자리라고 지우기를 건너뛰지 않게 한다
    found
}

/// 프로그램이 켜진 뒤로 지난 시간(초)
pub fn seconds_since(born: i64) -> u64 {
    let now = unsafe { GetSystemTimeAsFileTime() };
    ((ticks(now) - born) / 10_000_000).max(0) as u64
}

fn ticks(t: FILETIME) -> i64 {
    (t.dwHighDateTime as i64) << 32 | t.dwLowDateTime as i64
}

/// 열어 둔 프로그램. 놓으면 닫힌다.
struct Opened(HANDLE);

impl Opened {
    fn new(pid: u32, rights: PROCESS_ACCESS_RIGHTS) -> Option<Self> {
        unsafe { OpenProcess(rights, false, pid) }.ok().map(Opened)
    }

    /// 켤 때 받은 값들이 놓인 자리. PEB 의 0x20 에 적혀 있다(64비트 Windows).
    fn settings(&self) -> Option<usize> {
        let mut basic = PROCESS_BASIC_INFORMATION::default();
        let (to, size) = (&mut basic as *mut _ as _, size_of::<PROCESS_BASIC_INFORMATION>() as u32);
        unsafe { NtQueryInformationProcess(self.0, ProcessBasicInformation, to, size, &mut 0) }.ok().ok()?;
        Some(self.read::<1>(basic.PebBaseAddress as usize + 0x20)?[0] as usize)
    }

    /// `at` 에 놓인 글자 `length` 개
    fn text(&self, at: u64, length: usize) -> Option<Vec<u16>> {
        let mut to = vec![0u16; length];
        unsafe { ReadProcessMemory(self.0, at as _, to.as_mut_ptr() as _, length * 2, None) }.ok()?;
        Some(to)
    }

    fn read<const N: usize>(&self, at: usize) -> Option<[u64; N]> {
        let mut to = [0u64; N];
        unsafe { ReadProcessMemory(self.0, at as _, to.as_mut_ptr() as _, N * 8, None) }.ok()?;
        Some(to)
    }
}

impl Drop for Opened {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// 켠 프로그램이 메시지를 기다리는 데까지 갔는지
pub fn ready(new: &Child, ms: u32) -> bool {
    unsafe { WaitForInputIdle(HANDLE(new.as_raw_handle()), ms) == 0 }
}

/// 끝낼 수 있게 열어 둔 프로그램. 쥐고 있는 동안에는 그 번호가 다른 프로그램에 돌아가지 않는다.
pub struct Running(Opened);

impl Running {
    pub fn open(pid: u32) -> Option<Self> {
        Opened::new(pid, PROCESS_SYNCHRONIZE | PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION).map(Running)
    }
    /// 켜진 때. 여는 사이에 번호의 주인이 바뀌지 않았는지 확인할 때 쓴다.
    pub fn born(&self) -> Option<i64> {
        let mut t = [FILETIME::default(); 4];
        let [born, ended, kernel, user] = &mut t;
        unsafe { GetProcessTimes(self.0 .0, born, ended, kernel, user) }.ok()?;
        Some(ticks(*born))
    }
    pub fn ends_within(&self, ms: u32) -> bool {
        unsafe { WaitForSingleObject(self.0 .0, ms) == WAIT_OBJECT_0 }
    }
    pub fn kill(&self) {
        let _ = unsafe { TerminateProcess(self.0 .0, 0) };
    }
}
