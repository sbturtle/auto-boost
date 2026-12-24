//! 앱을 얼마나 썼는지 하루 단위로 모은다. `%LOCALAPPDATA%\AutoBoost\records\2026-01-31.txt` 처럼 날마다 파일 하나다.
//! 앱 이름과 합계만 남기고, 창 제목이나 연 파일은 보지 않는다. 어디로도 보내지 않는다.

use crate::apps::{Names, WINDOWS};
use crate::hooks;
use crate::process::processes;
use crate::rules::MINUTE;
use crate::sys::{self, Date};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::PathBuf;
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

/// 이만큼 지난 기록은 지운다
const KEEP_DAYS: i64 = 30;
/// 재는 간격
const STEP: u64 = MINUTE / 6;
/// 이만큼 손을 대지 않으면 자리를 비운 것으로 본다
const AWAY: u64 = 5 * 60_000;

/// 무엇으로 줄 세울지
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum By {
    Time,
    Memory,
    Cpu,
}

/// 앱 하나의 하루 합계
#[derive(Clone, Copy, Default, PartialEq, Debug)]
struct Use {
    /// 맨 앞에 두고 쓴 시간(초)
    front: f64,
    /// CPU 를 쓴 시간(초). 코어마다 따로 센다.
    cpu: f64,
    /// 잴 때마다 더한 메모리(MB)
    memory: f64,
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Day {
    pub date: Date,
    /// 메모리를 잰 횟수
    samples: u32,
    /// 그동안 CPU 가 낼 수 있던 시간(초). 코어 수를 곱한 값이다.
    room: f64,
    /// 메모리가 가장 많이 찬 때
    pub peak: Option<(f64, String)>,
    pub boosts: u32,
    /// 부스트한 때(자정부터 몇 분)
    pub boosted: Vec<u16>,
    /// 메모리 사용률(%)의 흐름. 하루를 `SLOT` 분씩 나눈 칸의 번호와, 그 칸에서 가장 높았던 값.
    pub flow: BTreeMap<u16, u8>,
    apps: BTreeMap<String, Use>,
}

/// 흐름 한 칸의 길이(분)
pub const SLOT: u16 = 5;
const DAY: u16 = 24 * 60;

/// "14:20" 이 자정부터 몇 분인지
pub fn minutes(at: &str) -> Option<u16> {
    let (h, m) = at.split_once(':')?;
    let (h, m) = (h.parse::<u16>().ok()?, m.parse::<u16>().ok()?);
    (h < 24 && m < 60).then_some(h * 60 + m)
}

impl Day {
    fn on(date: Date) -> Self {
        Day { date, ..Default::default() }
    }

    /// 적은 것이 하나도 없는지. 앱보다 메모리 최고치나 부스트를 먼저 적을 때도 있다.
    pub fn is_empty(&self) -> bool {
        *self == Day::on(self.date)
    }

    /// 많이 쓴 차례로 `n` 개. 값은 시간(초), 평균 메모리(MB), 평균 CPU(%)다.
    pub fn top(&self, by: By, n: usize) -> Vec<(&str, f64)> {
        let value = |u: &Use| match by {
            By::Time => u.front,
            By::Memory => u.memory / self.samples.max(1) as f64,
            By::Cpu => u.cpu * 100.0 / self.room.max(1e-9),
        };
        let least = if by == By::Cpu { 0.05 } else { 1.0 };
        let mut all: Vec<_> = self.apps.iter().map(|(n, u)| (n.as_str(), value(u))).collect();
        all.retain(|a| a.1 >= least && a.0 != WINDOWS);
        all.sort_by(|a, b| b.1.total_cmp(&a.1));
        all.truncate(n);
        all
    }

    /// 메모리 사용률을 흐름에 더하고, 가장 많이 찬 때를 적는다
    fn fill(&mut self, percent: f64, at: String) {
        if let Some(m) = minutes(&at) {
            let slot = self.flow.entry(m / SLOT).or_default();
            *slot = (*slot).max(percent.round().clamp(0.0, 100.0) as u8);
        }
        if self.peak.as_ref().is_none_or(|p| percent > p.0) {
            self.peak = Some((percent, at));
        }
    }

