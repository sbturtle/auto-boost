//! 지워도 되는 것만 골라 디스크를 비운다.
//!
//! 지우기 전에 셋을 확인한다.
//! 1. 정해진 곳에만 손댄다: 사용자의 임시 폴더, 오류 기록, 브라우저 캐시, 휴지통.
//! 2. 임시 파일은 안에 든 것까지 모두 7일 넘게 쓰지 않은 묶음만 지운다. 폴더에서 오래된 파일만 골라내지 않는다.
//! 3. 하나라도 쓰는 중이면 그 묶음을 통째로 남긴다.

use crate::{hooks, sys, win};
use std::fs::{self, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, SystemTime};

/// 임시 파일을 이만큼 쓰지 않았으면 지워도 된다고 본다
const OLD: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// 지우기 전에 옮겨 두는 이름. 지우다 말고 꺼졌으면 다음에 마저 지운다.
const TRASH: &str = "AutoBoost.trash.";
/// 바깥 폴더 하나에 작업 폴더를 계속 만드는 도구와, 작업 폴더가 있는 깊이. 바깥은 늘 쓰는 중이라 안쪽을 따로 본다.
const NESTS: [(&str, u32); 1] = [("claude", 2)];
/// 브라우저가 언제든 다시 받아 오는 것. 로그인, 방문 기록, 저장한 비밀번호는 다른 곳에 있다.
const CACHES: [&str; 3] = ["Cache", "Code Cache", "GPUCache"];
const BROWSERS: [&str; 4] = [
    r"Google\Chrome\User Data",
    r"Microsoft\Edge\User Data",
    r"Naver\Naver Whale\User Data",
    r"BraveSoftware\Brave-Browser\User Data",
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Temp,
    Reports,
    Browser,
    Bin,
}

impl Kind {
    pub const ALL: [Kind; 4] = [Kind::Temp, Kind::Reports, Kind::Browser, Kind::Bin];
    /// 묻지 않고 알아서 지워도 되는 것
    pub const SAFE: [Kind; 2] = [Kind::Temp, Kind::Reports];
}

/// 비울 수 있는 용량
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Survey {
    /// 아직 쓰는 것까지 합친 임시 파일 전체
    pub temp: u64,
    sizes: [u64; 4],
}

impl Survey {
    pub fn of(&self, kind: Kind) -> u64 {
        self.sizes[kind as usize]
    }
}

/// 정리한 결과
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Swept {
    pub freed: u64,
    /// 쓰는 중이라 남겨 둔 묶음의 수
    pub busy: usize,
}

/// 하나로 보고 통째로 지우거나 남기는 파일이나 폴더
struct Unit {
    path: PathBuf,
    folder: bool,
    size: u64,
    /// 안에 든 것 가운데 가장 나중에 쓴 때
    used: SystemTime,
}

/// 이 계정의 `%LOCALAPPDATA%`. 시험에서는 시험 폴더 안일 때만 돌려준다.
fn home() -> Option<PathBuf> {
    let p = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    (p.is_absolute() && hooks::mine(&p.join("Temp"))).then_some(p)
}

/// 사용자가 임시 폴더를 다른 곳으로 바꿨으면 그곳은 건드리지 않는다. 임시 폴더로만 쓰는 곳인지 알 수 없다.
fn trash_can(home: &Path) -> PathBuf {
    home.join("Temp")
}

fn entries(folder: &Path) -> impl Iterator<Item = fs::DirEntry> {
    fs::read_dir(folder).into_iter().flatten().flatten()
}

/// 묶음들을 `hands` 개의 스레드로 나누어 잰다
fn weigh_all(paths: &[PathBuf], hands: usize) -> Vec<Unit> {
    let next = AtomicUsize::new(0);
    let work =
        || std::iter::from_fn(|| paths.get(next.fetch_add(1, Ordering::Relaxed))).filter_map(|p| weigh(p)).collect();
    std::thread::scope(|s| {
        let others: Vec<_> = (1..hands).map(|_| s.spawn(work)).collect();
        let mine: Vec<Unit> = work();
        others.into_iter().filter_map(|t| t.join().ok()).fold(mine, |mut all, more| {
            all.extend(more);
            all
        })
    })
}

