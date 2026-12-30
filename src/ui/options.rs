//! 설정 화면. 확인하는 간격과, 켜고 끄는 것들을 모아 둔다.

use super::view::{W, WHITE};
use super::*;
use crate::gfx::{alpha, rect, Align, Font, Gfx, Rect};

const L: f32 = 24.0;
const LANGUAGES: Rect = rect(179.0, 97.0, 189.0, 34.0);
const R: f32 = W - 24.0;
/// 확인하는 간격 세 줄
const TIMER: f32 = 156.0;
const ROW: f32 = 44.0;
const NODE: f32 = L + 8.0;
const CHIP_X: f32 = L + 30.0;
const CHIP_W: f32 = 56.0;
/// 두 시간 값 사이에 설명을 놓는 자리
fn between(lang: Lang) -> f32 {
    match lang {
        Lang::Ko => 102.0,
        Lang::En => 149.0,
    }
}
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
            Ctl::Language(language) => {
                let w = LANGUAGES.w / Language::ALL.len() as f32;
                rect(LANGUAGES.x + w * language as u8 as f32, LANGUAGES.y, w, LANGUAGES.h)
            }
            Ctl::Value(Field::Every) => chip(if self.lang == Lang::En { CHIP_X + 96.0 } else { CHIP_X }, 0),
            Ctl::Value(Field::SlowAfter) => chip(CHIP_X, 1),
            Ctl::Value(Field::SlowEvery) => chip(CHIP_X + CHIP_W + between(self.lang), 1),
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
        let t = &self.theme;
        g.text(self.lang.settings(), rect(L, 102.0, 74.0, 24.0), Font::Head, Align::Left, t.text);
        g.text(self.lang.language(), rect(LANGUAGES.x - 70.0, 102.0, 60.0, 24.0), Font::Small, Align::Right, t.sub);
        g.fill(LANGUAGES, 11.0, t.well);
        for language in Language::ALL {
            self.draw_choice(g, Ctl::Language(language), language.label(self.lang), self.s.language == language);
        }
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
        let x = if self.lang == Lang::En { CHIP_X } else { after };
        word(0, x, 90.0, self.lang.check_every(), Align::Left, true);

        self.draw_chip(g, Field::SlowAfter);
        word(1, CHIP_X + CHIP_W, between(self.lang), self.lang.quiet_for(), Align::Center, r.slow_on);
        self.draw_chip(g, Field::SlowEvery);
        if self.lang == Lang::Ko {
            word(1, after + CHIP_W + between(self.lang), 40.0, self.lang.interval(), Align::Left, r.slow_on);
        }

        self.draw_chip(g, Field::StopAfter);
        let words = if r.slow_on { self.lang.stop_later() } else { self.lang.stop_after() };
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
        g.text(&self.lang.timer_value(self.s.rules.get(f)), a, Font::Strong, Align::Center, ink);
    }

    fn draw_options(&self, g: &Gfx) {
        let t = &self.theme;
        g.fill(PANEL, 18.0, t.panel);
        g.text(self.lang.boost_method(), rect(X, PANEL.y + 9.0, 140.0, 22.0), Font::Body, Align::Left, t.text);
        let about = match self.s.method {
            Method::Quiet => self.lang.quiet_about(),
            Method::PcManager => self.lang.manager_about(),
        };
        g.text(about, rect(X, PANEL.y + 30.0, 160.0, 20.0), Font::Small, Align::Left, t.sub);

        let (q, m) = (self.area(Ctl::Quiet), self.area(Ctl::Manager));
        g.fill(rect(q.x, q.y, q.w + m.w, q.h), 11.0, t.well);
        for (c, name, chosen) in [
            (Ctl::Quiet, self.lang.quiet(), self.s.method == Method::Quiet),
            (Ctl::Manager, "PC Manager", self.s.method == Method::PcManager),
        ] {
            self.draw_choice(g, c, name, chosen);
        }

        let now = Version::current();
        let news = match self.update {
            Update::Latest => self.lang.latest(now),
            Update::Failed => self.lang.check_failed(now),
            Update::Reverted => self.lang.reverted(now),
            Update::Unknown | Update::Ready(_) | Update::Switching => now.to_string(),
        };
        for (c, name, more, k) in [
            (Ctl::Widget, self.lang.show_widget(), "", self.knobs[5]),
            (Ctl::Autostart, self.lang.start_windows(), "", self.knobs[3]),
            (Ctl::Update, self.lang.auto_update(), news.as_str(), self.knobs[4]),
            (Ctl::Gauge, self.lang.gauge(), "", self.knobs[12]),
        ] {
            let y = self.area(c).y - 2.0;
            g.text(name, rect(X, y, 220.0, 30.0), Font::Body, Align::Left, t.text);
            let at = X + g.width(name, Font::Body) + 8.0;
            g.text(more, rect(at, y, 200.0, 31.0), Font::Small, Align::Left, t.sub);
            self.draw_switch(g, c, k);
        }
        g.fill(rect(X, 466.0, END - X, 1.0), 0.0, t.track);
        g.text(self.lang.warn(), rect(X, 520.0, 260.0, 22.0), Font::Body, Align::Left, t.text);
        let about = self.lang.warn_about();
        g.text(about, rect(X, 541.0, 260.0, 19.0), Font::Small, Align::Left, t.sub);
        self.draw_switch(g, Ctl::Warn, self.knobs[13]);
        let a = self.area(Ctl::Looks);
        g.fill(a, 10.0, if self.hover == Some(Ctl::Looks) { t.chip_hot } else { t.chip });
        g.text(self.lang.customize(), a, Font::Label, Align::Center, t.blue_text);

        let (foot, color) = match self.update {
            Update::Ready(new) => (self.lang.update_ready(new), t.blue_text),
            _ if self.s.widget => (self.lang.widget_remains().to_string(), t.sub),
            _ => (self.lang.tray_remains().to_string(), t.sub),
        };
        g.text(&foot, rect(0.0, 602.0, W, 20.0), Font::Small, Align::Center, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_and_timer_labels_fit_their_controls() {
        for lang in [Lang::Ko, Lang::En] {
            let g = Gfx::new(lang).unwrap();
            let cell = LANGUAGES.w / Language::ALL.len() as f32;
            for language in Language::ALL {
                let label = language.label(lang);
                assert!(g.width(label, Font::Label) + 10.0 <= cell, "{label}");
            }
            assert!(g.width(lang.quiet_for(), Font::Body) + 6.0 <= between(lang));
            assert!(g.width(&lang.timer_value(600), Font::Strong) + 8.0 <= CHIP_W);
            assert!(g.width(lang.stop_later(), Font::Body) <= 200.0);
        }
    }
}
