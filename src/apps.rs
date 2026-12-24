//! 지금 돌고 있는 프로그램들을 사람이 아는 앱 이름으로 묶는다.
//!
//! 작업 관리자에 보이는 이름은 대부분 앱이 뒤에서 켜 둔 부품이다. 부품은 그것을 켠 앱의 몫으로 센다.

use crate::sys;
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::path::Path;
use windows::core::{w, BOOL, HSTRING, PCWSTR};
use windows::Wdk::System::SystemInformation::{
    NtQuerySystemInformation, SystemProcessInformation, SYSTEM_INFORMATION_CLASS,
};
use windows::Win32::Foundation::{HWND, LPARAM, UNICODE_STRING};
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::UI::WindowsAndMessaging::*;

/// 주인을 알 수 없는 개발용 부품을 모아 부르는 이름
const TOOLS: &str = "개발 도구";
/// Windows 가 스스로 쓰는 몫. 사람이 쓴 앱이 아니어서 순위에는 넣지 않는다.
pub const WINDOWS: &str = "Windows";

/// 스스로는 앱이 아니라 다른 앱이나 사람이 시킨 일을 하는 프로그램
const HELPERS: &str = "node java javaw python pythonw python3 py ruby php perl deno bun dotnet go cargo rustc javac \
    msbuild make gcc ld esbuild cmd conhost openconsole powershell pwsh sh bash git ssh grep rg find wscript cscript \
    timeout curl tar adb postgres mysqld redis-server nginx wsl";

/// 여기서 켜진 것은 사용자가 직접 켰거나 Windows 가 켠 것이다. 이 위로는 올라가지 않는다.
const ROOTS: [&str; 12] = [
    "explorer",
    "services",
    "svchost",
    "wininit",
    "winlogon",
    "userinit",
    "sihost",
    "csrss",
    "smss",
    "runtimebroker",
    "taskhostw",
    "system",
];

/// 창은 있지만 앱이 아닌 Windows 의 부품
const PARTS: [&str; 7] = [
    "applicationframehost",
    "textinputhost",
    "shellexperiencehost",
    "startmenuexperiencehost",
    "searchhost",
    "lockapp",
    "dwm",
];

/// 파일에 적힌 이름이 없거나 알아보기 어려운 것
const NAMES: [(&str, &str); 8] = [
    ("explorer", "파일 탐색기"),
    ("windowsterminal", "터미널"),
    ("msmpeng", "Windows 보안"),
    ("msedgewebview2", "Microsoft Edge"),
    ("onedrive.sync.service", "Microsoft OneDrive"),
    ("mspcmanager", "PC Manager"),
    ("mspcmanagercore", "PC Manager"),
    ("mspcmanagerservice", "PC Manager"),
];

#[derive(Clone, Default)]
pub struct Process {
    pub pid: u32,
    parent: u32,
    /// 켜진 때. 번호(pid)는 다시 쓰이므로 둘을 함께 봐야 같은 프로그램인지 알 수 있다.
    pub born: i64,
    /// 지금까지 CPU 를 쓴 시간(초)
    pub cpu: f64,
    /// 혼자 쓰고 있는 실제 메모리
    pub memory: u64,
    /// 확장자를 뺀 파일 이름(소문자)
    file: String,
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

/// 제목이 있는 창을 띄워 둔 프로그램들
fn with_window() -> HashSet<u32> {
    unsafe extern "system" fn each(h: HWND, out: LPARAM) -> BOOL {
        if IsWindowVisible(h).as_bool() && GetWindowTextLengthW(h) > 0 && GetWindow(h, GW_OWNER).is_err() {
            (*(out.0 as *mut HashSet<u32>)).insert(sys::window_pid(h));
        }
        true.into()
    }
    let mut all = HashSet::new();
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&mut all as *mut _ as isize)) };
    all
}

/// 누구의 몫인지
enum Owner<'a> {
    App(&'a Process),
    Tools,
}

