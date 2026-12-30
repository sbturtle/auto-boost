//! 창과 트레이 메뉴. 상태(App)는 창 스레드에서만 만지고, 정리 작업만 다른 스레드에서 돈다.
//! 창의 배치와 그리기는 `ui/view.rs`, 물과 거기에 뜬 캐릭터는 `ui/tank.rs`, 작은 위젯은 `ui/widget.rs` 에 있다.
//! 화면은 저마다 파일이 하나씩이다: 홈 `home`, 로컬 서버 `servers`, 디스크 정리 `clean`(물길은 `lane`), 앱 기록 `page`,
//! 설정 `options`, 위젯 꾸미기 `looks`. 화면을 고르는 탭은 `tabs`.

mod clean;
mod home;
mod lane;
mod looks;
mod options;
mod page;
mod servers;
mod tabs;
mod tank;
mod view;
mod water;
mod widget;

use crate::apps::Eaters;
use crate::boost::{self, Method, Outcome};
use crate::clean::{Kind, Survey, Swept};
use crate::gfx::{Buffer, Gfx, Rect};
use crate::hooks;
use crate::i18n::{Lang, Language};
use crate::icon::Level;
use crate::pet::{Actor, Look, Pet};
use crate::picture::{Picture, Taken};
use crate::record::{self, By, Recorder};
use crate::rules::{Field, Verdict, Watch, MINUTE, SETTLE};
use crate::servers::{Finder, Seen, Server, Stopped};
use crate::settings::{Settings, WIDGET_SIZE};
use crate::sys::{self, Cpu, Memory};
use crate::tray::{Sizes, Tray};
use crate::update::{self, Found, Version};
use crate::win::{self, Cursor, Message};
use clean::Clean;
use home::Home;
use looks::{host, TINT_COUNT};
use page::Page;
use servers::Servers;
use std::cell::RefCell;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};
use view::{pop_at, H, PERCENT, W};
use water::{near, Stir, Water};
use widget::{beside, overlap, Widget};
use windows::core::Result;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::HMONITOR;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::NIN_SELECT;
use windows::Win32::UI::WindowsAndMessaging::*;

pub use view::{Theme, WHITE};

pub const CLASS: &str = "AutoBoostWindow";
pub const WM_APP_SHOW: u32 = WM_APP + 1;
const WM_APP_TRAY: u32 = WM_APP + 2;
/// 트레이에서 띄운 알림을 눌렀다
const NIN_BALLOONUSERCLICK: u32 = WM_USER + 5;
const WM_APP_NEWS: u32 = WM_APP + 3;
const WM_APP_ROOM: u32 = WM_APP + 4;
const WM_APP_ASK: u32 = WM_APP + 5;

// 타이머
const TICK: usize = 1; // 창이나 위젯이 보일 때 1초마다 숫자 갱신
const CHECK: usize = 2; // 다음 확인 시각
const FRAME: usize = 3; // 물결·스위치가 움직이는 동안
const REPEAT: usize = 4; // −/+ 를 누르고 있을 때
const SAVE: usize = 5; // 설정 저장(연속 변경은 한 번으로 모은다)
const TRAY: usize = 6; // 트레이 등록 재시도
const UPDATE: usize = 7; // 새 버전 확인
const TIDY: usize = 8; // 오래된 앱 기록과 임시 파일 지우기

/// 메뉴에서 위젯 크기를 고르는 번호. 여기부터 하나씩 늘어난다.
const SIZE_ID: usize = 10;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Ctl {
    Minimize,
    Close,
    Power,
    /// 바꿀 수 있는 값. `Threshold` 는 수조의 기준선 손잡이다.
    Value(Field),
    Slow,
    Stop,
    Now,
    Language(Language),
    Quiet,
    Manager,
    Widget,
    Autostart,
    Update,
    /// 트레이 아이콘의 물 높이와, 부스트로 안 풀릴 때의 알림
    Gauge,
    Warn,
    /// 맨 아래에서 화면을 고르는 탭
    Tab(Sheet),
    // 홈에서 다른 화면으로 가는 줄
    ToServers,
    ToSettings,
    // 앞뒤로 넘기기(앱 기록, 서버)
    Older,
    Newer,
    // 서버 화면. 몇 번째 줄인지로 적는다.
    Visit(usize),
    Halt(usize),
    // 정리 화면
    Sweep,
    /// 임시 파일을 얼마나 쓰지 않아야 지울지
    Wait,
    Pick(Kind),
    /// 부스트할 때 임시 파일도 정리하기
    Along,
    /// 며칠마다 알아서 정리하기
    Tidy,
    Startup,
    Storage,
    // 앱 기록 화면
    Rank(By),
    Record,
    Erase,
    /// 위젯 꾸미기 화면을 열고, 거기서 설정으로 돌아온다
    Looks,
    Back,
    // 위젯 꾸미기 화면. 색과 크기는 몇 번째 칸인지로 적는다.
    Pet(Pet),
    Tint(usize),
    Size(usize),
    // 값을 눌렀을 때 뜨는 조절 판
    Minus,
    Plus,
    Entry,
}

impl Ctl {
    /// 정리 화면에 있는 것인지
    fn cleans(self) -> bool {
        use Ctl::*;
        matches!(self, Sweep | Wait | Pick(_) | Along | Tidy | Startup | Storage)
    }
}

/// 누를 수 있는 것들. Tab 으로 옮겨 다니는 순서이기도 하다. 지금 화면에 없는 것은 `enabled` 가 걸러 낸다.
fn controls() -> impl Iterator<Item = Ctl> {
    let home = [Ctl::Power, Ctl::Value(Field::Threshold), Ctl::Now, Ctl::ToServers, Ctl::ToSettings];
    let turn = [Ctl::Back, Ctl::Older, Ctl::Newer];
    let servers = (0..servers::SHOWN).flat_map(|i| [Ctl::Visit(i), Ctl::Halt(i)]);
    let clean = [Ctl::Sweep, Ctl::Wait].into_iter().chain(Kind::ALL.map(Ctl::Pick));
    let clean = clean.chain([Ctl::Along, Ctl::Tidy, Ctl::Startup, Ctl::Storage]);
    let page = [By::Time, By::Memory, By::Cpu].map(Ctl::Rank).into_iter().chain([Ctl::Erase, Ctl::Record]);
    let options = Language::ALL.map(Ctl::Language).into_iter().chain([
        Ctl::Value(Field::Every),
        Ctl::Value(Field::SlowAfter),
        Ctl::Value(Field::SlowEvery),
        Ctl::Slow,
        Ctl::Value(Field::StopAfter),
        Ctl::Stop,
        Ctl::Quiet,
        Ctl::Manager,
    ]);
    let looks = Pet::ALL.map(Ctl::Pet).into_iter().chain((0..TINT_COUNT).map(Ctl::Tint));
    let looks = looks.chain((0..widget::SIZE_COUNT).map(Ctl::Size));
    let last = [Ctl::Looks, Ctl::Widget, Ctl::Autostart, Ctl::Update, Ctl::Gauge, Ctl::Warn];
    let all = home.into_iter().chain(turn).chain(servers).chain(clean).chain(page).chain(options).chain(looks);
    all.chain(last).chain(Sheet::TABS.map(Ctl::Tab))
}

// ---------------------------------------------------------------- 상태

/// 판에 나온 화면
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Sheet {
    Home,
    Servers,
    Clean,
    Records,
    Settings,
    /// 설정 안에서 연다
    Looks,
}

/// 열려 있는 조절 판
struct Edit {
    field: Field,
    /// 판의 자리. 기준선은 값에 따라 움직이지만, 누르던 −/+ 가 달아나지 않게 판은 열린 자리에 둔다.
    at: Rect,
    /// 아직 아무것도 치지 않았으면 None(원래 값이 통째로 선택된 상태)
    typed: Option<String>,
}

