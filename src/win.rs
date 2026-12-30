//! 창, 메뉴, 모니터를 다루는 Windows 함수를 안전하게 감싼 것.
//!
//! 화면 코드(`ui`, `remove`, `tray`)는 Windows 함수를 직접 부르지 않고 여기 있는 것만 쓴다.
//! 이미 사라진 창의 번호(HWND)를 넘겨도 Windows 가 실패로 답할 뿐이라, 부르는 쪽에서 지켜야 할 조건은 없다.

use windows::core::{w, Result, BOOL, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Controls::Dialogs::{ChooseColorW, CC_FULLOPEN, CC_RGBINIT, CHOOSECOLORW};
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::Ime::{ImmAssociateContext, HIMC};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

// ---------------------------------------------------------------- 메시지

/// Windows 가 창에 보낸 메시지. 이 파일에서만 만들 수 있어서, 딸려 온 주소를 믿고 읽을 수 있다.
pub struct Message {
    pub hwnd: HWND,
    pub id: u32,
    pub w: WPARAM,
    pub l: LPARAM,
    _from_windows: (),
}

impl Message {
    /// 배율이 바뀌었을 때(WM_DPICHANGED) Windows 가 권하는 자리
    pub fn advised(&self) -> Option<RECT> {
        let at = self.l.0 as *const RECT;
        (self.id == WM_DPICHANGED && !at.is_null()).then(|| unsafe { *at })
    }
}

/// 창이 메시지를 받아서 하는 일
pub trait Answer {
    /// 답하지 않으면(None) Windows 가 기본으로 하는 일을 한다
    fn answer(m: &Message) -> Option<LRESULT>;
}

extern "system" fn procedure<T: Answer>(hwnd: HWND, id: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let m = Message { hwnd, id, w, l, _from_windows: () };
    T::answer(&m).unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, id, w, l) })
}

/// 끝내라고 할 때까지(`quit`) 메시지를 나눠 준다
pub fn run() {
    let mut m = MSG::default();
    unsafe {
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
}

pub fn quit() {
    unsafe { PostQuitMessage(0) };
}

pub fn post(hwnd: HWND, message: u32, w: usize) {
    let _ = unsafe { PostMessageW(Some(hwnd), message, WPARAM(w), LPARAM(0)) };
}

/// 다른 스레드에서 일을 마치고 창에 알릴 때 쓴다
pub fn bell(hwnd: HWND, message: u32) -> impl FnOnce() + Send + 'static {
    let at = hwnd.0 as isize;
    move || post(HWND(at as _), message, 0)
}

/// 이름을 아는 프로그램끼리 주고받는 메시지의 번호
pub fn named_message(name: &str) -> u32 {
    unsafe { RegisterWindowMessageW(&HSTRING::from(name)) }
}

// ---------------------------------------------------------------- 창 만들기

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Cursor {
    Arrow,
    Hand,
    UpDown,
    LeftRight,
    Move,
}

impl Cursor {
    fn load(self) -> Result<HCURSOR> {
        let id = match self {
            Cursor::Arrow => IDC_ARROW,
            Cursor::Hand => IDC_HAND,
            Cursor::UpDown => IDC_SIZENS,
            Cursor::LeftRight => IDC_SIZEWE,
            Cursor::Move => IDC_SIZEALL,
        };
        unsafe { LoadCursorW(None, id) }
    }
    pub fn set(self) {
        unsafe { SetCursor(self.load().ok()) };
    }
}

fn me() -> HINSTANCE {
    unsafe { GetModuleHandleW(None) }.map(Into::into).unwrap_or_default()
}

/// 다 쓰면 버리는 아이콘
pub struct Icon(pub HICON);

impl Icon {
    /// 픽셀(파랑, 초록, 빨강, 투명도)로 만든다
    pub fn new(size: i32, pixels: &[u8]) -> Option<Icon> {
        let side = usize::try_from(size).ok()?;
        if side == 0 || pixels.len() != side * side * 4 {
            return None;
        }
        // 투명도가 따로 있으므로 가림판은 비워 둔다. 한 줄은 두 바이트의 배수다.
        let mask = vec![0u8; side.div_ceil(16) * 2 * side];
        unsafe { CreateIcon(Some(me()), size, size, 1, 32, mask.as_ptr(), pixels.as_ptr()) }.ok().map(Icon)
    }
}

