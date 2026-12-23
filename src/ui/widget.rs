//! 화면 한쪽에 늘 떠 있는 작은 위젯. 창의 수조를 줄인 모양이고, 누르면 창이 열린다.
//! 그림자는 따로 둔 창에 그린다. 카드와 같은 창에 그리면 그림자가 덮은 곳에 있는 것이 눌리지 않는다.

use super::view::{bolt, Tank, WHITE};
use super::water::{Stir, Water};
use super::*;
use crate::gfx::{alpha, mix, rect, rgb, Align, Buffer, Color, Font};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};

// ---------------------------------------------------------------- 배치 (배율 100% 기준)

/// 창 안에서 카드가 놓이는 곳. 위에는 오리 머리가 나올 자리를 둔다.
const CARD: Rect = rect(0.0, 16.0, 196.0, 84.0);
const ROUND: f32 = 20.0;
const TANK: Tank = Tank { area: CARD, round: ROUND, full: CARD.y + 9.0, zero: CARD.y + CARD.h, scale: 0.5 };
const BUTTON: (f32, f32) = (163.0, CARD.y + 47.0);
const BUTTON_R: f32 = 19.0;
const HIDE: (f32, f32) = (182.0, CARD.y + 14.0);
/// 그림자가 카드 밖으로 나오는 만큼
const SHADE: f32 = 16.0;
/// 화면 가장자리나 창과 띄우는 간격
const GAP: f32 = 12.0;
/// 이만큼 움직이면 누른 것이 아니라 끄는 것으로 본다
const DRAG: f32 = 4.0;
/// 부스트한 결과를 보여 주는 시간
const FRESH: u64 = 10_000;
/// 이만큼 안쪽까지는 양옆 가장자리로 본다. 끌면 크기가 바뀐다.
const EDGE: f32 = 8.0;
/// 메뉴에서 고르는 크기(%)
pub const SIZES: [(&str, u32); 4] = [("작게", 80), ("보통", 100), ("크게", 130), ("아주 크게", 160)];
/// 마우스를 올려 둔 채 가만히 있으면 물결도 멈추는 시간
const LULL: Duration = Duration::from_secs(4);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Part {
    Card,
    Boost,
    Hide,
    /// 양옆 가장자리
    Left,
    Right,
}

impl Part {
    fn is_edge(self) -> bool {
        matches!(self, Part::Left | Part::Right)
    }
}

fn part(x: f32, y: f32) -> Part {
    let near = |(a, b): (f32, f32), r: f32| (x - a).hypot(y - b) < r;
    match (near(HIDE, 11.0), near(BUTTON, BUTTON_R + 3.0)) {
        (true, _) => Part::Hide,
        (_, true) => Part::Boost,
        _ if x < EDGE => Part::Left,
        _ if x >= CARD.w - EDGE => Part::Right,
        _ => Part::Card,
    }
}

// ---------------------------------------------------------------- 상태

/// 누르고 있는 동안
struct Press {
    part: Part,
    /// 처음 누른 화면 자리
    from: (i32, i32),
    /// 카드 안에서 잡은 곳(배율 100% 기준)
    grip: (f32, f32),
    /// 누를 때 카드가 있던 자리와 보이던 크기(%)
    card: RECT,
    size: u32,
    /// 사용자가 고른 크기(%). 작은 화면에서는 보이는 것보다 클 수 있다.
    chosen: u32,
    /// 많이 움직여서 클릭이 아닌지
    moved: bool,
    /// 가장자리를 옆으로 끌어서 크기를 바꾸는 중인지
    pulled: bool,
}

/// 카드에 적는 글자
struct Words {
    n: String,
    /// 숫자 뒤에 붙는 % 의 자리
    unit: f32,
    cpu: String,
    line: String,
}

/// 카드에 보이는 것. 그대로면 다시 그리지 않는다.
#[derive(PartialEq)]
struct Face {
    percent: i64,
    cpu: String,
    line: String,
    threshold: u32,
    /// 기준을 넘었는지. 숫자는 그대로여도 물 색이 바뀐다.
    over: bool,
    /// 켜져 있는지와 부스트하는 중인지. 단추에 마우스를 올려 두면 글자가 그대로여도 바뀐다.
    on: bool,
    busy: bool,
    hover: Option<Part>,
    down: bool,
}

pub struct Widget {
    hwnd: HWND,
    shade: HWND,
    pub shown: bool,
    /// 카드 왼쪽 위의 화면 자리
    at: (i32, i32),
    /// 둔 자리를 바꾸지 않은 채 가장자리를 끌었을 때의 자리와 그 모니터. 둔 모니터가 돌아오면 쓰지 않는다.
    stay: Option<((i32, i32), u32)>,
    dpi: u32,
    pub water: Water,
    hover: Option<Part>,
    /// 마우스가 마지막으로 움직인 때
    touched: Instant,
    press: Option<Press>,
    /// 막 띄워서 물이 차오르는 중. 다 차오르면 처음에만 쓴 메모리를 돌려준다.
    pub filling: bool,
    buffer: Option<Buffer>,
    /// 마지막으로 그린 것. 움직이는 중이거나 다시 그려야 하면 없다.
    drawn: Option<Face>,
    /// 지금 크기에 맞는 그림자가 있는지
    shaded: bool,
}

