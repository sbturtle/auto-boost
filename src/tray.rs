//! 작업 표시줄 오른쪽 아래(트레이) 아이콘과, 거기서 띄우는 알림.
//! 아이콘에 지금 메모리만큼 물이 찬다. 기준을 넘으면 주황색, 꺼져 있으면 회색이다.

use crate::{hooks, win};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Shell::*;

/// 아이콘에 담을 물. 메모리 사용률(%)과, 기준을 넘었는지.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Level {
    pub percent: u8,
    pub over: bool,
}

/// 켜졌는지와 물 높이, 마우스를 올리면 나오는 글
type Face = (bool, Option<Level>, String);

pub struct Tray {
    hwnd: HWND,
    message: u32,
    size: i32,
    /// 꺼졌을 때와 켜졌을 때의 그림. 물 높이를 보이지 않을 때 쓴다.
    still: [win::Icon; 2],
    /// 물 높이에 맞춰 그린 그림
    drawn: Option<win::Icon>,
    added: bool,
    shown: Option<Face>,
}

impl Tray {
    pub fn new(hwnd: HWND, message: u32, dpi: u32) -> Self {
        let size = win::tray_icon_size(dpi);
        let still = [win::icon(2, size), win::icon(1, size)];
        Tray { hwnd, message, size, still, drawn: None, added: false, shown: None }
    }