    fn format(&self) -> String {
        let mut s = format!("samples={}\nroom={:.0}\nboosts={}\n", self.samples, self.room, self.boosts);
        if let Some((percent, at)) = &self.peak {
            s += &format!("peak={percent:.1},{at}\n");
        }
        let line = |name: &str, all: Vec<String>| match all.is_empty() {
            true => String::new(),
            false => format!("{name}={}\n", all.join(" ")),
        };
        s += &line("flow", self.flow.iter().map(|(slot, percent)| format!("{slot}:{percent}")).collect());
        s += &line("boosted", self.boosted.iter().map(u16::to_string).collect());
        for (name, u) in &self.apps {
            s += &format!("app={:.0},{:.1},{:.0},{name}\n", u.front, u.cpu, u.memory);
        }
        s
    }

    /// 모르는 줄과 깨진 줄은 건너뛴다
    fn parse(date: Date, text: &str) -> Self {
        let mut d = Day::on(date);
        let number = |v: &str| v.parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.0);
        for (k, v) in text.lines().filter_map(|l| l.split_once('=')) {
            match k {
                "samples" => d.samples = v.parse().unwrap_or(0),
                "room" => d.room = number(v).unwrap_or(0.0),
                "boosts" => d.boosts = v.parse().unwrap_or(0),
                "peak" => d.peak = v.split_once(',').and_then(|(p, at)| Some((number(p)?, at.to_string()))),
                "flow" => {
                    let one = |w: &str| {
                        let (slot, percent) = w.split_once(':')?;
                        Some((slot.parse::<u16>().ok()?, percent.parse::<u8>().ok()?))
                    };
                    let good = |s: &(u16, u8)| s.0 < DAY / SLOT && s.1 <= 100;
                    d.flow = v.split(' ').filter_map(one).filter(good).collect();
                }
                "boosted" => {
                    d.boosted = v.split(' ').filter_map(|m| m.parse().ok()).filter(|m| *m < DAY).collect();
                }
                "app" => {
                    let mut parts = v.splitn(4, ',');
                    let mut next = || parts.next().and_then(number);
                    if let (Some(front), Some(cpu), Some(memory)) = (next(), next(), next()) {
                        if let Some(name) = parts.next().filter(|n| !n.is_empty()) {
                            d.apps.insert(name.to_string(), Use { front, cpu, memory });
                        }
                    }
                }
                _ => {}
            }
        }
        d
    }

    pub fn load(date: Date) -> Self {
        let text = folder().and_then(|f| fs::read_to_string(f.join(file(date))).ok());
        text.map_or(Day::on(date), |t| Day::parse(date, &t))
    }

    /// 날이 바뀌었으면 저장하고 그날 기록으로 넘어간다. 시간대를 바꾸면 이미 기록한 날로 돌아갈 수도 있다.
    fn turn(&mut self, date: Date) {
        if self.date != date {
            self.save();
            *self = Day::load(date);
        }
    }

    fn save(&self) {
        let Some(f) = folder().filter(|_| !self.is_empty()) else { return };
        let (to, tmp) = (f.join(file(self.date)), f.join(HALF));
        let _ = fs::create_dir_all(&f);
        // 쓰다가 끊겨도 모아 둔 기록이 깨지지 않게 다른 이름으로 쓴 뒤 바꾼다
        if fs::write(&tmp, self.format()).and_then(|_| fs::rename(&tmp, &to)).is_err() {
            hooks::log("record not saved");
            let _ = fs::remove_file(&tmp);
        }
    }
}

/// 다 쓰기 전의 파일
const HALF: &str = "new.tmp";

pub fn folder() -> Option<PathBuf> {
    let f = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("AutoBoost").join("records");
    Some(f).filter(|f| hooks::mine(f))
}

fn file(d: Date) -> String {
    format!("{d}.txt")
}

fn date_of(file: &str) -> Option<Date> {
    Date::parse(file.strip_suffix(".txt")?)
}