impl Widget {
    /// 창 두 개를 숨긴 채로 만든다
    pub fn new(me: HINSTANCE) -> Result<Self> {
        let class = w!("AutoBoostWidget");
        let make = |style: WINDOW_EX_STYLE, owner: Option<HWND>| unsafe {
            let style = style | WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            let name = w!("자동 부스트 위젯");
            CreateWindowExW(style, class, name, WS_POPUP, 0, 0, 0, 0, owner.unwrap_or_default(), None, me, None)
        };
        unsafe {
            RegisterClassExW(&WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                style: CS_DBLCLKS,
                lpfnWndProc: Some(window),
                hInstance: me,
                hCursor: LoadCursorW(None, IDC_HAND)?,
                lpszClassName: class,
                ..Default::default()
            });
        }
        // 주인이 있는 창은 늘 주인보다 위에 있으므로 카드가 그림자에 덮이지 않는다
        let shade = make(WS_EX_TRANSPARENT, None)?;
        let hwnd = make(WINDOW_EX_STYLE(0), Some(shade))?;
        Ok(Widget {
            hwnd,
            shade,
            shown: false,
            at: (0, 0),
            dpi: 96,
            water: Water::at(0.0),
            hover: None,
            touched: Instant::now(),
            press: None,
            stay: None,
            filling: false,
            buffer: None,
            drawn: None,
            shaded: false,
        })
    }

    fn px(&self, v: f32) -> i32 {
        (v * self.dpi as f32 / 96.0).round() as i32
    }

    fn point(&self, (x, y): (i32, i32)) -> (f32, f32) {
        let z = self.dpi as f32 / 96.0;
        (x as f32 / z, y as f32 / z)
    }

    /// 카드가 놓인 화면 자리
    pub fn card(&self) -> RECT {
        let (x, y) = self.at;
        RECT { left: x, top: y, right: x + self.px(CARD.w), bottom: y + self.px(CARD.h) }
    }

    /// 배율 100% 기준의 `r` 을 카드 옆 어디에 어떤 크기로 둘지
    fn place(&self, r: Rect) -> (POINT, (i32, i32)) {
        let at = POINT { x: self.at.0 + self.px(r.x - CARD.x), y: self.at.1 + self.px(r.y - CARD.y) };
        (at, (self.px(r.w), self.px(r.h)))
    }

    pub fn monitor(&self) -> HMONITOR {
        monitor_at(self.at.0 + self.px(CARD.w) / 2, self.at.1 + self.px(CARD.h) / 2)
    }

    pub fn held(&self) -> bool {
        self.press.is_some()
    }

    fn down(&self) -> bool {
        self.press.as_ref().is_some_and(|p| self.hover == Some(p.part))
    }

    /// 가장자리를 끌어 크기를 바꾸는 중인지
    fn resizing(&self) -> bool {
        self.press.as_ref().is_some_and(|p| p.pulled)
    }

    /// 다음에 꼭 다시 그리게 한다
    pub fn stale(&mut self) {
        self.drawn = None;
    }
}

/// 카드 창과 그림자 창. 카드 창은 오리 머리까지 담는다.
const BODY: Rect = rect(0.0, 0.0, CARD.w, CARD.y + CARD.h);
const UNDER: Rect = rect(CARD.x - 12.0, CARD.y - 8.0, CARD.w + 24.0, CARD.h + 24.0);

// ---------------------------------------------------------------- 자리

pub fn monitor_at(x: i32, y: i32) -> HMONITOR {
    unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST) }
}

fn dpi_at(m: HMONITOR) -> u32 {
    let (mut x, mut y) = (96, 96);
    let _ = unsafe { GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y) };
    hooks::dpi().unwrap_or(x)
}

