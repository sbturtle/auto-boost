//! 설정 화면. 확인하는 간격과, 켜고 끄는 것들을 모아 둔다.

use super::view::{W, WHITE};
use super::*;
use crate::gfx::{alpha, rect, Align, Font, Gfx, Rect};

const L: f32 = 24.0;
const R: f32 = W - 24.0;
/// 확인하는 간격 세 줄
const TIMER: f32 = 156.0;
const ROW: f32 = 44.0;
const NODE: f32 = L + 8.0;
const CHIP_X: f32 = L + 30.0;
const CHIP_W: f32 = 56.0;
/// "동안 안 넘으면" 이 들어가는 두 값 사이
const BETWEEN: f32 = 102.0;
const PANEL: Rect = rect(16.0, 280.0, W - 32.0, 308.0);
const X: f32 = PANEL.x + 16.0;
const END: f32 = PANEL.x + PANEL.w - 16.0;

fn row_mid(i: usize) -> f32 {
    TIMER + ROW * i as f32
}

impl App {
    pub fn option_area(&self, c: Ctl) -> Rect {
        let chip = |x: f32, i: usize| rect(x, row_mid(i) - 15.0, CHIP_W, 30.0);
        let switch = |y: f32, right: f32| rect(right - 44.0, y - 13.0, 44.0, 26.0);
        match c {
            Ctl::Value(Field::Every) => chip(CHIP_X, 0),
            Ctl::Value(Field::SlowAfter) => chip(CHIP_X, 1),
            Ctl::Value(Field::SlowEvery) => chip(CHIP_X + CHIP_W + BETWEEN, 1),
            Ctl::Value(Field::StopAfter) => chip(CHIP_X, 2),
            Ctl::Slow => switch(row_mid(1), R),
            Ctl::Stop => switch(row_mid(2), R),
            Ctl::Quiet => rect(PANEL.x + PANEL.w - 190.0, PANEL.y + 12.0, 76.0, 34.0),
            Ctl::Manager => rect(PANEL.x + PANEL.w - 114.0, PANEL.y + 12.0, 102.0, 34.0),
            Ctl::Widget => switch(360.0, END),
            Ctl::Looks => rect(END - 120.0, 346.0, 64.0, 28.0),
            Ctl::Autostart => switch(400.0, END),
            Ctl::Update => switch(440.0, END),
            Ctl::Gauge => switch(492.0, END),
            Ctl::Warn => switch(540.0, END),
            _ => rect(0.0, 0.0, 0.0, 0.0),
        }
    }

    // --- 그리기 ---

    pub fn draw_settings(&self, g: &Gfx) {
        g.text("설정", rect(L, 102.0, 240.0, 24.0), Font::Head, Align::Left, self.theme.text);
        self.draw_timer(g);
        self.draw_options(g);
    }

    fn draw_timer(&self, g: &Gfx) {
        let t = &self.theme;
        let r = &self.s.rules;
        // 잠잠한 시간이 쌓일수록 세로선이 위에서부터 파랗게 찬다
        let stage = match (&self.watch, &self.stopped_at) {
            (Some(w), _) => w.stage(sys::awake_ms(), r),
            (None, Some(_)) => 2.0,
            (None, None) => -1.0,
        };
        for i in 0..2 {
            let (a, b) = (row_mid(i) + 14.0, row_mid(i + 1) - 11.5);
            g.line((NODE, a), (NODE, b), 3.0, t.track);
            let done = (stage - i as f32).clamp(0.0, 1.0);
            if done > 0.0 {
                g.line((NODE, a), (NODE, a + (b - a) * done), 3.0, t.blue);
            }
        }
        let used = [true, r.slow_on, r.stop_on];
        for (i, used) in used.into_iter().enumerate() {
            let at = (NODE, row_mid(i));
            let here = used && stage.floor() == i as f32;
            if here {
                g.dot(at, 11.0, alpha(t.blue, 0.18));
                g.dot(at, 6.5, t.blue);
                g.dot(at, 2.4, WHITE);
            } else {
                g.dot(at, 6.0, if used && stage > i as f32 { t.blue } else { t.track });
                if used && stage < i as f32 {
                    g.dot(at, 3.4, t.sheet);
                }
            }
        }

        let word = |i: usize, x: f32, w: f32, s: &str, align, on: bool| {
            let color = if on { t.text } else { t.off };
            g.text(s, rect(x, row_mid(i) - 15.0, w, 30.0), Font::Body, align, color);
        };
        let after = CHIP_X + CHIP_W + 8.0;
        self.draw_chip(g, Field::Every);
        word(0, after, 200.0, "마다 확인", Align::Left, true);

        self.draw_chip(g, Field::SlowAfter);
        word(1, CHIP_X + CHIP_W, BETWEEN, "동안 안 넘으면", Align::Center, r.slow_on);
        self.draw_chip(g, Field::SlowEvery);
        word(1, after + CHIP_W + BETWEEN, 40.0, "마다", Align::Left, r.slow_on);

        self.draw_chip(g, Field::StopAfter);
        let words = if r.slow_on { "더 안 넘으면 끄기" } else { "동안 안 넘으면 끄기" };
        word(2, after, 200.0, words, Align::Left, r.stop_on);

        self.draw_switch(g, Ctl::Slow, self.knobs[1]);
        self.draw_switch(g, Ctl::Stop, self.knobs[2]);
    }

