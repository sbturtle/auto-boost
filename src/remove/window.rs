//! 지우기 전에 무엇을 지울지 보여 주고, 지운 결과를 알려 주는 창

use super::{find, remove, Found};
use crate::gfx::{alpha, mix, rect, rgb, Align, Buffer, Font, Gfx, Rect};
use crate::hooks;
use crate::tray::icon;
use crate::ui::{self, duck, match_theme, monitor_at, Theme, WHITE};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use windows::core::{w, Result};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_CAPTION_COLOR};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const W: f32 = 392.0;
const H: f32 = 452.0;
const PANEL: Rect = rect(20.0, 184.0, W - 40.0, 180.0);
const ROW: f32 = 56.0;
const STYLE: WINDOW_STYLE = WINDOW_STYLE(WS_CAPTION.0 | WS_SYSMENU.0 | WS_MINIMIZEBOX.0);
const WM_APP_DONE: u32 = WM_APP + 1;
const RED: u32 = 0xD93A2B;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Step {
    /// 지울지 묻는다
    Ask,
    Busy,
    Done,
    /// 지우지 못하고 남은 것이 있다
    Left,
    /// 누구 것인지 읽지 못해서 남겨 둔 파일만 있다
    Unsure,
    /// 떠 있는 프로그램을 끝내지 못했다
    Running,
    /// 처음부터 지울 것이 없었다
    Nothing,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Ctl {
    Close,
    Remove,
}

struct App {
    hwnd: HWND,
    dpi: u32,
    step: Step,
    /// 처음에 찾은 것과 지금 남은 것
    found: Found,
    left: Found,
    /// 프로그램이 있던 자리. 파일이 하나씩 지워져도 잊지 않는다.
    places: Vec<PathBuf>,
    done: Option<Receiver<(bool, Found)>>,
    gfx: Option<Gfx>,
    buffer: Option<Buffer>,
    theme: Theme,
    hover: Option<Ctl>,
    down: Option<Ctl>,
    focus: Option<Ctl>,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

fn app<T>(f: impl FnOnce(&mut App) -> T) -> Option<T> {
    APP.with(|a| a.try_borrow_mut().ok()?.as_mut().map(f))
}

/// 한 폴더에 있는 파일들의 이름과 그 폴더. 폴더가 길어서 잘려도 이름은 보이게 앞에 적는다.
/// 뒤의 파일은 끝만 다르므로 끝만 적는다(AutoBoost.exe.new, .old).
/// 다른 폴더에도 있으면 몇 곳인지 적는다. 앞의 것을 지우고 다시 누르면 다음 폴더가 나온다.
fn places(files: &[PathBuf]) -> String {
    let mut folders: Vec<&Path> = files.iter().filter_map(|f| f.parent()).collect();
    folders.dedup();
    let Some(first) = folders.first() else { return String::new() };
    let mut here = files.iter().filter(|f| f.parent() == Some(first));
    let mut names = here.next().and_then(|f| f.file_name()).unwrap_or_default().to_string_lossy().to_string();
    for end in here.filter_map(|f| f.extension()) {
        names += &format!(", .{}", end.to_string_lossy());
    }
    let many = if folders.len() > 1 { format!("{}곳 · ", folders.len()) } else { String::new() };
    format!("{many}{names} · {}", first.display())
}

impl App {
    fn new(hwnd: HWND, dpi: u32) -> Self {
        let found = find(&[]);
        App {
            hwnd,
            dpi,
            step: if found.is_empty() { Step::Nothing } else { Step::Ask },
            left: found.clone(),
            places: found.programs.clone(),
            found,
            done: None,
            gfx: None,
            buffer: None,
            theme: Theme::load(),
            hover: None,
            down: None,
            focus: None,
        }
    }

    fn redraw(&self) {
        let _ = unsafe { InvalidateRect(self.hwnd, None, false) };
    }

    fn asks(&self) -> bool {
        matches!(self.step, Step::Ask | Step::Left | Step::Unsure | Step::Running)
    }

    fn enabled(&self, c: Ctl) -> bool {
        self.step != Step::Busy && (c == Ctl::Close || self.asks())
    }

    fn area(&self, c: Ctl) -> Rect {
        let y = H - 66.0;
        match c {
            Ctl::Close if self.asks() => rect(20.0, y, 112.0, 46.0),
            Ctl::Remove if self.asks() => rect(142.0, y, W - 162.0, 46.0),
            _ => rect(20.0, y, W - 40.0, 46.0),
        }
    }

    fn hit(&self, (x, y): (f32, f32)) -> Option<Ctl> {
        [Ctl::Close, Ctl::Remove].into_iter().find(|c| self.enabled(*c) && self.area(*c).has(x, y))
    }

    /// 끝내야 하면 true
    fn activate(&mut self, c: Ctl) -> bool {
        if c == Ctl::Close {
            return true;
        }
        (self.step, self.focus) = (Step::Busy, None);
        let (to, from) = channel();
        self.done = Some(from);
        let (places, hwnd) = (self.places.clone(), self.hwnd.0 as isize);
        std::thread::spawn(move || {
            let closed = remove(&places);
            let _ = to.send((closed, find(&places)));
            let _ = unsafe { PostMessageW(HWND(hwnd as _), WM_APP_DONE, WPARAM(0), LPARAM(0)) };
        });
        self.redraw();
        false
    }

    fn finish(&mut self) {
        let Some((closed, left)) = self.done.take().and_then(|d| d.try_recv().ok()) else { return };
        self.step = match (closed, left.is_empty()) {
            (_, true) => Step::Done,
            (true, _) if left.only_unsure() => Step::Unsure,
            (true, _) => Step::Left,
            (false, _) => Step::Running,
        };
        let new = left.programs.iter().filter(|p| !self.places.contains(p)).cloned().collect::<Vec<_>>();
        self.places.extend(new);
        self.left = left;
        self.redraw();
    }

    fn move_focus(&mut self) {
        let next = if self.focus == Some(Ctl::Close) { Ctl::Remove } else { Ctl::Close };
        self.focus = Some(if self.enabled(next) { next } else { Ctl::Close }).filter(|c| self.enabled(*c));
        self.redraw();
    }

    // --- 그리기 ---

    fn words(&self) -> (&'static str, &'static str) {
        match self.step {
            Step::Ask => ("자동 부스트를 지울까요?", "아래 항목을 지우면 되돌릴 수 없어요"),
            Step::Busy => ("지우는 중이에요", "잠시만 기다려 주세요"),
            Step::Done => ("깔끔하게 지웠어요", "이 삭제 프로그램도 이제 지워도 돼요"),
            Step::Left => ("지우지 못한 것이 있어요", "잠시 뒤에 다시 눌러 주세요"),
            Step::Unsure => ("확인하지 못한 파일이 남았어요", "자동 부스트의 파일이면 직접 지워 주세요"),
            Step::Running => ("자동 부스트를 끝내지 못했어요", "트레이 아이콘에서 직접 끝낸 뒤 다시 눌러 주세요"),
            Step::Nothing => ("지울 것이 없어요", "이 PC에서 자동 부스트를 찾지 못했어요"),
        }
    }

    /// 항목마다 이름과 설명, 처음에 있었는지, 아직 남아 있는지
    fn rows(&self) -> [(&'static str, String, bool, bool); 3] {
        let (f, l) = (&self.found, &self.left);
        let program = match &f.programs[..] {
            [] if f.is_empty() => "없어요".into(),
            [] => "찾지 못했어요. 남아 있으면 직접 지워 주세요".into(),
            [one] => one.display().to_string(),
            [one, more @ ..] => format!("{}곳 · {}", more.len() + 1, one.display()),
        };
        let data = match (f.settings, f.records) {
            (false, None) => "없어요".into(),
            (true, None) => "설정".into(),
            (_, Some(0)) => "쓰다 만 앱 기록".into(),
            (_, Some(n)) => format!("앱 기록 {n}일 치 포함"),
        };
        let startup = if f.startup { "등록되어 있어요" } else { "등록되어 있지 않아요" };
        [
            ("프로그램", program, !f.programs.is_empty(), !l.programs.is_empty() || !l.unsure.is_empty()),
            ("Windows 켤 때 같이 시작", startup.into(), f.startup, l.startup),
            ("설정과 앱 기록", data, f.has_data(), l.has_data()),
        ]
    }

    fn draw(&self, g: &Gfx) -> Result<()> {
        let t = &self.theme;
        g.fill(rect(0.0, 0.0, W, H), 0.0, t.sheet);
        let mid = W / 2.0;
        g.fill(rect(mid - 46.0, 81.0, 92.0, 16.0), 8.0, alpha(t.blue, 0.2));
        duck(g, (mid, 78.0), 0.0, (-2.6, 2.6), !matches!(self.step, Step::Done | Step::Nothing));
        let (title, about) = self.words();
        let bad = matches!(self.step, Step::Left | Step::Unsure | Step::Running);
        g.text(title, rect(0.0, 114.0, W, 26.0), Font::Head, Align::Center, t.text);
        g.text(about, rect(0.0, 141.0, W, 22.0), Font::Small, Align::Center, if bad { t.bad } else { t.sub });

        g.fill(PANEL, 18.0, t.panel);
        for (i, (name, note, had, left)) in self.rows().into_iter().enumerate() {
            let y = PANEL.y + 6.0 + ROW * i as f32;
            let gone = had && !left;
            let note = match self.step {
                Step::Unsure if had && left => places(&self.left.unsure),
                Step::Left if had && left => "지우지 못했어요".into(),
                Step::Done | Step::Left | Step::Unsure if gone => "지웠어요".into(),
                _ => note,
            };
            self.draw_mark(g, (PANEL.x + 26.0, y + ROW / 2.0), had, gone);
            let x = PANEL.x + 50.0;
            let w = PANEL.x + PANEL.w - 18.0 - x;
            g.text(name, rect(x, y + 8.0, w, 20.0), Font::Body, Align::Left, if had { t.text } else { t.sub });
            g.name(&note, rect(x, y + 28.0, w, 18.0), Font::Small, t.sub);
        }
        self.draw_buttons(g);
        Ok(())
    }

    /// 지울 것은 빈 동그라미, 지운 것은 체크, 처음부터 없던 것은 점
    fn draw_mark(&self, g: &Gfx, (x, y): (f32, f32), had: bool, gone: bool) {
        let t = &self.theme;
        if gone {
            g.dot((x, y), 9.0, t.blue);
            g.line((x - 3.8, y + 0.2), (x - 1.2, y + 2.9), 1.8, WHITE);
            g.line((x - 1.2, y + 2.9), (x + 4.0, y - 2.7), 1.8, WHITE);
        } else if had {
            let c = if matches!(self.step, Step::Left | Step::Unsure) { t.bad } else { t.off };
            g.frame(rect(x - 9.0, y - 9.0, 18.0, 18.0), 9.0, 1.8, c);
        } else {
            g.dot((x, y), 2.5, t.off);
        }
    }

    fn draw_buttons(&self, g: &Gfx) {
        let t = &self.theme;
        let button = |c: Ctl, words: &str, back, ink| {
            let a = self.area(c);
            let shade = if self.down == Some(c) { 0.16 } else { 0.08 };
            let hot = self.hover == Some(c) || self.down == Some(c);
            g.fill(a, 14.0, if hot { mix(back, rgb(0), shade) } else { back });
            g.text(words, a, Font::Strong, Align::Center, ink);
            if self.focus == Some(c) {
                g.frame(a.grow(3.0), 17.0, 2.0, t.blue);
            }
        };
        match self.step {
            Step::Busy => button(Ctl::Remove, "지우는 중…", t.well, t.sub),
            Step::Done | Step::Nothing => button(Ctl::Close, "닫기", t.blue, WHITE),
            _ => {
                let again = self.step != Step::Ask;
                button(Ctl::Close, if again { "닫기" } else { "취소" }, t.well, t.text);
                button(Ctl::Remove, if again { "다시 지우기" } else { "지우기" }, rgb(RED), WHITE);
            }
        }
    }

    fn paint(&mut self) {
        let mut ps = PAINTSTRUCT::default();
        let dc = unsafe { BeginPaint(self.hwnd, &mut ps) };
        if self.gfx.is_none() {
            self.gfx = Gfx::new().ok();
        }
        if let Some(g) = self.gfx.take() {
            let mut buffer = self.buffer.take();
            let (w, h) = size(self.dpi);
            let all = RECT { left: 0, top: 0, right: w, bottom: h };
            let drawn = g.paint(dc, &mut buffer, (all, (w, h)), self.dpi, |g| self.draw(g));
            (self.gfx, self.buffer) = (drawn.is_ok().then_some(g), buffer);
            hooks::areas(|| [Ctl::Close, Ctl::Remove].map(|c| (format!("{c:?}"), self.area(c))).to_vec());
        }
        let _ = unsafe { EndPaint(self.hwnd, &ps) };
    }
}

// ---------------------------------------------------------------- 창

pub fn run() -> Result<()> {
    unsafe {
        let me: HINSTANCE = GetModuleHandleW(None)?.into();
        let class = w!("AutoBoostUninstallWindow");
        RegisterClassExW(&WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(window),
            hInstance: me,
            hIcon: icon(1, GetSystemMetrics(SM_CXICON)),
            hIconSm: icon(1, GetSystemMetrics(SM_CXSMICON)),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: class,
            ..Default::default()
        });
        let mut at = POINT::default();
        let _ = GetCursorPos(&mut at);
        let area = ui::screen(monitor_at(at.x, at.y)).1;
        // 띄울 화면에 먼저 만들어야 그 화면의 배율을 알 수 있다
        let name = w!("자동 부스트 지우기");
        let none = WINDOW_EX_STYLE(0);
        let hwnd = CreateWindowExW(none, class, name, STYLE, area.left, area.top, 100, 100, None, None, me, None)?;
        let (dpi, (w, h)) = fit(hwnd, hooks::dpi().unwrap_or_else(|| GetDpiForWindow(hwnd)), &area);
        let (x, y) = ((area.left + area.right - w) / 2, (area.top + area.bottom - h) / 2);
        let _ = SetWindowPos(hwnd, None, x, y.max(area.top), w, h, SWP_NOZORDER | SWP_NOACTIVATE);
        let new = App::new(hwnd, dpi);
        APP.with(|a| *a.borrow_mut() = Some(new));
        match_caption(hwnd);
        let _ = ShowWindow(hwnd, if hooks::many() { SW_SHOWNOACTIVATE } else { SW_SHOWNORMAL });

        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            DispatchMessageW(&m);
        }
        APP.with(|a| a.borrow_mut().take());
    }
    Ok(())
}

/// 그리는 곳의 크기
fn size(dpi: u32) -> (i32, i32) {
    let px = |v: f32| (v * dpi as f32 / 96.0).round() as i32;
    (px(W), px(H))
}

/// 그릴 배율과, 제목 줄까지 더한 창의 크기. 배율이 커서 창이 화면보다 길어지면 다 보이는 만큼만 키운다.
fn fit(hwnd: HWND, dpi: u32, area: &RECT) -> (u32, (i32, i32)) {
    let mut r = RECT::default();
    // 제목 줄은 Windows가 그리므로 화면의 진짜 배율을 따른다
    let _ = unsafe { AdjustWindowRectExForDpi(&mut r, STYLE, false, WINDOW_EX_STYLE(0), GetDpiForWindow(hwnd)) };
    let (across, down) = (r.right - r.left, r.bottom - r.top);
    let dpi = dpi.min(((area.bottom - area.top - down) as f32 * 96.0 / H) as u32);
    let (w, h) = size(dpi);
    (dpi, (w + across, h + down))
}

/// 제목 줄을 창 바탕과 같은 색으로 맞춘다. Windows 10은 색을 바꾸지 못해서 기본 모양으로 나온다.
fn match_caption(hwnd: HWND) {
    match_theme(hwnd);
    let Some(c) = app(|a| a.theme.sheet) else { return };
    let part = |v: f32, at: u32| ((v * 255.0).round() as u32) << at;
    let color = COLORREF(part(c.r, 0) | part(c.g, 8) | part(c.b, 16));
    let _ = unsafe { DwmSetWindowAttribute(hwnd, DWMWA_CAPTION_COLOR, &color as *const _ as _, 4) };
}

extern "system" fn window(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let at = |a: &App| {
        let ((x, y), z) = (ui::point(l), a.dpi as f32 / 96.0);
        (x as f32 / z, y as f32 / z)
    };
    let mut close = false;
    let handled = match msg {
        WM_PAINT => app(|a| a.paint()).is_some(),
        WM_ERASEBKGND => return LRESULT(1),
        WM_MOUSEMOVE => app(|a| {
            ui::track_leave(hwnd);
            let now = a.hit(at(a));
            if now != a.hover {
                a.hover = now;
                a.redraw();
            }
        })
        .is_some(),
        WM_MOUSELEAVE => app(|a| {
            a.hover = None;
            a.redraw();
        })
        .is_some(),
        WM_LBUTTONDOWN => app(|a| {
            (a.down, a.focus) = (a.hit(at(a)), None);
            a.redraw();
        })
        .is_some(),
        WM_LBUTTONUP => {
            // 누른 단추 위에서 놓았을 때만 누른 것으로 친다
            let picked = app(|a| {
                let down = a.down.take();
                a.redraw();
                down.filter(|_| down == a.hit(at(a)))
            });
            close = picked.flatten().is_some_and(|c| app(|a| a.activate(c)) == Some(true));
            true
        }
        // 누르고 있는 키가 다음 화면의 단추까지 누르지 않게, 처음 눌렀을 때만 받는다
        WM_KEYDOWN if l.0 & (1 << 30) == 0 => {
            match VIRTUAL_KEY(w.0 as u16) {
                VK_TAB => {
                    app(|a| a.move_focus());
                }
                VK_RETURN | VK_SPACE => {
                    close = app(|a| a.focus.is_some_and(|c| a.enabled(c) && a.activate(c))) == Some(true);
                }
                VK_ESCAPE => close = app(|a| a.enabled(Ctl::Close)) == Some(true),
                _ => {}
            }
            true
        }
        WM_APP_DONE => app(|a| a.finish()).is_some(),
        // 지우는 동안에는 닫히지 않는다
        WM_CLOSE => {
            close = app(|a| a.enabled(Ctl::Close)) == Some(true);
            true
        }
        WM_DPICHANGED => {
            let r = unsafe { *(l.0 as *const RECT) };
            let area = ui::screen(unsafe { MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST) }).1;
            let (dpi, (w, h)) = fit(hwnd, (w.0 & 0xFFFF) as u32, &area);
            app(|a| a.dpi = dpi);
            let _ = unsafe { SetWindowPos(hwnd, None, r.left, r.top, w, h, SWP_NOZORDER | SWP_NOACTIVATE) };
            app(|a| a.redraw());
            true
        }
        WM_SETTINGCHANGE => {
            app(|a| {
                a.theme = Theme::load();
                a.redraw();
            });
            match_caption(hwnd);
            false
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            true
        }
        _ => false,
    };
    if close {
        let _ = unsafe { DestroyWindow(hwnd) };
    }
    if handled {
        LRESULT(0)
    } else {
        unsafe { DefWindowProcW(hwnd, msg, w, l) }
    }
}