/// 묶음 하나의 용량과 마지막으로 쓴 때. 다른 곳을 가리키는 바로 가기 폴더는 묶음으로 치지 않는다.
fn weigh(path: &Path) -> Option<Unit> {
    let top = fs::symlink_metadata(path).ok()?;
    if top.is_symlink() {
        return None;
    }
    let mut unit = Unit { path: path.into(), folder: top.is_dir(), size: 0, used: SystemTime::UNIX_EPOCH };
    let mut left = vec![];
    let mut count = |path: &dyn Fn() -> PathBuf, m: &fs::Metadata, left: &mut Vec<PathBuf>| {
        // 읽은 때는 파일만 본다. 폴더는 우리가 훑어보기만 해도 읽은 것이 된다.
        let read = if m.is_file() { m.accessed().ok() } else { None };
        for t in [m.created().ok(), m.modified().ok(), read].into_iter().flatten() {
            unit.used = unit.used.max(t);
        }
        if m.is_dir() {
            left.push(path());
        } else if m.is_file() {
            unit.size += m.len();
        }
    };
    count(&|| path.into(), &top, &mut left);
    while let Some(folder) = left.pop() {
        for e in entries(&folder) {
            if let Ok(m) = e.metadata() {
                count(&|| e.path(), &m, &mut left);
            }
        }
    }
    Some(unit)
}

/// 임시 폴더에 든 묶음들
fn temp_units(temp: &Path) -> Vec<PathBuf> {
    let mut all = vec![];
    for e in entries(temp) {
        let name = e.file_name().to_string_lossy().to_lowercase();
        let nest = NESTS.iter().find(|n| n.0 == name && e.file_type().is_ok_and(|t| t.is_dir()));
        let mut folders = vec![e.path()];
        for _ in 0..nest.map_or(0, |n| n.1) {
            folders = folders.iter().flat_map(|f| entries(f)).map(|e| e.path()).collect();
        }
        all.extend(folders);
    }
    all
}

/// 오래 쓰지 않았는지. 지우다 만 것은 언제든 지운다.
fn stale(u: &Unit, now: SystemTime) -> bool {
    let ours = u.path.file_name().is_some_and(|n| n.to_string_lossy().starts_with(TRASH));
    ours || now.duration_since(u.used).is_ok_and(|passed| passed > OLD)
}

fn report_units(home: &Path) -> Vec<PathBuf> {
    let places = ["CrashDumps", r"Microsoft\Windows\WER\ReportArchive", r"Microsoft\Windows\WER\ReportQueue"];
    places.iter().flat_map(|p| entries(&home.join(p))).map(|e| e.path()).collect()
}

fn browser_units(home: &Path) -> Vec<PathBuf> {
    let profiles = BROWSERS.iter().flat_map(|b| entries(&home.join(b))).map(|e| e.path());
    let chromium = profiles.flat_map(|p| CACHES.map(|c| p.join(c)));
    let firefox = entries(&home.join(r"Mozilla\Firefox\Profiles")).map(|e| e.path().join("cache2"));
    chromium.chain(firefox).filter(|p| p.is_dir()).collect()
}

/// 얼마나 비울 수 있는지 잰다. `quiet` 이면 다른 일을 방해하지 않게 천천히 잰다.
pub fn survey(quiet: bool) -> Survey {
    let hands = if quiet { 1 } else { 4 };
    if quiet {
        sys::step_back();
    }
    let mut s = Survey::default();
    let Some(home) = home() else { return s };
    let (now, temp) = (SystemTime::now(), trash_can(&home));
    let sum = |all: &[Unit], old: bool| all.iter().filter(|u| !old || stale(u, now)).map(|u| u.size).sum();
    let units = weigh_all(&temp_units(&temp), hands);
    let shown = std::env::temp_dir();
    let same = fs::canonicalize(&shown).ok() == fs::canonicalize(&temp).ok();
    s.temp = if same { sum(&units, false) } else { weigh(&shown).map_or(0, |u| u.size) };
    s.sizes = [
        sum(&units, true),
        sum(&weigh_all(&report_units(&home), hands), true),
        sum(&weigh_all(&browser_units(&home), hands), false),
        hooks::bin().unwrap_or_else(win::bin_size),
    ];
    s
}