/// 기록이 있는 날. 오래된 날부터.
pub fn days() -> Vec<Date> {
    let files = folder().and_then(|f| fs::read_dir(f).ok()).into_iter().flatten().flatten();
    let mut all: Vec<Date> = files.filter_map(|f| date_of(f.file_name().to_str()?)).collect();
    all.sort();
    all
}

/// 오래된 기록을 지운다. 기록을 꺼 두었을 때도 지워야 하므로 모으는 일과 따로 부른다.
pub fn tidy() {
    let (Some(f), today) = (folder(), sys::today().number()) else { return };
    for d in days().into_iter().filter(|d| today - d.number() > KEEP_DAYS) {
        let _ = fs::remove_file(f.join(file(d)));
    }
}

/// 우리가 적은 파일. 다 쓰기 전의 파일도 들어 있다.
pub fn files() -> Vec<PathBuf> {
    let Some(f) = folder() else { return vec![] };
    let names = days().into_iter().map(file).chain([HALF.to_string()]);
    names.map(|n| f.join(n)).filter(|p| p.exists()).collect()
}

/// 기록을 남김없이 지우고, 지우지 못한 파일을 돌려준다. 하나를 못 지워도 나머지는 지운다.
fn erase_all() -> Vec<PathBuf> {
    files().into_iter().filter(|p| fs::remove_file(p).is_err()).collect()
}

// ---------------------------------------------------------------- 모으기

struct Book {
    day: Day,
    /// 지금 모으고 있는 스레드의 차례. 멈추거나 새로 시작하면 바뀌어서, 끝나 가던 스레드가 더 적지 못한다.
    turn: u32,
}

/// 뒤에서 기록을 모은다. 화면은 필요할 때 오늘 치를 베껴 간다.
pub struct Recorder {
    book: Arc<Mutex<Book>>,
    /// 놓으면 스레드가 끝난다
    running: Option<Sender<()>>,
    /// 「모두 지우기」로 지우지 못한 파일
    left: Vec<PathBuf>,
}

impl Recorder {
    pub fn new() -> Self {
        let book = Book { day: Day::load(sys::today()), turn: 0 };
        Recorder { book: Arc::new(Mutex::new(book)), running: None, left: vec![] }
    }

    fn book(&self) -> MutexGuard<'_, Book> {
        self.book.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn start(&mut self) {
        self.stop();
        let (to, from) = channel();
        self.running = Some(to);
        let mut b = self.book();
        b.day = Day::load(sys::today());
        let (book, turn) = (self.book.clone(), b.turn);
        drop(b);
        std::thread::spawn(move || {
            let mut pen = Pen::new();
            for n in 0u64.. {
                if from.recv_timeout(Duration::from_millis(STEP)) != Err(RecvTimeoutError::Timeout) {
                    return;
                }
                let seen = pen.look();
                let mut b = book.lock().unwrap_or_else(|e| e.into_inner());
                if b.turn != turn {
                    return;
                }
                // 그사이 쓴 양은 재기 시작한 날의 몫이다
                let (percent, (date, time)) = seen.write(&mut b.day);
                // 메모리는 잰 날의 몫이다. 재는 사이에 자정이 지났을 수도 있다.
                b.day.turn(date);
                b.day.fill(percent, time);
                b.day.turn(sys::today());
                if n % 30 == 0 {
                    b.day.save();
                }
            }
        });
    }

    /// 그만 모으고 저장한다
    pub fn stop(&mut self) {
        if self.running.take().is_some() {
            let mut b = self.book();
            b.turn += 1;
            b.day.save();
        }
    }

    pub fn save(&self) {
        if self.running.is_some() {
            self.book().day.save();
        }
    }

    pub fn today(&self) -> Day {
        let (b, today) = (self.book(), sys::today());
        // 기록을 꺼 둔 채로 날이 바뀌었을 수 있다
        if b.day.date == today {
            b.day.clone()
        } else {
            Day::load(today)
        }
    }

    pub fn boosted(&self) {
        if self.running.is_some() {
            let (date, time) = sys::date_time();
            let d = &mut self.book().day;
            d.turn(date); // 자정이 막 지났거나, 자는 동안 날이 바뀌었을 수 있다
            d.boosts += 1;
            d.boosted.extend(minutes(&time));
        }
    }