/// 모니터를 알아보는 값. 배율이나 해상도를 바꿔도 그대로고, 다른 모니터면 다르다.
fn id_of(m: HMONITOR) -> u32 {
    if let Some(fake) = hooks::monitor() {
        return fake;
    }
    let mut i = MONITORINFOEXW::default();
    i.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    let mut d = DISPLAY_DEVICEW { cb: size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
    let hash = |name: &[u16]| {
        let name = name.iter().take_while(|c| **c != 0);
        name.fold(0x811C_9DC5, |h: u32, c| (h ^ *c as u32).wrapping_mul(0x0100_0193))
    };
    unsafe {
        let _ = GetMonitorInfoW(m, &mut i as *mut _ as *mut MONITORINFO);
        let mut n = 0;
        while EnumDisplayDevicesW(PCWSTR(i.szDevice.as_ptr()), n, &mut d, EDD_GET_DEVICE_INTERFACE_NAME).as_bool() {
            // 떼어 낸 모니터도 목록에 남아 있을 수 있어서 켜진 것을 찾는다
            if d.StateFlags & DISPLAY_DEVICE_ACTIVE != 0 && d.DeviceID[0] != 0 {
                return hash(&d.DeviceID);
            }
            n += 1;
        }
    }
    hash(&i.szDevice) // 이름이 없는 가상 모니터
}

/// 화면 가장자리에서 띄우는 간격
fn gap_at(m: HMONITOR) -> i32 {
    (GAP * dpi_at(m) as f32 / 96.0).round() as i32
}

/// 카드가 간격을 두고 다 들어오는 가장 큰 배율
fn most_dpi(area: &RECT, gap: i32) -> u32 {
    let room = |lo: i32, hi: i32, v: f32| (hi - lo - 2 * gap) as f32 * 96.0 / v;
    room(area.left, area.right, CARD.w).min(room(area.top, area.bottom, CARD.h)).max(1.0) as u32
}

/// `size`%였던 카드를 `by`픽셀 넓혔을 때의 크기(%). 원래 크기 근처에서는 딱 맞춰 준다.
fn percent_of(size: u32, by: i32, dpi: u32) -> u32 {
    if by == 0 {
        return size;
    }
    let size = size as f32 + by as f32 * 100.0 * 96.0 / (CARD.w * dpi as f32);
    let size = if (size - 100.0).abs() < 3.0 { 100.0 } else { size.round() };
    (size as u32).clamp(*WIDGET_SIZE.start(), *WIDGET_SIZE.end())
}

/// 크기를 `size`로 바꾼 카드의 왼쪽 위. 화면 가운데 쪽으로 커지게 위나 아래 한쪽을 그대로 두고, 가로는 `right`면 오른쪽 끝을 지킨다.
fn resized(card: &RECT, (w, h): (i32, i32), area: &RECT, right: bool) -> (i32, i32) {
    let low = card.top + card.bottom > area.top + area.bottom;
    (if right { card.right - w } else { card.left }, if low { card.bottom - h } else { card.top })
}

/// 화면 가장자리에서 `gap` 만큼 안쪽으로 맞춘다
fn keep_in((x, y): (i32, i32), (w, h): (i32, i32), area: &RECT, gap: i32) -> (i32, i32) {
    let fit = |v: i32, size: i32, lo: i32, hi: i32| v.min(hi - gap - size).max(lo + gap);
    (fit(x, w, area.left, area.right), fit(y, h, area.top, area.bottom))
}

pub fn overlap(a: &RECT, b: &RECT) -> bool {
    a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
}

/// 위젯 옆에서 창을 띄울 자리. 위, 아래, 왼쪽, 오른쪽 중에 화면에 다 들어오는 곳을 고른다.
/// 창이 이미 보이면(`now`) 가장 덜 움직이는 곳으로 한다.
pub fn beside(card: &RECT, (w, h): (i32, i32), area: &RECT, gap: i32, now: Option<(i32, i32)>) -> (i32, i32) {
    // 위젯이 화면의 오른쪽에 있으면 오른쪽 끝을, 아래쪽에 있으면 아래쪽 끝을 맞춘다
    let right = card.left + card.right > area.left + area.right;
    let low = card.top + card.bottom > area.top + area.bottom;
    let x = if right { card.right - w } else { card.left }.min(area.right - w).max(area.left);
    let y = if low { card.bottom - h } else { card.top }.min(area.bottom - h).max(area.top);
    let spots = [(x, card.top - gap - h), (x, card.bottom + gap), (card.left - gap - w, y), (card.right + gap, y)];
    let fits = |&(x, y): &(i32, i32)| x >= area.left && y >= area.top && x + w <= area.right && y + h <= area.bottom;
    let far = |&(x, y): &(i32, i32)| now.map_or(0, |(a, b)| (x - a).abs() + (y - b).abs());
    // 어디에도 다 들어오지 않는 작은 화면에서는 위젯과 겹치더라도 창이 다 보이게 한다
    spots.into_iter().filter(fits).min_by_key(far).unwrap_or((if right { area.left } else { area.right - w }, y))
}

/// 그 화면을 통째로 덮은 창이 있는지(동영상, 게임, 발표)
fn covered(m: HMONITOR) -> bool {
    let all = screen(m).0;
    let mut r = RECT::default();
    let mut class = [0u16; 16];
    unsafe {
        let top = |x, y| GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT);
        let one = top(all.left + 1, all.top + 1);
        if one.is_invalid() || one != top(all.right - 2, all.bottom - 2) || GetWindowRect(one, &mut r).is_err() {
            return false;
        }
        let fills = r.left <= all.left && r.top <= all.top && r.right >= all.right && r.bottom >= all.bottom;
        // 작업 표시줄이 없거나 숨는 화면에서는 최대화한 창과 바탕화면도 화면을 다 덮는다
        let titled = GetWindowLongW(one, GWL_STYLE) as u32 & WS_CAPTION.0 == WS_CAPTION.0;
        let len = GetClassNameW(one, &mut class).max(0) as usize;
        let name = String::from_utf16_lossy(&class[..len]);
        fills && !(titled && IsZoomed(one).as_bool()) && name != "Progman" && name != "WorkerW"
    }
}

impl App {
    /// 설정에 맞춰 위젯을 보이거나 숨긴다. 전체 화면으로 무언가를 볼 때는 비켜 준다.
    pub fn show_widget(&mut self) {
        let show = self.s.widget && (self.widget.held() || !covered(self.widget_spot().1));
        if show == self.widget.shown {
            return self.fit_widget();
        }
        let w = &mut self.widget;
        (w.shown, w.filling, w.hover, w.press, w.drawn) = (show, show, None, None, None);
        if show {
            w.water.refill();
            let (at, m) = self.widget_spot();
            self.put_widget(at, m);
            self.draw_widget();
        } else {
            w.buffer = None;
            if !self.open() {
                self.gfx = None;
            }
        }
        for h in [self.widget.shade, self.widget.hwnd] {
            let _ = unsafe { ShowWindow(h, if show { SW_SHOWNA } else { SW_HIDE }) };
        }
        self.animate();
    }

    pub fn set_widget(&mut self, on: bool) {
        self.s.widget = on;
        self.changed();
        self.show_widget();
        self.pulse();
        self.ask_room();
    }