/// 기준선을 끄는 중
struct Drag {
    from_y: f32,
    from: u32,
    moved: bool,
}

/// 다른 스레드에서 끝난 일
enum News {
    /// 부스트한 결과와, 알아서 한 것인지
    Boosted(Outcome, bool),
    Found(Option<Found>),
    /// 비울 수 있는 용량과, 몇 번째로 잰 것인지
    Weighed(Survey, u32),
    /// 정리한 결과와, 알아서 조용히 한 것인지
    Swept(Vec<(Kind, Swept)>, bool),
    Picture(Taken),
    Servers(Box<Finder>, Seen),
    Eaters(Box<Eaters>, Vec<(String, u64)>),
    /// 부스트한 뒤의 사용률과, 그때 메모리를 많이 쓰던 앱
    Stuck(f64, Vec<(String, u64)>),
    Stopped(Server, Stopped),
    Switched(bool),
}

/// 새 버전이 어떻게 됐는지
#[derive(Clone, Copy, PartialEq)]
enum Update {
    Unknown,
    Latest,
    /// 확인하지 못했다
    Failed,
    /// 바꿔 봤지만 제대로 뜨지 않아 되돌렸다
    Reverted,
    /// 받아 두었다. 창이 닫히면 바꾼다.
    Ready(Version),
    /// 새 프로그램을 켜는 중. 제대로 뜨면 이 프로그램은 끝난다.
    Switching,
}

struct App {
    hwnd: HWND,
    dpi: u32,
    s: Settings,
    lang: Lang,
    watch: Option<Watch>,
    /// 오래 잠잠해서 스스로 꺼진 시각
    stopped_at: Option<String>,
    boosting: bool,
    last: Option<(String, Outcome)>,
    /// 마지막 부스트가 끝난 때(PC 가 깨어 있던 시간)
    boosted_at: u64,
    mem: Memory,
    cpu: Cpu,
    recorder: Recorder,
    sheet: Sheet,
    /// 판이 올라온 만큼(0=홈, 1=다른 화면)과, 탭에서 고른 곳을 알리는 바탕의 자리
    raised: f32,
    tab_at: f32,
    home: Home,
    page: Page,
    servers: Servers,
    clean: Clean,
    /// 사용자가 고른 그림
    own: Option<Picture>,
    /// 고른 그림을 가져오는 중인지. 다 가져오면 바로 띄울지도 함께 둔다.
    taking: Option<bool>,
    /// 고른 그림을 쓰지 못한 까닭
    trouble: Option<looks::PictureError>,
    /// 색 고르는 창에 있는 내 색 열여섯 칸
    palette: [COLORREF; 16],
    autostart: bool,
    update: Update,
    /// 새 버전을 물어보고 답을 기다리는 중
    asking: bool,
    /// 바꿔 봤지만 제대로 뜨지 않은 버전
    skip: Option<Version>,
    tray: Tray,
    alarm: Alarm,
    menu_open: bool,
    gfx: Option<Gfx>,
    buffer: Option<Buffer>,
    theme: Theme,
    hover: Option<Ctl>,
    /// 마우스가 창 위에 있는지
    pointed: bool,
    down: Option<Ctl>,
    focus: Option<Ctl>,
    /// 키보드로 옮겨 다닐 때만 초점 테두리를 보인다
    ring: bool,
    edit: Option<Edit>,
    drag: Option<Drag>,
    /// 마지막으로 휠을 굴린 값과 자리. 기준선이 마우스 밑에서 빠져나가도 이어서 굴릴 수 있게 한다.
    wheel: Option<(Field, f32, f32)>,
    /// 스위치 손잡이 위치(0=끔, 1=켬): 전원, 늦추기, 끄기, 시작 프로그램, 자동 업데이트, 위젯, 앱 기록,
    /// 정리할 것 넷, 알아서 정리하기, 트레이의 물 높이, 알림, 부스트할 때 임시 파일도 정리하기
    knobs: [f32; 15],
    water: Water,
    /// 창의 물에 뜬 캐릭터
    actor: Actor,
    last_frame: Option<Instant>,
    widget: Widget,
    /// 프로그램이 창을 놓은 자리. 지금 자리와 다르면 사용자가 옮긴 것이다. 띄운 적이 없으면 없다.
    placed: Option<(i32, i32)>,
    news: (Sender<News>, Receiver<News>),
}

/// 같은 알림을 되풀이하지 않게 한다. 한 번 알렸으면, 기준 아래로 내려갔다가 다시 넘었을 때만 또 알린다.
#[derive(Default)]
struct Alarm {
    rang: Option<u64>,
    eased: bool,
}

impl Alarm {
    /// 기준 아래로 내려왔다
    fn ease(&mut self) {
        self.eased = true;
    }

    /// 지금 알려도 되는지. 기준 언저리를 오르내려도 한 시간에 한 번만 알린다.
    fn ring(&mut self, now: u64) -> bool {
        let quiet = self.rang.is_none_or(|at| self.eased && now >= at + 60 * MINUTE);
        if quiet {
            *self = Alarm { rang: Some(now), eased: false };
        }
        quiet
    }
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// 상태를 빌려 쓴다. 이미 빌린 채로 창 함수가 다시 불린 경우에는 None.
fn app<T>(f: impl FnOnce(&mut App) -> T) -> Option<T> {
    APP.with(|a| a.try_borrow_mut().ok()?.as_mut().map(f))
}

impl App {
    fn new(hwnd: HWND, widget: Widget, dpi: u32, stopped_at: Option<String>, s: Settings, lang: Lang) -> Self {
        let mut a = App {
            hwnd,
            dpi,
            s,
            lang,
            watch: None,
            stopped_at,
            boosting: false,
            last: None,
            boosted_at: 0,
            mem: sys::memory(),
            cpu: Cpu::default(),
            recorder: Recorder::new(),
            sheet: Sheet::Home,
            raised: 0.0,
            tab_at: 0.0,
            home: Home::new(),
            page: Page::new(),
            servers: Servers::new(),
            clean: Clean::default(),
            own: Picture::load(),
            taking: None,
            trouble: None,
            palette: looks::palette(),
            autostart: sys::autostart(),
            update: Update::Unknown,
            asking: false,
            skip: None,
            tray: Tray::new(hwnd, WM_APP_TRAY, icon_sizes(hwnd)),
            alarm: Alarm::default(),
            menu_open: false,
            gfx: None,
            buffer: None,
            theme: Theme::load(),
            hover: None,
            pointed: false,
            down: None,
            focus: None,
            ring: false,
            edit: None,
            drag: None,
            wheel: None,
            knobs: [0.0; 15],
            water: Water::at(0.0),
            actor: Actor::new(false),
            last_frame: None,
            widget,
            placed: None,
            news: channel(),
        };
        if a.s.on && a.stopped_at.is_none() {
            a.watch = Some(Watch::start(sys::awake_ms()));
        }
        record::tidy();
        a.timer(TIDY, 60 * MINUTE as u32);
        if a.s.record {
            a.recorder.start();
        }
        a.widget.actor.wear(a.s.pet);
        a.actor.wear(a.s.pet);
        a.rest();
        a.arm();
        a.show_widget();
        a.change_icons();
        a.pulse();
        // 켜자마자 바쁜 때는 피한다
        a.timer(UPDATE, MINUTE as u32);
        a
    }

    fn timer(&self, id: usize, ms: u32) {
        win::timer(self.hwnd, id, ms);
    }

    fn stop_timer(&self, id: usize) {
        win::stop_timer(self.hwnd, id);
    }

    fn redraw(&self) {
        win::redraw(self.hwnd, None);
    }

    /// 창의 `top` 부터 `bottom` 까지만 다시 그린다
    fn redraw_rows(&self, top: f32, bottom: f32) {
        let z = self.dpi as f32 / 96.0;
        let mut r = win::inside(self.hwnd);
        r.top = ((top * z).floor() as i32).max(0);
        r.bottom = r.bottom.min((bottom * z).ceil() as i32);
        win::redraw(self.hwnd, Some(&r));
    }