impl Drop for Icon {
    fn drop(&mut self) {
        let _ = unsafe { DestroyIcon(self.0) };
    }
}

/// 실행 파일에 넣어 둔 아이콘(`build.rs`)
pub fn icon(id: u16, size: i32) -> Icon {
    let icon = unsafe { LoadImageW(Some(me()), PCWSTR(id as usize as _), IMAGE_ICON, size, size, LR_DEFAULTCOLOR) };
    Icon(icon.map(|h| HICON(h.0)).unwrap_or_default())
}

/// 작업 표시줄과 창 전환 화면에 나올 아이콘(큰 것, 작은 것)을 바꾼다. 건 아이콘은 다음에 바꿀 때까지 버리면 안 된다.
pub fn wear(hwnd: HWND, [big, small]: &[Icon; 2]) {
    for (which, icon) in [(ICON_BIG, big), (ICON_SMALL, small)] {
        unsafe { SendMessageW(hwnd, WM_SETICON, Some(WPARAM(which as usize)), Some(LPARAM(icon.0 .0 as isize))) };
    }
}

/// 창 종류에 붙이는 아이콘은 프로그램이 끝날 때까지 쓴다
fn lasting(id: u16, size: i32) -> HICON {
    std::mem::ManuallyDrop::new(icon(id, size)).0
}

/// 창 종류를 등록한다. `icons` 는 작업 표시줄과 제목 줄에 나올 창인지.
pub fn register<T: Answer>(class: &str, style: WNDCLASS_STYLES, cursor: Cursor, icons: bool) -> Result<()> {
    let class = HSTRING::from(class);
    let icon = |size| if icons { lasting(1, unsafe { GetSystemMetrics(size) }) } else { HICON::default() };
    let kind = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        style,
        lpfnWndProc: Some(procedure::<T>),
        hInstance: me(),
        hIcon: icon(SM_CXICON),
        hIconSm: icon(SM_CXSMICON),
        hCursor: cursor.load()?,
        lpszClassName: PCWSTR(class.as_ptr()),
        ..Default::default()
    };
    unsafe { RegisterClassExW(&kind) };
    Ok(())
}

pub struct New<'a> {
    pub class: &'a str,
    pub title: &'a str,
    pub style: WINDOW_STYLE,
    pub extra: WINDOW_EX_STYLE,
    pub at: (i32, i32),
    pub size: (i32, i32),
    /// 주인이 있는 창은 늘 주인보다 위에 있다
    pub owner: Option<HWND>,
}

/// 창을 숨긴 채로 만든다
pub fn create(n: New) -> Result<HWND> {
    let (class, title) = (HSTRING::from(n.class), HSTRING::from(n.title));
    let ((x, y), (w, h)) = (n.at, n.size);
    unsafe { CreateWindowExW(n.extra, &class, &title, n.style, x, y, w, h, n.owner, None, Some(me()), None) }
}

pub fn set_title(hwnd: HWND, title: &str) {
    let _ = unsafe { SetWindowTextW(hwnd, &HSTRING::from(title)) };
}

pub fn destroy(hwnd: HWND) {
    let _ = unsafe { DestroyWindow(hwnd) };
}

/// 한글 입력기를 붙이지 않는다
pub fn no_ime(hwnd: HWND) {
    unsafe { ImmAssociateContext(hwnd, HIMC::default()) };
}

// ---------------------------------------------------------------- 창 모양

fn dress<T>(hwnd: HWND, what: DWMWINDOWATTRIBUTE, value: T) {
    let _ = unsafe { DwmSetWindowAttribute(hwnd, what, &value as *const T as _, size_of::<T>() as u32) };
}

/// 제목 줄까지 직접 그리는 창으로 만든다. 그림자와 둥근 모서리만 Windows 에 맡긴다.
pub fn frameless(hwnd: HWND) {
    let _ = unsafe { DwmExtendFrameIntoClientArea(hwnd, &MARGINS { cyBottomHeight: 1, ..Default::default() }) };
    dress(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND);
    let flags = SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
    let _ = unsafe { SetWindowPos(hwnd, None, 0, 0, 0, 0, flags) };
}

