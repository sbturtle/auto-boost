//! 앱 기록 화면. 하루의 메모리 흐름과 많이 쓴 앱을 보여 준다.

use super::view::{bolt, W, WHITE};
use super::*;
use crate::gfx::{alpha, rect, Align, Font, Gfx, Rect};
use crate::pet;
use crate::record::{days, minutes, By, Day, SLOT};
use crate::sys::Date;

const L: f32 = 24.0;
const R: f32 = W - 24.0;
/// 메모리 흐름을 그리는 칸과, 그 안에서 20% 와 100% 의 높이
const FLOW: Rect = rect(16.0, 140.0, W - 32.0, 126.0);
const FLOOR: f32 = 238.0;
const CEILING: f32 = 164.0;
/// 가장 많이 찬 때를 그래프 안에 적을 자리가 없으면 적는 곳. 제목 바로 옆이다.
const SPOT: Rect = rect(112.0, 149.0, 124.0, 16.0);
const TABS: Rect = rect(L, 278.0, R - L, 34.0);
const SAYS: Rect = rect(L + 64.0, 324.0, R - L - 64.0, 48.0);
const LIST: f32 = 382.0;
const ROW: f32 = 34.0;
const SHOWN: usize = 5;
const KEEP: Rect = rect(16.0, 562.0, W - 32.0, 50.0);

