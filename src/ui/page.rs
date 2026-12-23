//! 앱 기록 화면. 설정 대신 아래쪽 판에 나온다.

use super::view::{H, W, WHITE};
use super::widget::duck;
use super::*;
use crate::gfx::{alpha, mix, rect, rgb, Align, Font, Gfx, Rect};
use crate::record::{days, By, Day};
use crate::sys::Date;

const L: f32 = 24.0;
const R: f32 = W - 24.0;
const TABS: Rect = rect(L, 320.0, R - L, 36.0);
const SAYS: Rect = rect(L + 64.0, 368.0, R - L - 64.0, 48.0);
const LIST: f32 = 426.0;
const ROW: f32 = 34.0;
const SHOWN: usize = 5;
const KEEP: Rect = rect(16.0, 628.0, W - 32.0, 52.0);

pub struct Page {
    pub open: bool,
    /// 보고 있는 날. 오늘이면 없다.
    date: Option<Date>,
    day: Day,
    /// 기록이 있는 지난 날들. 오래된 날부터.
    past: Vec<Date>,
    by: By,
    /// 막대가 자라난 만큼(0~1)
    pub grown: f32,
    /// 「지우기」를 한 번 눌러서 다시 확인하는 중
    sure: bool,
}

impl Page {
    pub fn new() -> Self {
        Page { open: false, date: None, day: Day::default(), past: vec![], by: By::Time, grown: 1.0, sure: false }
    }

    /// 지금 보고 있는 날의 자리. 오늘은 지난 날들의 다음이다.
    fn at(&self) -> usize {
        self.date.and_then(|d| self.past.iter().position(|p| *p == d)).unwrap_or(self.past.len())
    }
}

impl App {
    /// 기록한 적이 없어서 소개만 보이는지
    fn invites(&self) -> bool {
        !self.s.record && !self.recorder.stuck() && self.page.past.is_empty() && self.page.day.is_empty()
    }

    pub fn page_area(&self, c: Ctl) -> Rect {
        let tab = |i: f32| rect(TABS.x + TABS.w / 3.0 * i, TABS.y, TABS.w / 3.0, TABS.h);
        match c {
            Ctl::Older => rect(R - 68.0, 281.0, 32.0, 32.0),
            Ctl::Newer => rect(R - 32.0, 281.0, 32.0, 32.0),
            Ctl::Rank(By::Time) => tab(0.0),
            Ctl::Rank(By::Memory) => tab(1.0),
            Ctl::Rank(By::Cpu) => tab(2.0),
            Ctl::Record if self.invites() => rect(W / 2.0 - 78.0, 548.0, 156.0, 46.0),
            Ctl::Record => rect(KEEP.x + KEEP.w - 60.0, KEEP.y + 13.0, 44.0, 26.0),
            Ctl::Erase => rect(KEEP.x + KEEP.w - 180.0, KEEP.y + 11.0, 104.0, 30.0),
            _ => rect(0.0, 0.0, 0.0, 0.0),
        }
    }

    pub fn page_enabled(&self, c: Ctl) -> bool {
        let p = &self.page;
        p.open
            && match c {
                Ctl::Older => p.at() > 0,
                Ctl::Newer => p.at() < p.past.len(),
                Ctl::Rank(_) => !self.invites(),
                Ctl::Erase => self.recorder.stuck() || !(p.past.is_empty() && p.day.is_empty()),
                _ => true,
            }
    }

    pub fn page_activate(&mut self, c: Ctl) {
        let sure = std::mem::take(&mut self.page.sure);
        match c {
            Ctl::Records => return self.open_page(!self.page.open),
            Ctl::Older | Ctl::Newer => {
                let at = if c == Ctl::Older { self.page.at() - 1 } else { self.page.at() + 1 };
                self.page.date = self.page.past.get(at).copied();
                self.page.day = self.page.date.map(Day::load).unwrap_or_default();
            }
            Ctl::Rank(by) => self.page.by = by,
            Ctl::Record => {
                self.s.record = !self.s.record;
                if self.s.record {
                    self.recorder.start();
                } else {
                    self.recorder.stop();
                }
                self.look_again();
                return self.changed();
            }
            Ctl::Erase if sure => {
                self.recorder.erase();
                return self.open_page(true);
            }
            Ctl::Erase => {
                self.page.sure = true;
                return;
            }
            _ => return,
        }
        self.look_again();
        self.page.grown = 0.0;
        self.animate();
    }

    pub fn open_page(&mut self, open: bool) {
        self.page = Page { open, by: self.page.by, ..Page::new() };
        if open {
            self.page.grown = 0.0;
        }
        self.look_again();
        self.animate();
    }

    /// 그사이 쌓인 기록을 가져온다. 화면을 열어 둔 채로 날이 바뀌면 어제도 지난 날이 된다.
    pub fn look_again(&mut self) {
        if !self.page.open {
            return;
        }
        self.recorder.recheck();
        let today = sys::today();
        self.page.past = days().into_iter().filter(|d| *d < today).collect();
        // 보고 있던 날이 30일이 지나 지워졌으면 오늘로 돌아온다
        self.page.date = self.page.date.filter(|d| self.page.past.contains(d));
        if self.page.date.is_none() {
            self.page.day = self.recorder.today();
        }
    }

