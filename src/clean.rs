//! 지워도 되는 것만 골라 디스크를 비운다.
//!
//! 지우기 전에 셋을 확인한다.
//! 1. 정해진 곳에만 손댄다: 사용자의 임시 폴더, 오류 기록, 브라우저 캐시, 휴지통. 다른 곳을 가리키는 바로 가기 폴더는 따라가지 않는다.
//!    지우는 동안에는 가는 길의 폴더를 쥐고 있어서 남이 바꿔치기할 수 없다.
//! 2. 임시 파일은 안에 든 것까지 모두 정해 둔 동안(`Wait`) 쓰지 않은 묶음만 지운다. 폴더에서 오래된 파일만 골라내지 않는다.
//! 3. 하나라도 쓰는 중이면 그 묶음을 통째로 남긴다.

use crate::{hooks, sys, win};
use std::fs::{self, File, Metadata, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, SystemTime};
use windows::Win32::Storage::FileSystem::{
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
};

/// 지우기 전에 바꿔 두는 이름. 지우다 말고 꺼지면 임시 폴더에 이 이름으로 남아, 다른 임시 파일과 똑같이 오래되면 지워진다.
/// 이름만 보고 우리 것으로 여겨 바로 지우지는 않는다. 사용자가 만든 폴더일 수도 있다.
const ASIDE: &str = "AutoBoost.aside.";
/// 바깥 폴더 하나에 작업 폴더를 계속 만드는 도구와, 작업 폴더가 있는 깊이. 바깥은 늘 쓰는 중이라 안쪽을 따로 본다.
/// 사람의 답을 몇 시간씩 기다리기도 해서, 쉬는 동안 사라지지 않게 적어도 하루는 둔다.
const NESTS: [(&str, u32); 1] = [("claude", 2)];
/// 브라우저가 언제든 다시 받아 오는 것. 로그인, 방문 기록, 저장한 비밀번호는 다른 곳에 있다.
const CACHES: [&str; 3] = ["Cache", "Code Cache", "GPUCache"];
const BROWSERS: [&str; 4] = [
    r"Google\Chrome\User Data",
    r"Microsoft\Edge\User Data",
    r"Naver\Naver Whale\User Data",
    r"BraveSoftware\Brave-Browser\User Data",
];

/// 파일 하나에 드는 품. 훑어보는 것을 1 로 치고, 쓰는 중인지 열어 보는 것과 지우는 것은 걸리는 시간을 재서 견준 값이다.
const OPEN: u64 = 3;
const ERASE: u64 = 8;
/// 지울 때는 옮기기 전과 뒤에 한 번씩 열어 본다
const REMOVE: u64 = OPEN * 2 + ERASE;
/// 휴지통은 Windows 가 비워서 어디까지 했는지 알 수 없다. 다른 것과 함께 비우면 전체의 이만큼(%)으로 친다.
const BIN: u64 = 15;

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

/// 임시 파일을 얼마나 쓰지 않아야 지워도 된다고 볼지. 짧은 것부터 적는다.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Debug)]
pub enum Wait {
    /// 쓰는 중인 것만 빼고 모두. 열어 두지 않고도 이어서 쓰는 프로그램이 있어서, 방금 쓴 것은 쓰는 중으로 본다.
    #[default]
    Hour,
    Day,
    Week,
}

impl Wait {
    pub const ALL: [Wait; 3] = [Wait::Hour, Wait::Day, Wait::Week];

    fn time(self) -> Duration {
        let hours = [1, 24, 7 * 24][self as usize];
        Duration::from_secs(hours * 60 * 60)
    }

    /// 설정 파일에 적는 이름
    pub fn key(self) -> &'static str {
        ["hour", "day", "week"][self as usize]
    }

    /// 화면에서 누를 때마다 바뀌는 차례
    pub fn next(self) -> Wait {
        Wait::ALL[(self as usize + 1) % Wait::ALL.len()]
    }
}