pub struct Page {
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
        Page { date: None, day: Day::default(), past: vec![], by: By::Time, grown: 1.0, sure: false }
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
            Ctl::Older => rect(R - 68.0, 98.0, 32.0, 32.0),
            Ctl::Newer => rect(R - 32.0, 98.0, 32.0, 32.0),
            Ctl::Rank(By::Time) => tab(0.0),
            Ctl::Rank(By::Memory) => tab(1.0),
            Ctl::Rank(By::Cpu) => tab(2.0),
            Ctl::Record if self.invites() => rect(W / 2.0 - 78.0, 428.0, 156.0, 46.0),
            Ctl::Record => rect(KEEP.x + KEEP.w - 60.0, KEEP.y + 12.0, 44.0, 26.0),
            Ctl::Erase => rect(KEEP.x + KEEP.w - 180.0, KEEP.y + 10.0, 104.0, 30.0),
            _ => rect(0.0, 0.0, 0.0, 0.0),
        }
    }

    pub fn page_enabled(&self, c: Ctl) -> bool {
        let p = &self.page;
        self.sheet == Sheet::Records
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
                return self.open_page();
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

    /// 기록 화면을 처음 상태로 돌린다
    pub fn open_page(&mut self) {
        let grown = if self.sheet == Sheet::Records { 0.0 } else { 1.0 };
        self.page = Page { grown, by: self.page.by, ..Page::new() };
        self.look_again();
        self.animate();
    }

    /// 그사이 쌓인 기록을 가져온다. 화면을 열어 둔 채로 날이 바뀌면 어제도 지난 날이 된다.
    pub fn look_again(&mut self) {
        if self.sheet != Sheet::Records {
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
            let foot = rect(0.0, 617.0, W, 20.0);
            g.text(self.lang.erase_failed(), foot, Font::Small, Align::Center, self.theme.bad);
        }
        if self.invites() {
            return self.draw_invite(g);
        }
        let t = &self.theme;
        let day = self.day_name();
        g.text(&self.lang.top_title(&day), rect(L, 102.0, 240.0, 24.0), Font::Head, Align::Left, t.text);
        self.draw_turn(g);
        self.draw_flow(g);
        g.fill(TABS, 11.0, t.well);
        for (by, name) in [(By::Time, self.lang.time()), (By::Memory, self.lang.memory()), (By::Cpu, "CPU")] {
            self.draw_choice(g, Ctl::Rank(by), name, self.page.by == by);
        }
        self.draw_rank(g, &day);
        self.draw_keep(g);
    }

    fn day_name(&self) -> String {
        match self.page.date {
            None => self.lang.today().into(),
            Some(d) if sys::today().number() - d.number() == 1 => self.lang.yesterday().into(),
            Some(Date(_, m, d)) => self.lang.month_day(m, d),
        }
    }

    fn draw_rank(&self, g: &Gfx, day: &str) {
        let (t, by) = (&self.theme, self.page.by);
        let top = self.page.day.top(by, SHOWN);
        let (title, about) = match (top.first(), by) {
            (Some((name, v)), By::Time) => (*name, self.lang.top_time(day, &amount(self.lang, by, *v))),
            (Some((name, _)), By::Memory) => (*name, self.lang.top_memory(day)),
            (Some((name, _)), By::Cpu) => (*name, self.lang.top_cpu(day)),
            (None, _) if self.page.date.is_none() && self.s.record => {
                (self.lang.collecting(), self.lang.rank_soon().to_string())
            }
            (None, _) => (self.lang.no_history(), self.lang.enable_history().to_string()),
        };
        self.draw_host(g, SAYS, !top.is_empty()); // 1등을 알려 준다
        let inside = rect(SAYS.x + 14.0, SAYS.y + 5.0, SAYS.w - 28.0, 21.0);
        g.name(self.lang.app_label(title), inside, Font::Name, t.text);
        g.text(&about, rect(inside.x, SAYS.y + 24.0, inside.w, 19.0), Font::Small, Align::Left, t.sub);

        let most = top.first().map_or(1.0, |a| a.1);
        for (i, (name, v)) in top.iter().enumerate() {
            let y = LIST + ROW * i as f32;
            self.draw_bar(g, y, i, name, &amount(self.lang, by, *v), (v / most) as f32 * self.page.grown);
        }
    }

    /// 하루의 메모리 흐름. 기준을 넘은 곳은 주황색이고, 부스트한 때에는 번개가 붙는다.
    fn draw_flow(&self, g: &Gfx) {
        let (t, d) = (&self.theme, &self.page.day);
        let small = |s: &str, r: Rect, align, c| g.text(s, r, Font::Axis, align, c);
        g.fill(FLOW, 18.0, t.panel);
        g.text(self.lang.flow(), rect(32.0, 148.0, 120.0, 18.0), Font::Label, Align::Left, t.sub);
        if d.boosts > 0 {
            let words = self.lang.boosts(d.boosts);
            small(&words, rect(260.0, 148.0, 100.0, 18.0), Align::Right, t.sub);
            bolt(g, (360.0 - g.width(&words, Font::Axis) - 9.0, 157.0), 10.0, t.dry);
        }
        let axis = Axis::of(d);
        for h in (axis.from..=24).step_by(6) {
            let (x, words) = (axis.x(h as f32 * 60.0), self.lang.axis_hour(h));
            let (x, align) = match h {
                24 => (x - 60.0, Align::Right),
                _ if h == axis.from => (x, Align::Left),
                _ => (x - 30.0, Align::Center),
            };
            small(&words, rect(x, 243.0, 60.0, 18.0), align, t.sub);
        }
        g.fill(rect(32.0, FLOOR, 328.0, 1.0), 0.0, t.track);
        let bolts = || {
            for at in &d.boosted {
                bolt(g, (axis.x(*at as f32), 229.0), 11.0, t.dry);
            }
        };
        let today = self.page.date.is_none() && self.s.record;
        if d.flow.is_empty() {
            bolts();
            let words = match &d.peak {
                Some((percent, at)) => self.lang.peak(at, *percent),
                None if today => self.lang.flow_soon().into(),
                None if self.page.date.is_none() => self.lang.enable_flow().into(),
                None => self.lang.no_flow().into(),
            };
            return g.text(&words, rect(0.0, 190.0, W, 20.0), Font::Small, Align::Center, t.sub);
        }

        let line = self.s.rules.threshold as f32;
        let now = today.then(|| (minutes(&sys::clock_hhmm()).unwrap_or(0), self.mem.percent as f32));
        let (y, runs) = (Axis::y(line), axis.points(d, now));
        let Ok(above) = g.rounded(rect(FLOW.x, FLOW.y, FLOW.w, y - FLOW.y), 0.0) else { return };
        for run in &runs {
            let ends = [(run[run.len() - 1].0, FLOOR), (run[0].0, FLOOR)];
            if let Ok(p) = g.path(&[&run[..], &ends].concat(), true) {
                let _ = g.pour(&p, &[(CEILING, alpha(t.blue, 0.3)), (FLOOR, alpha(t.blue, 0.06))]);
            }
        }
        g.dots((32.0, y), (360.0, y), 1.6, alpha(t.dry, 0.55));
        let trace = |width, c| {
            for p in runs.iter().filter_map(|run| g.path(run, false).ok()) {
                g.trace(&p, width, c);
            }
        };
        trace(2.0, t.blue);
        let last = runs.last().and_then(|run| run.last()).copied().filter(|_| today);
        if let Some(at) = last {
            g.dot(at, 6.0, t.panel);
            g.dot(at, 4.5, if self.mem.percent as f32 > line { t.over.1 } else { t.blue });
        }
        // 방금 기준을 넘은 곳이 지금을 나타내는 점에 가리지 않게 나중에 그린다
        let _ = g.inside(&above, || {
            trace(2.4, t.over.1);
            Ok(())
        });
        bolts();
        // 글자는 서로 겹치지 않고 선도 가리지 않는 자리에 적는다
        let mut taken = vec![rect(32.0, 148.0, 76.0, 18.0), rect(280.0, 148.0, 80.0, 18.0)];
        let mut write = |words: &str, font, align, c, places: &[Rect]| {
            let free = |r: &&Rect| {
                let inside = r.x >= 32.0 && r.x + r.w <= 361.0 && r.y >= FLOW.y + 6.0 && r.y + r.h <= FLOOR;
                let clear = |(x, y): &(f32, f32)| *x < r.x || *x > r.x + r.w || *y < r.y + 3.0 || *y > r.y + r.h - 3.0;
                inside && !taken.iter().any(|b| hits(r, b)) && runs.iter().flatten().all(clear)
            };
            let place = places.iter().find(free);
            if let Some(r) = place {
                g.text(words, *r, font, align, c);
                taken.push(*r);
            }
            place.is_some()
        };
        if let Some((x, y)) = last {
            let words = self.lang.current(self.mem.percent);
            let w = g.width(&words, Font::Axis) + 1.0;
            let at = |x, y| rect(x, y, w, 16.0);
            let mut places =
                vec![at(x + 9.0, y - 8.0), at(x + 9.0, y + 2.0), at(x - w - 6.0, y + 6.0), at(x - w - 6.0, y - 22.0)];
            places.retain(|r| !hits(r, &SPOT));
            write(&words, Font::Axis, Align::Left, t.text, &places);
        }
        if let Some((percent, at)) = &d.peak {
            let when = minutes(at).unwrap_or(0);
            let (x, y) = (axis.x(when as f32), Axis::y(*percent as f32));
            // 흐름을 남기지 않던 이전 버전이 적은 때에는 선이 없다
            if !d.flow.contains_key(&(when / SLOT)) {
                g.dot((x, y), 3.0, if *percent > self.s.rules.threshold as f64 { t.over.1 } else { t.blue });
            }
            let words = self.lang.peak_at(at, *percent);
            let w = g.width(&words, Font::Tiny) + 1.0;
            let at = |x: f32, y| rect(x.clamp(32.0, 360.0 - w), y, w, 16.0);
            let places = [
                at(x + 6.0, y - 18.0),
                at(x - w - 6.0, y - 18.0),
                at(x - w / 2.0, y - 21.0),
                at(x + 9.0, y - 6.0),
                at(x - w - 9.0, y - 6.0),
            ];
            // 지금이 가장 높으면 「지금」 하나로 충분하다
            let past = last.is_none_or(|(now, _)| x < now - 6.0 || percent.round() > self.mem.percent.round());
            if past && !write(&words, Font::Tiny, Align::Left, t.text, &places) {
                g.text(&self.lang.peak_caption(&words), SPOT, Font::Tiny, Align::Left, t.text);
            }
        }
        // 그날의 기준은 남기지 않으므로, 지난날에는 지금 기준을 그었다고 밝힌다
        let words = if self.page.date.is_some() { self.lang.current_limit(line) } else { self.lang.limit(line) };
        let w = g.width(&words, Font::Axis) + 1.0;
        let places =
            [(360.0 - w, 1.0), (32.0, 1.0), (360.0 - w, -17.0), (32.0, -17.0)].map(|(x, d)| rect(x, y + d, w, 16.0));
        write(&words, Font::Axis, Align::Left, t.sub, &places);
    }

    fn draw_keep(&self, g: &Gfx) {
        let t = &self.theme;
        g.fill(KEEP, 18.0, t.panel);
        let name = rect(KEEP.x + 16.0, KEEP.y, 140.0, KEEP.h);
        g.text(self.lang.record(), name, Font::Body, Align::Left, t.text);
        if self.enabled(Ctl::Erase) {
            let (a, hot) = (self.area(Ctl::Erase), self.hover == Some(Ctl::Erase));
            let (words, ink) =
                if self.page.sure { (self.lang.confirm_erase(), t.bad) } else { (self.lang.erase(), t.sub) };
            if hot || self.page.sure {
                g.fill(a, 10.0, t.well);
            }
            g.text(words, a, Font::Label, Align::Center, ink);
        }
        self.draw_switch(g, Ctl::Record, self.knobs[6]);
        if !self.recorder.stuck() {
            let foot = rect(0.0, 617.0, W, 20.0);
            g.text(self.lang.retention(), foot, Font::Small, Align::Center, t.sub);
        }
    }

    /// 기록을 켜기 전에 무엇을 남기는지 먼저 알린다
    fn draw_invite(&self, g: &Gfx) {
        let t = &self.theme;
        let mid = W / 2.0;
        g.fill(rect(mid - 46.0, 263.0, 92.0, 16.0), 8.0, alpha(t.blue, 0.2));
        pet::draw_still(g, self.host(), (mid, 260.0), (-2.6, 2.6), true);
        let line = |y: f32, s: &str, font, c| g.text(s, rect(0.0, y, W, 24.0), font, Align::Center, c);
        line(298.0, self.lang.invite(), Font::Head, t.text);
        line(328.0, self.lang.invite_about(), Font::Small, t.sub);
        line(362.0, self.lang.tracked(), Font::Small, t.sub);
        line(382.0, self.lang.private(), Font::Small, t.sub);
        self.draw_button(g, Ctl::Record, t.blue);
        g.text(self.lang.start_tracking(), self.area(Ctl::Record), Font::Strong, Align::Center, WHITE);
        g.text(self.lang.stop_anytime(), rect(0.0, 482.0, W, 20.0), Font::Small, Align::Center, t.sub);
    }
}