/// 고른 것을 지운다. 되돌릴 수 없다.
pub fn sweep(kinds: &[Kind], quiet: bool) -> Swept {
    if quiet {
        sys::step_back();
    }
    let Some(home) = home() else { return Swept::default() };
    let (now, temp) = (SystemTime::now(), trash_can(&home));
    let mut done = Swept::default();
    for kind in kinds {
        let units = match kind {
            Kind::Temp => temp_units(&temp),
            Kind::Reports => report_units(&home),
            Kind::Browser => browser_units(&home),
            Kind::Bin => {
                let size = hooks::bin().unwrap_or_else(win::bin_size);
                let emptied = hooks::empty_bin().unwrap_or_else(win::empty_bin);
                done.freed += if emptied { size } else { 0 };
                continue;
            }
        };
        let units = weigh_all(&units, if quiet { 1 } else { 4 });
        for u in units.iter().filter(|u| *kind == Kind::Browser || stale(u, now)) {
            match remove(u, &temp) {
                Some(freed) => done.freed += freed,
                None => done.busy += 1,
            }
        }
    }
    done
}

/// 묶음 하나를 지우고 비운 용량을 돌려준다. 쓰는 중이면 건드리지 않고 None.
fn remove(u: &Unit, temp: &Path) -> Option<u64> {
    if in_use(&u.path) {
        return None;
    }
    if !u.folder {
        return fs::remove_file(&u.path).ok().map(|_| u.size);
    }
    // 안의 파일을 누가 열어 두었으면 폴더 이름을 바꿀 수 없다. 이름부터 바꾸면 지우는 사이에 새로 쓰이지도 않는다.
    let id = std::process::id();
    let free = (0..).map(|i| temp.join(format!("{TRASH}{id}.{i}"))).find(|p| !p.exists())?;
    fs::create_dir_all(temp).ok()?;
    fs::rename(&u.path, &free).ok()?;
    match fs::remove_dir_all(&free) {
        Ok(()) => Some(u.size),
        Err(_) => Some(u.size.saturating_sub(weigh(&free).map_or(0, |left| left.size))),
    }
}