    fn switches(&self) -> [bool; 15] {
        let (s, r) = (&self.s, &self.s.rules);
        let [temp, reports, browser, bin] = Kind::ALL.map(|k| self.clean.chosen(k));
        let on = self.watch.is_some();
        let general = [on, r.slow_on, r.stop_on, self.autostart, s.update, s.widget, s.record];
        let [a, b, c, d, e, f, g] = general;
        [a, b, c, d, e, f, g, temp, reports, browser, bin, s.tidy, s.gauge, s.warn, s.along]
    }

    fn open(&self) -> bool {
        win::visible(self.hwnd)
    }

    /// 창이나 위젯이 보이는 동안에는 1초마다, 트레이 아이콘에만 보일 때는 5초마다 다시 잰다
    fn pulse(&self) {
        match (self.open() || self.s.widget, self.s.gauge) {
            (true, _) => self.timer(TICK, 1_000),
            (_, true) => self.timer(TICK, 5_000),
            _ => self.stop_timer(TICK),
        }
    }

    // --- 확인과 부스트 ---

    fn arm(&self) {
        match &self.watch {
            Some(w) => {
                let wait = w.next.saturating_sub(sys::awake_ms()).clamp(10, i32::MAX as u64);
                self.timer(CHECK, wait as u32);
            }
            None => self.stop_timer(CHECK),
        }
    }

    fn check(&mut self) {
        let now = sys::awake_ms();
        let Some(w) = self.watch.as_mut() else { return };
        if now < w.next {
            return self.arm(); // 절전 등으로 타이머가 먼저 울렸다
        }
        if self.boosting {
            w.skip(now, &self.s.rules);
            return self.arm();
        }
        self.mem = sys::memory();
        let verdict = w.check(now, self.mem.percent, &self.s.rules);
        hooks::log(&format!("check {verdict:?}"));
        match verdict {
            Verdict::Boost => self.boost(true),
            Verdict::Quiet => self.alarm.ease(),
            Verdict::Stop => {
                self.alarm.ease();
                self.watch = None;
                self.stopped_at = Some(sys::clock_hhmm());
            }
        }
        self.arm();
        self.refresh_tray();
        self.animate();
    }

    /// 알아서 부스트했는데도 기준보다 높으면, 무엇이 쓰고 있는지 알린다. 창을 보고 있으면 거기에 다 나온다.
    fn warn(&mut self, r: &Outcome) {
        let stuck = r.error.is_none() && r.after > self.s.rules.threshold as f64;
        let watching = self.open() && self.in_front();
        if stuck && self.s.warn && !watching && self.alarm.ring(sys::awake_ms()) {
            let after = r.after;
            self.behind(move || News::Stuck(after, Eaters::default().look(2)));
        }
    }

    fn boost(&mut self, by_timer: bool) {
        if std::mem::replace(&mut self.boosting, true) {
            return;
        }
        self.widget.actor.begin();
        self.actor.begin();
        let method = self.s.method;
        self.behind(move || News::Boosted(boost::run(method, by_timer), by_timer));
        self.animate();
    }

    fn set_power(&mut self, on: bool) {
        self.watch = on.then(|| Watch::start(sys::awake_ms()));
        self.stopped_at = None;
        self.s.on = on;
        self.arm();
        self.changed();
        self.refresh_tray();
    }

    fn refresh_language(&mut self) {
        let lang = self.s.language.resolve();
        if lang != self.lang {
            self.lang = lang;
            self.gfx = None;
            win::set_title(self.hwnd, lang.app_name());
            self.widget.set_language(lang);
            self.refresh_widget(false);
            self.refresh_tray();
            self.redraw();
        }
    }

    fn changed(&mut self) {
        self.timer(SAVE, 500);
        self.animate();
    }

    fn rules_changed(&mut self, check_soon: bool) {
        if let Some(w) = self.watch.as_mut() {
            w.retune(sys::awake_ms(), &self.s.rules, check_soon);
            self.arm();
        }
        self.refresh_tray();
        self.changed();
    }

    fn set_value(&mut self, f: Field, v: u32) {
        let old = self.s.rules;
        self.s.rules.set(f, v);
        if self.s.rules != old {
            self.rules_changed(f == Field::Threshold);
        }
    }

    fn step(&mut self, f: Field, up: bool) {
        self.set_value(f, self.s.rules.step(f, up));
    }

    fn save(&self) -> bool {
        self.save_or_retry(1_000)
    }

    fn save_or_retry(&self, retry_ms: u32) -> bool {
        let saved = self.s.save();
        if saved {
            self.stop_timer(SAVE);
        } else {
            hooks::log("save failed");
            self.timer(SAVE, retry_ms);
        }
        saved
    }

    // --- 업데이트 ---

    fn look_for_update(&mut self) {
        if !self.s.update {
            return self.stop_timer(UPDATE);
        }
        // 확인하지 못했으면 한 시간 뒤에 다시 물어본다
        self.timer(UPDATE, 60 * MINUTE as u32);
        let known = matches!(self.update, Update::Ready(_) | Update::Switching);
        if !known && !std::mem::replace(&mut self.asking, true) {
            let skip = self.skip;
            self.behind(move || News::Found(update::find(skip)));
        }
    }

    fn found(&mut self, found: Option<Found>) {
        self.asking = false;
        if !self.s.update {
            return update::forget(); // 물어보는 사이에 자동 업데이트를 껐다
        }
        self.update = match found {
            None => Update::Failed,
            Some(Found::Latest) if self.skip.is_some() => Update::Reverted,
            Some(Found::Latest) => Update::Latest,
            Some(Found::Ready(new)) => Update::Ready(new),
        };
        if self.update != Update::Failed {
            self.timer(UPDATE, 24 * 60 * MINUTE as u32);
        }
        self.redraw();
        self.switch_if_idle();
    }

    /// 받아 둔 새 버전이 있으면, 창이 닫혀 있고 하던 일이 없을 때 바꾼다
    fn switch_if_idle(&mut self) {
        let Update::Ready(new) = self.update else { return };
        let busy = self.boosting
            || self.clean.sweeping
            || self.servers.busy()
            || self.menu_open
            || self.taking.is_some()
            || self.widget.held()
            || self.open();
        if busy || !self.save() {
            return;
        }
        (self.update, self.skip) = (Update::Switching, Some(new));
        self.stop_timer(CHECK);
        self.recorder.stop(); // 새 프로그램이 이어서 적는다
        let stopped_at = self.stopped_at.clone();
        self.behind(move || News::Switched(update::switch(stopped_at)));
    }

    /// 오래 걸리는 일을 다른 스레드에서 하고, 끝나면 창에 알린다
    fn behind(&self, work: impl FnOnce() -> News + Send + 'static) {
        let (to, tell) = (self.news.0.clone(), win::bell(self.hwnd, WM_APP_NEWS));
        std::thread::spawn(move || {
            let _ = to.send(work());
            tell();
        });
    }

    /// 창을 닫고 끝내야 하면 true
    fn hear(&mut self, news: News) -> bool {
        match news {
            News::Boosted(r, by_timer) => {
                self.boosting = false;
                self.widget.actor.end(r.error.is_none());
                self.actor.end(r.error.is_none());
                self.home.stale();
                let done = r.error.is_none();
                if done {
                    self.recorder.boosted();
                    if r.after <= self.s.rules.threshold as f64 {
                        self.alarm.ease();
                    }
                }
                if by_timer {
                    self.warn(&r);
                }
                self.last = Some((sys::clock_hhmm(), r));
                self.boosted_at = sys::awake_ms();
                if done {
                    self.sweep_along(by_timer);
                }
                self.measure();
                self.switch_if_idle();
            }
            News::Found(r) => self.found(r),
            News::Weighed(survey, round) => self.weighed(survey, round),
            News::Swept(done, quiet) => self.swept(done, quiet),
            News::Picture(p) => self.took(p),
            News::Servers(finder, seen) => self.saw_servers(*finder, seen),
            News::Stuck(after, top) => {
                let (title, text) = home::warning(self.lang, after, &top);
                self.tray.tell(&title, &text);
            }
            News::Eaters(finder, top) => self.saw_eaters(*finder, top),
            News::Stopped(server, how) => self.stopped_server(server, how),
            News::Switched(true) => return true,
            News::Switched(false) => {
                self.update = Update::Reverted;
                if self.s.record {
                    self.recorder.start();
                }
                self.arm();
                self.redraw();
            }
        }
        false
    }