/// 두 칸이 겹치는지
fn hits(a: &Rect, b: &Rect) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}

/// 흐름 그래프의 눈금
struct Axis {
    /// 몇 시부터 그리는지. 새벽에 쓴 날이 아니면 6시부터 그린다.
    from: u16,
}

impl Axis {
    fn of(d: &Day) -> Self {
        let flow = d.flow.keys().map(|slot| slot * SLOT);
        let peak = d.peak.iter().filter_map(|p| minutes(&p.1));
        let early = flow.chain(peak).chain(d.boosted.iter().copied()).any(|m| m < 6 * 60);
        Axis { from: if early { 0 } else { 6 } }
    }

    fn x(&self, minutes: f32) -> f32 {
        let from = self.from as f32 * 60.0;
        32.0 + (minutes - from).max(0.0) / (24.0 * 60.0 - from) * 328.0
    }

    /// 20% 아래로는 거의 내려가지 않으므로 그 위만 크게 그린다
    fn y(percent: f32) -> f32 {
        FLOOR - ((percent - 20.0) / 80.0).max(0.0) * (FLOOR - CEILING)
    }

    /// 이어 그릴 점들. PC 를 껐던 동안은 끊는다. 칸에는 5분 동안 가장 높았던 값이 남으므로,
    /// 오늘은 지금(자정부터 몇 분, 사용률)까지 따로 잇는다.
    fn points(&self, d: &Day, now: Option<(u16, f32)>) -> Vec<Vec<(f32, f32)>> {
        let mut runs: Vec<Vec<(f32, f32)>> = vec![];
        let mut before = None;
        let kept = d.flow.iter().map(|(&slot, &v)| (slot, slot as f32 * SLOT as f32 + SLOT as f32 / 2.0, v as f32));
        for (slot, m, percent) in kept.chain(now.map(|(m, v)| (m / SLOT, m as f32, v))) {
            // 지금은 마지막 칸의 가운데보다 앞설 수도 있다
            let last = runs.last().and_then(|run| run.last()).map_or(0.0, |p| p.0 + 1.0);
            let at = (self.x(m).max(last).min(360.0), Self::y(percent));
            match runs.last_mut().filter(|_| before.is_some_and(|b| slot.saturating_sub(b) <= 3)) {
                Some(run) => run.push(at),
                None => runs.push(vec![at]),
            }
            before = Some(slot);
        }
        // 한 칸뿐이어도 보이게 앞으로 조금 늘린다. 끝점은 지금을 나타내는 점의 자리라서 옮기지 않는다.
        for run in runs.iter_mut().filter(|r| r.len() == 1) {
            run.insert(0, ((run[0].0 - 1.5).max(32.0), run[0].1));
        }
        runs
    }
}