    /// 사용자가 둔 자리와 그 화면. 옮긴 적이 없으면 첫 화면의 오른쪽 아래다.
    /// 그 화면이 없어졌으면 남은 화면에서 가장 가까운 곳이 되고, 다시 연결하면 돌아온다.
    fn widget_spot(&self) -> ((i32, i32), HMONITOR) {
        match self.s.widget_at {
            Some((x, y)) => {
                let m = monitor_at(x.saturating_add(CARD.w as i32 / 2), y.saturating_add(CARD.h as i32 / 2));
                let at = match self.widget.stay {
                    Some((at, id)) if id == id_of(m) => at,
                    _ if self.s.widget_screen.is_none() => self.old_spot((x, y), m),
                    _ => (x, y),
                };
                (at, m)
            }
            None => ((i32::MAX, i32::MAX), unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) }),
        }
    }

    /// 1.2.0까지는 크기가 늘 100%였다. 그때 둔 자리에서 지금 크기로 바꾼 자리
    fn old_spot(&self, at: (i32, i32), m: HMONITOR) -> (i32, i32) {
        let area = screen(m).1;
        let sized = |dpi: u32| {
            let px = |v: f32| (v * dpi as f32 / 96.0).round() as i32;
            (px(CARD.w), px(CARD.h))
        };
        let (w, h) = sized(dpi_at(m));
        let (x, y) = keep_in(at, (w, h), &area, gap_at(m));
        let card = RECT { left: x, top: y, right: x + w, bottom: y + h };
        resized(&card, sized(self.widget_dpi(m)), &area, card.left + card.right > area.left + area.right)
    }

    /// 모니터나 배율, 작업 표시줄이 바뀌었을 때
    pub fn fit_widget(&mut self) {
        if self.widget.shown && !self.widget.held() {
            let (at, m) = self.widget_spot();
            self.put_widget(at, m);
        }
    }

    /// 화면 배율에 사용자가 고른 크기를 곱한 것. 위젯은 모두 이 배율로 그린다. 작은 화면에서는 다 보일 만큼만 키운다.
    fn widget_dpi(&self, m: HMONITOR) -> u32 {
        ((dpi_at(m) * self.s.widget_size + 50) / 100).min(most_dpi(&screen(m).1, gap_at(m)))
    }

    /// 위젯이 사용자가 둔 모니터에 있는지. 그 모니터를 떼었으면 다른 모니터에 나와 있다. 모르면 아니라고 본다.
    fn at_home(&self) -> bool {
        self.s.widget_at.is_none() || self.s.widget_screen == Some(id_of(self.widget.monitor()))
    }

    /// 지금 자리를 사용자가 둔 자리로 기억한다
    fn keep_spot(&mut self) {
        self.widget.stay = None;
        if self.s.widget_at.is_none() {
            // 처음 자리인 구석에 그대로 있으면 화면이 바뀌어도 구석을 따라가게 둔다
            let ((at, m), w) = (self.widget_spot(), &self.widget);
            if keep_in(at, (w.px(CARD.w), w.px(CARD.h)), &screen(m).1, gap_at(m)) == w.at {
                return;
            }
        }
        self.s.widget_at = Some(self.widget.at);
        self.s.widget_screen = Some(id_of(self.widget.monitor()));
    }

    /// `card` 자리에 있던 위젯의 크기를 바꾼다
    fn size_widget(&mut self, size: u32, card: RECT, right: bool) {
        let m = self.widget.monitor();
        self.s.widget_size = size;
        let px = |v: f32| (v * self.widget_dpi(m) as f32 / 96.0).round() as i32;
        let at = resized(&card, (px(CARD.w), px(CARD.h)), &screen(m).1, right);
        self.put_widget(at, m);
    }

    /// 메뉴에서 크기를 골랐을 때
    pub fn choose_size(&mut self, size: u32) {
        let card = self.widget.card();
        // 옮긴 적이 없으면 화면 구석에 그대로 있고, 둔 자리에서 비켜나 있으면 크기만 바꾼다
        if self.widget.shown && self.s.widget_at == Some(self.widget.at) && self.at_home() {
            let area = screen(self.widget.monitor()).1;
            self.size_widget(size, card, card.left + card.right > area.left + area.right);
            self.keep_spot();
        }
        self.widget.stay = None; // 끌어서 바꾼 크기에 맞춘 자리는 새 크기에 맞지 않는다
        self.s.widget_size = size;
        self.fit_widget();
        self.ask_room();
        self.changed();
    }

    /// 창이 위젯을 가리는 자리에 있으면 비키게 한다
    fn ask_room(&self) {
        let _ = unsafe { PostMessageW(self.hwnd, WM_APP_ROOM, WPARAM(0), LPARAM(0)) };
    }

    /// 그 화면 안에서 `at` 에 가장 가까운 곳에 놓는다
    fn put_widget(&mut self, at: (i32, i32), m: HMONITOR) {
        let (dpi, gap) = (self.widget_dpi(m), gap_at(m));
        let w = &mut self.widget;
        let resized = std::mem::replace(&mut w.dpi, dpi) != dpi;
        let at = keep_in(at, (w.px(CARD.w), w.px(CARD.h)), &screen(m).1, gap);
        let moved = std::mem::replace(&mut w.at, at) != at;
        if resized {
            w.shaded = false;
            return self.draw_widget();
        }
        if !moved {
            return;
        }
        let w = &self.widget;
        unsafe {
            // 그림자가 뒤처지지 않게 한 번에 옮긴다
            let Ok(mut all) = BeginDeferWindowPos(2) else { return };
            for (h, r) in [(w.shade, UNDER), (w.hwnd, BODY)] {
                let (at, _) = w.place(r);
                let flags = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
                let Ok(next) = DeferWindowPos(all, h, None, at.x, at.y, 0, 0, flags) else { return };
                all = next;
            }
            let _ = EndDeferWindowPos(all);
        }
    }

    // --- 입력 ---

    fn press_widget(&mut self, at: (i32, i32)) {
        if self.update == Update::Switching {
            return; // 곧 새 버전의 위젯으로 바뀐다
        }
        // 화면이 작아서 고른 크기보다 작게 나와 있으면 보이는 크기에서 시작한다
        let real = dpi_at(self.widget.monitor());
        let whole = self.widget.dpi == (real * self.s.widget_size + 50) / 100;
        let size = if whole { self.s.widget_size } else { self.widget.dpi * 100 / real };
        let w = &mut self.widget;
        let (x, y) = w.point(at);
        w.press = Some(Press {
            part: part(x, y),
            from: to_screen(w.hwnd, at),
            grip: (x - CARD.x, y - CARD.y),
            card: w.card(),
            size,
            chosen: self.s.widget_size,
            moved: false,
            pulled: false,
        });
        unsafe { SetCapture(w.hwnd) };
        self.animate();
    }

    fn move_widget(&mut self, at: (i32, i32)) {
        let slack = self.widget.px(DRAG);
        let w = &mut self.widget;
        let Some(p) = &mut w.press else {
            let (x, y) = w.point(at);
            let over = Some(part(x, y));
            let calm = std::mem::replace(&mut w.touched, Instant::now()).elapsed() >= LULL;
            if std::mem::replace(&mut w.hover, over) != over || calm {
                self.animate();
            }
            return;
        };
        let (x, y) = to_screen(w.hwnd, at);
        if !p.moved {
            if (x - p.from.0).abs().max((y - p.from.1).abs()) <= slack {
                return; // 살짝 흔들린 클릭을 끌기로 보지 않는다
            }
            p.moved = true;
            if !p.part.is_edge() {
                unsafe { SetCursor(LoadCursorW(None, IDC_SIZEALL).unwrap_or_default()) };
            }
        }
        if p.part.is_edge() {
            if !p.pulled && (x - p.from.0).abs() <= slack {
                return; // 위아래로만 움직였다
            }
            p.pulled = true;
            // 끄는 가장자리가 마우스를 따라오고 반대쪽은 그대로 있는다
            let (card, left, size, chosen) = (p.card, p.part == Part::Left, p.size, p.chosen);
            let by = if left { p.from.0 - x } else { x - p.from.0 };
            let (m, real) = (w.monitor(), dpi_at(w.monitor()));
            let most = most_dpi(&screen(m).1, gap_at(m)) * 100 / real;
            // 화면이 작아서 더 커질 수 없으면 골라 둔 크기를 그대로 둔다
            let full = by >= 0 && chosen > size;
            let size = if full { chosen } else { percent_of(size, by, real).min(most.max(*WIDGET_SIZE.start())) };
            return self.size_widget(size, card, left);
        }
        let (m, grip) = (monitor_at(x, y), p.grip);
        let z = self.widget_dpi(m) as f32 / 96.0;
        self.put_widget((x - (grip.0 * z) as i32, y - (grip.1 * z) as i32), m);
    }

    /// 누른 곳에서 그대로 뗐으면 그 자리를 돌려준다. 끌어서 옮겼으면 옮긴 자리를 저장한다.
    fn release_widget(&mut self, at: Option<(i32, i32)>) -> Option<Part> {
        let p = self.widget.press.take()?;
        if p.moved {
            if !p.part.is_edge() || self.widget.card() != p.card && self.at_home() {
                self.keep_spot();
            } else if self.widget.card() != p.card {
                self.widget.stay = Some((self.widget.at, id_of(self.widget.monitor())));
            }
            self.changed();
            if p.pulled {
                self.fit_widget();
                self.ask_room();
            }
            return None;
        }
        let w = &self.widget;
        let same = at.map(|at| w.point(at)).is_some_and(|(x, y)| BODY.has(x, y) && part(x, y) == p.part);
        self.animate();
        same.then_some(p.part)
    }

    // --- 움직임 ---

    /// 다음 장면까지 쉴 시간. 마우스로 건드렸거나 부스트하는 중이거나 사용률이 크게 바뀌었을 때만 움직인다.
    pub fn stir_widget(&mut self, dt: f32) -> Option<u32> {
        let stir = match (self.boosting, self.widget.hover) {
            (true, _) => Stir::Rough,
            (_, Some(_)) if self.widget.touched.elapsed() < LULL => Stir::Calm,
            _ => Stir::Still,
        };
        let wait = self.widget.water.step(dt, self.mem.percent as f32, stir);
        wait.map(|ms| ms.max(33)) // 작아서 초당 30장이면 충분하다
    }

    // --- 그리기 ---

    /// 움직이는 중이거나 보이는 것이 바뀌었을 때만 다시 그린다
    pub fn refresh_widget(&mut self, moving: bool) {
        let (top, line) = self.marks(&TANK);
        let face = Face {
            percent: self.mem.percent.round() as i64,
            cpu: self.cpu_line(),
            line: self.widget_line(),
            threshold: self.s.rules.threshold,
            over: top < line,
            on: self.watch.is_some(),
            busy: self.boosting,
            hover: self.widget.hover,
            down: self.widget.down(),
        };
        if moving || self.widget.drawn.as_ref() != Some(&face) {
            self.widget.drawn = (!moving).then_some(face);
            self.draw_widget();
        }
    }

    fn draw_shade(&mut self) {
        let Some(g) = self.gfx.take().or_else(|| Gfx::new().ok()) else { return };
        let (w, mut b) = (&self.widget, None);
        let done = g.float(w.shade, &mut b, w.place(UNDER), w.dpi, |g| {
            g.shadow(rect(CARD.x - UNDER.x, CARD.y - UNDER.y, CARD.w, CARD.h), ROUND, SHADE, 0.34);
            Ok(())
        });
        hooks::picture("shade", b.as_ref());
        self.gfx = done.is_ok().then_some(g);
        self.widget.shaded = matches!(done, Ok(true));
    }

    /// 화면에 내보내지 못했으면 다음 1초에 다시 그린다
    fn draw_widget(&mut self) {
        if !self.widget.shown {
            return;
        }
        if !self.widget.shaded {
            self.draw_shade();
        }
        let Some(g) = self.gfx.take().or_else(|| Gfx::new().ok()) else { return };
        let mut b = self.widget.buffer.take();
        let w = &self.widget;
        hooks::log("draw widget");
        let done = g.float(w.hwnd, &mut b, w.place(BODY), w.dpi, |g| self.draw_card(g));
        if let Err(e) = &done {
            hooks::log(&format!("paint widget {e:?}"));
        }
        hooks::picture("widget", b.as_ref());
        self.gfx = done.is_ok().then_some(g);
        self.widget.buffer = b;
        if !(matches!(done, Ok(true)) && self.widget.shaded) {
            self.widget.stale();
        }
    }

    fn draw_card(&self, g: &Gfx) -> Result<()> {
        let (water, dry) = (&self.widget.water, self.dry());
        let n = format!("{:.0}", self.mem.percent);
        let unit = 18.0 + g.width(&n, Font::Big);
        let words = Words { n, unit, cpu: self.cpu_line(), line: self.widget_line() };
        // 기준선과 테두리는 오리 뒤로 지나가고, 물은 오리 앞을 가린다
        self.draw_sky(g, &TANK, water)?;
        self.draw_lines(g, dry, &words);
        self.draw_duck(g);
        let front = self.draw_water(g, &TANK, water)?;
        self.draw_words(g, dry, &words);
        g.inside(&front, || {
            self.draw_lines(g, WHITE, &words);
            self.draw_words(g, WHITE, &words);
            Ok(())
        })?;
        self.draw_boost(g);
        Ok(())
    }

    fn draw_lines(&self, g: &Gfx, ink: Color, words: &Words) {
        let y = TANK.y(self.s.rules.threshold as f32);
        g.dots((words.unit + 24.0, y), (CARD.w - 14.0, y), 1.6, alpha(ink, 0.45));
        g.frame(CARD, ROUND, 1.0, alpha(rgb(0), 0.1));
    }

    fn draw_words(&self, g: &Gfx, ink: Color, words: &Words) {
        g.text(&words.n, rect(16.0, CARD.y + 7.0, 90.0, 40.0), Font::Big, Align::Left, ink);
        g.text("%", rect(words.unit, CARD.y + 16.0, 30.0, 26.0), Font::BigUnit, Align::Left, ink);
        g.text(&words.cpu, rect(17.0, CARD.y + 43.0, 130.0, 18.0), Font::Tiny, Align::Left, alpha(ink, 0.9));
        g.text(&words.line, rect(17.0, CARD.y + 59.0, 130.0, 18.0), Font::Tiny, Align::Left, alpha(ink, 0.9));

        if self.widget.hover.is_some() {
            let hot = self.widget.hover == Some(Part::Hide);
            let (x, y) = HIDE;
            let ink = alpha(ink, if hot { 1.0 } else { 0.55 });
            g.line((x - 3.4, y - 3.4), (x + 3.4, y + 3.4), 1.4, ink);
            g.line((x - 3.4, y + 3.4), (x + 3.4, y - 3.4), 1.4, ink);
        }
        // 끌어서 크기를 바꿀 수 있는 양옆 손잡이
        if let Some(over) = self.widget.hover {
            let y = CARD.y + CARD.h / 2.0;
            for (edge, x) in [(Part::Left, 5.0), (Part::Right, CARD.w - 5.0)] {
                g.line((x, y - 8.0), (x, y + 8.0), 2.2, alpha(ink, if over == edge { 1.0 } else { 0.35 }));
            }
        }
    }

    fn cpu_line(&self) -> String {
        self.cpu.percent.map_or("CPU …".into(), |p| format!("CPU {p:.0}%"))
    }

    /// 맨 아래의 한 줄. 단추에 마우스를 올리면 그 단추가 하는 일을 알려 준다.
    fn widget_line(&self) -> String {
        let now = sys::awake_ms();
        match (self.widget.hover, &self.last, &self.watch, &self.stopped_at) {
            _ if self.widget.resizing() => format!("크기 {}%", self.s.widget_size),
            (Some(Part::Hide), ..) => "위젯 숨기기".into(),
            (Some(Part::Left | Part::Right), ..) => "끌어서 크기 조절".into(),
            _ if self.boosting => "부스트하는 중…".into(),
            (Some(Part::Boost), ..) => "지금 부스트".into(),
            (_, Some((_, o)), ..) if now.saturating_sub(self.boosted_at) < FRESH => match o.error {
                Some(_) => "부스트하지 못했어요".into(),
                None => format!("{:.1}% → {:.1}%", o.before, o.after),
            },
            // 구석에서 초가 계속 바뀌면 눈에 거슬린다. 정확한 시간은 창에서 보인다.
            (_, _, Some(w), _) => format!("{}분 뒤 확인", w.next.saturating_sub(now).div_ceil(MINUTE).max(1)),
            (_, _, None, Some(at)) => format!("{at}에 껐어요"),
            _ => "꺼져 있어요".into(),
        }
    }

    fn draw_boost(&self, g: &Gfx) {
        let ((x, y), r) = (BUTTON, BUTTON_R);
        let shade = match (self.widget.hover == Some(Part::Boost), self.widget.down()) {
            (true, true) => 1.0,
            (true, false) => 0.5,
            _ => 0.0,
        };
        g.shadow(rect(x - r, y - r, r * 2.0, r * 2.0), r, 9.0, 0.22);
        g.dot((x, y), r, mix(WHITE, rgb(0xD3E6FF), shade));
        let ink = mix(rgb(0x76828F), rgb(0x2F7CF6), self.knobs[0]);
        if self.boosting {
            // 끝날 때까지 단추 가장자리를 도는 표시
            let from = self.widget.water.rise * 1.6;
            let ring = (0..=20).map(|i| from + i as f32 * 0.09).map(|a| (x + 15.0 * a.cos(), y + 15.0 * a.sin()));
            if let Ok(p) = g.path(&ring.collect::<Vec<_>>(), false) {
                g.trace(&p, 2.2, ink);
            }
        }
        bolt(g, (x, y), if self.boosting { 14.0 } else { 18.0 }, ink);
    }

    /// 물에 떠서 사용률을 지켜보는 오리. 물결을 따라 오르내리며 기울고, 꺼져 있으면 잔다.
    fn draw_duck(&self, g: &Gfx) {
        let water = &self.widget.water;
        let surface = |x: f32| TANK.y(water.level) + water.wave(x / TANK.scale, false) * TANK.scale;
        let x = 118.0;
        let tilt = ((surface(x + 9.0) - surface(x - 9.0)) / 18.0).atan();
        duck(g, (x, surface(x)), tilt, (1.0, 1.0), self.watch.is_some());
    }
}