    /// 바뀐 것이 있을 때만 갱신한다. 등록에 실패하면 false(작업 표시줄이 아직 준비되지 않은 경우).
    pub fn show(&mut self, on: bool, level: Option<Level>, tip: String) -> bool {
        let now = Some((on, level, tip));
        if self.shown == now && (self.added || hooks::many()) {
            return true;
        }
        self.shown = now;
        // 새 그림을 내건 뒤에 예전 그림을 버린다
        let old = std::mem::replace(
            &mut self.drawn,
            level.and_then(|l| win::Icon::new(self.size, &paint(self.size as usize, on, l))),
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
                hooks::tray(&format!("{on} {level:?} {}", self.drawn.is_some()));
                return true;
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

    /// 알림을 띄운다. 방해 금지 중이면 Windows 가 알림 센터에만 넣는다.
    pub fn tell(&self, title: &str, text: &str) {
        hooks::log(&format!("tell {title} | {text}"));
        if hooks::many() || !self.added {
            return;
        }
        let mut d = self.data();
        d.uFlags = NIF_INFO;
        copy(&mut d.szInfoTitle, title);
        copy(&mut d.szInfo, text);
        d.dwInfoFlags = NIIF_USER | NIIF_NOSOUND | NIIF_RESPECT_QUIET_TIME;
        d.hBalloonIcon = self.still[1].0;
        win::tray(NIM_MODIFY, &d);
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

// ---------------------------------------------------------------- 물 높이 그림

type Rgb = [f32; 3];
/// 가로세로 64칸에 그리는 번개
const BOLT: [(f32, f32); 6] = [(35.7, 9.0), (16.4, 35.2), (30.2, 35.2), (27.4, 55.0), (47.6, 27.4), (33.8, 27.4)];

/// 가로세로 64칸을 기준으로 그 자리의 색. 둥근 모서리 밖이면 없다.
fn color(x: f32, y: f32, on: bool, level: Level) -> Option<Rgb> {
    const ROUND: f32 = 15.0;
    let out = |v: f32| (ROUND - v).max(v - (64.0 - ROUND)).max(0.0);
    if out(x).hypot(out(y)) > ROUND {
        return None;
    }
    // 점에서 옆으로 그은 선이 변을 홀수 번 지나면 도형 안이다
    let edges = (0..BOLT.len()).map(|i| (BOLT[i], BOLT[(i + 1) % BOLT.len()]));
    let crosses =
        |&(a, b): &((f32, f32), (f32, f32))| (a.1 > y) != (b.1 > y) && x < (b.0 - a.0) * (y - a.1) / (b.1 - a.1) + a.0;
    if edges.filter(crosses).count() % 2 == 1 {
        return Some([255.0; 3]);
    }
    let (sky, top, low): (Rgb, Rgb, Rgb) = match (on, level.over) {
        (false, _) => ([184.0, 192.0, 203.0], [142.0, 154.0, 169.0], [95.0, 107.0, 120.0]),
        (_, true) => ([255.0, 184.0, 152.0], [232.0, 98.0, 44.0], [207.0, 67.0, 19.0]),
        _ => ([137.0, 190.0, 255.0], [63.0, 140.0, 250.0], [21.0, 82.0, 207.0]),
    };
    let surface = 64.0 - 0.6 * level.percent as f32 - 2.5 * ((x - 3.0) / 10.5).sin();
    if y < surface {
        return Some(sky);
    }
    let t = y / 64.0;
    Some([0, 1, 2].map(|i| top[i] + (low[i] - top[i]) * t))
}

/// 한 변이 `size` 픽셀인 그림(파랑, 초록, 빨강, 투명도). 점마다 열여섯 곳의 색을 섞어 가장자리를 부드럽게 한다.
pub fn paint(size: usize, on: bool, level: Level) -> Vec<u8> {
    const FINE: usize = 4;
    let at = |pixel: usize, part: usize| (pixel as f32 + (part as f32 + 0.5) / FINE as f32) * 64.0 / size as f32;
    let mut pixels = Vec::with_capacity(size * size * 4);
    for (row, column) in (0..size).flat_map(|row| (0..size).map(move |column| (row, column))) {
        let parts = (0..FINE * FINE).filter_map(|i| color(at(column, i % FINE), at(row, i / FINE), on, level));
        let (sum, count) = parts.fold(([0.0; 3], 0), |(sum, n), c| ([0, 1, 2].map(|i| sum[i] + c[i]), n + 1));
        let mean = |i: usize| (sum[i] / count.max(1) as f32).round() as u8;
        pixels.extend([mean(2), mean(1), mean(0), (count * 255 / (FINE * FINE)) as u8]);
    }
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 메모리만큼_물이_찬다() {
        let blue = |percent| {
            let pixels = paint(32, true, Level { percent, over: false });
            assert_eq!(pixels.len(), 32 * 32 * 4);
            assert_eq!((pixels[3], pixels[(16 * 32 + 1) * 4 + 3]), (0, 255), "모서리는 비고 안쪽은 찬다");
            // 번개가 지나지 않는 왼쪽 가장자리를 위에서부터 센다
            (0..32).filter(|y| pixels[(y * 32 + 2) * 4 + 2] < 100).count()
        };
        let heights = [10, 30, 50, 70, 90].map(blue);
        assert!(heights.windows(2).all(|h| h[1] >= h[0] + 5), "{heights:?}");
    }

    #[test]
    fn 켜졌는지와_넘었는지가_색으로_보인다() {
        let look = |on, over| paint(16, on, Level { percent: 80, over })[(14 * 16 + 8) * 4..][..3].to_vec();
        let all = [look(true, false), look(true, true), look(false, true)];
        assert!(all[0][0] > all[0][2] && all[1][2] > all[1][0], "{all:?}");
        assert!(all[2].iter().max().unwrap() - all[2].iter().min().unwrap() < 40, "{all:?}");
        assert_eq!(look(false, false), look(false, true));
    }

    #[test]
    fn 긴_글은_끝을_남기고_자른다() {
        let mut to = [7u16; 5];
        to[4] = 0;
        copy(&mut to, "가나다라마바");
        assert_eq!(String::from_utf16_lossy(&to), "가나다라\0");
    }

    /// 그림을 크기별로 늘어놓아 눈으로 볼 때 쓴다: TRAY_SHOTS=폴더 cargo test --lib 트레이_그림 -- --ignored
    #[test]
    #[ignore]
    fn 트레이_그림을_남긴다() {
        let to = std::path::PathBuf::from(std::env::var("TRAY_SHOTS").unwrap());
        for size in [16, 20, 24, 32, 48] {
            for (i, percent) in [5, 30, 45, 62, 86, 100].into_iter().enumerate() {
                for (k, on) in [true, false].into_iter().enumerate() {
                    let pixels = paint(size, on, Level { percent, over: percent > 75 });
                    std::fs::write(to.join(format!("{size}-{i}-{k}.bgra")), pixels).unwrap();
                }
            }
        }
    }
}