/// 안의 파일 가운데 하나라도 쓰는 중인지.
/// 켜져 있는 프로그램의 파일은 폴더 이름을 바꾸는 것만으로는 걸러지지 않는다. 쓰기로 열어 보면 거절당한다.
fn in_use(path: &Path) -> bool {
    let Ok(m) = fs::symlink_metadata(path) else { return true };
    if m.is_dir() {
        return entries(path).any(|e| in_use(&e.path()));
    }
    if !m.is_file() {
        return false;
    }
    if m.permissions().readonly() {
        // 읽기 전용은 늘 거절당해서 알 수 없다. 켜져 있을지 모르는 프로그램이면 남긴다.
        let end = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        return ["exe", "dll", "node", "pyd"].contains(&end.as_str());
    }
    OpenOptions::new().write(true).open(path).is_err()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};

    struct Room(PathBuf);

    impl Room {
        fn new(name: &str) -> Self {
            let root = std::env::temp_dir().join(format!("autoboost-clean-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(root.join("Temp")).unwrap();
            Room(root)
        }
        fn put(&self, name: &str, size: usize) -> PathBuf {
            let p = self.0.join("Temp").join(name);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(&p, vec![7; size]).unwrap();
            p
        }
        /// 지금으로부터 `days` 일이 지났다고 치고 임시 파일을 지운다
        fn sweep(&self, days: u64) -> (u64, usize) {
            let (temp, now) = (self.0.join("Temp"), SystemTime::now() + Duration::from_secs(days * 86_400));
            let units = weigh_all(&temp_units(&temp), 3);
            let all: Vec<_> = units.iter().filter(|u| stale(u, now)).map(|u| remove(u, &temp)).collect();
            (all.iter().flatten().sum(), all.iter().filter(|r| r.is_none()).count())
        }
        fn left(&self) -> Vec<String> {
            let mut all: Vec<_> =
                entries(&self.0.join("Temp")).map(|e| e.file_name().to_string_lossy().to_string()).collect();
            all.sort();
            all
        }
    }

    impl Drop for Room {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// `days` 일 뒤에 쓴 것처럼 만든다
    fn touch(p: &Path, days: u64) {
        let t = SystemTime::now() + Duration::from_secs(days * 86_400);
        OpenOptions::new().write(true).open(p).unwrap().set_modified(t).unwrap();
    }

    #[test]
    fn 오래된_묶음만_통째로_지운다() {
        let r = Room::new("old");
        r.put("a.tmp", 100);
        r.put("old/deep/x", 20);
        r.put("old/y", 3);
        r.put("mixed/old", 5);
        touch(&r.put("mixed/deep/new", 6), 6); // 하나라도 최근에 썼으면 오래된 것까지 남긴다
        assert_eq!(r.sweep(6), (0, 0));
        assert_eq!(r.sweep(8), (123, 0));
        assert_eq!(r.left(), ["mixed"]);
        assert!(r.0.join("Temp/mixed/old").exists());
        assert_eq!(r.sweep(14), (11, 0));
        assert!(r.left().is_empty());
    }

    #[test]
    fn 시계가_거꾸로_가도_지우지_않는다() {
        let r = Room::new("clock");
        touch(&r.put("future", 9), 30);
        assert_eq!(r.sweep(8), (0, 0));
    }

    #[test]
    fn 쓰는_중인_묶음은_하나도_건드리지_않는다() {
        let r = Room::new("busy");
        let (open, _) = (r.put("open/in/log", 10), r.put("open/other", 10));
        let held = fs::File::open(&open).unwrap();
        // 켜져 있는 프로그램
        let exe = r.put("run/bin/tool.exe", 0);
        fs::copy(r"C:\Windows\System32\ping.exe", &exe).unwrap();
        r.put("run/data", 10);
        let mut child = Command::new(&exe)
            .args(["-n", "60", "127.0.0.1"])
            .current_dir(r"C:\")
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        // 그 폴더에서 일하는 중인 프로그램
        fs::create_dir_all(r.0.join("Temp/desk")).unwrap();
        let mut other = Command::new(r"C:\Windows\System32\ping.exe")
            .args(["-n", "60", "127.0.0.1"])
            .current_dir(r.0.join("Temp/desk"))
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        // 켜지자마자는 아직 그 폴더를 잡지 않았다
        std::thread::sleep(Duration::from_millis(500));
        let got = r.sweep(8);
        let kept = r.0.join("Temp/run/data").exists() && r.0.join("Temp/open/other").exists();
        for c in [&mut child, &mut other] {
            c.kill().unwrap();
            c.wait().unwrap();
        }
        drop(held);
        assert_eq!((got, kept), ((0, 3), true));
        assert_eq!(r.left(), ["desk", "open", "run"]);
        assert_eq!(r.sweep(8).1, 0); // 다 쓰고 나면 지운다
        assert!(r.left().is_empty());
    }

    #[test]
    fn 바로_가기가_가리키는_곳은_지우지_않는다() {
        let r = Room::new("link");
        let real = r.0.join("real");
        fs::create_dir_all(&real).unwrap();
        fs::write(real.join("소중한 것"), "x").unwrap();
        r.put("old/file", 4);
        for at in ["Temp/top", "Temp/old/inside"] {
            let at = r.0.join(at.replace('/', "\\"));
            let done = Command::new("cmd").args(["/c", "mklink", "/J"]).arg(&at).arg(&real).output().unwrap();
            assert!(done.status.success() && at.join("소중한 것").exists());
        }
        assert_eq!(r.sweep(8), (4, 0));
        assert_eq!(r.left(), ["top"]);
        assert!(real.join("소중한 것").exists());
    }

    #[test]
    fn 읽기_전용과_지우다_만_것도_지운다() {
        let r = Room::new("rest");
        let p = r.put("git/objects/ab", 8);
        let mut only = fs::metadata(&p).unwrap().permissions();
        only.set_readonly(true);
        fs::set_permissions(&p, only).unwrap();
        r.put(&format!("{TRASH}1.0/x"), 2);
        assert_eq!(r.sweep(0), (2, 0)); // 지우다 만 것은 오래되지 않아도 지운다
        assert_eq!(r.sweep(8), (8, 0));
        assert!(r.left().is_empty());
    }

    #[test]
    fn 작업_폴더는_하나씩_따로_본다() {
        let r = Room::new("nest");
        r.put("claude/proj/one/a", 10);
        touch(&r.put("claude/proj/two/b", 20), 5);
        touch(&r.put("other/proj/two/b", 40), 5);
        r.put("other/proj/one/a", 30);
        assert_eq!(r.sweep(8), (10, 0));
        assert!(r.0.join("Temp/claude/proj/two/b").exists() && r.0.join("Temp/other/proj/one/a").exists());
    }

    /// 이 PC 에서 얼마나 비울 수 있는지 재기만 할 때: cargo test 재_보기 -- --ignored --nocapture
    #[test]
    #[ignore]
    fn 재_보기() {
        let t = std::time::Instant::now();
        println!("{:?} {:?}", survey(false), t.elapsed());
        let t = std::time::Instant::now();
        println!("천천히 {:?} {:?}", survey(true), t.elapsed());
    }
}
