//! 작업 표시줄 오른쪽 아래(트레이) 아이콘. 켜져 있으면 파란색, 꺼져 있으면 회색이다.

use crate::win;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::HICON;

pub struct Tray {
    hwnd: HWND,
    message: u32,
    icons: [HICON; 2],
    added: bool,
    shown: Option<(bool, String)>,
}

impl Tray {
    pub fn new(hwnd: HWND, message: u32, dpi: u32) -> Self {
        let size = win::tray_icon_size(dpi);
        Tray { hwnd, message, icons: [win::icon(2, size), win::icon(1, size)], added: false, shown: None }
    }

    /// 바뀐 것이 있을 때만 갱신한다. 등록에 실패하면 false(작업 표시줄이 아직 준비되지 않은 경우).
    pub fn show(&mut self, on: bool, tip: String) -> bool {
        let now = Some((on, tip));
        if self.added && self.shown == now || crate::hooks::many() {
            return true;
        }
        self.shown = now;
        let mut d = self.data();
        d.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
        d.uCallbackMessage = self.message;
        d.hIcon = self.icons[on as usize];
        if let Some((_, tip)) = &self.shown {
            // 마지막 한 칸은 문자열 끝(0)으로 남긴다
            let room = d.szTip.len() - 1;
            for (to, c) in d.szTip[..room].iter_mut().zip(tip.encode_utf16()) {
                *to = c;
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