    /// 확인할 차례가 아니어도 기준 아래로 내려온 것을 보면 다음에 다시 알릴 수 있게 한다
    fn read_memory(&mut self) {
        self.mem = sys::memory();
        if self.mem.percent <= self.s.rules.threshold as f64 {
            self.alarm.ease();
        }
    }

    /// 메모리를 다시 재고 트레이와 화면에 알린다
    fn measure(&mut self) {
        self.read_memory();
        // 위젯만 떠 있을 때는 3초마다 잰다. 구석에서 숫자가 1초마다 바뀌면 눈에 거슬린다.
        let away = !self.open() || win::iconic(self.hwnd);
        let calm = away && self.cpu.percent.is_some();
        self.cpu.measure(if calm { 2_800 } else { 800 });
        self.look_again();
        self.refresh_tray();
        self.animate();
    }

    fn refresh_tray(&mut self) {
        let on = self.watch.is_some();
        let state = if on { self.lang.on() } else { self.lang.off() };
        let tip = self.lang.tray_tip(state, self.mem.percent, self.s.rules.threshold);
        let level = Level {
            percent: self.mem.percent.round().clamp(0.0, 100.0) as u8,
            over: self.mem.percent > self.s.rules.threshold as f64,
        };
        if self.tray.show(on, self.s.gauge.then_some(level), tip) && self.inform() {
            self.stop_timer(TRAY);
        } else {
            self.timer(TRAY, 2_000);
        }
    }

    /// 부스트할 때 임시 파일도 지우게 된 것을 한 번 알린다. 알아서 부스트할 때는 알린 다음 날부터 지운다.
    /// 알릴 것이 남았으면 false.
    fn inform(&mut self) -> bool {
        let text = self.lang.temp_notice_body();
        if !self.s.told && self.tray.tell(self.lang.temp_notice(), text) {
            (self.s.told, self.s.along_on) = (true, Some(sys::today()));
            self.changed();
        }
        self.s.told
    }

    /// 화면의 배율이 달라졌으면 아이콘을 그 크기로 다시 그린다
    fn fit_icons(&mut self) {
        if self.tray.sizes != icon_sizes(self.hwnd) {
            self.change_icons();
        }
    }

    /// 트레이와 작업 표시줄의 아이콘을 고른 캐릭터로 바꾼다
    fn change_icons(&mut self) {
        let g = self.gfx.take().or_else(|| Gfx::new(self.lang).ok());
        let (pet, own) = (self.s.pet, self.own.as_ref());
        // 그림이 없어졌으면 화면에서처럼 비오리가 대신한다
        let look = host(Look { pet, tint: self.s.tint, own });
        self.tray.wear(icon_sizes(self.hwnd), g.as_ref().map(|g| (g, look)).filter(|_| pet != Pet::None));
        self.gfx = g;
        if !(self.open() || self.widget.shown) {
            // 창도 위젯도 없을 때는 그리기 도구를 들고 있지 않는다
            self.gfx = None;
            boost::trim_self();
        }
        self.refresh_tray();
    }

    // --- 움직임 ---

    /// 창을 쓰고 있는지. Windows 가 창을 앞으로 보내 주지 않을 때도 있어서 신호만 믿지 않고 직접 확인한다.
    fn in_front(&self) -> bool {
        hooks::front().unwrap_or_else(|| win::front() == self.hwnd)
    }

    /// 움직임 없이 제자리에 둔다
    fn rest(&mut self) {
        self.knobs = self.switches().map(|on| on as u8 as f32);
        (self.raised, self.tab_at) = self.stance();
        self.page.grown = 1.0;
        let level = self.mem.percent as f32;
        self.water.settle(level);
        self.widget.water.settle(level);
        self.widget.actor.settle();
        self.actor.settle();
        self.clean.rest();
        self.halt();
    }

    /// 지금 화면에서 판이 올라와 있을 만큼과 고른 탭의 자리
    fn stance(&self) -> (f32, f32) {
        ((self.sheet != Sheet::Home) as u8 as f32, self.sheet.tab() as f32)
    }

    fn halt(&mut self) {
        self.last_frame = None;
        self.stop_timer(FRAME);
        if std::mem::take(&mut self.widget.filling) && !self.open() {
            boost::trim_self();
        }
    }

    /// 바뀐 값까지 부드럽게 움직이기 시작한다
    fn animate(&mut self) {
        if !win::animations() || hooks::still() || !(self.open() || self.widget.shown) {
            self.rest();
            self.refresh_widget(false);
        } else if self.last_frame.is_none() {
            // 1초마다 재는 값은 늘 조금씩 다르다. 위젯은 늘 떠 있으므로 조금 바뀐 것은 움직이지 않고 그냥 옮긴다.
            let (water, level) = (&mut self.widget.water, self.mem.percent as f32);
            if (water.level - level).abs() < 3.0 {
                water.level = level;
            }
            self.last_frame = Some(Instant::now());
            self.timer(FRAME, 15);
        }
        self.redraw();
    }

    fn frame(&mut self) {
        let now = Instant::now();
        let Some(before) = self.last_frame.replace(now) else { return };
        let dt = now.duration_since(before).as_secs_f32().min(0.1);
        let goals = self.switches().map(|on| on as u8 as f32);
        let mut sliding = false;
        for (k, goal) in self.knobs.iter_mut().zip(goals) {
            sliding |= near(k, goal, 16.0 * dt, 0.01);
        }
        sliding |= near(&mut self.page.grown, 1.0, 9.0 * dt, 0.004);
        let (raised, tab) = self.stance();
        sliding |= near(&mut self.raised, raised, 14.0 * dt, 0.004);
        sliding |= near(&mut self.tab_at, tab, 16.0 * dt, 0.01);
        let mut next = sliding.then_some(15);
        let mut sooner = |wait: Option<u32>| next = [next, wait].into_iter().flatten().min();
        if self.open() {
            sooner(self.stir_window(dt, sliding));
            sooner(self.swim(dt));
        }
        if self.widget.shown {
            let wait = self.stir_widget(dt);
            sooner(wait);
            self.refresh_widget(sliding || wait.is_some());
        }
        match next {
            Some(wait) => self.timer(FRAME, wait),
            None => self.halt(),
        }
    }

    /// 창의 물을 움직이고, 바뀐 곳만 다시 그린다
    fn stir_window(&mut self, dt: f32, sliding: bool) -> Option<u32> {
        let stir = match (self.boosting, self.in_front()) {
            (true, _) => Stir::Rough,
            (_, true) => Stir::Calm,
            _ => Stir::Still,
        };
        let acting = self.actor.step(dt).then_some(33);
        let stir = if acting.is_some() && stir == Stir::Still { Stir::Calm } else { stir };
        let was = self.waves();
        let next = self.water.step(dt, self.mem.percent as f32, stir);
        let now = self.waves();
        match (sliding, self.water.bubbling() || acting.is_some()) {
            (true, _) => self.redraw(),
            (_, true) => self.redraw_rows(0.0, self.shore()),
            _ => self.redraw_rows(was.0.min(now.0), was.1.max(now.1)),
        }
        next.into_iter().chain(acting).min()
    }

    // --- 입력 ---