pub fn dark_frame(hwnd: HWND, on: bool) {
    dress(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, BOOL::from(on));
}

pub fn caption_color(hwnd: HWND, color: COLORREF) {
    dress(hwnd, DWMWA_CAPTION_COLOR, color);
}

/// 떠 있어도 보이지 않게 가린다
pub fn cloak(hwnd: HWND, on: bool) {
    dress(hwnd, DWMWA_CLOAK, BOOL::from(on));
}

// ---------------------------------------------------------------- 창의 상태와 자리

pub fn show(hwnd: HWND, how: SHOW_WINDOW_CMD) {
    let _ = unsafe { ShowWindow(hwnd, how) };
}

pub fn visible(hwnd: HWND) -> bool {
    unsafe { IsWindowVisible(hwnd) }.as_bool()
}

/// 작업 표시줄로 내려가 있는지
pub fn iconic(hwnd: HWND) -> bool {
    unsafe { IsIconic(hwnd) }.as_bool()
}

pub fn front() -> HWND {
    unsafe { GetForegroundWindow() }
}

pub fn to_front(hwnd: HWND) {
    let _ = unsafe { SetForegroundWindow(hwnd) };
}

/// 그리는 곳의 크기. 왼쪽 위는 늘 (0, 0)이다.
pub fn inside(hwnd: HWND) -> RECT {
    let mut r = RECT::default();
    let _ = unsafe { GetClientRect(hwnd, &mut r) };
    r
}

pub fn rect_of(hwnd: HWND) -> Option<RECT> {
    let mut r = RECT::default();
    unsafe { GetWindowRect(hwnd, &mut r) }.is_ok().then_some(r)
}

/// 창을 옮긴다. `size` 가 없으면 크기는 그대로 둔다.
pub fn place(hwnd: HWND, (x, y): (i32, i32), size: Option<(i32, i32)>) {
    let ((w, h), keep) = size.map_or(((0, 0), SWP_NOSIZE), |s| (s, SET_WINDOW_POS_FLAGS(0)));
    let _ = unsafe { SetWindowPos(hwnd, None, x, y, w, h, keep | SWP_NOZORDER | SWP_NOACTIVATE) };
}

/// 한 창이 뒤처지지 않게 여러 창을 한 번에 옮긴다
pub fn place_all(all: &[(HWND, POINT)]) {
    unsafe {
        let Ok(mut moves) = BeginDeferWindowPos(all.len() as i32) else { return };
        for (h, at) in all {
            let flags = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
            let Ok(next) = DeferWindowPos(moves, *h, None, at.x, at.y, 0, 0, flags) else { return };
            moves = next;
        }
        let _ = EndDeferWindowPos(moves);
    }
}

pub fn to_client(hwnd: HWND, (x, y): (i32, i32)) -> (i32, i32) {
    let mut p = POINT { x, y };
    let _ = unsafe { ScreenToClient(hwnd, &mut p) };
    (p.x, p.y)
}

pub fn to_screen(hwnd: HWND, (x, y): (i32, i32)) -> (i32, i32) {
    let mut p = POINT { x, y };
    let _ = unsafe { ClientToScreen(hwnd, &mut p) };
    (p.x, p.y)
}

/// Windows 가 그리는 테두리와 제목 줄의 너비와 높이
pub fn frame_size(hwnd: HWND, style: WINDOW_STYLE) -> (i32, i32) {
    let mut r = RECT::default();
    let _ = unsafe { AdjustWindowRectExForDpi(&mut r, style, false, WINDOW_EX_STYLE(0), dpi_of(hwnd)) };
    (r.right - r.left, r.bottom - r.top)
}

// ---------------------------------------------------------------- 그리기

/// 다음에 다시 그리게 한다. `part` 가 있으면 그곳만.
pub fn redraw(hwnd: HWND, part: Option<&RECT>) {
    let _ = unsafe { InvalidateRect(Some(hwnd), part.map(|r| r as *const _), false) };
}

/// 다시 그릴 것이 있으면 지금 그린다
pub fn redraw_now(hwnd: HWND) {
    let _ = unsafe { UpdateWindow(hwnd) };
}