impl App {
    /// 캐릭터가 말하는 것처럼 보이는 칸
    pub fn draw_host(&self, g: &Gfx, says: Rect, awake: bool) {
        let (t, y) = (&self.theme, says.mid().1);
        g.fill(rect(L + 6.0, y + 12.0, 42.0, 9.0), 4.5, alpha(t.blue, 0.22));
        pet::draw_still(g, self.host(), (L + 27.0, y + 10.0), (-1.25, 1.25), awake);
        g.fill(says, 14.0, t.panel);
        if let Ok(p) = g.path(&[(says.x + 1.0, y - 7.0), (says.x - 7.0, y + 1.0), (says.x + 1.0, y + 7.0)], true) {
            g.fill_path(&p, t.panel);
        }
    }

    /// 앞뒤로 넘기는 단추
    pub fn draw_turn(&self, g: &Gfx) {
        let t = &self.theme;
        for (c, d) in [(Ctl::Older, -1.0), (Ctl::Newer, 1.0)] {
            let (a, on) = (self.area(c), self.enabled(c));
            g.fill(a, 16.0, if on && self.hover == Some(c) { t.pressed } else { t.panel });
            chevron(g, a.mid(), d, if on { t.text } else { t.off });
        }
    }
}

/// `d` 가 음수면 왼쪽, 양수면 오른쪽을 가리킨다
pub fn chevron(g: &Gfx, (x, y): (f32, f32), d: f32, c: crate::gfx::Color) {
    for up in [-1.0, 1.0] {
        g.line((x - 2.2 * d, y + 4.6 * up), (x + 2.4 * d, y), 1.8, c);
    }
}