    fn enabled(&self, c: Ctl) -> bool {
        match c {
            Ctl::Minus | Ctl::Plus | Ctl::Entry => self.edit.is_some(),
            Ctl::Minimize | Ctl::Close | Ctl::Tab(_) => true,
            Ctl::Now => self.sheet == Sheet::Home && !self.boosting,
            Ctl::Power | Ctl::Value(Field::Threshold) | Ctl::ToServers | Ctl::ToSettings => self.sheet == Sheet::Home,
            Ctl::Older | Ctl::Newer if self.sheet == Sheet::Servers => self.servers_enabled(c),
            Ctl::Older | Ctl::Newer | Ctl::Rank(_) | Ctl::Record | Ctl::Erase => self.page_enabled(c),
            Ctl::Visit(_) | Ctl::Halt(_) => self.servers_enabled(c),
            c if c.cleans() => self.clean_enabled(c),
            Ctl::Pet(_) | Ctl::Tint(_) | Ctl::Size(_) | Ctl::Back => self.looks_enabled(c),
            Ctl::Widget => matches!(self.sheet, Sheet::Settings | Sheet::Looks),
            _ if self.sheet != Sheet::Settings => false,
            Ctl::Value(Field::SlowAfter | Field::SlowEvery) => self.s.rules.slow_on,
            Ctl::Value(Field::StopAfter) => self.s.rules.stop_on,
            _ => true,
        }
    }

    fn hit(&self, x: f32, y: f32) -> Option<Ctl> {
        // 조절 판이 맨 위에 있으므로 먼저 본다
        [Ctl::Minus, Ctl::Plus, Ctl::Entry, Ctl::Minimize, Ctl::Close]
            .into_iter()
            .chain(controls())
            .find(|&c| self.enabled(c) && self.area(c).has(x, y))
            .or_else(|| self.on_line(x, y).then_some(Ctl::Value(Field::Threshold)))
    }

    /// 빈 곳을 잡고 창을 옮길 수 있는 자리인지
    fn grabs_window(&self, x: f32, y: f32) -> bool {
        self.in_tank(y) && self.edit.is_none() && self.hit(x, y).is_none()
    }

    fn cursor(&self, x: f32, y: f32) -> Cursor {
        match self.hit(x, y) {
            _ if self.drag.as_ref().is_some_and(|d| d.moved) => Cursor::UpDown,
            Some(Ctl::Value(Field::Threshold)) => Cursor::UpDown,
            Some(Ctl::Minimize | Ctl::Close | Ctl::Entry) | None => Cursor::Arrow,
            Some(_) => Cursor::Hand,
        }
    }

    fn activate(&mut self, c: Ctl) {
        match c {
            Ctl::Power => self.set_power(self.watch.is_none()),
            Ctl::Slow => {
                self.s.rules.slow_on = !self.s.rules.slow_on;
                self.rules_changed(false);
            }
            Ctl::Stop => {
                self.s.rules.stop_on = !self.s.rules.stop_on;
                self.rules_changed(false);
            }
            Ctl::Language(language) => {
                self.s.language = language;
                // 제거 창을 바로 열어도 새 언어를 읽도록 먼저 저장한다. 잠겨 있으면 평소 저장 시점에 다시 쓴다.
                self.save_or_retry(500);
                self.refresh_language();
                self.animate();
            }
            Ctl::Quiet => {
                self.s.method = Method::Quiet;
                self.changed();
            }
            Ctl::Manager => {
                self.s.method = Method::PcManager;
                self.changed();
            }
            Ctl::Autostart => {
                sys::set_autostart(!self.autostart);
                self.autostart = sys::autostart();
                self.animate();
            }
            Ctl::Update => {
                self.s.update = !self.s.update;
                self.update = Update::Unknown;
                if self.s.update {
                    self.timer(UPDATE, SETTLE as u32);
                } else {
                    update::forget();
                }
                self.changed();
            }
            Ctl::Gauge => {
                self.s.gauge = !self.s.gauge;
                self.pulse();
                self.refresh_tray();
                self.changed();
            }
            Ctl::Warn => {
                self.s.warn = !self.s.warn;
                self.changed();
            }
            Ctl::Widget => self.set_widget(!self.s.widget),
            Ctl::Now => self.boost(false),
            Ctl::Value(f) => self.edit(f),
            // 보고 있는 화면의 탭을 다시 눌러도 하던 것을 잃지 않는다
            Ctl::Tab(s) if s == self.sheet => {}
            Ctl::Tab(s) => self.turn_to(s),
            Ctl::ToServers => self.turn_to(Sheet::Servers),
            Ctl::ToSettings | Ctl::Back => self.turn_to(Sheet::Settings),
            Ctl::Looks => self.turn_to(Sheet::Looks),
            Ctl::Sweep | Ctl::Wait | Ctl::Pick(_) | Ctl::Along | Ctl::Tidy | Ctl::Startup | Ctl::Storage => {
                self.clean_activate(c)
            }
            Ctl::Older | Ctl::Newer if self.sheet == Sheet::Servers => self.servers_activate(c),
            Ctl::Visit(_) | Ctl::Halt(_) => self.servers_activate(c),
            Ctl::Older | Ctl::Newer | Ctl::Rank(_) | Ctl::Record | Ctl::Erase => self.page_activate(c),
            Ctl::Pet(_) | Ctl::Tint(_) | Ctl::Size(_) => self.looks_activate(c),
            // 창 단추는 상태를 놓은 뒤에 창 함수가 처리한다. −/+ 는 누르는 순간 이미 움직였다.
            Ctl::Minimize | Ctl::Close | Ctl::Minus | Ctl::Plus | Ctl::Entry => {}
        }
        self.redraw();
    }

    /// 화면을 바꾼다
    fn turn_to(&mut self, sheet: Sheet) {
        self.show_sheet(sheet);
        self.look_for_eaters();
        self.open_page();
        self.open_servers();
        self.open_clean();
    }

    /// 새 화면에 없는 것에 초점이 있었으면 그 화면의 탭이나, 꾸미기를 여닫는 자리로 옮긴다
    fn show_sheet(&mut self, sheet: Sheet) {
        let was = std::mem::replace(&mut self.sheet, sheet);
        self.wheel = None; // 이제 보이지 않는 값을 이어서 굴리지 않는다
        if was == Sheet::Looks && sheet != Sheet::Looks {
            self.trouble = None; // 다른 화면에 있을 때 실패했으면 다음에 들어왔을 때 알린다
        }
        if self.focus.is_some_and(|c| !self.enabled(c)) {
            self.focus = Some(match (was, sheet) {
                (_, Sheet::Looks) => Ctl::Pet(self.s.pet),
                (Sheet::Looks, Sheet::Settings) => Ctl::Looks,
                (_, to) => Ctl::Tab(to),
            });
        }
    }

    fn edit(&mut self, f: Field) {
        self.edit = Some(Edit { field: f, at: pop_at(self.area(Ctl::Value(f))), typed: None });
    }

    fn mouse_down(&mut self, x: f32, y: f32) {
        self.ring = false;
        self.down = self.hit(x, y);
        match self.down {
            Some(Ctl::Minus) => self.hold(false, 400),
            Some(Ctl::Plus) => self.hold(true, 400),
            Some(Ctl::Entry) => {}
            down => {
                self.commit();
                self.calm(down);
                self.calm_servers(down);
                self.calm_clean(down);
                self.focus = down.filter(|c| controls().any(|d| d == *c));
                if down == Some(Ctl::Value(Field::Threshold)) {
                    self.drag = Some(Drag { from_y: y, from: self.s.rules.threshold, moved: false });
                }
            }
        }
        win::capture(self.hwnd);
        self.redraw();
    }

    fn hold(&mut self, up: bool, again: u32) {
        self.enter();
        if let Some(e) = &self.edit {
            self.step(e.field, up);
            self.timer(REPEAT, again);
        }
    }