/// WM_PAINT 를 받았을 때 그린다. `draw` 는 그릴 곳과 다시 그려야 하는 자리를 받는다.
pub fn paint(hwnd: HWND, draw: impl FnOnce(HDC, RECT)) {
    let mut p = PAINTSTRUCT::default();
    let dc = unsafe { BeginPaint(hwnd, &mut p) };
    draw(dc, p.rcPaint);
    let _ = unsafe { EndPaint(hwnd, &p) };
}

/// Windows 설정에서 애니메이션을 켜 두었는지
pub fn animations() -> bool {
    let mut on = BOOL(1);
    let _ = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(&mut on as *mut _ as _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    on.as_bool()
}

// ---------------------------------------------------------------- 입력과 타이머

pub fn timer(hwnd: HWND, id: usize, ms: u32) {
    unsafe { SetTimer(Some(hwnd), id, ms, None) };
}

pub fn stop_timer(hwnd: HWND, id: usize) {
    let _ = unsafe { KillTimer(Some(hwnd), id) };
}

/// 마우스가 있는 화면 자리
pub fn mouse() -> (i32, i32) {
    let mut p = POINT::default();
    let _ = unsafe { GetCursorPos(&mut p) };
    (p.x, p.y)
}

/// 단추를 놓을 때까지 창 밖의 마우스도 받는다
pub fn capture(hwnd: HWND) {
    unsafe { SetCapture(hwnd) };
}

pub fn release() {
    let _ = unsafe { ReleaseCapture() };
}

/// 마우스가 창을 벗어나면 WM_MOUSELEAVE 를 받는다
pub fn track_leave(hwnd: HWND) {
    let mut t = TRACKMOUSEEVENT {
        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: TME_LEAVE,
        hwndTrack: hwnd,
        dwHoverTime: 0,
    };
    let _ = unsafe { TrackMouseEvent(&mut t) };
}

pub fn shift() -> bool {
    unsafe { GetKeyState(VK_SHIFT.0 as i32) < 0 }
}

// ---------------------------------------------------------------- 모니터

pub fn monitor_at(x: i32, y: i32) -> HMONITOR {
    unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST) }
}

pub fn monitor_of(hwnd: HWND) -> HMONITOR {
    unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) }
}

pub fn monitor_under(r: &RECT) -> HMONITOR {
    unsafe { MonitorFromRect(r, MONITOR_DEFAULTTONEAREST) }
}

pub fn main_monitor() -> HMONITOR {
    unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) }
}

/// 화면 전체와, 거기서 작업 표시줄을 뺀 곳
pub fn areas(m: HMONITOR) -> (RECT, RECT) {
    let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = unsafe { GetMonitorInfoW(m, &mut i) };
    (i.rcMonitor, i.rcWork)
}

pub fn dpi_of(hwnd: HWND) -> u32 {
    unsafe { GetDpiForWindow(hwnd) }
}

pub fn dpi_at(m: HMONITOR) -> u32 {
    let (mut x, mut y) = (96, 96);
    let _ = unsafe { GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y) };
    x
}

/// 모니터를 가리키는 장치 경로. 배율이나 해상도를 바꿔도 그대로다. 경로가 없는 가상 모니터면 화면 이름(`\\.\DISPLAY1`)을 쓴다.
pub fn monitor_name(m: HMONITOR) -> Vec<u16> {
    let mut i = MONITORINFOEXW::default();
    i.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    let mut d = DISPLAY_DEVICEW { cb: size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
    let text = |name: &[u16]| name.iter().copied().take_while(|c| *c != 0).collect();
    unsafe {
        let _ = GetMonitorInfoW(m, &mut i as *mut _ as *mut MONITORINFO);
        let mut n = 0;
        while EnumDisplayDevicesW(PCWSTR(i.szDevice.as_ptr()), n, &mut d, EDD_GET_DEVICE_INTERFACE_NAME).as_bool() {
            // 떼어 낸 모니터도 목록에 남아 있을 수 있어서 켜진 것을 찾는다
            if d.StateFlags.contains(DISPLAY_DEVICE_ACTIVE) && d.DeviceID[0] != 0 {
                return text(&d.DeviceID);
            }
            n += 1;
        }
    }
    text(&i.szDevice)
}

// ---------------------------------------------------------------- 다른 창 살펴보기

/// 그 자리에 맨 위로 나와 있는 창
pub fn top_at(x: i32, y: i32) -> Option<HWND> {
    let top = unsafe { GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT) };
    (!top.is_invalid()).then_some(top)
}