/// 물에 뜬 오리. `at` 은 물에 닿는 자리다. 가로 크기가 음수면 오른쪽을 본다. 깨어 있지 않으면 눈을 감는다.
pub fn duck(g: &Gfx, (x0, y0): (f32, f32), tilt: f32, (w, h): (f32, f32), awake: bool) {
    const BODY: [(f32, f32); 11] = [
        (-10.6, -1.5),
        (-8.0, 3.6),
        (-1.0, 5.6),
        (6.5, 4.4),
        (11.0, -0.6),
        (13.6, -8.2),
        (10.4, -7.2),
        (6.4, -4.6),
        (1.6, -5.4),
        (-4.0, -8.6),
        (-9.2, -6.4),
    ];
    const WING: [(f32, f32); 6] = [(-1.6, -1.8), (1.0, 1.4), (5.6, 1.0), (8.6, -2.8), (5.0, -2.6), (1.4, -3.6)];
    const BEAK: [(f32, f32); 6] =
        [(-10.6, -13.6), (-13.4, -12.8), (-16.8, -12.4), (-15.6, -10.2), (-12.6, -9.2), (-10.0, -9.8)];
    let (sin, cos) = tilt.sin_cos();
    let at = |(x, y): (f32, f32)| (x0 + x * w * cos - y * h * sin, y0 + x * w * sin + y * h * cos);
    let shape = |points: &[(f32, f32)], c: Color| {
        let points: Vec<_> = curve(points).into_iter().map(at).collect();
        if let Ok(p) = g.path(&points, true) {
            g.fill_path(&p, c);
        }
    };
    shape(&BEAK, rgb(0xFF8A3D));
    shape(&BODY, rgb(0xFFD23F));
    g.dot(at((-5.6, -12.6)), 6.6 * h, rgb(0xFFD23F));
    shape(&WING, rgb(0xF7B52C));
    g.dot(at((-4.0, -10.2)), 1.5 * h, alpha(rgb(0xFF7A59), 0.5));
    if awake {
        g.dot(at((-8.0, -13.8)), 1.25 * h, rgb(0x33261D));
        g.dot(at((-8.4, -14.2)), 0.45 * h, WHITE);
    } else {
        let lid = |i: i32| (-8.2 + 1.5 * (i as f32 / 4.0), -13.6 + 0.7 * (1.0 - (i as f32 / 4.0).powi(2)));
        let points: Vec<_> = (-4..=4).map(lid).map(at).collect();
        if let Ok(p) = g.path(&points, false) {
            g.trace(&p, 0.9 * h, rgb(0x33261D));
        }
    }
}