    /// 「지우기」를 누르고 다른 곳을 누르면 없던 일로 한다
    pub fn calm(&mut self, pressed: Option<Ctl>) {
        self.page.sure &= pressed == Some(Ctl::Erase);
    }

    // --- 그리기 ---

    pub fn draw_page(&self, g: &Gfx) {
        if self.recorder.stuck() {
            let foot = rect(0.0, 690.0, W, 20.0);
            g.text("지우지 못한 기록이 있어요. 다시 눌러 주세요", foot, Font::Small, Align::Center, self.theme.bad);
        }
        if self.invites() {
            return self.draw_invite(g);
        }
        let t = &self.theme;
        let day = self.day_name();
        g.text(&format!("{day} 많이 쓴 앱"), rect(L, 285.0, 240.0, 24.0), Font::Head, Align::Left, t.text);
        for (c, d) in [(Ctl::Older, -1.0), (Ctl::Newer, 1.0)] {
            let (a, on) = (self.area(c), self.enabled(c));
            g.fill(a, 16.0, if on && self.hover == Some(c) { t.pressed } else { t.panel });
            chevron(g, a.mid(), d, if on { t.text } else { t.off });
        }
        g.fill(TABS, 11.0, t.well);
        for (by, name) in [(By::Time, "쓴 시간"), (By::Memory, "메모리"), (By::Cpu, "CPU")] {
            let (c, chosen) = (Ctl::Rank(by), self.page.by == by);
            let a = self.area(c);
            if chosen {
                g.shadow(a.grow(-3.0), 8.0, 5.0, 0.14);
                g.fill(a.grow(-3.0), 8.0, t.float);
            }
            let color = if chosen || self.hover == Some(c) { t.text } else { t.sub };
            g.text(name, a, Font::Label, Align::Center, color);
        }
        self.draw_rank(g, &day);
        self.draw_keep(g);
    }

    fn day_name(&self) -> String {
        match self.page.date {
            None => "오늘".into(),
            Some(d) if sys::today().number() - d.number() == 1 => "어제".into(),
            Some(Date(_, m, d)) => format!("{m}월 {d}일"),
        }
    }

    fn draw_rank(&self, g: &Gfx, day: &str) {
        let (t, by) = (&self.theme, self.page.by);
        let top = self.page.day.top(by, SHOWN);
        let (title, about) = match (top.first(), by) {
            (Some((name, v)), By::Time) => (*name, format!("{day} {} 동안 함께했어요", amount(by, *v))),
            (Some((name, _)), By::Memory) => (*name, format!("{day} 메모리를 가장 많이 차지했어요")),
            (Some((name, _)), By::Cpu) => (*name, format!("{day} PC에 일을 가장 많이 시켰어요")),
            (None, _) if self.page.date.is_none() && self.s.record => {
                ("기록을 모으고 있어요", "잠시 뒤에 여기에 나와요".to_string())
            }
            (None, _) => ("아직 기록이 없어요", "앱 기록을 켜면 여기에 나와요".to_string()),
        };
        // 1등을 알려 주는 오리
        g.fill(rect(L + 6.0, SAYS.y + 36.0, 42.0, 9.0), 4.5, alpha(t.blue, 0.22));
        duck(g, (L + 27.0, SAYS.y + 34.0), 0.0, (-1.25, 1.25), !top.is_empty());
        g.fill(SAYS, 14.0, t.panel);
        if let Ok(p) =
            g.path(&[(SAYS.x + 1.0, SAYS.y + 17.0), (SAYS.x - 7.0, SAYS.y + 25.0), (SAYS.x + 1.0, SAYS.y + 31.0)], true)
        {
            g.fill_path(&p, t.panel);
        }
        let inside = rect(SAYS.x + 14.0, SAYS.y + 5.0, SAYS.w - 28.0, 21.0);
        g.name(title, inside, Font::Name, t.text);
        g.text(&about, rect(inside.x, SAYS.y + 24.0, inside.w, 19.0), Font::Small, Align::Left, t.sub);

        let most = top.first().map_or(1.0, |a| a.1);
        for (i, (name, v)) in top.iter().enumerate() {
            let y = LIST + ROW * i as f32;
            let value = amount(by, *v);
            let w = g.width(&value, Font::Label);
            let ink = if i == 0 { t.blue_text } else { t.sub };
            g.text(&(i + 1).to_string(), rect(L, y, 16.0, 22.0), Font::Label, Align::Left, ink);
            g.name(name, rect(L + 20.0, y, R - L - 32.0 - w, 22.0), Font::Name, t.text);
            g.text(&value, rect(R - w, y, w + 2.0, 22.0), Font::Label, Align::Left, ink);
            let bar = rect(L + 20.0, y + 23.0, R - L - 20.0, 5.0);
            g.fill(bar, 2.5, t.well);
            let long = bar.w * (v / most) as f32 * self.page.grown;
            g.fill(
                rect(bar.x, bar.y, long.max(5.0), bar.h),
                2.5,
                if i == 0 { t.blue } else { mix(t.well, t.blue, 0.55) },
            );
        }

        let d = &self.page.day;
        let peak = d.peak.as_ref().map(|(percent, at)| format!("메모리는 {at}에 {percent:.0}%로 가장 많이 찼어요"));
        let boosts = (d.boosts > 0).then(|| format!("부스트 {}번", d.boosts));
        let s = peak.into_iter().chain(boosts).collect::<Vec<_>>().join(" · ");
        g.text(&s, rect(0.0, 600.0, W, 20.0), Font::Small, Align::Center, t.sub);
    }

