//! 창과 트레이 메뉴. 상태(App)는 창 스레드에서만 만지고, 정리 작업만 다른 스레드에서 돈다.
//! 창의 배치와 그리기는 `ui/view.rs`, 앱 기록 화면은 `ui/page.rs`, 작은 위젯은 `ui/widget.rs`,
//! 위젯을 꾸미는 화면은 `ui/looks.rs` 에 있다.

mod looks;
mod page;
mod view;
mod water;
mod widget;

use crate::boost::{self, Method, Outcome};
use crate::gfx::{Buffer, Gfx, Rect};
use crate::hooks;
use crate::pet::Pet;
use crate::picture::{Picture, Taken};
use crate::record::{self, By, Recorder};
use crate::rules::{Field, Verdict, Watch, MINUTE, SETTLE};
use crate::settings::{Settings, WIDGET_SIZE};
use crate::sys::{self, Cpu, Memory};
use crate::tray::{icon, Tray};
use crate::update::{self, Found, Version};
use looks::TINT_COUNT;
use page::Page;
use std::cell::RefCell;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};
use view::{pop_at, H, PERCENT, TANK_END, W};
use water::{near, Stir, Water};
use widget::{beside, overlap, Widget};
use windows::core::{w, Result, BOOL, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{MARGINS, WM_MOUSELEAVE};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::Ime::{ImmAssociateContext, HIMC};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::NIN_SELECT;
use windows::Win32::UI::WindowsAndMessaging::*;

pub use view::{Theme, WHITE};
pub use widget::monitor_at;

pub const CLASS: PCWSTR = w!("AutoBoostWindow");
pub const WM_APP_SHOW: u32 = WM_APP + 1;
const WM_APP_TRAY: u32 = WM_APP + 2;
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
const TIDY: usize = 8; // 오래된 앱 기록 지우기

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
    Quiet,
    Manager,
    Widget,
    Autostart,
    Update,
    /// 앱 기록 화면을 여닫는다
    Records,
    // 앱 기록 화면
    Older,
    Newer,
    Rank(By),
    Record,
    Erase,
    /// 위젯 꾸미기 화면을 연다
    Looks,
    // 위젯 꾸미기 화면. 색과 크기는 몇 번째 칸인지로 적는다.
    Pet(Pet),
    Tint(usize),
    Size(usize),
    // 값을 눌렀을 때 뜨는 조절 판
    Minus,
    Plus,
    Entry,
}

/// Tab 으로 옮겨 다니는 순서. 지금 화면에 없는 것은 `enabled` 가 걸러 낸다.
const FOCUS: [Ctl; 23 + Pet::ALL.len() + TINT_COUNT + widget::SIZES.len()] = [
    Ctl::Power,
    Ctl::Value(Field::Threshold),
    Ctl::Records,
    Ctl::Older,
    Ctl::Newer,
    Ctl::Rank(By::Time),
    Ctl::Rank(By::Memory),
    Ctl::Rank(By::Cpu),
    Ctl::Erase,
    Ctl::Record,
    Ctl::Now,
    Ctl::Value(Field::Every),
    Ctl::Value(Field::SlowAfter),
    Ctl::Value(Field::SlowEvery),
    Ctl::Slow,
    Ctl::Value(Field::StopAfter),
    Ctl::Stop,
    Ctl::Quiet,
    Ctl::Manager,
    Ctl::Pet(Pet::Duck),
    Ctl::Pet(Pet::Penguin),
    Ctl::Pet(Pet::Frog),
    Ctl::Pet(Pet::Cat),
    Ctl::Pet(Pet::Whale),
    Ctl::Pet(Pet::Boat),
    Ctl::Pet(Pet::Own),
    Ctl::Pet(Pet::None),
    Ctl::Tint(0),
    Ctl::Tint(1),
    Ctl::Tint(2),
    Ctl::Tint(3),
    Ctl::Tint(4),
    Ctl::Tint(5),
    Ctl::Tint(6),
    Ctl::Tint(7),
    Ctl::Size(0),
    Ctl::Size(1),
    Ctl::Size(2),
    Ctl::Size(3),
    Ctl::Looks,
    Ctl::Widget,
    Ctl::Autostart,
    Ctl::Update,
];

// ---------------------------------------------------------------- 상태