pub fn class_of(hwnd: HWND) -> String {
    let mut class = [0u16; 32];
    let len = unsafe { GetClassNameW(hwnd, &mut class) }.max(0) as usize;
    String::from_utf16_lossy(&class[..len])
}

/// 제목 줄이 있는 창인지
pub fn titled(hwnd: HWND) -> bool {
    unsafe { GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_CAPTION.0 == WS_CAPTION.0 }
}

/// 최대화한 창인지
pub fn zoomed(hwnd: HWND) -> bool {
    unsafe { IsZoomed(hwnd) }.as_bool()
}

pub fn child(hwnd: HWND, class: &str) -> Option<HWND> {
    unsafe { FindWindowExW(Some(hwnd), None, &HSTRING::from(class), None) }.ok()
}

/// 떠 있는 그 종류의 창 모두
pub fn all_of(class: &str) -> Vec<HWND> {
    let (class, mut all) = (HSTRING::from(class), vec![]);
    while let Ok(h) = unsafe { FindWindowExW(None, all.last().copied(), &class, None) } {
        all.push(h);
    }
    all
}

/// 제목이 있는 창을 띄워 둔 프로그램들
pub fn owners() -> std::collections::HashSet<u32> {
    unsafe extern "system" fn each(h: HWND, out: LPARAM) -> BOOL {
        if IsWindowVisible(h).as_bool() && GetWindowTextLengthW(h) > 0 && GetWindow(h, GW_OWNER).is_err() {
            (*(out.0 as *mut std::collections::HashSet<u32>)).insert(pid_of(h));
        }
        true.into()
    }
    let mut all = std::collections::HashSet::new();
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&mut all as *mut _ as isize)) };
    all
}

pub fn pid_of(hwnd: HWND) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    pid
}

// ---------------------------------------------------------------- 메뉴, 트레이, 고르는 창

/// 놓으면 지워지는 메뉴
pub struct Menu(HMENU);

impl Menu {
    pub fn new() -> Option<Self> {
        unsafe { CreatePopupMenu() }.ok().map(Menu)
    }
    pub fn add(&self, look: MENU_ITEM_FLAGS, id: usize, text: &str) {
        let _ = unsafe { AppendMenuW(self.0, look, id, &HSTRING::from(text)) };
    }
    pub fn line(&self) {
        let _ = unsafe { AppendMenuW(self.0, MF_SEPARATOR, 0, None) };
    }
    /// 다른 메뉴를 안에 넣는다. 넣은 메뉴는 이 메뉴와 함께 지워진다.
    pub fn fold(&self, look: MENU_ITEM_FLAGS, text: &str, inner: Menu) {
        if unsafe { AppendMenuW(self.0, MF_POPUP | look, inner.0 .0 as usize, &HSTRING::from(text)) }.is_ok() {
            std::mem::forget(inner);
        }
    }
    /// 두 번 눌렀을 때 고를 것. 굵게 나온다.
    pub fn bold(&self, id: u32) {
        let _ = unsafe { SetMenuDefaultItem(self.0, id, 0) };
    }
    /// 띄우고 고를 때까지 기다린다. 고르지 않으면 0.
    pub fn pick(&self, (x, y): (i32, i32), owner: HWND) -> usize {
        let how = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON;
        let picked = unsafe { TrackPopupMenu(self.0, how, x, y, None, owner, None) }.0 as usize;
        post(owner, WM_NULL, 0); // 메뉴가 바로 닫히지 않는 오래된 문제를 피한다
        picked
    }
}

impl Drop for Menu {
    fn drop(&mut self) {
        let _ = unsafe { DestroyMenu(self.0) };
    }
}

/// 트레이 아이콘을 더하거나 바꾸거나 지운다
pub fn tray(what: NOTIFY_ICON_MESSAGE, icon: &NOTIFYICONDATAW) -> bool {
    unsafe { Shell_NotifyIconW(what, icon) }.as_bool()
}

/// 이 배율에서 쓰는 큰 아이콘과 작은 아이콘의 한 변. 트레이에는 작은 것을 쓴다.
pub fn icon_sizes(dpi: u32) -> (i32, i32) {
    unsafe { (GetSystemMetricsForDpi(SM_CXICON, dpi), GetSystemMetricsForDpi(SM_CXSMICON, dpi)) }
}

