//! 작업 표시줄 오른쪽 아래(트레이) 아이콘과, 거기서 띄우는 알림. 작업 표시줄의 창 아이콘도 여기서 바꾼다.
//! 셋 다 고른 캐릭터를 따라가고, 트레이 아이콘에는 지금 메모리만큼 물이 찬다. 그림은 `icon.rs` 가 그린다.

use crate::gfx::Gfx;
use crate::icon::{self, Level, Swimmer, CALM};
use crate::pet::Look;
use crate::{hooks, win};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Shell::*;

/// 켜졌는지와 물 높이, 마우스를 올리면 나오는 글
type Face = (bool, Option<Level>, String);

/// 아이콘의 한 변(픽셀). 작업 표시줄과 창이 있는 화면의 배율이 다를 수 있다.
#[derive(Clone, Copy, PartialEq)]
pub struct Sizes {
    /// 창 아이콘의 큰 것과 작은 것
    pub window: (i32, i32),
    pub tray: i32,
}

pub struct Tray {
    hwnd: HWND,
    message: u32,
    pub sizes: Sizes,
    /// 물에 띄울 캐릭터. 없으면 번개를 그린다.
    swimmer: Option<Swimmer>,
    /// 작업 표시줄의 창 아이콘. 큰 것과 작은 것이다.
    window: [win::Icon; 2],
    /// 꺼졌을 때와 켜졌을 때의 그림. 물 높이를 보이지 않을 때와 알림에 쓴다.
    still: [win::Icon; 2],
    /// 물 높이에 맞춰 그린 그림
    drawn: Option<win::Icon>,
    added: bool,
    shown: Option<Face>,
}

impl Tray {
    pub fn new(hwnd: HWND, message: u32, sizes: Sizes) -> Self {
        let window = [sizes.window.0, sizes.window.1].map(|size| win::icon(1, size));
        let still = [2, 1].map(|id| win::icon(id, sizes.tray));
        Tray { hwnd, message, sizes, swimmer: None, window, still, drawn: None, added: false, shown: None }
    }

    /// 아이콘의 크기와 캐릭터를 바꾼다. 캐릭터가 없으면 트레이에는 번개를, 창에는 실행 파일의 아이콘을 쓴다.
    /// 트레이에는 다음 `show` 때 나온다.
    pub fn wear(&mut self, sizes: Sizes, look: Option<(&Gfx, Look)>) {
        let swimmer = |size: i32, calm| look.and_then(|(g, look)| Swimmer::new(g, look, size as usize, calm));
        let draw = |size: i32, on: bool, who: Option<&Swimmer>| {
            let drawn = win::Icon::new(size, &icon::paint(size as usize, on, CALM, who));
            drawn.unwrap_or_else(|| win::icon(if on { 1 } else { 2 }, size))
        };
        let window = [sizes.window.0, sizes.window.1]
            .map(|size| swimmer(size, true).map_or_else(|| win::icon(1, size), |s| draw(size, true, Some(&s))));
        let calm = swimmer(sizes.tray, true);
        let still = [false, true].map(|on| draw(sizes.tray, on, calm.as_ref()));
        win::wear(self.hwnd, &window);
        // 창에 새 아이콘을 건 뒤에 예전 것을 버린다
        (self.window, self.still, self.swimmer) = (window, still, swimmer(sizes.tray, false));
        (self.sizes, self.shown) = (sizes, None);
    }

    /// 바뀐 것이 있을 때만 갱신한다. 등록에 실패하면 false(작업 표시줄이 아직 준비되지 않은 경우).
    pub fn show(&mut self, on: bool, level: Option<Level>, tip: String) -> bool {
        let now = Some((on, level, tip));
        if self.shown == now && self.ready() {
            return true;
        }
        self.shown = now;
        // 새 그림을 내건 뒤에 예전 그림을 버린다
        let old = std::mem::replace(
            &mut self.drawn,
            level.and_then(|l| {
                let size = self.sizes.tray;
                win::Icon::new(size, &icon::paint(size as usize, on, l, self.swimmer.as_ref()))
            }),
        );
        let done = self.hang(on);
        drop(old);
        done
    }

    fn hang(&mut self, on: bool) -> bool {
        let mut d = self.data();
        d.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
        d.uCallbackMessage = self.message;
        d.hIcon = self.drawn.as_ref().unwrap_or(&self.still[on as usize]).0;
        if let Some((_, level, tip)) = &self.shown {
            copy(&mut d.szTip, tip);
            if hooks::many() {
                hooks::tray(&format!("{on} {level:?} {}", self.drawn.is_some()), d.hIcon.0 as usize);
                return !hooks::trayless();
            }
        }
        if self.added && win::tray(NIM_MODIFY, &d) {
            return true;
        }
        // 작업 표시줄이 신호만 다시 보내고 아이콘은 남아 있는 경우가 있어, 추가가 안 되면 수정도 해 본다
        self.added = win::tray(NIM_ADD, &d) || win::tray(NIM_MODIFY, &d);
        if self.added {
            d.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            win::tray(NIM_SETVERSION, &d);
        }
        self.added
    }

    /// 아이콘이 나와 있는지
    fn ready(&self) -> bool {
        self.added || hooks::many() && !hooks::trayless()
    }

    /// 알림을 띄운다. 아이콘이 아직 없으면 띄울 수 없어서 false. 방해 금지 중이면 Windows 가 알림 센터에만 넣는다.
    pub fn tell(&self, title: &str, text: &str) -> bool {
        if !self.ready() {
            return false;
        }
        hooks::log(&format!("tell {title} | {text}"));
        if hooks::many() {
            return true;
        }
        let mut d = self.data();
        d.uFlags = NIF_INFO;
        copy(&mut d.szInfoTitle, title);
        copy(&mut d.szInfo, text);
        d.dwInfoFlags = NIIF_USER | NIIF_NOSOUND | NIIF_RESPECT_QUIET_TIME;
        d.hBalloonIcon = self.still[1].0;
        win::tray(NIM_MODIFY, &d)
    }

    /// 탐색기가 다시 시작되면 아이콘이 사라지므로 새로 등록하게 한다
    pub fn forget(&mut self) {
        self.added = false;
    }

    pub fn remove(&mut self) {
        if std::mem::take(&mut self.added) {
            win::tray(NIM_DELETE, &self.data());
        }
    }

    fn data(&self) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: self.hwnd, uID: 1, ..Default::default() }
    }
}

/// 자리가 모자라면 자른다. 마지막 한 칸은 문자열 끝(0)으로 남긴다.
fn copy(to: &mut [u16], text: &str) {
    let room = to.len() - 1;
    for (to, c) in to[..room].iter_mut().zip(text.encode_utf16()) {
        *to = c;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 긴_글은_끝을_남기고_자른다() {
        let mut to = [7u16; 5];
        to[4] = 0;
        copy(&mut to, "가나다라마바");
        assert_eq!(String::from_utf16_lossy(&to), "가나다라\0");
    }
}