/// `p` 에서 켠 쪽으로 거슬러 올라가며 주인을 찾는다. 창을 띄운 가장 가까운 앱이 주인이고,
/// 창이 없으면(트레이에만 있는 앱) 맨 처음 켜진 앱이 주인이다.
fn owner<'a>(p: &'a Process, by: &HashMap<u32, &'a Process>, windowed: &HashSet<u32>) -> Owner<'a> {
    let helper = |p: &Process| HELPERS.split_whitespace().any(|h| h == p.file);
    let (mut now, mut first) = (p, None);
    for _ in 0..64 {
        if !helper(now) {
            if windowed.contains(&now.pid) {
                return Owner::App(now);
            }
            first = Some(now);
        }
        match by.get(&now.parent) {
            // 켠 쪽이 이미 꺼졌으면 그 번호를 나중에 켜진 다른 프로그램이 쓰고 있을 수 있다
            Some(up) if up.born <= now.born && up.pid != now.pid && !ROOTS.contains(&up.file.as_str()) => now = up,
            _ => break,
        }
    }
    first.map_or(Owner::Tools, Owner::App)
}

/// 앱 이름을 찾아 준다. 파일에 적힌 이름은 한 번만 읽고 기억한다.
#[derive(Default)]
pub struct Names {
    files: HashMap<String, String>,
    pids: HashMap<u32, String>,
}

impl Names {
    /// 프로그램마다 앱 이름을 붙인다
    pub fn sort(&mut self, all: &[Process]) -> Vec<String> {
        let (by, windowed) = (all.iter().map(|p| (p.pid, p)).collect(), with_window());
        let mut known: HashMap<u32, String> = HashMap::new();
        let names: Vec<String> = all
            .iter()
            .map(|p| match owner(p, &by, &windowed) {
                Owner::Tools => TOOLS.to_string(),
                Owner::App(o) => known.entry(o.pid).or_insert_with(|| self.name(o, windowed.contains(&o.pid))).clone(),
            })
            .collect();
        self.pids = all.iter().map(|p| p.pid).zip(names.iter().cloned()).collect();
        names
    }

    fn name(&mut self, p: &Process, windowed: bool) -> String {
        let file = p.file.as_str();
        // 바탕화면과 작업 표시줄도 탐색기가 그린다. 폴더 창이 있을 때만 앱으로 본다.
        if PARTS.contains(&file) || (file == "explorer" && !windowed) {
            return WINDOWS.into();
        }
        if let Some((_, name)) = NAMES.iter().find(|n| n.0 == file) {
            return name.to_string();
        }
        let Some(path) = path_of(p.pid).filter(|p| windowed || !in_windows(p)) else { return WINDOWS.into() };
        self.files.entry(path).or_insert_with_key(|path| neat(written(&format!(r"\\?\GLOBALROOT{path}")), path)).clone()
    }

    /// 지금 쓰고 있는 앱. 바탕화면이나 작업 표시줄이면 없다.
    pub fn front(&mut self) -> Option<String> {
        if let Some(name) = crate::hooks::front_app() {
            return name;
        }
        let mut class = [0u16; 32];
        let pid = unsafe {
            let h = GetForegroundWindow();
            let n = GetClassNameW(h, &mut class).max(0) as usize;
            match String::from_utf16_lossy(&class[..n]).as_str() {
                "" | "Progman" | "WorkerW" | "Shell_TrayWnd" => return None,
                // 스토어 앱은 Windows 가 만든 틀 안에 진짜 창이 들어 있다
                "ApplicationFrameWindow" => {
                    sys::window_pid(FindWindowExW(Some(h), None, w!("Windows.UI.Core.CoreWindow"), None).unwrap_or(h))
                }
                _ => sys::window_pid(h),
            }
        };
        if !self.pids.contains_key(&pid) {
            self.sort(&processes());
        }
        self.pids.get(&pid).filter(|n| *n != WINDOWS).cloned()
    }
}

