//! 지워도 되는 것만 골라 디스크를 비운다.
//!
//! 지우기 전에 셋을 확인한다.
//! 1. 정해진 곳에만 손댄다: 사용자의 임시 폴더, 오류 기록, 브라우저 캐시, 휴지통. 다른 곳을 가리키는 바로 가기 폴더는 따라가지 않는다.
//!    지우는 동안에는 가는 길의 폴더를 쥐고 있어서 남이 바꿔치기할 수 없다.
//! 2. 임시 파일은 안에 든 것까지 모두 7일 넘게 쓰지 않은 묶음만 지운다. 폴더에서 오래된 파일만 골라내지 않는다.
//! 3. 하나라도 쓰는 중이면 그 묶음을 통째로 남긴다.

use crate::{hooks, sys, win};
use std::fs::{self, File, Metadata, OpenOptions};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, SystemTime};
use windows::Win32::Storage::FileSystem::{
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
};

/// 임시 파일을 이만큼 쓰지 않았으면 지워도 된다고 본다
const OLD: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// 지우기로 한 폴더를 옮겨 두는 우리 폴더. 여기 있는 것은 모두 우리가 옮긴 것이라, 지우다 말고 꺼졌으면 다음에 마저 지운다.
const YARD: &str = r"AutoBoost\trash";
/// 지워도 되는지 마지막으로 보는 동안의 이름. 보다 말고 꺼졌으면 다음에 여느 묶음처럼 다시 살펴본다.
const ASIDE: &str = "AutoBoost.aside.";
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

/// 다른 곳을 가리키는 바로 가기 폴더가 아닌지
fn real(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| !m.is_symlink())
}

/// `home` 에서 `path` 까지 가는 길에 바로 가기 폴더가 하나도 없는지. 있으면 정해진 곳 밖으로 나갈 수 있다.
fn straight(home: &Path, path: &Path) -> bool {
    path.ancestors().take_while(|p| *p != home).all(real)
}