/// 비울 수 있는 용량
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Survey {
    /// 아직 쓰는 것까지 합친 임시 파일 전체
    pub temp: u64,
    /// 그 전체를 잰 곳이 우리가 정리하는 폴더인지. 사용자가 임시 폴더를 옮겼으면 다르다.
    ours: bool,
    sizes: [u64; 4],
    /// 정리하는 데 드는 품
    costs: [u64; 4],
    /// 임시 파일의 용량과 품을 `Wait` 마다 재 둔 것. 기준을 바꿔도 다시 재지 않는다.
    temps: [(u64, u64); 3],
}

impl Survey {
    pub fn of(&self, kind: Kind) -> u64 {
        self.sizes[kind as usize]
    }

    /// 임시 파일의 기준을 `wait` 로 바꾼 값
    pub fn after(mut self, wait: Wait) -> Self {
        (self.sizes[Kind::Temp as usize], self.costs[Kind::Temp as usize]) = self.temps[wait as usize];
        self
    }

    /// 고른 것을 다 정리하는 데 드는 품. 얼마나 걸릴지 짐작할 수 없으면 없다.
    pub fn cost(&self, kinds: &[Kind]) -> Option<u64> {
        let files: u64 = kinds.iter().map(|k| self.costs[*k as usize]).sum();
        let bin = if kinds.contains(&Kind::Bin) { BIN } else { 0 };
        (files > 0).then_some(files * 100 / (100 - bin))
    }

    /// 방금 비운 만큼 뺀다. 다시 재는 데는 시간이 걸려서 그동안 보여 줄 값이다.
    pub fn less(&mut self, done: &[(Kind, Swept)]) {
        for (kind, swept) in done {
            let size = &mut self.sizes[*kind as usize];
            *size = size.saturating_sub(swept.freed);
            if *kind == Kind::Temp {
                for (t, freed) in self.temps.iter_mut().zip(swept.temps) {
                    t.0 = t.0.saturating_sub(freed);
                }
                self.temp = self.temp.saturating_sub(if self.ours { swept.freed } else { 0 });
            }
        }
    }
}

/// 재거나 정리하는 일이 어디까지 갔는지. 일하는 스레드가 적고 창이 읽는다.
#[derive(Default)]
pub struct Meter {
    /// 지금까지 들인 품과, 지금 지우는 묶음을 마쳤을 때의 품, 훑어본 파일의 수
    spent: AtomicU64,
    aim: AtomicU64,
    looked: AtomicU64,
    /// 종류마다 비운 용량
    freed: [AtomicU64; 4],
    /// 지금 정리하는 종류와, 살펴보기를 마치고 지우는 중인지
    now: AtomicUsize,
}

impl Meter {
    pub fn spent(&self) -> u64 {
        self.spent.load(Ordering::Relaxed)
    }

    /// 묶음을 통째로 지우는 동안에는 어디까지 지웠는지 알 수 없다. 다 지우면 어디까지 하게 되는지는 안다.
    pub fn aim(&self) -> u64 {
        self.aim.load(Ordering::Relaxed)
    }

    pub fn looked(&self) -> u64 {
        self.looked.load(Ordering::Relaxed)
    }

    pub fn freed(&self, kind: Kind) -> u64 {
        self.freed[kind as usize].load(Ordering::Relaxed)
    }

    pub fn now(&self) -> (Kind, bool) {
        let now = self.now.load(Ordering::Relaxed);
        (Kind::ALL[now / 2], now % 2 == 1)
    }

    fn turn_to(&self, kind: Kind, erasing: bool) {
        self.now.store(kind as usize * 2 + erasing as usize, Ordering::Relaxed);
    }

    fn look(&self, files: u64) {
        self.looked.fetch_add(files, Ordering::Relaxed);
        self.spent.fetch_add(files, Ordering::Relaxed);
    }

    fn open(&self) {
        self.spent.fetch_add(OPEN, Ordering::Relaxed);
    }
}