fn amount(lang: Lang, by: By, v: f64) -> String {
    match by {
        By::Time => match v as u64 / 60 {
            0 => lang.under_minute().into(),
            m @ 1..60 => lang.minutes(m),
            m if m % 60 == 0 => lang.hours(m / 60),
            m => lang.time_spent(m / 60, m % 60),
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
    fn 하루의_흐름을_잇는다() {
        let day = |slots: &[u16]| {
            let mut d = Day::default();
            d.flow.extend(slots.iter().map(|s| (*s, 60)));
            d
        };
        // 껐던 동안은 이어 그리지 않고, 새벽에 쓴 날만 0시부터 그린다
        let d = day(&[108, 109, 112, 120]);
        let runs = Axis::of(&d).points(&d, None);
        assert_eq!((Axis::of(&d).from, runs.iter().map(Vec::len).collect::<Vec<_>>()), (6, vec![3, 2]));
        // 이전 버전은 가장 많이 찬 때만 남겼다. 그때도 그래프 안에 들어와야 한다.
        let mut old = d.clone();
        old.peak = Some((95.0, "05:10".into()));
        assert_eq!(Axis::of(&old).from, 0);
        // 방금 부스트했어도 그 앞의 높은 값은 남고, 끝은 지금 값이다
        let axis = Axis { from: 6 };
        for (m, runs_want, len) in [(600, 2, 2), (602, 2, 2), (604, 2, 2), (700, 3, 2)] {
            let runs = axis.points(&d, Some((m, 30.0)));
            let end = &runs[runs.len() - 1];
            assert_eq!((runs.len(), end.len()), (runs_want, len), "{m}");
            assert_eq!(end[end.len() - 1].1, Axis::y(30.0), "{m}");
            assert!(runs.iter().flatten().zip(runs.iter().flatten().skip(1)).all(|(a, b)| a.0 < b.0), "{m}");
        }
        assert_eq!(axis.points(&d, Some((600, 30.0)))[1][0].1, Axis::y(60.0));
        let late = axis.points(&day(&[287]), Some((24 * 60 - 1, 30.0)));
        assert!(late[0].iter().all(|p| p.0 <= 360.0));
        // 한참 쉬었다가 자정 직전에 켜도 지금을 나타내는 점은 제자리에 있다
        let alone = axis.points(&d, Some((24 * 60 - 1, 30.0)));
        assert_eq!(alone[2][1].0, axis.x(24.0 * 60.0 - 1.0));
        assert_eq!((Axis::of(&day(&[3, 288 / 2])).from, Axis::of(&Day::default()).from), (0, 6));
        assert_eq!((Axis { from: 6 }.x(6.0 * 60.0), Axis { from: 6 }.x(24.0 * 60.0)), (32.0, 360.0));
        assert_eq!([Axis::y(100.0), Axis::y(20.0), Axis::y(3.0)], [CEILING, FLOOR, FLOOR]);
    }

    #[test]
    fn english_history() {
        assert_eq!(amount(Lang::En, By::Time, 59.0), "<1 min");
        assert_eq!(amount(Lang::En, By::Time, 7859.0), "2h 10m");
        assert_eq!(Lang::En.peak("09:35", 95.2), "Peak 95% at 09:35");
    }

    #[test]
    fn 읽기_쉬운_단위로_적는다() {
        for (v, want) in
            [(59.0, "1분 미만"), (60.0, "1분"), (3599.0, "59분"), (3600.0, "1시간"), (7859.0, "2시간 10분")]
        {
            assert_eq!(amount(Lang::Ko, By::Time, v), want);
        }
        assert_eq!(amount(Lang::Ko, By::Memory, 999.0), "999MB");
        assert_eq!(amount(Lang::Ko, By::Memory, 1536.0), "1.5GB");
        assert_eq!(amount(Lang::Ko, By::Cpu, 12.34), "12.3%");
    }
}