    fn draw_chip(&self, g: &Gfx, f: Field) {
        let t = &self.theme;
        let c = Ctl::Value(f);
        let on = self.enabled(c);
        let hot = self.hover == Some(c);
        let (back, ink) = match (on, hot) {
            (false, _) => (t.chip_off, t.off),
            (true, false) => (t.chip, t.blue_text),
            (true, true) => (t.chip_hot, t.blue_text),
        };
        let a = self.area(c);
        g.fill(a, 10.0, back);
        g.text(&format!("{}분", self.s.rules.get(f)), a, Font::Strong, Align::Center, ink);
    }

    fn draw_options(&self, g: &Gfx) {
        let t = &self.theme;
        g.fill(PANEL, 18.0, t.panel);
        g.text("부스트 방법", rect(X, PANEL.y + 9.0, 140.0, 22.0), Font::Body, Align::Left, t.text);
        let about = match self.s.method {
            Method::Quiet => "창 없이 바로 정리해요",
            Method::PcManager => "버튼을 대신 눌러요",
        };
        g.text(about, rect(X, PANEL.y + 30.0, 160.0, 20.0), Font::Small, Align::Left, t.sub);

        let (q, m) = (self.area(Ctl::Quiet), self.area(Ctl::Manager));
        g.fill(rect(q.x, q.y, q.w + m.w, q.h), 11.0, t.well);
        for (c, name, chosen) in [
            (Ctl::Quiet, "조용히", self.s.method == Method::Quiet),
            (Ctl::Manager, "PC Manager", self.s.method == Method::PcManager),
        ] {
            self.draw_choice(g, c, name, chosen);
        }

        let now = Version::current();
        let news = match self.update {
            Update::Latest => format!("{now} · 최신이에요"),
            Update::Failed => format!("{now} · 확인하지 못했어요"),
            Update::Reverted => format!("{now} · 업데이트하지 못했어요"),
            Update::Unknown | Update::Ready(_) | Update::Switching => now.to_string(),
        };
        for (c, name, more, k) in [
            (Ctl::Widget, "작은 위젯 보이기", "", self.knobs[5]),
            (Ctl::Autostart, "Windows 켤 때 같이 시작", "", self.knobs[3]),
            (Ctl::Update, "자동 업데이트", news.as_str(), self.knobs[4]),
            (Ctl::Gauge, "트레이 아이콘에 물 높이", "", self.knobs[12]),
        ] {
            let y = self.area(c).y - 2.0;
            g.text(name, rect(X, y, 220.0, 30.0), Font::Body, Align::Left, t.text);
            let at = X + g.width(name, Font::Body) + 8.0;
            g.text(more, rect(at, y, 200.0, 31.0), Font::Small, Align::Left, t.sub);
            self.draw_switch(g, c, k);
        }
        g.fill(rect(X, 466.0, END - X, 1.0), 0.0, t.track);
        g.text("부스트로 안 풀리면 알려 주기", rect(X, 520.0, 260.0, 22.0), Font::Body, Align::Left, t.text);
        let about = "무엇이 메모리를 쓰는지 알림으로 보여 줘요";
        g.text(about, rect(X, 541.0, 260.0, 19.0), Font::Small, Align::Left, t.sub);
        self.draw_switch(g, Ctl::Warn, self.knobs[13]);
        let a = self.area(Ctl::Looks);
        g.fill(a, 10.0, if self.hover == Some(Ctl::Looks) { t.chip_hot } else { t.chip });
        g.text("꾸미기", a, Font::Label, Align::Center, t.blue_text);

        let (foot, color) = match self.update {
            Update::Ready(new) => (format!("창을 닫으면 새 버전({new})으로 바뀌어요"), t.blue_text),
            _ if self.s.widget => ("창을 닫으면 작은 위젯만 남아요".to_string(), t.sub),
            _ => ("창을 닫아도 트레이에서 계속 돌아요".to_string(), t.sub),
        };
        g.text(&foot, rect(0.0, 602.0, W, 20.0), Font::Small, Align::Center, color);
    }
}