/// 점들을 지나는 매끄러운 닫힌 곡선
fn curve(p: &[(f32, f32)]) -> Vec<(f32, f32)> {
    let n = p.len();
    let mix = |a: f32, b: f32, c: f32, d: f32, t: f32| {
        b + 0.5 * t * (c - a + t * (2.0 * a - 5.0 * b + 4.0 * c - d + t * (3.0 * (b - c) + d - a)))
    };
    let step = |i: usize, t: f32| {
        let [a, b, c, d] = [n - 1, 0, 1, 2].map(|k| p[(i + k) % n]);
        (mix(a.0, b.0, c.0, d.0, t), mix(a.1, b.1, c.1, d.1, t))
    };
    (0..n).flat_map(|i| (0..8).map(move |k| (i, k as f32 / 8.0))).map(|(i, t)| step(i, t)).collect()
}

// ---------------------------------------------------------------- 창

fn to_screen(hwnd: HWND, (x, y): (i32, i32)) -> (i32, i32) {
    let mut p = POINT { x, y };
    let _ = unsafe { ClientToScreen(hwnd, &mut p) };
    (p.x, p.y)
}

extern "system" fn window(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        // 눌러도 쓰고 있던 창이 뒤로 가지 않는다
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_MOUSEMOVE => {
            track_leave(hwnd);
            app(|a| a.move_widget(point(l)));
        }
        WM_SETCURSOR => {
            let mut p = POINT::default();
            let _ = unsafe { GetCursorPos(&mut p) };
            let edge = app(|a| {
                let (x, y) = a.widget.point(to_client(hwnd, (p.x, p.y)));
                part(x, y).is_edge()
            });
            let id = if edge == Some(true) { IDC_SIZEWE } else { IDC_HAND };
            unsafe { SetCursor(LoadCursorW(None, id).unwrap_or_default()) };
            return LRESULT(1);
        }
        WM_MOUSELEAVE => {
            app(|a| {
                a.widget.hover = None;
                a.animate();
            });
        }
        // 두 번 누르면 창이 열렸다 바로 닫히지 않게, 두 번째(WM_LBUTTONDBLCLK)는 받지 않는다
        WM_LBUTTONDOWN => {
            app(|a| a.press_widget(point(l)));
        }
        WM_LBUTTONUP => {
            let part = app(|a| a.release_widget(Some(point(l)))).flatten();
            let _ = unsafe { ReleaseCapture() };
            match part {
                Some(Part::Card | Part::Left | Part::Right) => {
                    if let Some(main) = app(|a| a.hwnd) {
                        toggle(main);
                    }
                }
                Some(Part::Boost) => {
                    app(|a| a.boost(false));
                }
                Some(Part::Hide) => {
                    app(|a| a.set_widget(false));
                }
                None => {}
            }
        }
        WM_CAPTURECHANGED => {
            app(|a| a.release_widget(None));
        }
        WM_RBUTTONUP => {
            if let Some(main) = app(|a| a.hwnd) {
                menu(main, hwnd);
            }
        }
        WM_DPICHANGED => {
            app(|a| a.fit_widget());
        }
        WM_CLOSE => {}
        _ => return unsafe { DefWindowProcW(hwnd, msg, w, l) },
    }
    LRESULT(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: RECT = RECT { left: 0, top: 0, right: 2560, bottom: 1392 };
    const WINDOW: (i32, i32) = (392, 720);

    fn card(x: i32, y: i32) -> RECT {
        RECT { left: x, top: y, right: x + 196, bottom: y + 84 }
    }

    #[test]
    fn 위젯은_화면_안에_머문다() {
        let keep = |x, y| keep_in((x, y), (196, 84), &AREA, 12);
        assert_eq!(keep(300, 200), (300, 200));
        assert_eq!(keep(i32::MAX, i32::MAX), (2352, 1296)); // 옮긴 적이 없으면 오른쪽 아래
        assert_eq!(keep(-900, 5), (12, 12));
        // 왼쪽에 붙은 모니터는 좌표가 음수다
        let left = RECT { left: -2560, top: -200, right: 0, bottom: 1240 };
        assert_eq!(keep_in((-40, -500), (196, 84), &left, 12), (-208, -188));
    }

    #[test]
    fn 창은_위젯_옆에_다_보이게_열린다() {
        for x in (12..=2352).step_by(60) {
            for y in (12..=1296).step_by(36) {
                for now in [None, Some((2156, 660)), Some((0, 0))] {
                    let (c, (a, b)) = (card(x, y), beside(&card(x, y), WINDOW, &AREA, 12, now));
                    let r = RECT { left: a, top: b, right: a + WINDOW.0, bottom: b + WINDOW.1 };
                    assert!(!overlap(&r, &c), "{x},{y} → {a},{b}");
                    assert!(a >= 0 && b >= 0 && r.right <= 2560 && r.bottom <= 1392, "{x},{y} → {a},{b}");
                }
            }
        }
        // 오른쪽 아래에 있으면 바로 위에 오른쪽 끝을 맞춰서
        assert_eq!(beside(&card(2352, 1296), WINDOW, &AREA, 12, None), (2156, 564));
        // 왼쪽 위에 있으면 바로 아래에 왼쪽 끝을 맞춰서
        assert_eq!(beside(&card(12, 12), WINDOW, &AREA, 12, None), (12, 108));
        // 이미 보이는 창은 가장 덜 움직이는 쪽으로
        assert_eq!(beside(&card(2352, 700), WINDOW, &AREA, 12, Some((1950, 64))), (1948, 64));
        // 어디에도 안 들어가는 작은 화면에서는 겹치더라도 창이 다 보인다
        let small = RECT { left: 0, top: 0, right: 560, bottom: 728 };
        assert_eq!(beside(&card(352, 632), WINDOW, &small, 12, None), (0, 0));
    }

    #[test]
    fn 크기를_바꿔도_한쪽은_그대로다() {
        // 오른쪽 아래에 있으면 왼쪽 위로, 왼쪽 위에 있으면 오른쪽 아래로 커진다
        assert_eq!(resized(&card(2352, 1296), (294, 126), &AREA, true), (2254, 1254));
        assert_eq!(resized(&card(12, 12), (294, 126), &AREA, false), (12, 12));
        assert_eq!(resized(&resized_card((2254, 1254), (294, 126)), (196, 84), &AREA, true), (2352, 1296));
        // 배율 150% 화면에서 100%는 294픽셀이다
        let pulls = [(100, 0, 144), (100, 6, 144), (100, 147, 144), (150, -147, 144), (100, -999, 96), (100, 999, 96)];
        assert_eq!(pulls.map(|(size, by, dpi)| percent_of(size, by, dpi)), [100, 100, 150, 100, 70, 200]);
        // 옆으로 끌지 않았으면 100% 근처여도 그대로 둔다
        assert_eq!((percent_of(103, 0, 144), percent_of(103, -1, 144)), (103, 100));
    }

    #[test]
    fn 작은_화면에서는_다_들어올_만큼만_커진다() {
        let area = RECT { left: 0, top: 0, right: 768, bottom: 1300 };
        let w = (CARD.w * most_dpi(&area, 30) as f32 / 96.0).round() as i32;
        assert!((700..=708).contains(&w), "{w}");
        let flat = RECT { left: 0, top: 0, right: 3000, bottom: 200 };
        assert!(CARD.h * most_dpi(&flat, 12) as f32 / 96.0 <= 176.0);
        assert!(most_dpi(&RECT::default(), 12) >= 1);
    }

    fn resized_card((x, y): (i32, i32), (w, h): (i32, i32)) -> RECT {
        RECT { left: x, top: y, right: x + w, bottom: y + h }
    }

    #[test]
    fn 단추는_자기_자리에서만_눌린다() {
        assert_eq!(part(BUTTON.0, BUTTON.1), Part::Boost);
        assert_eq!(part(HIDE.0, HIDE.1), Part::Hide);
        for (x, y) in [(30.0, 40.0), (100.0, 90.0), (130.0, 60.0), (186.0, 96.0)] {
            assert_eq!(part(x, y), Part::Card, "{x},{y}");
        }
        for y in [20.0, 58.0, 96.0] {
            assert_eq!(part(2.0, y), Part::Left);
            assert_ne!(part(194.0, y), Part::Card);
        }
    }
}