    fn draw_keep(&self, g: &Gfx) {
        let t = &self.theme;
        g.fill(KEEP, 18.0, t.panel);
        let name = rect(KEEP.x + 16.0, KEEP.y, 140.0, KEEP.h);
        g.text("앱 기록 남기기", name, Font::Body, Align::Left, t.text);
        if self.enabled(Ctl::Erase) {
            let (a, hot) = (self.area(Ctl::Erase), self.hover == Some(Ctl::Erase));
            let (words, ink) =
                if self.page.sure { ("정말 지울까요?", t.bad) } else { ("모두 지우기", t.sub) };
            if hot || self.page.sure {
                g.fill(a, 10.0, t.well);
            }
            g.text(words, a, Font::Label, Align::Center, ink);
        }
        self.draw_switch(g, Ctl::Record, self.knobs[6]);
        if !self.recorder.stuck() {
            let foot = rect(0.0, 690.0, W, 20.0);
            g.text("이 PC에만 저장하고 30일이 지나면 지워요", foot, Font::Small, Align::Center, t.sub);
        }
    }

    /// 기록을 켜기 전에 무엇을 남기는지 먼저 알린다
    fn draw_invite(&self, g: &Gfx) {
        let t = &self.theme;
        let mid = W / 2.0;
        g.fill(rect(mid - 46.0, 383.0, 92.0, 16.0), 8.0, alpha(t.blue, 0.2));
        duck(g, (mid, 380.0), 0.0, (-2.6, 2.6), true);
        let line = |y: f32, s: &str, font, c| g.text(s, rect(0.0, y, W, 24.0), font, Align::Center, c);
        line(418.0, "오늘 가장 많이 쓴 앱은 뭘까요?", Font::Head, t.text);
        line(448.0, "앱마다 쓴 시간과 메모리, CPU를 하루씩 모아 보여 드려요", Font::Small, t.sub);
        line(482.0, "앱 이름과 사용량, 메모리 최고치와 시각, 부스트 횟수만 저장해요", Font::Small, t.sub);
        line(502.0, "창 제목이나 연 파일은 보지 않고, 어디로도 보내지 않아요", Font::Small, t.sub);
        let a = self.area(Ctl::Record);
        let shade = if self.hover == Some(Ctl::Record) { 0.08 } else { 0.0 };
        g.fill(a, 23.0, mix(t.blue, rgb(0x0B2E73), shade));
        g.text("기록 시작하기", a, Font::Strong, Align::Center, WHITE);
        g.text("언제든 끄고 지울 수 있어요", rect(0.0, H - 118.0, W, 20.0), Font::Small, Align::Center, t.sub);
    }
}

/// `d` 가 음수면 왼쪽, 양수면 오른쪽을 가리킨다
pub fn chevron(g: &Gfx, (x, y): (f32, f32), d: f32, c: crate::gfx::Color) {
    for up in [-1.0, 1.0] {
        g.line((x - 2.2 * d, y + 4.6 * up), (x + 2.4 * d, y), 1.8, c);
    }
}

fn amount(by: By, v: f64) -> String {
    match by {
        By::Time => match v as u64 / 60 {
            0 => "1분 미만".into(),
            m @ 1..60 => format!("{m}분"),
            m if m % 60 == 0 => format!("{}시간", m / 60),
            m => format!("{}시간 {}분", m / 60, m % 60),
        },
        By::Memory if v >= 1000.0 => format!("{:.1}GB", v / 1024.0),
        By::Memory => format!("{v:.0}MB"),
        By::Cpu => format!("{v:.1}%"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 읽기_쉬운_단위로_적는다() {
        for (v, want) in
            [(59.0, "1분 미만"), (60.0, "1분"), (3599.0, "59분"), (3600.0, "1시간"), (7859.0, "2시간 10분")]
        {
            assert_eq!(amount(By::Time, v), want);
        }
        assert_eq!(amount(By::Memory, 999.0), "999MB");
        assert_eq!(amount(By::Memory, 1536.0), "1.5GB");
        assert_eq!(amount(By::Cpu, 12.34), "12.3%");
    }
}