/// 폴더에 든 것들. 바로 가기 폴더에는 들어가지 않는다.
fn entries(folder: &Path) -> impl Iterator<Item = fs::DirEntry> {
    real(folder).then(|| fs::read_dir(folder)).into_iter().flatten().flatten().flatten()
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

/// 마지막으로 쓴 때. 읽은 때는 파일만 본다. 폴더는 우리가 훑어보기만 해도 읽은 것이 된다.
fn used(m: &Metadata) -> SystemTime {
    let read = if m.is_file() { m.accessed().ok() } else { None };
    [m.created().ok(), m.modified().ok(), read].into_iter().flatten().max().unwrap_or(SystemTime::UNIX_EPOCH)
}

/// 묶음 하나의 용량과 마지막으로 쓴 때. 다른 곳을 가리키는 바로 가기 폴더는 묶음으로 치지 않는다.
fn weigh(path: &Path) -> Option<Unit> {
    let top = fs::symlink_metadata(path).ok().filter(|m| !m.is_symlink())?;
    let size = |m: &Metadata| if m.is_file() { m.len() } else { 0 };
    let mut unit = Unit { path: path.into(), size: size(&top), used: used(&top) };
    let mut left = if top.is_dir() { vec![path.to_path_buf()] } else { vec![] };
    while let Some(folder) = left.pop() {
        for e in entries(&folder) {
            let Ok(m) = e.metadata() else { continue };
            unit.size += size(&m);
            unit.used = unit.used.max(used(&m));
            if m.is_dir() {
                left.push(e.path());
            }
        }
    }
    Some(unit)
}

/// 임시 폴더에 든 묶음들
fn temp_units(home: &Path) -> Vec<PathBuf> {
    let (temp, mut all) = (trash_can(home), vec![]);
    for e in entries(&temp).filter(|_| straight(home, &temp)) {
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

/// 오래 쓰지 않았는지
fn stale(used: SystemTime, now: SystemTime) -> bool {
    now.duration_since(used).is_ok_and(|passed| passed > OLD)
}

fn report_units(home: &Path) -> Vec<PathBuf> {
    let places = ["CrashDumps", r"Microsoft\Windows\WER\ReportArchive", r"Microsoft\Windows\WER\ReportQueue"];
    let places = places.iter().map(|p| home.join(p)).filter(|p| straight(home, p));
    places.flat_map(|p| entries(&p)).map(|e| e.path()).collect()
}

fn browser_units(home: &Path) -> Vec<PathBuf> {
    let profiles = BROWSERS.iter().flat_map(|b| entries(&home.join(b))).map(|e| e.path());
    let chromium = profiles.flat_map(|p| CACHES.map(|c| p.join(c)));
    let firefox = entries(&home.join(r"Mozilla\Firefox\Profiles")).map(|e| e.path().join("cache2"));
    chromium.chain(firefox).filter(|p| p.is_dir() && straight(home, p)).collect()
}

/// 지우다 만 것들
fn leftovers(home: &Path) -> Vec<PathBuf> {
    let yard = home.join(YARD);
    let folders = entries(&yard).filter(|e| straight(home, &yard) && e.file_type().is_ok_and(|t| t.is_dir()));
    folders.map(|e| e.path()).collect()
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
    let sum = |all: &[Unit], old: bool| all.iter().filter(|u| !old || stale(u.used, now)).map(|u| u.size).sum();
    let units = weigh_all(&temp_units(&home), hands);
    let shown = fs::canonicalize(std::env::temp_dir()).unwrap_or_default();
    let same = straight(&home, &temp) && fs::canonicalize(&temp).is_ok_and(|t| t == shown);
    s.temp = if same { sum(&units, false) } else { weigh(&shown).map_or(0, |u| u.size) };
    let left: u64 = sum(&weigh_all(&leftovers(&home), hands), false);
    s.temp += left;
    s.sizes = [
        sum(&units, true) + left,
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
    let (now, hands) = (SystemTime::now(), if quiet { 1 } else { 4 });
    let first = Swept { freed: finish(&home), busy: 0 };
    let done = kinds.iter().fold(first, |done, kind| {
        let more = clear(&home, *kind, now, hands);
        Swept { freed: done.freed + more.freed, busy: done.busy + more.busy }
    });
    fold_up(&home);
    done
}

fn clear(home: &Path, kind: Kind, now: SystemTime, hands: usize) -> Swept {
    let mut done = Swept::default();
    let units = match kind {
        Kind::Temp => temp_units(home),
        Kind::Reports => report_units(home),
        Kind::Browser => browser_units(home),
        Kind::Bin => {
            let size = hooks::bin().unwrap_or_else(win::bin_size);
            let emptied = hooks::empty_bin().unwrap_or_else(win::empty_bin);
            done.freed = if emptied { size } else { 0 };
            return done;
        }
    };
    let cache = kind == Kind::Browser;
    let fit = |used| cache || stale(used, now);
    for u in weigh_all(&units, hands).iter().filter(|u| fit(u.used)) {
        match remove(home, &u.path, cache, &fit) {
            Some(freed) => done.freed += freed,
            None => done.busy += 1,
        }
    }
    done
}

/// 지난번에 지우다 만 것을 마저 지우고 비운 용량을 돌려준다
fn finish(home: &Path) -> u64 {
    let freed = leftovers(home).iter().filter_map(|p| Some(erase(p, road(home, p)?))).sum();
    fold_up(home);
    freed
}

/// 다 지웠으면 우리 폴더도 치운다. 남은 것이 있으면 지워지지 않는다.
fn fold_up(home: &Path) {
    let yard = home.join(YARD);
    if straight(home, &yard) {
        let _ = fs::remove_dir(yard);
    }
}

/// 앱을 삭제할 때, 지우다 만 것이 있으면 마저 지운다
pub fn forget() {
    if let Some(home) = home() {
        finish(&home);
    }
}

/// 묶음 하나를 지우고 비운 용량을 돌려준다. 쓰는 중이거나, 마지막으로 쓴 때가 이제 `fit` 에 맞지 않으면 그대로 두고 None.
/// 다른 묶음을 재는 동안 누가 썼을 수 있어서 모두 처음부터 다시 본다.
/// `cache` 이면 언제든 다시 받아 올 수 있는 것이라, 쓰는 중이 아니기만 하면 지운다.
fn remove(home: &Path, path: &Path, cache: bool, fit: &dyn Fn(SystemTime) -> bool) -> Option<u64> {
    let _road = road(home, path)?;
    let m = fs::symlink_metadata(path).ok()?;
    if m.is_file() {
        let held = hold(path)?;
        let same = held.metadata().is_ok_and(|n| n.modified().ok() == m.modified().ok() && n.len() == m.len());
        return (fit(used(&m)) && same && fs::remove_file(path).is_ok()).then_some(m.len());
    }
    let first = Look::at(path)?;
    if !m.is_dir() || !fit(first.used) {
        return None;
    }
    let yard = home.join(YARD);
    fs::create_dir_all(&yard).ok()?;
    let fence = road(home, &yard.join("0"))?;
    // 안의 파일을 누가 열어 두었으면 폴더를 옮길 수 없고, 옮기고 나면 남이 찾아 들어올 수 없다.
    // 그러니 옮긴 뒤에 한 번 더 보면, 옮기기 바로 전에 쓴 것까지 알 수 있다.
    // 보다 말고 꺼지면 캐시는 우리 폴더에 남아 다음에 지워지고, 나머지는 원래 있던 곳 옆에 남아 여느 묶음처럼 다시 살펴본다.
    let aside = if cache { free(&yard, "") } else { free(path.parent()?, ASIDE) };
    fs::rename(path, &aside).ok()?;
    if !Look::at(&aside).is_some_and(|l| cache || l.before.finish() == first.after.finish()) {
        let _ = fs::rename(&aside, path);
        return None;
    }
    let trash = if cache { None } else { Some(free(&yard, "")).filter(|t| fs::rename(&aside, t).is_ok()) };
    Some(erase(&trash.unwrap_or(aside), fence))
}

/// 가는 길을 쥔 채로 폴더를 지우고 비운 용량을 돌려준다
fn erase(path: &Path, _road: Vec<File>) -> u64 {
    let size = || weigh(path).map_or(0, |u| u.size);
    let all = size();
    match fs::remove_dir_all(path) {
        Ok(()) => all,
        Err(_) => all.saturating_sub(size()),
    }
}

/// `folder` 안에서 `mark` 로 시작하는, 아직 없는 이름
fn free(folder: &Path, mark: &str) -> PathBuf {
    let id = std::process::id();
    let mut all = (0u32..).map(|i| folder.join(format!("{mark}{id}.{i}")));
    all.find(|p| fs::symlink_metadata(p).is_err()).unwrap_or_default()
}

/// `home` 에서 `path` 까지 가는 길의 폴더를 바깥쪽부터 쥔다. 바로 가기 폴더가 있으면 None.
/// 쥐고 있는 동안에는 남이 그 폴더를 옮기거나 지우고 바로 가기로 바꿔 놓을 수 없다.
fn road(home: &Path, path: &Path) -> Option<Vec<File>> {
    let mut folders: Vec<&Path> = path.ancestors().skip(1).take_while(|p| *p != home).collect();
    folders.reverse();
    let mut how = OpenOptions::new();
    how.read(true).share_mode(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0);
    how.custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0 | FILE_FLAG_OPEN_REPARSE_POINT.0);
    let real = |f: &File| f.metadata().is_ok_and(|m| m.is_dir());
    folders.into_iter().map(|p| how.open(p).ok().filter(real)).collect()
}

/// 폴더에 든 것을 하나하나 살펴본 것
struct Look {
    /// 가장 나중에 쓴 때
    used: SystemTime,
    /// 이름, 용량, 쓴 때를 모두 한 수로 줄인 것. 쥐어 보기 전과 후를 따로 적는다.
    /// 우리가 쥐어 볼 때 백신이 읽을 수 있어서, 앞서 본 것의 `after` 와 다음에 본 것의 `before` 를 견주어야 그 사이에 남이 쓴 것만 안다.
    before: DefaultHasher,
    after: DefaultHasher,
}

impl Look {
    /// 하나라도 쓰는 중이거나 볼 수 없으면 None
    fn at(path: &Path) -> Option<Look> {
        let new = DefaultHasher::new;
        let mut look = Look { used: SystemTime::UNIX_EPOCH, before: new(), after: new() };
        look.add(path)?;
        Some(look)
    }

    fn add(&mut self, path: &Path) -> Option<()> {
        let before = fs::symlink_metadata(path).ok()?;
        let after = if before.is_file() { hold(path)?.metadata().ok()? } else { before.clone() };
        for (m, sum) in [(&before, &mut self.before), (&after, &mut self.after)] {
            (m.len(), m.created().ok(), m.modified().ok(), used(m)).hash(sum);
        }
        // 쥐는 사이에 고친 것도 쓴 것으로 친다
        self.used = self.used.max(used(&before)).max(after.modified().ok()?);
        if before.is_dir() {
            for e in fs::read_dir(path).ok()? {
                let e = e.ok()?;
                e.file_name().hash(&mut self.before);
                e.file_name().hash(&mut self.after);
                self.add(&e.path())?;
            }
        }
        Some(())
    }
}

/// 아무도 쓰지 않는 파일이면 연다. 쥐고 있는 동안에는 지우는 것 말고는 남이 열 수 없다.
/// 켜져 있는 프로그램의 파일은 쥐고 있는 쪽이 없어도, 쓰기로 열면 거절당한다.
fn hold(path: &Path) -> Option<File> {
    let mut how = OpenOptions::new();
    if fs::symlink_metadata(path).ok()?.permissions().readonly() {
        // 읽기 전용은 쓰기로 열 수 없어서 알 수 없다. 켜져 있을지 모르는 프로그램이면 남긴다.
        let end = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        if ["exe", "dll", "node", "pyd"].contains(&end.as_str()) {
            return None;
        }
        how.read(true);
    } else {
        how.write(true);
    }
    how.share_mode(FILE_SHARE_DELETE.0).open(path).ok()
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
            let done = clear(&self.0, Kind::Temp, SystemTime::now() + Duration::from_secs(days * 86_400), 3);
            (done.freed, done.busy)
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
            point(&r.0.join(at.replace('/', "\\")), &real);
        }
        assert_eq!(r.sweep(8), (4, 0));
        assert_eq!(r.left(), ["top"]);
        assert!(real.join("소중한 것").exists());
    }

    /// `at` 이 `to` 를 가리키는 바로 가기 폴더가 되게 한다
    fn point(at: &Path, to: &Path) {
        fs::create_dir_all(at.parent().unwrap()).unwrap();
        let done = Command::new("cmd").args(["/c", "mklink", "/J"]).arg(at).arg(to).output().unwrap();
        assert!(done.status.success() && at.is_dir());
    }

    #[test]
    fn 가는_길에_바로_가기가_있으면_들어가지_않는다() {
        let r = Room::new("road");
        let real = r.0.join("real");
        let far = SystemTime::now() + Duration::from_secs(30 * 86_400);
        // 임시 폴더의 작업 폴더, 오류 기록, 브라우저 프로필이 저마다 바깥을 가리킨다
        for name in ["one/keep", "ReportQueue/a/keep", "Default/Cache/keep"] {
            fs::create_dir_all(real.join(name).parent().unwrap()).unwrap();
            fs::write(real.join(name), "x").unwrap();
        }
        point(&r.0.join(r"Temp\claude\proj"), &real);
        point(&r.0.join(r"Microsoft\Windows\WER"), &real);
        point(&r.0.join(r"Google\Chrome\User Data"), &real);
        point(&r.0.join(r"Microsoft\Edge\User Data\Default"), &real.join("Default"));
        for kind in [Kind::Temp, Kind::Reports, Kind::Browser] {
            assert_eq!(clear(&r.0, kind, far, 2), Swept::default(), "{kind:?}");
        }
        // 임시 폴더 자체가 바깥을 가리킨다
        fs::remove_dir(r.0.join(r"Temp\claude\proj")).unwrap();
        fs::remove_dir_all(r.0.join("Temp")).unwrap();
        point(&r.0.join("Temp"), &real);
        assert_eq!(clear(&r.0, Kind::Temp, far, 2), Swept::default());
        for name in ["one/keep", "ReportQueue/a/keep", "Default/Cache/keep"] {
            assert!(real.join(name).exists(), "{name}");
        }
        fs::remove_dir(r.0.join("Temp")).unwrap();
    }

    #[test]
    fn 함께_쓰도록_열어_둔_파일도_남긴다() {
        let r = Room::new("share");
        let p = r.put("log.txt", 5);
        // 남이 쓰거나 지워도 된다고 하고 연 것
        let held = OpenOptions::new().read(true).write(true).share_mode(7).open(&p).unwrap();
        assert_eq!(r.sweep(8), (0, 1));
        assert!(p.exists());
        drop(held);
        assert_eq!(r.sweep(8), (5, 0));
    }

    /// 만들고 쓰고 읽은 때를 모두 `days` 일 전으로
    fn age(p: &Path, days: u64) {
        use std::os::windows::fs::FileTimesExt;
        let t = SystemTime::now() - Duration::from_secs(days * 86_400);
        let times = fs::FileTimes::new().set_created(t).set_modified(t).set_accessed(t);
        let mut how = OpenOptions::new();
        how.write(true).custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0).open(p).unwrap().set_times(times).unwrap();
    }

    #[test]
    fn 우리가_살펴본_것은_쓴_것으로_치지_않는다() {
        let r = Room::new("look");
        let file = r.put("folder/in/a", 4);
        for p in [&file, file.parent().unwrap(), &r.0.join("Temp/folder"), &r.put("b", 3)] {
            age(p, 8);
        }
        assert_eq!(r.sweep(0), (7, 0));
        assert!(r.left().is_empty());
    }

    #[test]
    fn 재고_나서_쓰거나_읽은_것이_있으면_남긴다() {
        let r = Room::new("late");
        let temp = r.0.join("Temp");
        let read = |p: &Path| {
            let now = fs::FileTimes::new().set_accessed(SystemTime::now());
            OpenOptions::new().write(true).open(p).unwrap().set_times(now).unwrap();
        };
        let write = |_: &Path| {
            r.put("folder/deep/new", 1);
        };
        for change in [&read as &dyn Fn(&Path), &write] {
            let old = r.put("folder/old", 4);
            age(&old, 8);
            age(&temp.join("folder"), 8);
            // 살펴볼 때는 오래된 것이었는데, 옮기기 바로 전에 누가 읽거나 쓴다
            let fit = |used| {
                let good = stale(used, SystemTime::now());
                change(&old);
                good
            };
            assert_eq!(remove(&r.0, &temp.join("folder"), false, &fit), None);
            assert!(old.exists());
            assert_eq!(r.left(), ["folder"]); // 이름도 처음대로 돌려놓는다
        }
        assert!(temp.join("folder/deep/new").exists());
        // 재는 동안에 읽은 것
        let one = r.put("one", 4);
        age(&one, 8);
        read(&one);
        assert_eq!(remove(&r.0, &one, false, &|used| stale(used, SystemTime::now())), None);
        assert!(one.exists());
    }

    #[test]
    fn 지우는_동안에는_길을_바꿔치기할_수_없다() {
        let r = Room::new("swap");
        let (old, proj) = (r.put("claude/proj/work/a", 4), r.0.join(r"Temp\claude\proj"));
        let away = r.0.join(r"Temp\claude\away");
        let tried = std::cell::Cell::new(false);
        let fit = |_| {
            tried.set(true);
            assert!(fs::rename(&proj, &away).is_err());
            true
        };
        assert_eq!(remove(&r.0, &proj.join("work"), false, &fit), Some(4));
        assert!(tried.get() && !old.exists());
        // 재고 나서 이미 바꿔치기했으면 들어가지 않는다
        let real = r.0.join("real");
        fs::create_dir_all(real.join("work")).unwrap();
        fs::write(real.join("work/keep"), "x").unwrap();
        fs::rename(&proj, &away).unwrap();
        point(&proj, &real);
        for p in ["work", r"work\keep"] {
            assert_eq!(remove(&r.0, &proj.join(p), false, &|_| true), None, "{p}");
        }
        assert!(real.join("work/keep").exists());
    }

    #[test]
    fn 우리가_옮긴_것만_마저_지운다() {
        let r = Room::new("yard");
        let put = |name: &str| {
            let p = r.0.join(name);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(&p, "12").unwrap();
            p
        };
        let chrome = r"Google\Chrome\User Data\Default";
        let named = ["trash.backup", "trash.1.0", "aside.1.0"].map(|n| put(&format!(r"{chrome}\AutoBoost.{n}\x")));
        let (cache, fox) = (put(&format!(r"{chrome}\Cache\x")), put(r"Mozilla\Firefox\Profiles\a\cache2\x"));
        // 옮긴 뒤에 꺼졌다
        let (left, other) = (put(r"AutoBoost\trash\1.0\deep\x"), put(r"AutoBoost\trash\note.txt"));
        assert_eq!(finish(&r.0), 2);
        assert!(!left.exists() && other.exists());
        assert_eq!(clear(&r.0, Kind::Browser, SystemTime::now(), 2), Swept { freed: 4, busy: 0 });
        assert!(!cache.exists() && !fox.exists() && named.iter().all(|p| p.exists()));
        fs::remove_file(other).unwrap();
        assert_eq!(finish(&r.0), 0);
        assert!(!r.0.join(YARD).exists());
        // 우리 폴더가 바깥을 가리키면 아무것도 지우지 않는다
        let (keep, more) = (put(r"real\1.0\keep"), put(r"real\trash\1.0\keep"));
        fs::remove_dir(r.0.join("AutoBoost")).unwrap();
        point(&r.0.join("AutoBoost"), &r.0.join("real"));
        assert!(leftovers(&r.0).is_empty() && finish(&r.0) == 0 && more.exists());
        fs::remove_dir(r.0.join("AutoBoost")).unwrap();
        point(&r.0.join(YARD), &r.0.join("real"));
        assert_eq!(finish(&r.0), 0);
        put(&format!(r"{chrome}\Cache\x"));
        assert_eq!(clear(&r.0, Kind::Browser, SystemTime::now(), 1), Swept { freed: 0, busy: 1 });
        assert!(keep.exists() && cache.exists());
        fs::remove_dir(r.0.join(YARD)).unwrap();
    }

    #[test]
    fn 읽기_전용도_지운다() {
        let r = Room::new("rest");
        let p = r.put("git/objects/ab", 8);
        let mut only = fs::metadata(&p).unwrap().permissions();
        only.set_readonly(true);
        fs::set_permissions(&p, only).unwrap();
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