/// 색 고르는 창을 띄운다. 창에서 더한 내 색은 `mine` 에 남는다.
pub fn pick_color(owner: HWND, now: COLORREF, mine: &mut [COLORREF; 16]) -> Option<COLORREF> {
    let mut ask = CHOOSECOLORW {
        lStructSize: size_of::<CHOOSECOLORW>() as u32,
        hwndOwner: owner,
        rgbResult: now,
        lpCustColors: mine.as_mut_ptr(),
        Flags: CC_RGBINIT | CC_FULLOPEN,
        ..Default::default()
    };
    unsafe { ChooseColorW(&mut ask) }.as_bool().then_some(ask.rgbResult)
}

// ---------------------------------------------------------------- 하나만 켜기

/// 이 이름으로 처음 켜진 프로그램인지. 끝날 때까지 이름을 쥐고 있는다.
pub fn first(name: &str) -> Result<bool> {
    let name = HSTRING::from(name);
    unsafe {
        CreateMutexW(None, false, &name)?;
        Ok(GetLastError() != ERROR_ALREADY_EXISTS)
    }
}

/// 주소를 기본 브라우저나 Windows 설정으로 연다. 여는 데 오래 걸릴 수 있어서 창 스레드에서 부르지 않는다.
pub fn open(url: &str) -> bool {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        let r = ShellExecuteW(None, w!("open"), &HSTRING::from(url), None, None, SW_SHOWNORMAL);
        CoUninitialize();
        r.0 as usize > 32
    }
}

/// 휴지통에 든 것의 용량
pub fn bin_size() -> u64 {
    let mut b = SHQUERYRBINFO { cbSize: size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
    unsafe { SHQueryRecycleBinW(None, &mut b) }.map_or(0, |_| b.i64Size.max(0) as u64)
}

/// 모든 드라이브의 휴지통을 비운다. 물어보는 것은 부르는 쪽에서 한다.
pub fn empty_bin() -> bool {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        let r = SHEmptyRecycleBinW(None, None, SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND);
        CoUninitialize();
        r.is_ok()
    }
}

/// 이미 떠 있는 우리 창에 알린다. 그 창이 앞으로 나올 수 있게 허락해 준다.
pub fn call(class: &str, message: u32) {
    if let Ok(h) = unsafe { FindWindowW(&HSTRING::from(class), None) } {
        let _ = unsafe { AllowSetForegroundWindow(pid_of(h)) };
        post(h, message, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 픽셀로_만든_아이콘을_그대로_그린다() {
        // 왼쪽은 비우고, 오른쪽은 파랗게 칠한다
        const N: i32 = 16;
        let paint = |i: i32| if i % N < N / 2 { [0; 4] } else { [250, 120, 30, 255] };
        let pixels: Vec<u8> = (0..N * N).flat_map(paint).collect();
        assert!(Icon::new(N, &pixels[4..]).is_none() && Icon::new(0, &[]).is_none() && Icon::new(-1, &[]).is_none());
        let icon = Icon::new(N, &pixels).unwrap();
        let seen = unsafe {
            let screen = GetDC(None);
            let (dc, bmp) = (CreateCompatibleDC(Some(screen)), CreateCompatibleBitmap(screen, N, N));
            ReleaseDC(None, screen);
            let old = SelectObject(dc, bmp.into());
            let _ = PatBlt(dc, 0, 0, N, N, WHITENESS);
            DrawIconEx(dc, 0, 0, icon.0, N, N, 0, None, DI_NORMAL).unwrap();
            let seen = [2, 13].map(|x| GetPixel(dc, x, 8).0);
            SelectObject(dc, old);
            let _ = (DeleteObject(bmp.into()), DeleteDC(dc));
            seen
        };
        assert_eq!(seen, [0xFFFFFF, 0xFA781E]);
    }

    #[test]
    fn 다른_프로그램으로_연다() {
        // 할 일을 주지 않으면 아무것도 띄우지 않고 바로 끝나는 프로그램
        let quiet = format!(r"{}\System32\rundll32.exe", std::env::var("SystemRoot").unwrap());
        assert!(open(&quiet));
    }
}