/// 실행 파일의 경로(`\Device\HarddiskVolume3\…`). 백신처럼 보호된 프로그램은 열어 볼 수 없어서 번호로 묻는다.
fn path_of(pid: u32) -> Option<String> {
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

/// Windows 폴더에 들어 있는지
fn in_windows(path: &str) -> bool {
    let root = std::env::var("SystemRoot").unwrap_or_default().to_lowercase();
    let folder = root.split_once('\\').map_or("", |r| r.1);
    // 드라이브 글자를 떼고, \Device\HarddiskVolume3\ 다음부터 견준다
    let inside = path.splitn(4, '\\').nth(3).unwrap_or_default().to_lowercase();
    !folder.is_empty() && inside.strip_prefix(folder).is_some_and(|rest| rest.starts_with('\\'))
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

/// 군더더기를 뗀다. 적힌 이름이 없으면 파일 이름을 쓴다.
fn neat(written: Option<String>, path: &str) -> String {
    let file = Path::new(path).file_stem().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
    let mut name = written.unwrap_or(file).replace(['\r', '\n', '\t'], " ").replace(['®', '™'], "");
    for end in [" (GUI launcher)", ".exe"] {
        if let Some(short) = name.strip_suffix(end) {
            name = short.to_string();
        }
    }
    name.trim().chars().take(60).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(pid: u32, parent: u32, born: i64, file: &str) -> Process {
        Process { pid, parent, born, file: file.into(), ..Default::default() }
    }

    fn who(all: &[Process], windowed: &[u32], pid: u32) -> String {
        let by: HashMap<_, _> = all.iter().map(|p| (p.pid, p)).collect();
        match owner(by[&pid], &by, &windowed.iter().copied().collect()) {
            Owner::App(p) => p.file.clone(),
            Owner::Tools => "?".into(),
        }
    }

    #[test]
    fn 부품은_켠_앱의_몫이다() {
        let all = [
            p(1, 0, 0, "explorer"),
            p(10, 1, 1, "editor"),
            p(11, 10, 2, "cmd"),
            p(12, 11, 3, "grep"),
            p(20, 1, 1, "store"),
            p(21, 20, 5, "game"),
            p(22, 21, 6, "crashhandler"),
            p(30, 1, 1, "messenger"),
            p(31, 30, 2, "updater"),
        ];
        let w = [1, 10, 20, 21];
        assert_eq!(who(&all, &w, 12), "editor");
        assert_eq!(who(&all, &w, 21), "game"); // 다른 앱에서 켰어도 창이 있으면 스스로 앱이다
        assert_eq!(who(&all, &w, 22), "game");
        assert_eq!(who(&all, &w, 31), "messenger"); // 트레이에만 있는 앱
        assert_eq!(who(&all, &w, 1), "explorer");
    }

    #[test]
    fn 주인을_모르는_부품은_따로_모은다() {
        // 켠 앱이 꺼지고 그 번호를 나중에 켜진 다른 앱이 쓰는 경우
        let all = [p(1, 0, 0, "explorer"), p(5, 1, 90, "browser"), p(12, 5, 3, "node"), p(13, 12, 4, "java")];
        assert_eq!(who(&all, &[5], 12), "?");
        assert_eq!(who(&all, &[5], 13), "?");
        // 창이 있어도 부품은 앱이 아니다(명령 창)
        assert_eq!(who(&[p(1, 0, 0, "explorer"), p(7, 1, 2, "cmd")], &[7], 7), "?");
        // 서로를 가리키는 이상한 기록에도 멈추지 않는다
        assert_eq!(who(&[p(1, 2, 0, "node"), p(2, 1, 0, "cmd")], &[], 1), "?");
    }

    #[test]
    fn 실제로_돌고_있는_것을_읽는다() {
        let all = processes();
        let me = all.iter().find(|p| p.pid == std::process::id()).unwrap();
        assert!(me.memory > 100_000 && me.memory < 1 << 32, "{}", me.memory);
        assert!(me.born > 0 && me.cpu >= 0.0 && !me.file.is_empty());
        assert_eq!(Names::default().sort(&all).len(), all.len());
        // 서비스와 다른 사람의 화면에서 도는 것은 세지 않는다
        assert!(!all.iter().any(|p| ["services", "lsass", "wininit"].contains(&p.file.as_str())));
    }

    #[test]
    fn 실행_파일에서_이름을_읽는다() {
        let me = path_of(std::process::id()).unwrap();
        assert!(me.starts_with(r"\Device\") && !in_windows(&me), "{me}");
        let explorer = processes().into_iter().find(|p| p.file == "explorer");
        if let Some(path) = explorer.and_then(|p| path_of(p.pid)) {
            assert!(in_windows(&path), "{path}");
            assert!(written(&format!(r"\\?\GLOBALROOT{path}")).is_some(), "{path}");
        }
        assert!(!in_windows(r"\Device\HarddiskVolume3\WindowsApps\x.exe"));
        assert!(!in_windows(r"\Device\HarddiskVolume3\Apps\Windows\x.exe"));
        assert_eq!(path_of(4), None); // Windows 의 속
    }

    #[test]
    fn 이름을_다듬는다() {
        assert_eq!(neat(Some("IntelliJ IDEA (GUI launcher)".into()), r"c:\x\idea64.exe"), "IntelliJ IDEA");
        assert_eq!(neat(Some("Microsoft® Word\n".into()), ""), "Microsoft Word");
        assert_eq!(neat(None, r"C:\Apps\Ego.exe"), "Ego");
    }
}