    /// 모아 둔 기록을 모두 지운다. 켜져 있으면 처음부터 다시 모은다.
    pub fn erase(&mut self) {
        let on = self.running.take().is_some();
        let mut b = self.book();
        b.turn += 1;
        let left = erase_all();
        b.day = Day::load(sys::today()); // 지우지 못했으면 아직 남아 있다
        drop(b);
        self.left = left;
        if on {
            self.start();
        }
    }

    /// 「모두 지우기」로 지우지 못한 파일이 남아 있는지
    pub fn stuck(&self) -> bool {
        !self.left.is_empty()
    }

    /// 지우지 못했던 파일이 그사이 지워졌는지 다시 본다
    pub fn recheck(&mut self) {
        self.left.retain(|f| f.exists());
    }
}

/// 재는 데 필요한, 앞서 잰 값
struct Pen {
    names: Names,
    /// 앞서 쟀을 때 프로그램마다 CPU 를 쓴 시간
    cpu: HashMap<(u32, i64), f64>,
    at: u64,
    cores: f64,
}

/// 한 번 재서 더할 값
#[derive(Default)]
struct Seen {
    front: Option<(String, f64)>,
    /// 앱마다 (CPU 초, 메모리 MB)
    apps: HashMap<String, (f64, f64)>,
    room: f64,
    percent: f64,
    /// `percent` 를 잰 날과 시각
    when: (Date, String),
}

impl Pen {
    fn new() -> Self {
        let now = sys::awake_ms();
        let cpu = processes().iter().map(|p| ((p.pid, p.born), p.cpu)).collect();
        let cores = std::thread::available_parallelism().map_or(1.0, |n| n.get() as f64);
        Pen { names: Names::default(), cpu, at: now, cores }
    }

    fn look(&mut self) -> Seen {
        let mut seen = Seen { percent: sys::memory().percent, when: sys::date_time(), ..Default::default() };
        let now = sys::awake_ms();
        let passed = now - std::mem::replace(&mut self.at, now);
        let list = processes();
        for (p, name) in list.iter().zip(self.names.sort(&list)) {
            let a = seen.apps.entry(name).or_default();
            a.0 += (p.cpu - self.cpu.get(&(p.pid, p.born)).unwrap_or(&0.0)).max(0.0);
            a.1 += p.memory as f64 / (1 << 20) as f64;
        }
        self.cpu = list.iter().map(|p| ((p.pid, p.born), p.cpu)).collect();
        seen.room = passed as f64 / 1e3 * self.cores;
        if hooks::many() || (sys::input_idle_ms() as u64) < AWAY {
            // PC 가 멈칫했더라도 두 번 치보다 길게 세지 않는다
            let seconds = passed.min(STEP * 2) as f64 * 60.0 / MINUTE as f64;
            seen.front = self.names.front().map(|n| (n, seconds));
        }
        seen
    }
}

