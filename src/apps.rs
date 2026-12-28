//! 지금 돌고 있는 프로그램들을 사람이 아는 앱 이름으로 묶는다.
//!
//! 작업 관리자에 보이는 이름은 대부분 앱이 뒤에서 켜 둔 부품이다. 부품은 그것을 켠 앱의 몫으로 센다.

use crate::process::{path_of, processes, written, Process};
use crate::win;
use std::collections::{HashMap, HashSet};
use std::path::Path;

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

/// 스스로는 앱이 아닌지
pub fn helper(p: &Process) -> bool {
    HELPERS.split_whitespace().any(|h| h == p.file)
}

/// `p` 를 켠 프로그램. 이미 꺼졌으면 없다.
/// 켠 쪽이 꺼지면 그 번호를 나중에 켜진 다른 프로그램이 쓰고 있을 수 있어서 켜진 때도 견준다.
pub fn parent<'a>(p: &Process, by: &HashMap<u32, &'a Process>) -> Option<&'a Process> {
    by.get(&p.parent).copied().filter(|up| up.born <= p.born && up.pid != p.pid)
}

/// 사용자가 직접 켜거나 Windows 가 켠 것이 갈라져 나오는 뿌리인지
pub fn root(p: &Process) -> bool {
    ROOTS.contains(&p.file.as_str())
}

/// 누구의 몫인지
pub enum Owner<'a> {
    App(&'a Process),
    Tools,
}

/// `p` 에서 켠 쪽으로 거슬러 올라가며 주인을 찾는다. 창을 띄운 가장 가까운 앱이 주인이고,
/// 창이 없으면(트레이에만 있는 앱) 맨 처음 켜진 앱이 주인이다.
pub fn owner<'a>(p: &'a Process, by: &HashMap<u32, &'a Process>, windowed: &HashSet<u32>) -> Owner<'a> {
    let (mut now, mut first) = (p, None);
    for _ in 0..64 {
        if !helper(now) {
            if windowed.contains(&now.pid) {
                return Owner::App(now);
            }
            first = Some(now);
        }
        match parent(now, by) {
            Some(up) if !root(up) => now = up,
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
        let (by, windowed) = (all.iter().map(|p| (p.pid, p)).collect(), win::owners());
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

    /// 앱 하나의 이름
    pub fn name(&mut self, p: &Process, windowed: bool) -> String {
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
        let h = win::front();
        let pid = win::pid_of(match win::class_of(h).as_str() {
            "" | "Progman" | "WorkerW" | "Shell_TrayWnd" => return None,
            // 스토어 앱은 Windows 가 만든 틀 안에 진짜 창이 들어 있다
            "ApplicationFrameWindow" => win::child(h, "Windows.UI.Core.CoreWindow").unwrap_or(h),
            _ => h,
        });
        if !self.pids.contains_key(&pid) {
            self.sort(&processes());
        }
        self.pids.get(&pid).filter(|n| *n != WINDOWS).cloned()
    }
}

/// 지금 메모리를 많이 쓰는 앱을 찾는다. 앱 이름은 한 번 읽고 기억한다.
#[derive(Default)]
pub struct Eaters {
    names: Names,
}

impl Eaters {
    /// 많이 쓰는 차례로 `n` 개. Windows 가 스스로 쓰는 몫은 뺀다.
    pub fn look(&mut self, n: usize) -> Vec<(String, u64)> {
        let mut all = crate::hooks::eaters().unwrap_or_else(|| {
            let list = processes();
            let mut sum: HashMap<String, u64> = HashMap::new();
            for (p, name) in list.iter().zip(self.names.sort(&list)) {
                *sum.entry(name).or_default() += p.memory;
            }
            sum.into_iter().collect()
        });
        all.retain(|a| a.0 != WINDOWS && a.1 > 0);
        all.sort_by(|a, b| (b.1, &a.0).cmp(&(a.1, &b.0)));
        all.truncate(n);
        all
    }
}

/// Windows 폴더에 들어 있는지
fn in_windows(path: &str) -> bool {
    let root = std::env::var("SystemRoot").unwrap_or_default().to_lowercase();
    let folder = root.split_once('\\').map_or("", |r| r.1);
    // 드라이브 글자를 떼고, \Device\HarddiskVolume3\ 다음부터 견준다
    let inside = path.splitn(4, '\\').nth(3).unwrap_or_default().to_lowercase();
    !folder.is_empty() && inside.strip_prefix(folder).is_some_and(|rest| rest.starts_with('\\'))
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