/// 아래쪽 판에 나온 것
#[derive(Clone, Copy, PartialEq, Eq)]
enum Sheet {
    Settings,
    Records,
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
    Boosted(Outcome),
    Found(Option<Found>),
    /// 임시 파일의 용량
    Temp(u64),
    Picture(Taken),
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
    watch: Option<Watch>,
    /// 오래 잠잠해서 스스로 꺼진 시각
    stopped_at: Option<String>,
    boosting: bool,
    last: Option<(String, Outcome)>,
    /// 마지막 부스트가 끝난 때(PC 가 깨어 있던 시간)
    boosted_at: u64,
    mem: Memory,
    cpu: Cpu,
    /// 임시 파일의 용량. 아직 재지 못했으면 없다.
    temp: Option<u64>,
    /// 임시 파일을 재기 시작한 때
    temp_at: Option<u64>,
    recorder: Recorder,
    sheet: Sheet,
    page: Page,
    /// 사용자가 고른 그림
    own: Option<Picture>,
    /// 고른 그림을 가져오는 중인지. 다 가져오면 바로 띄울지도 함께 둔다.
    taking: Option<bool>,
    /// 고른 그림을 쓰지 못한 까닭
    trouble: Option<&'static str>,
    /// 색 고르는 창에 있는 내 색 열여섯 칸
    palette: [COLORREF; 16],
    autostart: bool,
    update: Update,
    /// 새 버전을 물어보고 답을 기다리는 중
    asking: bool,
    /// 바꿔 봤지만 제대로 뜨지 않은 버전
    skip: Option<Version>,
    tray: Tray,
    menu_open: bool,
    gfx: Option<Gfx>,
    buffer: Option<Buffer>,
    theme: Theme,
    hover: Option<Ctl>,
    down: Option<Ctl>,
    focus: Option<Ctl>,
    /// 키보드로 옮겨 다닐 때만 초점 테두리를 보인다
    ring: bool,
    edit: Option<Edit>,
    drag: Option<Drag>,
    /// 마지막으로 휠을 굴린 값과 자리. 기준선이 마우스 밑에서 빠져나가도 이어서 굴릴 수 있게 한다.
    wheel: Option<(Field, f32, f32)>,
    /// 스위치 손잡이 위치(0=끔, 1=켬): 전원, 늦추기, 끄기, 시작 프로그램, 자동 업데이트, 위젯, 앱 기록
    knobs: [f32; 7],
    water: Water,
    last_frame: Option<Instant>,
    widget: Widget,
    /// 프로그램이 창을 놓은 자리. 지금 자리와 다르면 사용자가 옮긴 것이다. 띄운 적이 없으면 없다.
    placed: Option<(i32, i32)>,
    news: (Sender<News>, Receiver<News>),
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// 상태를 빌려 쓴다. 이미 빌린 채로 창 함수가 다시 불린 경우에는 None.
fn app<T>(f: impl FnOnce(&mut App) -> T) -> Option<T> {
    APP.with(|a| a.try_borrow_mut().ok()?.as_mut().map(f))
}

impl App {
    fn new(hwnd: HWND, widget: Widget, dpi: u32, stopped_at: Option<String>) -> Self {
        let mut a = App {
            hwnd,
            dpi,
            s: Settings::load(),
            watch: None,
            stopped_at,
            boosting: false,
            last: None,
            boosted_at: 0,
            mem: sys::memory(),
            cpu: Cpu::default(),
            temp: None,
            temp_at: None,
            recorder: Recorder::new(),
            sheet: Sheet::Settings,
            page: Page::new(),
            own: Picture::load(),
            taking: None,
            trouble: None,
            palette: looks::palette(),
            autostart: sys::autostart(),
            update: Update::Unknown,
            asking: false,
            skip: None,
            tray: Tray::new(hwnd, WM_APP_TRAY, dpi),
            menu_open: false,
            gfx: None,
            buffer: None,
            theme: Theme::load(),
            hover: None,
            down: None,
            focus: None,
            ring: false,
            edit: None,
            drag: None,
            wheel: None,
            knobs: [0.0; 7],
            water: Water::at(0.0),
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
        a.rest();
        a.arm();
        a.refresh_tray();
        a.show_widget();
        a.pulse();
        // 켜자마자 바쁜 때는 피한다
        a.timer(UPDATE, MINUTE as u32);
        a
    }

    fn timer(&self, id: usize, ms: u32) {
        unsafe { SetTimer(Some(self.hwnd), id, ms, None) };
    }

    fn stop_timer(&self, id: usize) {
        let _ = unsafe { KillTimer(Some(self.hwnd), id) };
    }

    fn redraw(&self) {
        let _ = unsafe { InvalidateRect(Some(self.hwnd), None, false) };
    }

    /// 창의 `top` 부터 `bottom` 까지만 다시 그린다
    fn redraw_rows(&self, top: f32, bottom: f32) {
        let z = self.dpi as f32 / 96.0;
        let mut r = RECT::default();
        let _ = unsafe { GetClientRect(self.hwnd, &mut r) };
        r.top = ((top * z).floor() as i32).max(0);
        r.bottom = r.bottom.min((bottom * z).ceil() as i32);
        let _ = unsafe { InvalidateRect(Some(self.hwnd), Some(&r), false) };
    }

    fn switches(&self) -> [bool; 7] {
        let r = &self.s.rules;
        let s = &self.s;
        [self.watch.is_some(), r.slow_on, r.stop_on, self.autostart, s.update, s.widget, s.record]
    }

    fn open(&self) -> bool {
        unsafe { IsWindowVisible(self.hwnd) }.as_bool()
    }

    /// 창이나 위젯이 보이는 동안에만 1초마다 다시 잰다
    fn pulse(&self) {
        if self.open() || self.s.widget {
            self.timer(TICK, 1_000);
        } else {
            self.stop_timer(TICK);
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
            Verdict::Quiet => {}
            Verdict::Stop => {
                self.watch = None;
                self.stopped_at = Some(sys::clock_hhmm());
            }
        }
        self.arm();
        self.refresh_tray();
        self.animate();
    }

    fn boost(&mut self, by_timer: bool) {
        if std::mem::replace(&mut self.boosting, true) {
            return;
        }
        let method = self.s.method;
        self.behind(move || News::Boosted(boost::run(method, by_timer)));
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
        let saved = self.s.save();
        if saved {
            self.stop_timer(SAVE);
        } else {
            hooks::log("save failed");
            self.timer(SAVE, 1_000);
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
        let busy = self.boosting || self.menu_open || self.taking.is_some() || self.widget.held() || self.open();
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
        let (to, hwnd) = (self.news.0.clone(), self.hwnd.0 as isize);
        std::thread::spawn(move || {
            let _ = to.send(work());
            let _ = unsafe { PostMessageW(Some(HWND(hwnd as _)), WM_APP_NEWS, WPARAM(0), LPARAM(0)) };
        });
    }

    /// 창을 닫고 끝내야 하면 true
    fn hear(&mut self, news: News) -> bool {
        match news {
            News::Boosted(r) => {
                self.boosting = false;
                if r.error.is_none() {
                    self.recorder.boosted();
                }
                self.last = Some((sys::clock_hhmm(), r));
                self.boosted_at = sys::awake_ms();
                self.measure();
                self.switch_if_idle();
            }
            News::Found(r) => self.found(r),
            News::Temp(size) => {
                self.temp = Some(size);
                self.redraw();
            }
            News::Picture(p) => self.took(p),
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

    /// 메모리를 다시 재고 트레이와 화면에 알린다
    fn measure(&mut self) {
        self.mem = sys::memory();
        // 위젯만 떠 있을 때는 3초마다 잰다. 구석에서 숫자가 1초마다 바뀌면 눈에 거슬린다.
        let away = !self.open() || unsafe { IsIconic(self.hwnd) }.as_bool();
        let calm = away && self.cpu.percent.is_some();
        self.cpu.measure(if calm { 2_800 } else { 800 });
        self.look_again();
        self.refresh_tray();
        self.animate();
    }

    /// 임시 파일은 한나절에 한 번만 잰다
    fn weigh_temp(&mut self) {
        let now = sys::awake_ms();
        if self.temp_at.is_none_or(|at| now - at > 12 * 60 * MINUTE) {
            self.temp_at = Some(now);
            self.behind(|| News::Temp(sys::temp_size()));
        }
    }

    fn refresh_tray(&mut self) {
        let on = self.watch.is_some();
        let tip = format!(
            "자동 부스트 {}\n메모리 {:.0}% · {}% 넘으면 부스트",
            if on { "켜짐" } else { "꺼짐" },
            self.mem.percent,
            self.s.rules.threshold
        );
        if self.tray.show(on, tip) {
            self.stop_timer(TRAY);
        } else {
            self.timer(TRAY, 2_000);
        }
    }

    // --- 움직임 ---

    /// 창을 쓰고 있는지. Windows 가 창을 앞으로 보내 주지 않을 때도 있어서 신호만 믿지 않고 직접 확인한다.
    fn in_front(&self) -> bool {
        hooks::front().unwrap_or_else(|| unsafe { GetForegroundWindow() } == self.hwnd)
    }

    /// 움직임 없이 제자리에 둔다
    fn rest(&mut self) {
        self.knobs = self.switches().map(|on| on as u8 as f32);
        self.page.grown = 1.0;
        let level = self.mem.percent as f32;
        self.water.settle(level);
        self.widget.water.settle(level);
        self.halt();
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
        let mut allowed = BOOL(1);
        let _ = unsafe {
            SystemParametersInfoW(
                SPI_GETCLIENTAREAANIMATION,
                0,
                Some(&mut allowed as *mut _ as _),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            )
        };
        if !allowed.as_bool() || hooks::still() || !(self.open() || self.widget.shown) {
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
        let mut next = sliding.then_some(15);
        let mut sooner = |wait: Option<u32>| next = [next, wait].into_iter().flatten().min();
        if self.open() {
            sooner(self.stir_window(dt, sliding));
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
        let was = self.waves();
        let next = self.water.step(dt, self.mem.percent as f32, stir);
        let now = self.waves();
        match (sliding, self.water.bubbling()) {
            (true, _) => self.redraw(),
            (_, true) => self.redraw_rows(0.0, TANK_END),
            _ => self.redraw_rows(was.0.min(now.0), was.1.max(now.1)),
        }
        next
    }

    // --- 입력 ---

    fn enabled(&self, c: Ctl) -> bool {
        match c {
            Ctl::Minus | Ctl::Plus | Ctl::Entry => self.edit.is_some(),
            Ctl::Minimize | Ctl::Close | Ctl::Power | Ctl::Value(Field::Threshold) | Ctl::Records => true,
            Ctl::Older | Ctl::Newer | Ctl::Rank(_) | Ctl::Record | Ctl::Erase => self.page_enabled(c),
            Ctl::Pet(_) | Ctl::Tint(_) | Ctl::Size(_) => self.looks_enabled(c),
            Ctl::Widget => self.sheet != Sheet::Records,
            _ if self.sheet != Sheet::Settings => false,
            Ctl::Value(Field::SlowAfter | Field::SlowEvery) => self.s.rules.slow_on,
            Ctl::Value(Field::StopAfter) => self.s.rules.stop_on,
            Ctl::Now => !self.boosting,
            _ => true,
        }
    }

    fn hit(&self, x: f32, y: f32) -> Option<Ctl> {
        // 조절 판이 맨 위에 있으므로 먼저 본다
        [Ctl::Minus, Ctl::Plus, Ctl::Entry, Ctl::Minimize, Ctl::Close]
            .into_iter()
            .chain(FOCUS)
            .find(|&c| self.enabled(c) && self.area(c).has(x, y))
            .or_else(|| self.on_line(x, y).then_some(Ctl::Value(Field::Threshold)))
    }

    /// 빈 곳을 잡고 창을 옮길 수 있는 자리인지
    fn grabs_window(&self, x: f32, y: f32) -> bool {
        self.in_tank(y) && self.edit.is_none() && self.hit(x, y).is_none()
    }

    fn cursor(&self, x: f32, y: f32) -> PCWSTR {
        match self.hit(x, y) {
            _ if self.drag.as_ref().is_some_and(|d| d.moved) => IDC_SIZENS,
            Some(Ctl::Value(Field::Threshold)) => IDC_SIZENS,
            Some(Ctl::Minimize | Ctl::Close | Ctl::Entry) | None => IDC_ARROW,
            Some(_) => IDC_HAND,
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
            Ctl::Widget => self.set_widget(!self.s.widget),
            Ctl::Now => self.boost(false),
            Ctl::Value(f) => self.edit(f),
            Ctl::Records if self.sheet == Sheet::Settings => self.turn_to(Sheet::Records),
            Ctl::Records => self.turn_to(Sheet::Settings),
            Ctl::Looks => self.turn_to(Sheet::Looks),
            Ctl::Older | Ctl::Newer | Ctl::Rank(_) | Ctl::Record | Ctl::Erase => self.page_activate(c),
            Ctl::Pet(_) | Ctl::Tint(_) | Ctl::Size(_) => self.looks_activate(c),
            // 창 단추는 상태를 놓은 뒤에 창 함수가 처리한다. −/+ 는 누르는 순간 이미 움직였다.
            Ctl::Minimize | Ctl::Close | Ctl::Minus | Ctl::Plus | Ctl::Entry => {}
        }
        self.redraw();
    }

    /// 아래쪽 판을 바꾼다
    fn turn_to(&mut self, sheet: Sheet) {
        self.show_sheet(sheet);
        self.open_page();
    }

    /// 새 화면에 없는 것에 초점이 있었으면 그 화면을 여닫는 단추나 고른 캐릭터로 옮긴다
    fn show_sheet(&mut self, sheet: Sheet) {
        let was = std::mem::replace(&mut self.sheet, sheet);
        if was == Sheet::Looks && sheet != Sheet::Looks {
            self.trouble = None; // 다른 화면에 있을 때 실패했으면 다음에 들어왔을 때 알린다
        }
        if self.focus.is_some_and(|c| !self.enabled(c)) {
            self.focus = Some(match (was, sheet) {
                (_, Sheet::Looks) => Ctl::Pet(self.s.pet),
                (Sheet::Looks, _) => Ctl::Looks,
                _ => Ctl::Records,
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
                self.focus = down.filter(|c| FOCUS.contains(c));
                if down == Some(Ctl::Value(Field::Threshold)) {
                    self.drag = Some(Drag { from_y: y, from: self.s.rules.threshold, moved: false });
                }
            }
        }
        unsafe { SetCapture(self.hwnd) };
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
        let shift = hooks::shift().unwrap_or_else(|| unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0);
        match vk {
            VK_TAB => {
                self.commit();
                self.calm(None);
                let usable: Vec<Ctl> = FOCUS.into_iter().filter(|&c| self.enabled(c)).collect();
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
            VK_ESCAPE if self.sheet != Sheet::Settings => self.turn_to(Sheet::Settings),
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
        unsafe {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(self.hwnd, &mut ps);
            let mut rc = RECT::default();
            let _ = GetClientRect(self.hwnd, &mut rc);
            if let (Some(g), true) = (self.gfx.take().or_else(|| Gfx::new().ok()), rc.right > 0) {
                let mut b = self.buffer.take();
                let done = g.paint(dc, &mut b, (ps.rcPaint, (rc.right, rc.bottom)), self.dpi, |g| self.draw(g));
                if let Err(e) = &done {
                    hooks::log(&format!("paint {e:?}"));
                }
                // 실패하면 버리고 다음에 새로 만든다
                self.gfx = done.is_ok().then_some(g);
                self.buffer = b;
                hooks::areas(|| {
                    let all = [Ctl::Minus, Ctl::Plus, Ctl::Entry, Ctl::Minimize, Ctl::Close].into_iter().chain(FOCUS);
                    all.map(|c| (format!("{c:?}"), self.area(c))).collect()
                });
            }
            let _ = EndPaint(self.hwnd, &ps);
        }
    }
}

// ---------------------------------------------------------------- 창

pub fn run(in_tray: bool, stopped_at: Option<String>) -> Result<()> {
    unsafe {
        let me: HINSTANCE = GetModuleHandleW(None)?.into();
        RegisterClassExW(&WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(window),
            hInstance: me,
            hIcon: icon(1, GetSystemMetrics(SM_CXICON)),
            hIconSm: icon(1, GetSystemMetrics(SM_CXSMICON)),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: CLASS,
            ..Default::default()
        });
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            CLASS,
            w!("자동 부스트"),
            WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            W as i32,
            H as i32,
            None,
            None,
            Some(me),
            None,
        )?;
        // 숫자만 받으므로 한글 입력기를 붙이지 않는다
        ImmAssociateContext(hwnd, HIMC::default());
        // 제목 줄까지 직접 그린다. 그림자와 둥근 모서리만 Windows 에 맡긴다.
        let _ = DwmExtendFrameIntoClientArea(hwnd, &MARGINS { cyBottomHeight: 1, ..Default::default() });
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &DWMWCP_ROUND as *const _ as _, 4);
        let flags = SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
        let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, flags);
        let new = App::new(hwnd, Widget::new(me)?, dpi_of(hwnd), stopped_at);
        APP.with(|a| *a.borrow_mut() = Some(new));
        match_theme(hwnd);
        if !in_tray {
            show(hwnd, false);
        }

        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        // 창이 사라졌으니 남은 상태도 정리한다
        APP.with(|a| a.borrow_mut().take());
    }
    Ok(())
}

fn dpi_of(hwnd: HWND) -> u32 {
    hooks::dpi().unwrap_or_else(|| unsafe {
        let area = screen(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST)).1;
        fit(GetDpiForWindow(hwnd), area.bottom - area.top)
    })
}

/// 배율이 커서 창이 화면보다 길어지면 다 보이는 만큼만 키운다
fn fit(dpi: u32, height: i32) -> u32 {
    dpi.min((height as f32 * 96.0 / H) as u32)
}

/// 화면 전체와, 거기서 작업 표시줄을 뺀 곳
pub fn screen(m: HMONITOR) -> (RECT, RECT) {
    if let Some(fake) = hooks::screen() {
        return (fake, fake);
    }
    let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = unsafe { GetMonitorInfoW(m, &mut i) };
    (i.rcMonitor, i.rcWork)
}

/// 창 테두리도 밝은·어두운 테마에 맞춘다
pub fn match_theme(hwnd: HWND) {
    let dark = BOOL::from(sys::dark_mode());
    let _ = unsafe { DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as _, 4) };
}

/// 창을 그 화면의 배율에 맞춰 옮긴다. `at` 은 창 크기, 화면, 띄우는 간격을 받아 자리를 정한다.
fn move_to(hwnd: HWND, m: HMONITOR, at: impl FnOnce((i32, i32), &RECT, i32) -> (i32, i32)) {
    let area = screen(m).1;
    unsafe {
        if MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) != m {
            // 먼저 그 화면으로 옮겨야 배율을 알 수 있다
            let _ = SetWindowPos(hwnd, None, area.left, area.top, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        }
        let dpi = dpi_of(hwnd);
        app(|a| a.dpi = dpi);
        let (w, h) = size(dpi);
        let (x, y) = at((w, h), &area, 12 * dpi as i32 / 96);
        let _ = SetWindowPos(hwnd, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
        app(|a| a.placed = Some((x, y)));
    }
}

fn rect_of(hwnd: HWND) -> RECT {
    let mut r = RECT::default();
    let _ = unsafe { GetWindowRect(hwnd, &mut r) };
    r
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
    unsafe {
        let was_open = IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool();
        let (now, placed) = (rect_of(hwnd), app(|a| a.placed).flatten());
        let follow = from_widget && !was_open && placed.is_none_or(|at| at == (now.left, now.top));
        if placed.is_none() {
            let mut at = POINT::default();
            let _ = GetCursorPos(&mut at);
            move_to(hwnd, monitor_at(at.x, at.y), |(w, h), area, gap| {
                (area.right - w - gap, (area.bottom - h - gap).max(area.top))
            });
        }
        app(|a| {
            a.mem = sys::memory();
            a.cpu.measure(800);
            a.weigh_temp();
            a.autostart = sys::autostart();
            if !was_open {
                // 열 때마다 바닥에서부터 물이 차오른다
                a.knobs = a.switches().map(|on| on as u8 as f32);
                a.water.refill();
            }
        });
        // 다 그린 뒤에 보여서 흰 화면이 번쩍이지 않게 한다
        let cover = |on: bool| {
            let _ = DwmSetWindowAttribute(hwnd, DWMWA_CLOAK, &BOOL::from(on) as *const _ as _, 4);
        };
        cover(!was_open);
        let shy = hooks::many(); // 시험하는 동안 사용자가 쓰던 창을 뒤로 보내지 않는다
        let how = if shy { SW_SHOWNA } else { SW_SHOW };
        let _ = ShowWindow(hwnd, if IsIconic(hwnd).as_bool() { SW_RESTORE } else { how });
        make_room(hwnd, follow);
        let _ = UpdateWindow(hwnd);
        cover(false);
        if !shy {
            let _ = SetForegroundWindow(hwnd);
        }
        app(|a| {
            a.pulse();
            a.animate();
        });
    }
}

fn hide(hwnd: HWND) {
    let _ = unsafe { ShowWindow(hwnd, SW_HIDE) };
    app(|a| {
        a.commit();
        a.show_sheet(Sheet::Settings);
        a.hover = None;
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
    let Some((on, busy, widget, size, false)) = app(|a| {
        let now = a.update == Update::Switching;
        (a.watch.is_some(), a.boosting, a.s.widget, a.s.widget_size, now)
    }) else {
        return;
    };
    unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        let Ok(sizes) = CreatePopupMenu() else {
            let _ = DestroyMenu(m);
            return;
        };
        for (i, (name, percent)) in widget::SIZES.into_iter().enumerate() {
            let mark = if percent == size { MF_CHECKED } else { MF_STRING };
            let _ = AppendMenuW(sizes, mark, SIZE_ID + i, &HSTRING::from(format!("{name}\t{percent}%")));
        }
        let _ = AppendMenuW(m, MF_STRING, 1, if on { w!("끄기") } else { w!("켜기") });
        let _ = AppendMenuW(m, if busy { MF_GRAYED } else { MF_STRING }, 2, w!("지금 부스트"));
        let _ = AppendMenuW(m, MF_STRING, 3, w!("설정 열기"));
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(m, if widget { MF_CHECKED } else { MF_STRING }, 5, w!("작은 위젯 보이기"));
        let look = MF_POPUP | if widget { MF_STRING } else { MF_GRAYED };
        if AppendMenuW(m, look, sizes.0 as usize, w!("위젯 크기")).is_err() {
            let _ = DestroyMenu(sizes); // 붙이지 못한 메뉴는 따로 지워야 한다
        }
        let _ = AppendMenuW(m, MF_STRING, 6, w!("위젯 꾸미기"));
        let _ = AppendMenuW(m, MF_STRING, 4, w!("프로그램 끝내기"));
        let _ = SetMenuDefaultItem(m, 3, 0);
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        // 이 창을 앞으로 가져와야 메뉴 밖을 눌렀을 때 메뉴가 닫힌다
        let before = GetForegroundWindow();
        let _ = SetForegroundWindow(from);
        // 그림을 고르는 창이 떠 있을 때 메뉴를 열었다 닫아도, 그 창은 아직 떠 있다
        let asking = app(|a| std::mem::replace(&mut a.menu_open, true)) == Some(true);
        let picked = TrackPopupMenu(m, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, p.x, p.y, None, from, None);
        let _ = PostMessageW(Some(from), WM_NULL, WPARAM(0), LPARAM(0));
        app(|a| a.menu_open = asking);
        let _ = DestroyMenu(m);
        if from != hwnd {
            let _ = SetForegroundWindow(before); // 위젯은 쓰던 창을 방해하지 않는다
        }
        match picked.0 {
            1 => {
                app(|a| a.set_power(!on));
            }
            2 => {
                app(|a| a.boost(false));
            }
            3 => show(hwnd, false),
            4 => {
                let _ = DestroyWindow(hwnd);
            }
            5 => {
                app(|a| a.set_widget(!widget));
            }
            6 => {
                show(hwnd, false);
                app(|a| a.turn_to(Sheet::Looks));
            }
            id if id as usize >= SIZE_ID => {
                app(|a| a.choose_size(widget::SIZES[id as usize - SIZE_ID].1));
            }
            _ => {
                app(|a| a.switch_if_idle());
            }
        }
    }
}

pub fn point(l: LPARAM) -> (i32, i32) {
    (l.0 as i16 as i32, (l.0 >> 16) as i16 as i32)
}

fn to_client(hwnd: HWND, (x, y): (i32, i32)) -> (i32, i32) {
    let mut p = POINT { x, y };
    let _ = unsafe { ScreenToClient(hwnd, &mut p) };
    (p.x, p.y)
}

/// 마우스가 창을 벗어나면 WM_MOUSELEAVE 를 받는다
pub fn track_leave(hwnd: HWND) {
    if hooks::many() {
        return; // 시험에서는 실제 마우스가 창 위에 없다
    }
    let mut t = TRACKMOUSEEVENT {
        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: TME_LEAVE,
        hwndTrack: hwnd,
        dwHoverTime: 0,
    };
    let _ = unsafe { TrackMouseEvent(&mut t) };
}

extern "system" fn window(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // 배율을 걷어 낸 좌표
    let at = |(x, y): (i32, i32), a: &App| (x as f32 * 96.0 / a.dpi as f32, y as f32 * 96.0 / a.dpi as f32);
    let handled = match msg {
        WM_PAINT => app(|a| a.paint()).is_some(),
        WM_ERASEBKGND => return LRESULT(1),
        // 창 전체를 우리가 그리는 영역으로 쓴다
        WM_NCCALCSIZE if w.0 != 0 => return LRESULT(0),
        WM_NCHITTEST => {
            let grab = app(|a| {
                let (x, y) = at(to_client(hwnd, point(l)), a);
                a.grabs_window(x, y)
            });
            return LRESULT(if grab == Some(true) { HTCAPTION } else { HTCLIENT } as isize);
        }
        WM_NCLBUTTONDOWN => {
            app(|a| a.commit());
            false
        }
        WM_SETCURSOR if l.0 as u32 & 0xFFFF == HTCLIENT => {
            let mut p = POINT::default();
            let _ = unsafe { GetCursorPos(&mut p) };
            let id = app(|a| {
                let (x, y) = at(to_client(hwnd, (p.x, p.y)), a);
                a.cursor(x, y)
            });
            unsafe { SetCursor(LoadCursorW(None, id.unwrap_or(IDC_ARROW)).ok()) };
            return LRESULT(1);
        }
        WM_TIMER => app(|a| match w.0 {
            TICK => {
                a.show_widget();
                a.measure();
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
            TIDY => record::tidy(),
            _ => {}
        })
        .is_some(),
        WM_MOUSEMOVE => app(|a| {
            track_leave(hwnd);
            let (x, y) = at(point(l), a);
            a.mouse_move(x, y);
        })
        .is_some(),
        WM_MOUSELEAVE => app(|a| {
            a.hover = None;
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
            let _ = unsafe { ReleaseCapture() };
            match done.flatten() {
                Some(Ctl::Close) => hide(hwnd),
                Some(Ctl::Minimize) => {
                    let _ = unsafe { ShowWindow(hwnd, SW_MINIMIZE) };
                }
                _ => {}
            }
            true
        }
        WM_CAPTURECHANGED => app(|a| a.mouse_up(None)).is_some(),
        WM_MOUSEWHEEL => app(|a| {
            let (x, y) = at(to_client(hwnd, point(l)), a);
            a.wheel(x, y, (w.0 >> 16) as i16 > 0);
        })
        .is_some(),
        WM_KEYDOWN => {
            // 누르고 있는 Enter·Space 는 한 번으로 친다. 「모두 지우기」를 두 번 누른 것이 되면 안 된다.
            let (vk, held) = (VIRTUAL_KEY(w.0 as u16), l.0 & 1 << 30 != 0);
            if held && matches!(vk, VK_RETURN | VK_SPACE) {
                return LRESULT(0);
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
                let _ = unsafe { DestroyWindow(hwnd) };
            }
            true
        }
        WM_APP_TRAY => {
            match l.0 as u32 & 0xFFFF {
                NIN_SELECT => show(hwnd, false),
                WM_CONTEXTMENU => menu(hwnd, hwnd),
                WM_MOUSEMOVE => {
                    app(|a| a.measure());
                }
                _ => {}
            }
            true
        }
        WM_DPICHANGED => {
            let r = unsafe { *(l.0 as *const RECT) };
            let area = screen(unsafe { MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST) }).1;
            let dpi = fit((w.0 & 0xFFFF) as u32, area.bottom - area.top);
            app(|a| a.dpi = dpi);
            let (w, h) = size(dpi);
            let _ = unsafe { SetWindowPos(hwnd, None, r.left, r.top, w, h, SWP_NOZORDER | SWP_NOACTIVATE) };
            app(|a| a.redraw());
            true
        }
        WM_DISPLAYCHANGE => {
            app(|a| a.fit_widget());
            false
        }
        WM_SETTINGCHANGE => {
            app(|a| {
                a.theme = Theme::load();
                a.widget.stale();
                a.animate();
                a.fit_widget(); // 작업 표시줄을 옮겼을 때도 이 메시지가 온다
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
            unsafe { PostQuitMessage(0) };
            true
        }
        _ if msg == taskbar_created() => app(|a| {
            a.tray.forget();
            a.refresh_tray();
        })
        .is_some(),
        _ => false,
    };
    if handled {
        LRESULT(0)
    } else {
        unsafe { DefWindowProcW(hwnd, msg, w, l) }
    }
}

/// 탐색기(작업 표시줄)가 다시 시작됐을 때 오는 메시지
fn taskbar_created() -> u32 {
    use std::sync::OnceLock;
    static ID: OnceLock<u32> = OnceLock::new();
    *ID.get_or_init(|| unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) })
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
