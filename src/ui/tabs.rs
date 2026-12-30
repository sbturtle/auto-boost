//! 창 맨 아래에서 화면을 고르는 탭과, 화면마다 붙는 그림

use super::view::W;
use super::*;
use crate::gfx::{alpha, rect, Align, Color, Font, Gfx, Rect};

const BAR: Rect = rect(16.0, 652.0, W - 32.0, 56.0);
const WIDE: f32 = BAR.w / Sheet::TABS.len() as f32;

impl Sheet {
    pub const TABS: [Sheet; 5] = [Sheet::Home, Sheet::Servers, Sheet::Clean, Sheet::Records, Sheet::Settings];

    /// 몇 번째 탭인지. 꾸미기는 설정 안에 있다.
    pub fn tab(self) -> usize {
        Self::TABS.iter().position(|s| *s == self).unwrap_or(Self::TABS.len() - 1)
    }
}

impl App {
    pub fn tab_area(&self, c: Ctl) -> Rect {
        let Ctl::Tab(s) = c else { return rect(0.0, 0.0, 0.0, 0.0) };
        rect(BAR.x + WIDE * s.tab() as f32 + 4.0, BAR.y + 4.0, WIDE - 8.0, BAR.h - 8.0)
    }

    pub fn draw_tabs(&self, g: &Gfx) {
        let t = &self.theme;
        g.fill(BAR, 18.0, t.panel);
        g.fill(rect(BAR.x + WIDE * self.tab_at + 4.0, BAR.y + 4.0, WIDE - 8.0, BAR.h - 8.0), 14.0, t.chip);
        for s in Sheet::TABS {
            let (c, here) = (Ctl::Tab(s), s.tab() == self.sheet.tab());
            let a = self.area(c);
            if !here && self.hover == Some(c) {
                g.fill(a, 14.0, alpha(t.well, 0.6));
            }
            let ink = if here { t.blue_text } else { t.sub };
            icon(g, s, (a.mid().0 - 10.0, a.y + 5.0), ink);
            let name = match s {
                Sheet::Home => self.lang.tab_home(),
                Sheet::Servers => self.lang.tab_servers(),
                Sheet::Clean => self.lang.tab_clean(),
                Sheet::Records => self.lang.tab_records(),
                Sheet::Settings | Sheet::Looks => self.lang.settings(),
            };
            g.text(name, rect(a.x, a.y + 27.0, a.w, 18.0), Font::Tiny, Align::Center, ink);
        }
    }
}

/// 가로세로 20 안에 그린다. `at` 은 왼쪽 위.
pub fn icon(g: &Gfx, of: Sheet, at: (f32, f32), c: Color) {
    const WIDTH: f32 = 1.7;
    let p = |x: f32, y: f32| (at.0 + x, at.1 + y);
    let line = |from: (f32, f32), to: (f32, f32), w| g.line(p(from.0, from.1), p(to.0, to.1), w, c);
    let chain = |points: &[(f32, f32)], closed| {
        let points: Vec<_> = points.iter().map(|&(x, y)| p(x, y)).collect();
        if let Ok(path) = g.path(&points, closed) {
            g.trace(&path, WIDTH, c);
        }
    };
    let ring = |x: f32, y: f32, r: f32| {
        let r = r + WIDTH / 2.0;
        let (x, y) = p(x, y);
        g.frame(rect(x - r, y - r, r * 2.0, r * 2.0), r, WIDTH, c);
    };
    match of {
        Sheet::Home => {
            chain(&[(3.0, 9.4), (10.0, 3.4), (17.0, 9.4), (17.0, 16.6), (3.0, 16.6)], true);
            chain(&[(8.0, 16.6), (8.0, 12.2), (12.0, 12.2), (12.0, 16.6)], false);
        }
        Sheet::Servers => {
            for y in [3.0, 11.0] {
                let (x, y) = p(3.0, y);
                g.frame(rect(x - 0.6, y - 0.4, 15.2, 7.0), 2.4, WIDTH, c);
                g.dot((x + 3.4, y + 3.1), 1.0, c);
            }
        }
        Sheet::Clean => {
            line((3.6, 6.0), (16.4, 6.0), WIDTH);
            chain(&[(7.6, 6.0), (7.8, 3.6), (12.2, 3.6), (12.4, 6.0)], false);
            chain(&[(5.2, 6.0), (5.9, 15.6), (7.2, 17.0), (12.8, 17.0), (14.1, 15.6), (14.8, 6.0)], false);
            line((8.6, 9.4), (8.6, 13.6), 1.5);
            line((11.4, 9.4), (11.4, 13.6), 1.5);
        }
        Sheet::Records => {
            for (x, y) in [(4.4, 11.8), (10.0, 4.0), (15.6, 8.4)] {
                line((x, 16.4), (x, y), 2.6);
            }
        }
        Sheet::Settings | Sheet::Looks => {
            line((3.0, 6.0), (9.0, 6.0), WIDTH);
            line((15.0, 6.0), (17.0, 6.0), WIDTH);
            ring(12.0, 6.0, 2.3);
            line((3.0, 14.0), (5.0, 14.0), WIDTH);
            line((11.0, 14.0), (17.0, 14.0), WIDTH);
            ring(8.0, 14.0, 2.3);
        }
    }
}