impl Seen {
    /// 쓴 양을 더하고, 메모리 사용률과 그것을 잰 때를 돌려준다
    fn write(self, d: &mut Day) -> (f64, (Date, String)) {
        if let Some((name, seconds)) = self.front {
            d.apps.entry(name).or_default().front += seconds;
        }
        d.samples += 1;
        d.room += self.room;
        for (name, (cpu, memory)) in self.apps {
            let u = d.apps.entry(name).or_default();
            (u.cpu, u.memory) = (u.cpu + cpu, u.memory + memory);
        }
        (self.percent, self.when)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(front: &str, apps: &[(&str, f64, f64)]) -> Seen {
        Seen {
            front: Some((front.into(), 10.0)),
            apps: apps.iter().map(|a| (a.0.into(), (a.1, a.2))).collect(),
            room: 240.0, // 4코어 60초
            ..Default::default()
        }
    }

    #[test]
    fn 하루치를_더해_줄_세운다() {
        let mut d = Day::on(Date(2026, 1, 31));
        seen("브라우저", &[("브라우저", 24.0, 1000.0), ("편집기", 60.0, 300.0)]).write(&mut d);
        seen("브라우저", &[("브라우저", 0.0, 2000.0)]).write(&mut d);
        seen("편집기", &[("브라우저", 0.0, 0.0), (WINDOWS, 90.0, 9000.0)]).write(&mut d);
        assert_eq!(d.top(By::Time, 5), [("브라우저", 20.0), ("편집기", 10.0)]);
        // 꺼져 있던 동안은 0 으로 쳐서 하루 평균을 낸다
        assert_eq!(d.top(By::Memory, 1), [("브라우저", 1000.0)]);
        let cpu = d.top(By::Cpu, 5);
        assert_eq!((cpu[0].0, (cpu[0].1 * 10.0).round()), ("편집기", 83.0)); // 60초 / 720초
        for (percent, at) in [(62.0, "09:00"), (91.0, "14:20"), (91.0, "15:00"), (70.0, "16:00")] {
            d.fill(percent, at.into());
        }
        assert_eq!(d.peak, Some((91.0, "14:20".into())));
        // 흐름은 5분에 한 칸이고, 칸마다 가장 높았던 값을 남긴다
        for (percent, at) in [(71.4, "14:21"), (88.6, "14:24"), (69.0, "14:25")] {
            d.fill(percent, at.into());
        }
        let flow: Vec<_> = d.flow.into_iter().collect();
        assert_eq!(flow, [(108, 62), (172, 91), (173, 69), (180, 91), (192, 70)]);
    }

    #[test]
    fn 저장한_그대로_읽는다() {
        let mut d = Day::on(Date(2026, 1, 31));
        seen("쉼표, 등호= 든 앱", &[("나", 1.5, 20.0)]).write(&mut d);
        d.fill(50.0, "09:00".into());
        d.boosts = 3;
        d.boosted = vec![0, 870, 1439];
        d.fill(3.0, "23:59".into());
        assert_eq!(d.flow.len(), 2);
        assert_eq!(Day::parse(d.date, &d.format()), d);
        assert_eq!(Day::parse(d.date, &Day::on(d.date).format()), Day::on(d.date));
        // 앱을 재기 전에 메모리 최고치나 부스트만 적은 날도 저장할 것이 있다
        assert!(Day::on(d.date).is_empty());
        assert!(!Day { peak: d.peak.clone(), ..Day::on(d.date) }.is_empty());
        assert!(!Day { boosts: 1, ..Day::on(d.date) }.is_empty());
        // 깨진 줄은 버리고 나머지는 살린다
        let bad = "samples=x\napp=1,2\napp=NaN,1,1,가\napp=-3,1,1,나\napp=5,1,1,\napp=5,0,0,다\n쓰레기";
        assert_eq!(Day::parse(d.date, bad).top(By::Time, 5), [("다", 5.0)]);
        let half = Day::parse(d.date, "flow=3:50 288:9 4:101 x:1 5: 6 7:70\nboosted=1440 12 -1 x");
        assert_eq!((half.flow, half.boosted), (BTreeMap::from([(3, 50), (7, 70)]), vec![12]));
        assert_eq!(
            [minutes("00:00"), minutes("23:59"), minutes("24:00"), minutes("9")],
            [Some(0), Some(1439), None, None]
        );
    }

    #[test]
    fn 날짜를_센다() {
        assert_eq!(date_of("2026-01-31.txt"), Some(Date(2026, 1, 31)));
        for bad in ["new.tmp", "2026-13-01.txt", "2026-1.txt", "a-b-c.txt", "2026-01-31-2.txt"] {
            assert_eq!(date_of(bad), None, "{bad}");
        }
        assert_eq!(Date(2026, 1, 1).number() - Date(2025, 12, 31).number(), 1);
        assert_eq!(Date(2028, 3, 1).number() - Date(2028, 2, 28).number(), 2); // 윤년
        assert_eq!(Date(1970, 1, 1).number(), 0);
        assert_eq!(Date(2028, 2, 28).after(2), Date(2028, 3, 1));
        assert_eq!(Date(2026, 12, 30).after(3), Date(2027, 1, 2));
        for n in 0..60_000 {
            assert_eq!(Date(1970, 1, 1).after(n).number(), n);
        }
    }
}