    fn mouse_move(&mut self, x: f32, y: f32) {
        if let Some(d) = &mut self.drag {
            let by = d.from_y - y;
            // 살짝 흔들린 클릭을 끌기로 보지 않는다
            d.moved |= by.abs() > 3.0;
            if d.moved {
                let v = d.from as f32 + by / PERCENT;
                self.set_value(Field::Threshold, v.round().clamp(0.0, 100.0) as u32);
            }
            return;
        }
        let h = self.hit(x, y);
        if h != self.hover {
            self.hover = h;
            self.redraw();
        }
    }

    /// 누른 곳에서 그대로 뗐을 때만 동작한다. 놓친 경우(`at` 없음)는 취소로 본다.
    fn mouse_up(&mut self, at: Option<(f32, f32)>) -> Option<Ctl> {
        self.stop_timer(REPEAT);
        let dragged = self.drag.take().is_some_and(|d| d.moved);
        let c = self.down.take()?;
        self.redraw();
        if dragged || at.is_none_or(|(x, y)| self.hit(x, y) != Some(c)) {
            return None;
        }
        self.activate(c);
        Some(c)
    }

    fn wheel(&mut self, x: f32, y: f32, up: bool) {
        let same = self.wheel.filter(|(_, a, b)| (a - x).abs() < 4.0 && (b - y).abs() < 4.0).map(|w| w.0);
        let over = match self.hit(x, y) {
            Some(Ctl::Value(f)) => Some(f),
            Some(Ctl::Minus | Ctl::Plus | Ctl::Entry) => self.edit.as_ref().map(|e| e.field),
            _ => None,
        };
        let Some(f) = same.or(over) else { return };
        self.wheel = Some((f, x, y));
        self.enter();
        self.step(f, up);
    }

    /// 직접 친 숫자를 적용한다. 조절 판은 열어 둔다.
    fn enter(&mut self) {
        let Some(e) = &mut self.edit else { return };
        let (f, typed) = (e.field, e.typed.take());
        if let Some(v) = typed.and_then(|t| t.parse().ok()) {
            self.set_value(f, v);
        }
        self.redraw();
    }

    /// 친 숫자를 적용하고 조절 판을 닫는다
    fn commit(&mut self) {
        self.enter();
        self.edit = None;
    }

    /// 창을 닫아야 하면 true. 창을 숨기면 창 함수가 다시 불리므로 상태를 놓은 뒤에 처리한다.
    fn key(&mut self, vk: VIRTUAL_KEY) -> bool {
        let shift = hooks::shift().unwrap_or_else(win::shift);
        match vk {
            VK_TAB => {
                self.commit();
                self.calm(None);
                self.calm_servers(None);
                self.calm_clean(None);
                let usable: Vec<Ctl> = controls().filter(|&c| self.enabled(c)).collect();
                let n = usable.len();
                let at = self.focus.and_then(|f| usable.iter().position(|&c| c == f));
                let next = match (at, shift) {
                    (Some(i), false) => (i + 1) % n,
                    (Some(i), true) => (i + n - 1) % n,
                    (None, false) => 0,
                    (None, true) => n - 1,
                };
                self.focus = Some(usable[next]);
                self.ring = true;
            }
            VK_RETURN if self.edit.is_some() => self.commit(),
            VK_RETURN | VK_SPACE => {
                if let Some(c) = self.focus.filter(|&c| self.enabled(c)) {
                    self.ring = true;
                    self.activate(c);
                }
            }
            VK_UP | VK_DOWN | VK_LEFT | VK_RIGHT => {
                if let Some(Ctl::Value(f)) = self.focus.filter(|&c| self.enabled(c)) {
                    self.enter();
                    self.step(f, matches!(vk, VK_UP | VK_RIGHT));
                }
            }
            VK_ESCAPE if self.edit.is_some() => self.edit = None,
            VK_ESCAPE if self.sheet == Sheet::Looks => self.turn_to(Sheet::Settings),
            VK_ESCAPE if self.sheet != Sheet::Home => self.turn_to(Sheet::Home),
            VK_ESCAPE => return true,
            _ => {}
        }
        self.redraw();
        false
    }

    fn char(&mut self, c: char) {
        if self.edit.is_none() && c.is_ascii_digit() {
            if let Some(Ctl::Value(f)) = self.focus.filter(|&c| self.enabled(c)) {
                self.edit(f);
            }
        }
        if let Some(e) = &mut self.edit {
            match c {
                '0'..='9' => {
                    let t = e.typed.get_or_insert_with(String::new);
                    if t.len() < 3 {
                        t.push(c);
                    }
                }
                '\u{8}' => {
                    e.typed.get_or_insert_with(String::new).pop();
                }
                _ => {}
            }
            self.redraw();
        }
    }

    // --- 그리기 ---