/// 정리한 결과
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Swept {
    pub freed: u64,
    /// 쓰는 중이라 남겨 둔 묶음의 수
    pub busy: usize,
    /// 임시 파일에서 비운 용량을 `Wait` 마다 나눈 것. 짧은 기준으로 비운 것이 긴 기준에는 맞지 않을 수 있다.
    temps: [u64; 3],
}

/// 하나로 보고 통째로 지우거나 남기는 파일이나 폴더
struct Unit {
    path: PathBuf,
    size: u64,
    files: u64,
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
fn weigh_all(paths: &[PathBuf], hands: usize, meter: &Meter) -> Vec<Unit> {
    let next = AtomicUsize::new(0);
    let take = || paths.get(next.fetch_add(1, Ordering::Relaxed));
    let work = || std::iter::from_fn(take).filter_map(|p| weigh(p, &|files| meter.look(files))).collect();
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
/// 훑어본 파일의 수를 `seen` 에 조금씩 알린다.
fn weigh(path: &Path, seen: &dyn Fn(u64)) -> Option<Unit> {
    let top = fs::symlink_metadata(path).ok().filter(|m| !m.is_symlink())?;
    let size = |m: &Metadata| if m.is_file() { m.len() } else { 0 };
    let mut unit = Unit { path: path.into(), size: size(&top), files: top.is_file() as u64, used: used(&top) };
    seen(unit.files);
    let mut left = if top.is_dir() { vec![path.to_path_buf()] } else { vec![] };
    while let Some(folder) = left.pop() {
        let mut told = unit.files;
        for e in entries(&folder) {
            let Ok(m) = e.metadata() else { continue };
            unit.size += size(&m);
            unit.used = unit.used.max(used(&m));
            if m.is_dir() {
                left.push(e.path());
            } else {
                unit.files += 1;
            }
            // 파일이 한 폴더에 몰려 있어도 멈춰 보이지 않게 한다
            if unit.files - told >= 200 {
                seen(unit.files - told);
                told = unit.files;
            }
        }
        seen(unit.files - told);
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

/// `wait` 보다 오래 쓰지 않았는지
fn stale(used: SystemTime, now: SystemTime, wait: Wait) -> bool {
    now.duration_since(used).is_ok_and(|passed| passed > wait.time())
}

/// 임시 폴더에 있는 묶음을 얼마나 두고 볼지. 도구가 만든 작업 폴더는 안쪽에 있다.
fn patience(home: &Path, path: &Path, wait: Wait) -> Wait {
    if path.parent() == Some(&trash_can(home)) {
        wait
    } else {
        wait.max(Wait::Day)
    }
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

/// `fit` 에 맞는 묶음들의 용량과, 정리하는 데 드는 품
fn tally(units: &[Unit], fit: impl Fn(&Unit) -> bool) -> (u64, u64) {
    units.iter().fold((0, 0), |(size, cost), u| match fit(u) {
        true => (size + u.size, cost + u.files * (1 + REMOVE)),
        false => (size, cost + u.files),
    })
}

/// 얼마나 비울 수 있는지 잰다. 임시 파일은 `after` 로 기준을 정해야 값이 나온다. `quiet` 이면 다른 일을 방해하지 않게 천천히 잰다.
pub fn survey(quiet: bool, meter: &Meter) -> Survey {
    let hands = if quiet { 1 } else { 4 };
    if quiet {
        sys::step_back();
    }
    let mut s = Survey::default();
    let Some(home) = home() else { return s };
    let (now, temp) = (SystemTime::now(), trash_can(&home));
    let units = weigh_all(&temp_units(&home), hands, meter);
    s.temps = Wait::ALL.map(|w| tally(&units, |u| stale(u.used, now, patience(&home, &u.path, w))));
    let reports = tally(&weigh_all(&report_units(&home), hands, meter), |u| stale(u.used, now, Wait::Week));
    let browser = tally(&weigh_all(&browser_units(&home), hands, meter), |_| true);
    for (kind, found) in [(Kind::Reports, reports), (Kind::Browser, browser)] {
        (s.sizes[kind as usize], s.costs[kind as usize]) = found;
    }
    s.sizes[Kind::Bin as usize] = hooks::bin().unwrap_or_else(win::bin_size);
    let shown = fs::canonicalize(std::env::temp_dir()).unwrap_or_default();
    s.ours = straight(&home, &temp) && fs::canonicalize(&temp).is_ok_and(|t| t == shown);
    let all = || units.iter().map(|u| u.size).sum();
    s.temp = if s.ours { all() } else { weigh(&shown, &|files| meter.look(files)).map_or(0, |u| u.size) };
    s
}

/// 고른 것을 지우고 무엇을 얼마나 비웠는지 돌려준다. 되돌릴 수 없다.
pub fn sweep(kinds: &[Kind], wait: Wait, quiet: bool, meter: &Meter) -> Vec<(Kind, Swept)> {
    if quiet {
        sys::step_back();
    }
    hooks::clog();
    let (home, now, hands) = (home(), SystemTime::now(), if quiet { 1 } else { 4 });
    let clear = |kind| home.as_ref().map_or(Swept::default(), |home| clear(home, kind, wait, now, hands, meter));
    kinds.iter().map(|&kind| (kind, clear(kind))).collect()
}

fn clear(home: &Path, kind: Kind, wait: Wait, now: SystemTime, hands: usize, meter: &Meter) -> Swept {
    let mut done = Swept::default();
    let free = |size| meter.freed[kind as usize].fetch_add(size, Ordering::Relaxed);
    meter.turn_to(kind, kind == Kind::Bin);
    let units = match kind {
        Kind::Temp => temp_units(home),
        Kind::Reports => report_units(home),
        Kind::Browser => browser_units(home),
        Kind::Bin => {
            let size = hooks::bin().unwrap_or_else(win::bin_size);
            let emptied = hooks::empty_bin().unwrap_or_else(win::empty_bin);
            done.freed = if emptied { size } else { 0 };
            free(done.freed);
            return done;
        }
    };
    let fit = |path: &Path, used| match kind {
        Kind::Browser => true,
        Kind::Temp => stale(used, now, patience(home, path, wait)),
        _ => stale(used, now, Wait::Week),
    };
    let units = weigh_all(&units, hands, meter);
    meter.turn_to(kind, true);
    let mut spent = meter.spent();
    for u in units.iter().filter(|u| fit(&u.path, u.used)) {
        spent += u.files * REMOVE;
        meter.aim.store(spent, Ordering::Relaxed);
        match remove(home, &u.path, &|used| fit(&u.path, used), meter) {
            Some(freed) => {
                done.freed += freed;
                free(freed);
                let fits = |w| kind == Kind::Temp && stale(u.used, now, patience(home, &u.path, w));
                Wait::ALL.into_iter().filter(|w| fits(*w)).for_each(|w| done.temps[w as usize] += freed);
            }
            None => done.busy += 1,
        }
        // 열어 보다가 그만두었어도 이 묶음은 끝났다
        meter.spent.store(spent, Ordering::Relaxed);
    }
    done
}

/// 묶음 하나를 지우고 비운 용량을 돌려준다. 쓰는 중이거나, 마지막으로 쓴 때가 이제 `fit` 에 맞지 않으면 그대로 두고 None.
/// 다른 묶음을 재는 동안 누가 썼을 수 있어서 모두 처음부터 다시 본다.
fn remove(home: &Path, path: &Path, fit: &dyn Fn(SystemTime) -> bool, meter: &Meter) -> Option<u64> {
    let _road = road(home, path)?;
    if !real(path) || !idle(path, meter).is_some_and(fit) {
        return None;
    }
    let temp = trash_can(home);
    // 임시 폴더에 있던 것은 그 옆에, 다른 곳에 있던 것은 임시 폴더에 둔다
    let place = if path.starts_with(&temp) { path.parent()? } else { &temp };
    let id = std::process::id();
    let mut names = (0u32..).map(|i| place.join(format!("{ASIDE}{id}.{i}")));
    let aside = names.find(|p| fs::symlink_metadata(p).is_err())?;
    let _ = fs::create_dir(&temp); // 임시 폴더를 다른 곳으로 바꾼 PC에는 없을 수 있다
    let _place = road(home, &aside)?;
    // 폴더는 안의 파일을 누가 열어 두었으면 옮길 수 없고, 무엇이든 옮기고 나면 남이 찾아 들어올 수 없다.
    // 그러니 옮긴 뒤에 한 번 더 보면, 옮기기 바로 전에 쓴 것까지 알 수 있다.
    if !sys::rename_new(path, &aside) {
        return None;
    }
    // 그사이 누가 같은 이름으로 새로 만들었으면 덮어쓰지 않는다. 그때는 옮긴 것도 임시 폴더에 그대로 남는다.
    let back = || {
        sys::rename_new(&aside, path);
        None
    };
    if !idle(&aside, meter).is_some_and(fit) {
        return back();
    }
    let size = || weigh(&aside, &|_| ()).map_or(0, |u| u.size);
    let all = size();
    let folder = fs::symlink_metadata(&aside).is_ok_and(|m| m.is_dir());
    if (if folder { fs::remove_dir_all(&aside) } else { fs::remove_file(&aside) }).is_ok() {
        return Some(all);
    }
    // 하나도 지우지 못했으면 돌려놓고, 지우다 말았으면 지운 만큼만 센다
    match all.saturating_sub(size()) {
        0 => back(),
        freed => Some(freed),
    }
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

/// 안에 든 것 가운데 가장 나중에 쓴 때. 하나라도 쓰는 중이거나 볼 수 없으면 None.
/// 파일은 쥔 채로 보므로, 보는 사이에 남이 쓴 것을 놓치지 않는다.
fn idle(path: &Path, meter: &Meter) -> Option<SystemTime> {
    let m = fs::symlink_metadata(path).ok()?;
    if m.is_file() {
        meter.open();
        return hold(path, &m)?.metadata().ok().map(|m| used(&m));
    }
    let mut last = used(&m);
    if m.is_dir() {
        for e in fs::read_dir(path).ok()? {
            last = last.max(idle(&e.ok()?.path(), meter)?);
        }
    }
    Some(last)
}

/// 아무도 쓰지 않는 파일이면 연다. 쥐고 있는 동안에는 지우는 것 말고는 남이 열 수 없다.
/// 켜져 있는 프로그램의 파일은 쥐고 있는 쪽이 없어도, 쓰기로 열면 거절당한다.
fn hold(path: &Path, m: &Metadata) -> Option<File> {
    let mut how = OpenOptions::new();
    if m.permissions().readonly() {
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
            self.sweep_after(Wait::Week, days * 24 * 60)
        }
        fn sweep_after(&self, wait: Wait, minutes: u64) -> (u64, usize) {
            let now = SystemTime::now() + Duration::from_secs(minutes * 60);
            let done = clear(&self.0, Kind::Temp, wait, now, 3, &Meter::default());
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
    fn 기준을_고르면_그만큼_쓰지_않은_것만_지운다() {
        for (wait, kept, gone) in
            [(Wait::Hour, 59, 61), (Wait::Day, 23 * 60, 25 * 60), (Wait::Week, 167 * 60, 169 * 60)]
        {
            let r = Room::new(wait.key());
            r.put("a.tmp", 10);
            r.put("b/c", 5);
            assert_eq!(r.sweep_after(wait, kept), (0, 0), "{wait:?}");
            assert_eq!(r.sweep_after(wait, gone), (15, 0), "{wait:?}");
        }
    }

    #[test]
    fn 비운_용량을_기준마다_나누어_센다() {
        let r = Room::new("split");
        age(&r.put("weeks", 100), 8);
        age(&r.put("days", 20), 2);
        r.put("claude/project/session/note", 7);
        r.put("hours", 3);
        // 세 시간 뒤: 작업 폴더는 아직 두고, 나머지는 저마다 맞는 기준에만 센다
        let later = SystemTime::now() + Duration::from_secs(3 * 3_600);
        let done = clear(&r.0, Kind::Temp, Wait::Hour, later, 2, &Meter::default());
        assert_eq!(done, Swept { freed: 123, busy: 0, temps: [123, 120, 100] });
    }

    #[test]
    fn 쓰는_중인_것은_기준이_짧아도_남긴다() {
        let r = Room::new("short");
        let held = File::open(r.put("open/log", 10)).unwrap();
        r.put("open/other", 10);
        r.put("free", 3);
        assert_eq!(r.sweep_after(Wait::Hour, 120), (3, 1));
        assert!(r.0.join("Temp/open/other").exists());
        drop(held);
        assert_eq!(r.sweep_after(Wait::Hour, 120), (20, 0));
    }

    #[test]
    fn 도구의_작업_폴더는_적어도_하루는_둔다() {
        let r = Room::new("tools");
        r.put("claude/project/session/note", 10);
        r.put("other/project/session/note", 5);
        assert_eq!(r.sweep_after(Wait::Hour, 23 * 60), (5, 0));
        assert!(r.0.join("Temp/claude/project/session/note").exists());
        assert_eq!(r.sweep_after(Wait::Hour, 25 * 60), (10, 0));
        assert!(r.0.join("Temp/claude/project").exists());
    }

    #[test]
    fn 기준마다_잰_값을_따로_보여_준다() {
        let s = Survey { temps: [(30, 3), (20, 2), (10, 1)], sizes: [0, 5, 0, 0], ..Default::default() };
        let of = |w| (s.after(w).of(Kind::Temp), s.after(w).of(Kind::Reports), s.after(w).cost(&[Kind::Temp]));
        assert_eq!(Wait::ALL.map(of), [(30, 5, Some(3)), (20, 5, Some(2)), (10, 5, Some(1))]);
        let mut s = s.after(Wait::Day);
        // 하루 기준으로 비운 15 가운데 이레가 지난 것은 8 이다
        s.less(&[(Kind::Temp, Swept { freed: 15, temps: [15, 15, 8], ..Default::default() })]);
        assert_eq!(s.of(Kind::Temp), 5);
        assert_eq!(Wait::ALL.map(|w| s.after(w).of(Kind::Temp)), [15, 5, 2]);
        assert_eq!(Wait::ALL.map(Wait::next), [Wait::Day, Wait::Week, Wait::Hour]);
    }

    #[test]
    fn 비운_용량은_잰_곳에서만_뺀다() {
        let done = [(Kind::Temp, Swept { freed: 300, ..Default::default() })];
        for (ours, left) in [(true, 700), (false, 1_000)] {
            let mut s = Survey { temp: 1_000, ours, sizes: [300, 50, 0, 0], ..Default::default() };
            s.less(&done);
            assert_eq!((s.temp, s.of(Kind::Temp), s.of(Kind::Reports)), (left, 0, 50));
        }
    }

    #[test]
    fn 한_폴더에_몰린_파일도_훑는_동안_알린다() {
        let room = Room::new("many");
        for i in 0..450 {
            room.put(&format!(r"many\{i}.tmp"), 1);
        }
        let told = std::cell::RefCell::new(vec![]);
        let unit = weigh(&room.0.join(r"Temp\many"), &|files| told.borrow_mut().push(files)).unwrap();
        assert_eq!((unit.files, unit.size), (450, 450));
        assert_eq!(told.into_inner(), [0, 200, 200, 50]);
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
            assert_eq!(clear(&r.0, kind, Wait::Week, far, 2, &Meter::default()), Swept::default(), "{kind:?}");
        }
        // 임시 폴더 자체가 바깥을 가리킨다
        fs::remove_dir(r.0.join(r"Temp\claude\proj")).unwrap();
        fs::remove_dir_all(r.0.join("Temp")).unwrap();
        point(&r.0.join("Temp"), &real);
        assert_eq!(clear(&r.0, Kind::Temp, Wait::Week, far, 2, &Meter::default()), Swept::default());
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
                if old.exists() {
                    change(&old);
                }
                stale(used, SystemTime::now(), Wait::Week)
            };
            assert_eq!(remove(&r.0, &temp.join("folder"), &fit, &Meter::default()), None);
            assert!(old.exists());
            assert_eq!(r.left(), ["folder"]); // 이름도 처음대로 돌려놓는다
        }
        assert!(temp.join("folder/deep/new").exists());
        // 파일 하나를 살펴본 뒤에 누가 읽거나, 지우고 같은 이름으로 새로 만든다
        for new in [false, true] {
            let one = r.put("one", 4);
            age(&one, 8);
            let fit = |used| {
                if one.exists() && new {
                    fs::remove_file(&one).unwrap();
                    fs::write(&one, "새로 쓴 것").unwrap();
                } else if one.exists() {
                    read(&one);
                }
                stale(used, SystemTime::now(), Wait::Week)
            };
            assert_eq!(remove(&r.0, &one, &fit, &Meter::default()), None);
            assert_eq!(fs::read(&one).unwrap().len() > 4, new);
        }
        assert_eq!(r.left(), ["folder", "one"]);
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
        assert_eq!(remove(&r.0, &proj.join("work"), &fit, &Meter::default()), Some(4));
        assert!(tried.get() && !old.exists());
        // 재고 나서 이미 바꿔치기했으면 들어가지 않는다
        let real = r.0.join("real");
        fs::create_dir_all(real.join("work")).unwrap();
        fs::write(real.join("work/keep"), "x").unwrap();
        fs::rename(&proj, &away).unwrap();
        point(&proj, &real);
        for p in ["work", r"work\keep"] {
            assert_eq!(remove(&r.0, &proj.join(p), &|_| true, &Meter::default()), None, "{p}");
        }
        assert!(real.join("work/keep").exists());
    }

    #[test]
    fn 옮긴_뒤에도_쓰고_있으면_늘_돌려놓는다() {
        let r = Room::new("grow");
        let log = r.put("log", 4);
        let writer = std::cell::RefCell::new(None);
        // 살펴본 뒤에, 옮기거나 지워도 된다고 하고 열어서 계속 쓴다
        let fit = |_| {
            let mut file = OpenOptions::new().append(true).share_mode(7).open(&log).unwrap();
            std::io::Write::write_all(&mut file, b"more").unwrap();
            *writer.borrow_mut() = Some(file);
            true
        };
        assert_eq!(remove(&r.0, &log, &fit, &Meter::default()), None);
        assert_eq!((r.left(), fs::read(&log).unwrap().len()), (vec!["log".to_string()], 8));
    }

    #[test]
    fn 돌려놓을_때_새로_생긴_것을_덮어쓰지_않는다() {
        for folder in [false, true] {
            let r = Room::new(if folder { "over-folder" } else { "over-file" });
            r.put(if folder { "x/old" } else { "x" }, 4);
            let path = r.0.join("Temp").join("x");
            // 옮긴 사이에 같은 이름으로 새로 만든다
            let fit = |_| {
                let moved = !path.exists();
                if moved && folder {
                    fs::create_dir(&path).unwrap();
                } else if moved {
                    fs::write(&path, "새것").unwrap();
                }
                !moved
            };
            assert_eq!(remove(&r.0, &path, &fit, &Meter::default()), None);
            let left = r.left();
            assert!(left.len() == 2 && left[0].starts_with(ASIDE) && left[1] == "x", "{left:?}");
            let old = r.0.join("Temp").join(&left[0]);
            assert_eq!(fs::read(if folder { old.join("old") } else { old }).unwrap(), [7; 4]);
            assert!(if folder { !path.join("old").exists() } else { fs::read(&path).unwrap() == "새것".as_bytes() });
        }
    }

    #[test]
    fn 경로가_길어도_지우고_돌려놓는다() {
        let r = Room::new("long");
        let deep = format!("claude/{}/{}", "가".repeat(120), "나".repeat(120));
        let (one, folder) = (r.put(&"다".repeat(250), 3), r.0.join("Temp").join(&deep));
        r.put(&format!("{deep}/in/x"), 4);
        assert!(one.as_os_str().len() > 260 && folder.as_os_str().len() > 260);
        for path in [&one, &folder] {
            let last = std::cell::Cell::new(true);
            assert_eq!(remove(&r.0, path, &|_| last.replace(false), &Meter::default()), None); // 옮긴 뒤에 쓴 것을 알았다
            assert!(path.exists() && !last.get());
        }
        assert_eq!(r.sweep(8), (7, 0));
        assert!(!one.exists() && !folder.exists());
    }

    #[test]
    fn 이름이_비슷해도_따로_대하지_않는다() {
        let r = Room::new("name");
        let put = |name: &str| {
            let p = r.0.join(name);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(&p, "12").unwrap();
            p
        };
        let chrome = r"Google\Chrome\User Data\Default";
        let theirs = [
            put(&format!(r"{chrome}\AutoBoost.aside.1.0\x")),
            put(r"AutoBoost\trash\backup\x"),
            put(r"Temp\AutoBoost.aside.1.0\x"),
        ];
        let caches = [put(&format!(r"{chrome}\Cache\x")), put(r"Mozilla\Firefox\Profiles\a\cache2\x")];
        let now = SystemTime::now();
        assert_eq!(
            clear(&r.0, Kind::Browser, Wait::Week, now, 2, &Meter::default()),
            Swept { freed: 4, ..Default::default() }
        );
        assert_eq!(clear(&r.0, Kind::Temp, Wait::Week, now, 2, &Meter::default()), Swept::default());
        assert!(theirs.iter().all(|p| p.exists()) && !caches.iter().any(|p| p.exists()));
        // 지우다 말고 꺼져서 남은 것도 오래되면 지운다
        assert_eq!(r.sweep(8), (2, 0));
        assert!(r.left().is_empty() && theirs[0].exists() && theirs[1].exists());
    }

    #[test]
    fn 쓰는_중인_캐시는_제자리에_남긴다() {
        let r = Room::new("cache");
        let cache = r.0.join(r"Google\Chrome\User Data\Default\Cache\in\x");
        fs::create_dir_all(cache.parent().unwrap()).unwrap();
        fs::write(&cache, "12").unwrap();
        let clear = || clear(&r.0, Kind::Browser, Wait::Week, SystemTime::now(), 1, &Meter::default());
        let held = fs::File::open(&cache).unwrap();
        assert_eq!(clear(), Swept { busy: 1, ..Default::default() });
        drop(held);
        // 임시 폴더가 바깥을 가리키면 그리로 옮기지 않는다
        fs::remove_dir(r.0.join("Temp")).unwrap();
        fs::create_dir(r.0.join("real")).unwrap();
        point(&r.0.join("Temp"), &r.0.join("real"));
        assert_eq!(clear(), Swept { busy: 1, ..Default::default() });
        assert!(cache.exists() && r.0.join("real").read_dir().unwrap().next().is_none());
        // 임시 폴더가 없으면 만들어서 쓴다
        fs::remove_dir(r.0.join("Temp")).unwrap();
        assert_eq!(clear(), Swept { freed: 2, ..Default::default() });
        assert!(!cache.exists() && r.left().is_empty());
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
        println!("{:?} {:?}", survey(false, &Meter::default()), t.elapsed());
        let t = std::time::Instant::now();
        println!("천천히 {:?} {:?}", survey(true, &Meter::default()), t.elapsed());
    }
}