    fn paint(&mut self) {
        let room = win::inside(self.hwnd);
        win::paint(self.hwnd, |dc, dirty| {
            let (Some(g), true) = (self.gfx.take().or_else(|| Gfx::new(self.lang).ok()), room.right > 0) else {
                return;
            };
            let mut b = self.buffer.take();
            let done = g.paint(dc, &mut b, (dirty, (room.right, room.bottom)), self.dpi, |g| self.draw(g));
            if let Err(e) = &done {
                hooks::log(&format!("paint {e:?}"));
            }
            // 실패하면 버리고 다음에 새로 만든다
            self.gfx = done.is_ok().then_some(g);
            hooks::picture("window", b.as_ref());
            self.buffer = b;
            hooks::areas(|| {
                let all = [Ctl::Minus, Ctl::Plus, Ctl::Entry, Ctl::Minimize, Ctl::Close].into_iter().chain(controls());
                let sheet = (format!("Sheet({:?})", self.sheet), Rect::default());
                all.map(|c| (format!("{c:?}"), self.area(c))).chain([sheet]).collect()
            });
        });
    }
}

// ---------------------------------------------------------------- 창

pub fn run(in_tray: bool, stopped_at: Option<String>) -> Result<()> {
    let settings = Settings::load();
    let lang = settings.language.resolve();
    win::register::<Main>(CLASS, WNDCLASS_STYLES(0), Cursor::Arrow, true)?;
    let hwnd = win::create(win::New {
        class: CLASS,
        title: lang.app_name(),
        style: WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX,
        extra: WINDOW_EX_STYLE(0),
        at: (CW_USEDEFAULT, CW_USEDEFAULT),
        size: (W as i32, H as i32),
        owner: None,
    })?;
    win::no_ime(hwnd); // 숫자만 받는다
    win::frameless(hwnd);
    let new = App::new(hwnd, Widget::new(lang)?, dpi_of(hwnd), stopped_at, settings, lang);
    APP.with(|a| *a.borrow_mut() = Some(new));
    match_theme(hwnd);
    if !in_tray {
        show(hwnd, false);
    }
    win::run();
    // 창이 사라졌으니 남은 상태도 정리한다
    APP.with(|a| a.borrow_mut().take());
    Ok(())
}

fn dpi_of(hwnd: HWND) -> u32 {
    hooks::dpi().unwrap_or_else(|| {
        let area = screen(win::monitor_of(hwnd)).1;
        fit(win::dpi_of(hwnd), area.bottom - area.top)
    })
}

/// 지금 배율에 맞는 아이콘 크기. 트레이는 주 화면에 있다.
fn icon_sizes(hwnd: HWND) -> Sizes {
    let at = |m| win::icon_sizes(widget::dpi_at(m));
    Sizes { window: at(win::monitor_of(hwnd)), tray: at(win::main_monitor()).1 }
}

/// 배율이 커서 창이 화면보다 길어지면 다 보이는 만큼만 키운다
fn fit(dpi: u32, height: i32) -> u32 {
    dpi.min((height as f32 * 96.0 / H) as u32)
}

/// 화면 전체와, 거기서 작업 표시줄을 뺀 곳
pub fn screen(m: HMONITOR) -> (RECT, RECT) {
    hooks::screen().map_or_else(|| win::areas(m), |fake| (fake, fake))
}

/// 창 테두리도 밝은·어두운 테마에 맞춘다
pub fn match_theme(hwnd: HWND) {
    win::dark_frame(hwnd, sys::dark_mode());
}

/// 창을 그 화면의 배율에 맞춰 옮긴다. `at` 은 창 크기, 화면, 띄우는 간격을 받아 자리를 정한다.
fn move_to(hwnd: HWND, m: HMONITOR, at: impl FnOnce((i32, i32), &RECT, i32) -> (i32, i32)) {
    let area = screen(m).1;
    if win::monitor_of(hwnd) != m {
        // 먼저 그 화면으로 옮겨야 배율을 알 수 있다
        win::place(hwnd, (area.left, area.top), None);
    }
    let dpi = dpi_of(hwnd);
    app(|a| a.dpi = dpi);
    let (w, h) = size(dpi);
    let (x, y) = at((w, h), &area, 12 * dpi as i32 / 96);
    win::place(hwnd, (x, y), Some((w, h)));
    app(|a| {
        a.placed = Some((x, y));
        a.fit_icons();
    });
}

fn rect_of(hwnd: HWND) -> RECT {
    win::rect_of(hwnd).unwrap_or_default()
}

/// 창이 위젯에 가리면 위젯 옆으로 옮긴다. 위젯에서 연 창(`follow`)은 가리지 않아도 옆으로 온다.
fn make_room(hwnd: HWND, follow: bool) {
    let Some(Some((card, m))) = app(|a| a.widget.shown.then(|| (a.widget.card(), a.widget.monitor()))) else {
        return;
    };
    let now = rect_of(hwnd);
    if follow || overlap(&now, &card) {
        let from = (!follow).then_some((now.left, now.top));
        move_to(hwnd, m, |size, area, gap| beside(&card, size, area, gap, from));
    }
}

/// 창을 연다. 처음에는 트레이 가까운 오른쪽 아래나 누른 위젯 옆에 띄우고, 사용자가 옮긴 뒤로는 그 자리를 지킨다.
fn show(hwnd: HWND, from_widget: bool) {
    // 새 버전으로 바꾸는 2~3초 동안은 곧 사라질 창을 보이지 않는다
    if app(|a| a.update == Update::Switching) != Some(false) {
        return;
    }
    let was_open = win::visible(hwnd) && !win::iconic(hwnd);
    let (now, placed) = (rect_of(hwnd), app(|a| a.placed).flatten());
    let follow = from_widget && !was_open && placed.is_none_or(|at| at == (now.left, now.top));
    if placed.is_none() {
        let (x, y) = win::mouse();
        move_to(hwnd, win::monitor_at(x, y), |(w, h), area, gap| {
            (area.right - w - gap, (area.bottom - h - gap).max(area.top))
        });
    }
    app(|a| {
        a.read_memory();
        a.cpu.measure(800);
        a.weigh_temp();
        a.autostart = sys::autostart();
        if !was_open {
            // 열 때마다 바닥에서부터 물이 차오른다
            a.knobs = a.switches().map(|on| on as u8 as f32);
            (a.raised, a.tab_at) = a.stance();
            a.water.refill();
            a.home.stale();
            // 숨어 있는 동안 끝난 부스트를 이제 와서 흉내 내지 않는다
            a.actor.settle();
            if a.boosting {
                a.actor.begin();
            }
        }
    });
    // 다 그린 뒤에 보여서 흰 화면이 번쩍이지 않게 한다
    win::cloak(hwnd, !was_open);
    let shy = hooks::many(); // 시험하는 동안 사용자가 쓰던 창을 뒤로 보내지 않는다
    let how = if shy { SW_SHOWNA } else { SW_SHOW };
    win::show(hwnd, if win::iconic(hwnd) { SW_RESTORE } else { how });
    make_room(hwnd, follow);
    win::redraw_now(hwnd);
    win::cloak(hwnd, false);
    if !shy {
        win::to_front(hwnd);
    }
    app(|a| {
        a.pulse();
        a.look_for_eaters();
        a.open_servers();
        a.animate();
    });
}

fn hide(hwnd: HWND) {
    win::show(hwnd, SW_HIDE);
    app(|a| {
        a.commit();
        a.show_sheet(Sheet::Home);
        (a.hover, a.pointed) = (None, false);
        a.buffer = None;
        if !a.widget.shown {
            a.rest();
            a.gfx = None;
        }
        a.pulse();
        a.switch_if_idle();
    });
    boost::trim_self();
}

/// 위젯을 눌렀을 때: 창이 앞에 나와 있으면 닫고, 아니면 연다
fn toggle(hwnd: HWND) {
    if app(|a| a.open() && a.in_front()) == Some(true) {
        hide(hwnd);
    } else {
        show(hwnd, true);
    }
}

fn size(dpi: u32) -> (i32, i32) {
    let px = |v: f32| (v * dpi as f32 / 96.0).round() as i32;
    (px(W), px(H))
}

/// 트레이 아이콘이나 위젯(`from`)을 오른쪽 단추로 눌렀을 때
fn menu(hwnd: HWND, from: HWND) {
    let Some((on, busy, widget, size, lang, false)) = app(|a| {
        let now = a.update == Update::Switching;
        (a.watch.is_some(), a.boosting, a.s.widget, a.s.widget_size, a.lang, now)
    }) else {
        return;
    };
    let (Some(m), Some(sizes)) = (win::Menu::new(), win::Menu::new()) else { return };
    let check = |on: bool| if on { MF_CHECKED } else { MF_STRING };
    let gray = |on: bool| if on { MF_GRAYED } else { MF_STRING };
    for (i, (name, percent)) in widget::sizes(lang).into_iter().enumerate() {
        sizes.add(check(percent == size), SIZE_ID + i, &format!("{name}\t{percent}%"));
    }
    m.add(MF_STRING, 1, if on { lang.turn_off() } else { lang.turn_on() });
    m.add(gray(busy), 2, lang.boost_now());
    m.add(MF_STRING, 3, lang.open_app());
    m.line();
    m.add(check(widget), 5, lang.show_widget());
    m.fold(gray(!widget), lang.widget_size(), sizes);
    m.add(MF_STRING, 6, lang.customize_widget());
    m.add(MF_STRING, 4, lang.quit());
    m.bold(3);
    let at = win::mouse();
    // 이 창을 앞으로 가져와야 메뉴 밖을 눌렀을 때 메뉴가 닫힌다
    let before = win::front();
    win::to_front(from);
    // 그림을 고르는 창이 떠 있을 때 메뉴를 열었다 닫아도, 그 창은 아직 떠 있다
    let asking = app(|a| std::mem::replace(&mut a.menu_open, true)) == Some(true);
    let picked = m.pick(at, from);
    app(|a| a.menu_open = asking);
    drop(m);
    if from != hwnd {
        win::to_front(before); // 위젯은 쓰던 창을 방해하지 않는다
    }
    match picked {
        1 => {
            app(|a| a.set_power(!on));
        }
        2 => {
            app(|a| a.boost(false));
        }
        3 => show(hwnd, false),
        4 => win::destroy(hwnd),
        5 => {
            app(|a| a.set_widget(!widget));
        }
        6 => {
            show(hwnd, false);
            app(|a| a.turn_to(Sheet::Looks));
        }
        id if id >= SIZE_ID => {
            app(|a| a.choose_size(widget::sizes(lang)[id - SIZE_ID].1));
        }
        _ => {
            app(|a| a.switch_if_idle());
        }
    }
}

pub fn point(l: LPARAM) -> (i32, i32) {
    (l.0 as i16 as i32, (l.0 >> 16) as i16 as i32)
}

/// 마우스가 창을 벗어나면 WM_MOUSELEAVE 를 받는다. 시험에서는 실제 마우스가 창 위에 없어서 받지 않는다.
pub fn track_leave(hwnd: HWND) {
    if !hooks::many() {
        win::track_leave(hwnd);
    }
}

struct Main;

impl win::Answer for Main {
    fn answer(m: &Message) -> Option<LRESULT> {
        window(m)
    }
}

fn window(m: &Message) -> Option<LRESULT> {
    let (hwnd, w, l) = (m.hwnd, m.w, m.l);
    // 배율을 걷어 낸 좌표
    let at = |(x, y): (i32, i32), a: &App| (x as f32 * 96.0 / a.dpi as f32, y as f32 * 96.0 / a.dpi as f32);
    let handled = match m.id {
        WM_PAINT => app(|a| a.paint()).is_some(),
        WM_ERASEBKGND => return Some(LRESULT(1)),
        // 창 전체를 우리가 그리는 영역으로 쓴다
        WM_NCCALCSIZE if w.0 != 0 => return Some(LRESULT(0)),
        WM_NCHITTEST => {
            let grab = app(|a| {
                let (x, y) = at(win::to_client(hwnd, point(l)), a);
                a.grabs_window(x, y)
            });
            return Some(LRESULT(if grab == Some(true) { HTCAPTION } else { HTCLIENT } as isize));
        }
        WM_NCLBUTTONDOWN => {
            app(|a| a.commit());
            false
        }
        WM_SETCURSOR if l.0 as u32 & 0xFFFF == HTCLIENT => {
            let now = app(|a| {
                let (x, y) = at(win::to_client(hwnd, win::mouse()), a);
                a.cursor(x, y)
            });
            now.unwrap_or(Cursor::Arrow).set();
            return Some(LRESULT(1));
        }
        WM_TIMER => app(|a| match w.0 {
            TICK => {
                a.show_widget();
                a.measure();
                a.look_for_servers();
                a.look_for_eaters();
                a.switch_if_idle(); // 새 버전을 받았을 때 위젯을 누르고 있었으면 놓은 뒤에 바꾼다
            }
            CHECK => a.check(),
            FRAME => a.frame(),
            REPEAT => match a.down {
                Some(Ctl::Minus) => a.hold(false, 60),
                Some(Ctl::Plus) => a.hold(true, 60),
                _ => a.stop_timer(REPEAT),
            },
            SAVE => {
                a.save();
                a.switch_if_idle();
            }
            TRAY => a.refresh_tray(),
            UPDATE => a.look_for_update(),
            TIDY => {
                record::tidy();
                a.tidy_up();
            }
            _ => {}
        })
        .is_some(),
        WM_MOUSEMOVE => app(|a| {
            track_leave(hwnd);
            a.pointed = true;
            let (x, y) = at(point(l), a);
            a.mouse_move(x, y);
        })
        .is_some(),
        WM_MOUSELEAVE => app(|a| {
            (a.hover, a.pointed) = (None, false);
            a.redraw();
        })
        .is_some(),
        WM_LBUTTONDOWN => app(|a| {
            let (x, y) = at(point(l), a);
            a.mouse_down(x, y);
        })
        .is_some(),
        WM_LBUTTONUP => {
            let done = app(|a| {
                let p = at(point(l), a);
                a.mouse_up(Some(p))
            });
            win::release();
            match done.flatten() {
                Some(Ctl::Close) => hide(hwnd),
                Some(Ctl::Minimize) => win::show(hwnd, SW_MINIMIZE),
                _ => {}
            }
            true
        }
        WM_CAPTURECHANGED => app(|a| a.mouse_up(None)).is_some(),
        WM_MOUSEWHEEL => app(|a| {
            let (x, y) = at(win::to_client(hwnd, point(l)), a);
            a.wheel(x, y, (w.0 >> 16) as i16 > 0);
        })
        .is_some(),
        WM_KEYDOWN => {
            // 누르고 있는 Enter·Space 는 한 번으로 친다. 「모두 지우기」를 두 번 누른 것이 되면 안 된다.
            let (vk, held) = (VIRTUAL_KEY(w.0 as u16), l.0 & 1 << 30 != 0);
            if held && matches!(vk, VK_RETURN | VK_SPACE) {
                return Some(LRESULT(0));
            }
            if app(|a| a.key(vk)) == Some(true) {
                hide(hwnd);
            }
            true
        }
        WM_CHAR => app(|a| a.char(char::from_u32(w.0 as u32).unwrap_or('\0'))).is_some(),
        WM_ACTIVATE => {
            app(|a| {
                if w.0 & 0xFFFF == 0 {
                    a.commit();
                }
                a.animate();
            });
            false
        }
        WM_CLOSE => {
            hide(hwnd);
            true
        }
        WM_APP_SHOW => {
            show(hwnd, false);
            true
        }
        WM_APP_ROOM => {
            make_room(hwnd, false);
            true
        }
        WM_APP_ASK => {
            looks::choose(hwnd, w.0);
            true
        }
        WM_APP_NEWS => {
            if app(|a| a.news.1.try_recv().is_ok_and(|n| a.hear(n))) == Some(true) {
                win::destroy(hwnd);
            }
            true
        }
        WM_APP_TRAY => {
            match l.0 as u32 & 0xFFFF {
                NIN_SELECT | NIN_BALLOONUSERCLICK => show(hwnd, false),
                WM_CONTEXTMENU => menu(hwnd, hwnd),
                WM_MOUSEMOVE => {
                    app(|a| a.measure());
                }
                _ => {}
            }
            true
        }
        WM_DPICHANGED => {
            let r = m.advised()?;
            let area = screen(win::monitor_under(&r)).1;
            let dpi = fit((w.0 & 0xFFFF) as u32, area.bottom - area.top);
            app(|a| a.dpi = dpi);
            win::place(hwnd, (r.left, r.top), Some(size(dpi)));
            app(|a| {
                a.fit_icons();
                a.redraw();
            });
            true
        }
        WM_DISPLAYCHANGE => {
            app(|a| {
                a.fit_widget();
                a.fit_icons();
            });
            false
        }
        WM_SETTINGCHANGE => {
            app(|a| {
                a.theme = Theme::load();
                a.refresh_language();
                a.widget.stale();
                a.animate();
                a.fit_widget(); // 작업 표시줄을 옮겼을 때도 이 메시지가 온다
                a.fit_icons();
            });
            match_theme(hwnd);
            false
        }
        WM_POWERBROADCAST => {
            app(|a| a.arm());
            false
        }
        WM_ENDSESSION if w.0 != 0 => app(|a| {
            a.recorder.save();
            a.save()
        })
        .is_some(),
        WM_DESTROY => {
            app(|a| {
                // 새 버전에 넘긴 뒤라면 그쪽에서 바꾼 설정을 덮어쓰지 않는다
                if a.update != Update::Switching {
                    a.save();
                }
                a.recorder.stop();
                a.tray.remove();
            });
            win::quit();
            true
        }
        id if id == taskbar_created() => app(|a| {
            a.tray.forget();
            a.refresh_tray();
        })
        .is_some(),
        _ => false,
    };
    handled.then_some(LRESULT(0))
}

/// 탐색기(작업 표시줄)가 다시 시작됐을 때 오는 메시지
fn taskbar_created() -> u32 {
    use std::sync::OnceLock;
    static ID: OnceLock<u32> = OnceLock::new();
    *ID.get_or_init(|| win::named_message("TaskbarCreated"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 창이_화면보다_길어지지_않는다() {
        // 1080p 노트북(작업 표시줄 48px)의 100·125·150·175%, 768p 의 100%
        for (dpi, screen, want) in [(96, 1032, 96), (120, 1032, 120), (144, 1032, 137), (168, 1032, 137), (96, 728, 96)]
        {
            assert_eq!(fit(dpi, screen), want);
            assert!(size(fit(dpi, screen)).1 <= screen);
        }
    }
}
