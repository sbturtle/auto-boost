//! 디스크를 정리하는 화면. 무엇을 지울지는 `clean.rs` 가 정한다.

use super::lane::{Gone, Lane};
use super::page::chevron;
use super::view::{size, H, W, WHITE};
use super::*;
use crate::clean::{survey, sweep, Kind, Meter, Survey, Swept, Wait};
use crate::gfx::{rect, rgb, Align, Font, Gfx, Rect};
use crate::sys::Date;
use std::sync::Arc;

const L: f32 = 24.0;
const R: f32 = W - 24.0;
/// 정리한 결과를 알려 주는 말풍선
const SAYS: Rect = rect(L + 64.0, 102.0, R - L - 64.0, 54.0);
/// 정리하는 동안 하는 일을 적는 줄. 그 아래로 물길이 있다.
const ABOVE: f32 = 97.0;
const ITEMS: Rect = rect(16.0, 172.0, W - 32.0, 196.0);
const ROW: f32 = 46.0;
const ITEM_LABEL: f32 = ITEMS.x + 16.0;

/// 임시 파일 이름이 끝나는 곳과 용량 사이에 기준 단추를 둔다.
fn wait_area(lang: Lang) -> Rect {
    let offset = match lang {
        Lang::Ko => 62.0,
        Lang::En => 82.0,
    };
    rect(ITEM_LABEL + offset, mid(ITEMS, 0) - 20.0, 106.0, 22.0)
}
/// 알아서 정리하는 두 줄
const REGULAR: Rect = rect(16.0, 378.0, W - 32.0, 104.0);
const PAGING: Rect = rect(16.0, 492.0, W - 32.0, 56.0);
const LINKS: Rect = rect(16.0, 558.0, (W - 40.0) / 2.0, 34.0);
/// 비운 결과를 크게 보여 주는 시간. 비울 것이 남아 있으면 그 뒤에 단추가 돌아온다.
const PROUD: u64 = 10_000;
/// 알아서 정리하는 간격(날)
const EVERY: i64 = 7;

/// 정리 화면의 상태
#[derive(Default)]
pub struct Clean {
    /// 비울 수 있는 용량. 아직 재지 못했으면 없다.
    pub survey: Option<Survey>,
    /// 재기 시작한 때
    weighed_at: Option<u64>,
    /// 화면을 보면서 재는 것을 기다리는 중
    weighing: bool,
    /// 몇 번째로 재는 것인지. 그사이 다시 재거나 정리했으면 먼저 잰 것은 버린다.
    round: u32,
    pub sweeping: bool,
    /// 정리하는 것들과, 다 하는 데 드는 품(얼마나 걸릴지 짐작할 수 없으면 없다), 시작한 때
    jobs: Vec<Kind>,
    cost: Option<u64>,
    began: u64,
    /// 재거나 정리하는 스레드가 어디까지 했는지
    meter: Arc<Meter>,
    lane: Lane,
    /// 목록의 남은 용량은 실제로 파일을 비운 프레임에만 다시 그린다.
    last_freed: u64,
    chosen: [bool; 4],
    /// 휴지통을 정말 비울지 다시 확인하는 중
    sure: bool,
    /// 방금 종류마다 비운 용량과, 남긴 것이 있으면 그 까닭
    said: Option<([u64; 4], String)>,
    /// 부스트하면서 정리하는 중이면, 알아서 부스트한 것인지
    along: Option<bool>,
    /// 다른 것을 정리하는 중에 부스트해서, 그것이 끝나면 임시 파일도 정리하기로 한 것
    owed: Option<bool>,
    /// 그렇게 이어서 정리하는 중이면, 먼저 끝난 것의 결과. 다 끝나고 함께 보여 준다.
    before: Vec<(Kind, Swept)>,
    /// 마지막 부스트에서 비운 용량
    pub also: u64,
}

impl Clean {
    pub fn chosen(&self, kind: Kind) -> bool {
        self.chosen[kind as usize]
    }

    /// 단추 자리에 크게 보여 줄 결과. 브라우저를 닫고 다시 정리할 수 있게, 비울 것이 남았으면 곧 물러난다.
    fn result(&self) -> Option<[u64; 4]> {
        let fresh = self.weighed_at.is_some_and(|at| sys::awake_ms().saturating_sub(at) < PROUD);
        self.said.as_ref().filter(|_| !self.busy() && (fresh || self.sum() == 0)).map(|s| s.0)
    }

    /// 정리하는 중이거나, 끝나고 캐릭터가 물길의 끝으로 가는 중
    fn busy(&self) -> bool {
        self.sweeping || self.lane.landing()
    }

    /// 물길을 보여 줄 때. 처음 재는 동안에도 보여 준다.
    fn working(&self) -> bool {
        self.busy() || self.survey.is_none() && self.said.is_none()
    }

    /// 어디까지 했는지. 짐작할 수 없으면 없다.
    fn gone(&self) -> Option<Gone> {
        let all = self.cost.filter(|_| self.busy())?;
        // 재고 나서 파일이 늘었을 수도 있으니, 다 하기 전에는 끝에 닿지 않는다
        let of = |spent: u64| (spent as f32 / all as f32).min(0.97);
        let now = sys::awake_ms().saturating_sub(self.began) as f32 / 1_000.0;
        Some(Gone { now, done: of(self.meter.spent()), aim: of(self.meter.aim()) })
    }

    /// 이번에 비운 용량
    fn freed(&self) -> u64 {
        self.jobs.iter().filter(|_| self.busy()).map(|k| self.meter.freed(*k)).sum()
    }

    /// 움직임 없이 제자리에 둔다
    pub fn rest(&mut self) {
        let (gone, freed) = (self.gone(), self.freed());
        self.lane.settle(gone, freed);
    }

    /// 지금 하는 일
    fn doing(&self, lang: Lang) -> String {
        if !self.busy() {
            return lang.scanning().into();
        }
        let (kind, erasing) = self.meter.now();
        let item = name(lang, kind);
        if erasing {
            lang.cleaning(item)
        } else {
            lang.checking(item)
        }
    }

    /// 지금까지 한 만큼
    fn so_far(&self, lang: Lang) -> String {
        match (self.lane.freed as u64, self.meter.looked()) {
            (0, 0) => String::new(),
            (0, files) => lang.checked(&commas(files)),
            (freed, _) => lang.cleared(&size(freed)),
        }
    }

    /// 부스트하면서 임시 파일을 정리하는 중이면, 지금까지 비운 용량
    pub fn alongside(&self) -> Option<u64> {
        self.along.filter(|_| self.sweeping).map(|_| self.meter.freed(Kind::Temp))
    }

    /// 고른 것들의 용량
    fn sum(&self) -> u64 {
        let of = |s: &Survey| Kind::ALL.iter().filter(|k| self.chosen(**k)).map(|k| s.of(*k)).sum();
        self.survey.as_ref().map_or(0, of)
    }
}

impl App {
    pub fn clean_area(&self, c: Ctl) -> Rect {
        let switch = |p: Rect, row: usize| rect(p.x + p.w - 60.0, mid(p, row) - 13.0, 44.0, 26.0);
        match c {
            Ctl::Sweep => rect(R - 116.0, 106.0, 116.0, 42.0),
            Ctl::Wait => wait_area(self.lang),
            Ctl::Pick(k) => switch(ITEMS, k as usize),
            Ctl::Along => switch(REGULAR, 0),
            Ctl::Tidy => switch(REGULAR, 1),
            Ctl::Startup => LINKS,
            Ctl::Storage => rect(LINKS.x + LINKS.w + 8.0, LINKS.y, LINKS.w, LINKS.h),
            _ => rect(0.0, 0.0, 0.0, 0.0),
        }
    }

    pub fn clean_enabled(&self, c: Ctl) -> bool {
        self.sheet == Sheet::Clean
            && match c {
                Ctl::Sweep => !self.clean.busy() && self.clean.result().is_none() && self.clean.sum() > 0,
                Ctl::Pick(_) | Ctl::Wait => !self.clean.busy(),
                _ => true,
            }
    }

    pub fn clean_activate(&mut self, c: Ctl) {
        let sure = std::mem::take(&mut self.clean.sure);
        match c {
            Ctl::Pick(k) => {
                self.clean.chosen[k as usize] ^= true;
                self.clean.said = None; // 더 비울지 다시 고른다
                self.animate();
            }
            Ctl::Wait => {
                let wait = self.s.wait.next();
                self.s.wait = wait;
                self.clean.survey = self.clean.survey.map(|s| s.after(wait));
                self.clean.said = None;
                self.changed();
            }
            Ctl::Along => {
                self.s.along = !self.s.along;
                self.s.told = true; // 직접 바꿨으면 알고 있는 것이다
                self.changed();
            }
            Ctl::Tidy => {
                self.s.tidy = !self.s.tidy;
                self.changed();
            }
            Ctl::Sweep => {
                // 휴지통이 비어 있었더라도 잰 뒤에 버린 것이 있을 수 있어서 늘 묻는다
                if self.clean.chosen(Kind::Bin) && !sure {
                    self.clean.sure = true;
                    return;
                }
                self.sweep(Kind::ALL.into_iter().filter(|k| self.clean.chosen(*k)).collect(), false);
            }
            Ctl::Startup => self.visit("ms-settings:startupapps"),
            Ctl::Storage => self.visit("ms-settings:storagesense"),
            _ => {}
        }
    }

    /// 브라우저나 Windows 설정이 늦게 떠도 창이 멈추지 않게 한다
    pub fn visit(&self, url: &str) {
        hooks::log(&format!("visit {url}"));
        let url = url.to_string();
        std::thread::spawn(move || hooks::many() || win::open(&url));
    }

    /// 정리 화면을 처음 상태로 돌린다. 지워도 되는 것만 골라 두고, 잰 지 오래됐으면 다시 잰다.
    pub fn open_clean(&mut self) {
        let c = &mut self.clean;
        (c.sure, c.said) = (false, None);
        c.chosen = Kind::ALL.map(|k| Kind::SAFE.contains(&k));
        let now = sys::awake_ms();
        let old = c.survey.is_none() || c.weighed_at.is_none_or(|at| now - at > MINUTE);
        if self.sheet == Sheet::Clean && old && !c.weighing && !c.sweeping {
            (c.weighing, c.weighed_at) = (true, Some(now));
            self.weigh(false);
        }
    }

    /// 비울 수 있는 용량을 잰다
    fn weigh(&mut self, quiet: bool) {
        let c = &mut self.clean;
        let meter = Arc::new(Meter::default());
        c.round += 1;
        let round = c.round;
        // 방금 정리한 결과를 아직 보여 주고 있으면 그대로 둔다
        if !c.busy() {
            c.meter = meter.clone();
        }
        self.behind(move || News::Weighed(survey(quiet, &meter), round));
    }

    /// 창에 보이는 임시 파일의 용량은 한나절에 한 번만 잰다
    pub fn weigh_temp(&mut self) {
        let now = sys::awake_ms();
        if self.clean.weighed_at.is_none_or(|at| now - at > 12 * 60 * MINUTE) {
            self.clean.weighed_at = Some(now);
            self.weigh(true);
        }
    }

    pub fn weighed(&mut self, survey: Survey, round: u32) {
        if round == self.clean.round {
            self.clean.survey = Some(survey.after(self.s.wait));
            self.clean.weighing = false;
            self.redraw();
        }
    }

    fn sweep(&mut self, kinds: Vec<Kind>, quiet: bool) {
        let (c, meter) = (&mut self.clean, Arc::new(Meter::default()));
        (c.sweeping, c.weighing, c.said) = (true, false, None);
        (c.round, c.meter, c.began) = (c.round + 1, meter.clone(), sys::awake_ms());
        c.cost = c.survey.as_ref().and_then(|s| s.cost(&kinds));
        (c.jobs, c.lane) = (kinds.clone(), Lane::new(c.cost.is_some()));
        c.last_freed = 0;
        let wait = self.s.wait;
        self.behind(move || News::Swept(sweep(&kinds, wait, quiet, &meter), quiet));
        if self.open() {
            self.animate();
        }
    }

    /// 부스트하고 나서 임시 파일도 정리한다. 알아서 부스트할 때는 자주 돌 수 있어서 하루에 한 번만 한다.
    pub fn sweep_along(&mut self, by_timer: bool) {
        let c = &mut self.clean;
        c.also = 0;
        let enough = by_timer && self.s.along_on == Some(sys::today());
        if !self.s.along || !self.s.told || enough {
            return;
        }
        if !c.sweeping {
            self.sweep(vec![Kind::Temp], by_timer);
            self.clean.along = Some(by_timer);
        } else if !c.jobs.contains(&Kind::Temp) {
            // 직접 누른 것이 하나라도 있으면 직접 누른 것으로 친다
            c.owed = Some(by_timer && c.owed != Some(false));
        }
    }

    pub fn swept(&mut self, done: Vec<(Kind, Swept)>, quiet: bool) {
        hooks::log(&format!("swept {done:?}"));
        self.clean.sweeping = false;
        let along = self.clean.along.take();
        if let Some(by_timer) = along {
            // 오래 걸렸어도 결과를 볼 수 있게, 부스트가 이제 끝난 것으로 친다
            self.clean.also = done.iter().map(|d| d.1.freed).sum();
            self.boosted_at = sys::awake_ms();
            if by_timer {
                // 정리하다가 꺼졌으면 적지 않아서, 다음에 부스트할 때 다시 한다
                self.s.along_on = Some(sys::today());
            }
        }
        self.clean.lane.finish(self.sheet == Sheet::Clean && self.open() && !win::iconic(self.hwnd));
        self.clean.weighed_at = Some(sys::awake_ms());
        // 다시 재는 데 몇 초가 걸리기도 해서, 결과부터 알리고 뒤에서 잰다
        if let Some(s) = &mut self.clean.survey {
            s.less(&done);
        }
        self.weigh(quiet || along.is_some());
        let before = std::mem::take(&mut self.clean.before);
        // 부스트하다가 비울 것이 없었던 것까지 알리지는 않는다
        let worth = along.is_none() || !before.is_empty() || self.clean.also > 0;
        let done = [before, done].concat();
        let tried = |kind| done.iter().any(|d| d.0 == kind);
        // 브라우저가 켜져 있으면 캐시를 쥐고 있다
        let browser = done.iter().any(|d| d.0 == Kind::Browser && d.1.busy > 0);
        let left = match done.iter().map(|d| d.1.busy).sum::<usize>() {
            0 => String::new(),
            _ if browser => self.lang.browser_busy().into(),
            n => self.lang.left_in_use(n),
        };
        let mut freed = [0; 4];
        for (kind, swept) in &done {
            freed[*kind as usize] = swept.freed;
        }
        self.clean.said = worth.then_some((freed, left));
        // 하나만 정리했는데 날짜를 적으면, 알아서 정리할 때 나머지까지 함께 미뤄진다
        if Kind::SAFE.into_iter().all(tried) {
            self.s.tidied = Some(sys::today());
        }
        if let Some(by_timer) = self.clean.owed.take() {
            self.sweep_along(by_timer);
            if self.clean.sweeping {
                self.clean.before = done;
            }
        }
        self.changed();
        self.switch_if_idle();
    }

    /// 알아서 정리하기로 했고 정리할 날이 됐으면 뒤에서 조용히 정리한다
    pub fn tidy_up(&mut self) {
        if self.s.tidy && next(self.s.tidied, sys::today()).is_none() && !self.clean.sweeping {
            self.sweep(Kind::SAFE.to_vec(), true);
        }
    }

    /// 물길을 움직이고 달라지는 곳만 다시 그린다. 보고 있을 때만 움직인다.
    pub fn swim(&mut self, dt: f32) -> Option<u32> {
        let seen = self.sheet == Sheet::Clean && !win::iconic(self.hwnd);
        if !seen || !self.clean.working() {
            self.clean.lane.finish(false);
            return None;
        }
        let (gone, freed) = (self.clean.gone(), self.clean.freed());
        self.clean.lane.step(dt, gone, freed);
        if !self.clean.working() {
            // 도착하면 결과와 함께 단추, 목록, 하단 안내가 다시 바뀐다.
            self.redraw();
            return None;
        }
        let changed = self.clean.sweeping && freed != self.clean.last_freed;
        self.clean.last_freed = freed;
        self.redraw_rows(ABOVE, if changed { ITEMS.y + ITEMS.h } else { ITEMS.y });
        // 빠르게 남은 거리를 채우는 짧은 동안, 앞에 놓인 창에만 더 자주 그린다.
        Some(if self.clean.lane.fast_finish() && self.in_front() { 15 } else { 33 })
    }

    /// 휴지통을 비울지 묻는 중에 다른 곳을 누르면 없던 일로 한다
    pub fn calm_clean(&mut self, pressed: Option<Ctl>) {
        self.clean.sure &= pressed == Some(Ctl::Sweep);
    }

    // --- 그리기 ---

    pub fn draw_clean(&self, g: &Gfx) {
        let (t, c) = (&self.theme, &self.clean);
        let free =
            || sys::free_space().map(|(drive, free)| self.lang.drive_space(drive, &size(free))).unwrap_or_default();
        if c.working() {
            g.text(&c.doing(self.lang), rect(L, ABOVE, 240.0, 24.0), Font::Head, Align::Left, t.text);
            g.text(
                &c.so_far(self.lang),
                rect(R - 120.0, ABOVE + 1.0, 120.0, 24.0),
                Font::Label,
                Align::Right,
                t.blue_text,
            );
            let _ = self.draw_lane(g, &c.lane);
        } else if let Some(freed) = c.result().map(|d| d.iter().sum::<u64>()) {
            self.draw_host(g, SAYS, true);
            let words = if freed > 0 { self.lang.freed(&size(freed)) } else { self.lang.nothing_cleared().into() };
            let inside = rect(SAYS.x + 14.0, SAYS.y + 3.0, SAYS.w - 28.0, 28.0);
            g.text(&words, inside, Font::Result, Align::Left, t.blue_text);
            g.text(&free(), rect(inside.x, SAYS.y + 29.0, inside.w, 19.0), Font::Small, Align::Left, t.sub);
        } else {
            let head = match c.sum() {
                0 => self.lang.nothing_to_clear().to_string(),
                sum => self.lang.can_free(&size(sum)),
            };
            g.text(&head, rect(L, 105.0, 220.0, 24.0), Font::Head, Align::Left, t.text);
            g.text(&free(), rect(L, 129.0, 224.0, 20.0), Font::Small, Align::Left, t.sub);
            self.draw_sweep(g);
        }

        if !g.sees(rect(0.0, ITEMS.y, W, H - ITEMS.y)) {
            return;
        }
        g.fill(ITEMS, 18.0, t.panel);
        let all = c.survey.map_or(self.lang.measuring_total().into(), |s| self.lang.total(&size(s.temp)));
        for (k, about) in [
            (Kind::Temp, all.as_str()),
            (Kind::Reports, self.lang.reports_about()),
            (Kind::Browser, self.lang.browser_about()),
            (Kind::Bin, self.lang.bin_about()),
        ] {
            let a = self.area(Ctl::Pick(k));
            self.draw_item(g, a.mid().1, name(self.lang, k), (about, t.sub));
            // 비우는 동안에는 비운 만큼 줄어든다
            let freed = if c.sweeping { c.meter.freed(k) } else { 0 };
            let left = c.survey.map(|s| s.of(k).saturating_sub(freed));
            // 방금 비웠으면 원래 없던 것과 다르게 적는다
            let emptied = freed > 0 || c.said.as_ref().is_some_and(|s| s.0[k as usize] > 0);
            let none = if emptied { self.lang.emptied() } else { self.lang.none() };
            let value = left.map_or("…".into(), |left| if left == 0 { none.into() } else { size(left) });
            let ink = if c.chosen(k) && left.is_some_and(|left| left > 0) { t.blue_text } else { t.sub };
            let w = g.width(&value, Font::Label);
            g.text(&value, rect(a.x - 12.0 - w, a.y, w + 2.0, a.h), Font::Label, Align::Left, ink);
            self.draw_switch(g, Ctl::Pick(k), self.knobs[7 + k as usize]);
        }
        self.draw_wait(g);

        if !g.sees(rect(0.0, REGULAR.y, W, H - REGULAR.y)) {
            return;
        }
        g.fill(REGULAR, 18.0, t.panel);
        let along = self.lang.along_about();
        self.draw_item(g, mid(REGULAR, 0), self.lang.along(), (along, t.sub));
        self.draw_switch(g, Ctl::Along, self.knobs[14]);
        let plan = plan(self.lang, self.s.tidy, self.s.tidied, sys::today());
        self.draw_item(g, mid(REGULAR, 1), &self.lang.schedule(EVERY), (&plan, t.sub));
        self.draw_switch(g, Ctl::Tidy, self.knobs[11]);

        g.fill(PAGING, 18.0, t.panel);
        let name = |size_of: u64| self.lang.paging_size(&size(size_of));
        let (name, about) = match sys::paging() {
            None => (self.lang.paging().to_string(), (self.lang.paging_unknown(), t.sub)),
            Some(p) if p.size == 0 => (self.lang.paging_off().to_string(), (self.lang.paging_off_about(), t.bad)),
            Some(p) if p.promised >= 90.0 => {
                // 껐다 켜면 Windows 는 속의 메모리를 그대로 이어 쓸 수 있다(빠른 시작). 다시 시작해야 모두 비워진다.
                (name(p.size), (self.lang.paging_full(), t.bad))
            }
            Some(p) => (name(p.size), (self.lang.paging_about(), t.sub)),
        };
        self.draw_item(g, PAGING.mid().1, &name, about);

        for (c, name) in [(Ctl::Startup, self.lang.startup()), (Ctl::Storage, self.lang.storage())] {
            let a = self.area(c);
            g.fill(a, 11.0, if self.hover == Some(c) { t.chip_hot } else { t.chip });
            let (w, (x, y)) = (g.width(name, Font::Label), a.mid());
            g.text(name, rect(x - w / 2.0 - 5.0, a.y, w + 2.0, a.h), Font::Label, Align::Left, t.blue_text);
            chevron(g, (x + w / 2.0 + 4.0, y + 0.5), 1.0, t.blue_text);
        }

        let (foot, color) = match &c.said {
            _ if c.sure => (self.lang.bin_confirm(), t.bad),
            Some((_, left)) if !c.busy() && !left.is_empty() => (left.as_str(), t.text),
            _ if self.s.wait == Wait::Hour => (self.lang.keep_recent(), t.sub),
            _ => (self.lang.keep_busy(), t.sub),
        };
        g.text(foot, rect(0.0, 602.0, W, 20.0), Font::Small, Align::Center, color);
    }

    /// 이름과, 그 아래의 작은 설명. `mid` 는 두 줄의 가운데 높이.
    fn draw_item(&self, g: &Gfx, mid: f32, name: &str, (about, ink): (&str, crate::gfx::Color)) {
        let x = ITEM_LABEL;
        g.text(name, rect(x, mid - 20.0, 240.0, 22.0), Font::Body, Align::Left, self.theme.text);
        g.text(about, rect(x, mid + 0.5, 300.0, 19.0), Font::Small, Align::Left, ink);
    }

    /// 임시 파일의 기준. 누를 때마다 다음 것으로 바뀐다.
    fn draw_wait(&self, g: &Gfx) {
        let (t, c, a) = (&self.theme, Ctl::Wait, self.area(Ctl::Wait));
        let name = match self.s.wait {
            Wait::Hour => self.lang.wait_hour(),
            Wait::Day => self.lang.wait_day(),
            Wait::Week => self.lang.wait_week(),
        };
        let (back, ink) = match (self.enabled(c), self.hover == Some(c)) {
            (false, _) => (t.chip_off, t.off),
            (true, false) => (t.chip, t.blue_text),
            (true, true) => (t.chip_hot, t.blue_text),
        };
        g.fill(a, a.h / 2.0, back);
        g.text(name, rect(a.x, a.y, a.w - 12.0, a.h), Font::Label, Align::Center, ink);
        chevron(g, (a.x + a.w - 11.0, a.mid().1), 0.8, ink);
    }

    fn draw_sweep(&self, g: &Gfx) {
        let (t, a) = (&self.theme, self.area(Ctl::Sweep));
        if !self.enabled(Ctl::Sweep) {
            g.fill(a, 21.0, t.chip_off);
            return g.text(self.lang.clean_now(), a, Font::Strong, Align::Center, t.off);
        }
        let (words, back) =
            if self.clean.sure { (self.lang.confirm_clean(), rgb(0xD93A2B)) } else { (self.lang.clean_now(), t.blue) };
        self.draw_button(g, Ctl::Sweep, back);
        g.text(words, a, Font::Strong, Align::Center, WHITE);
    }
}

/// 묶어 놓은 줄에서 `row` 번째 줄의 가운데 높이
fn mid(panel: Rect, row: usize) -> f32 {
    panel.y + 6.0 + ROW * (row as f32 + 0.5)
}

fn name(lang: Lang, kind: Kind) -> &'static str {
    match kind {
        Kind::Temp => lang.temp(),
        Kind::Reports => lang.reports(),
        Kind::Browser => lang.browser(),
        Kind::Bin => lang.recycle(),
    }
}

/// 큰 수를 세 자리마다 끊어 적는다
fn commas(n: u64) -> String {
    let digits = n.to_string();
    let cut =
        |(i, c): (usize, char)| (i > 0 && (digits.len() - i).is_multiple_of(3)).then_some(',').into_iter().chain([c]);
    digits.chars().enumerate().flat_map(cut).collect()
}

/// 다음에 알아서 정리할 날. 정리할 때가 됐으면 없다.
fn next(last: Option<Date>, today: Date) -> Option<Date> {
    let last = last?;
    // 지난번이 오늘보다 뒤면 PC 날짜가 바뀐 것이니 기다리지 않는다
    (0..EVERY).contains(&(today.number() - last.number())).then(|| last.after(EVERY))
}

/// 알아서 정리하기 아래에 적는 설명
fn plan(lang: Lang, on: bool, last: Option<Date>, today: Date) -> String {
    let day = |d: Date| lang.month_day(d.1, d.2);
    match (last, next(last, today)) {
        (Some(last), Some(next)) if on => lang.schedule_dates(&day(last), &day(next)),
        _ if on => lang.clean_soon().into(),
        (Some(last), _) => lang.last_clean(&day(last)),
        _ => lang.clean_only().into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paging_text_fits_the_description() {
        for lang in [Lang::Ko, Lang::En] {
            let g = Gfx::new(lang).unwrap();
            for text in [lang.paging_full(), lang.paging_off_about(), lang.paging_about()] {
                assert!(g.width(text, Font::Small) <= 300.0, "{text} ({})", g.width(text, Font::Small));
            }
        }
    }

    #[test]
    fn temp_label_and_filter_fit_between_name_and_size() {
        for lang in [Lang::Ko, Lang::En] {
            let g = Gfx::new(lang).unwrap();
            let button = wait_area(lang);
            let label = g.width(name(lang, Kind::Temp), Font::Body);
            assert!(label > 0.0 && ITEM_LABEL + label + 4.0 <= button.x, "{lang:?}: {label}");
            for text in [lang.wait_hour(), lang.wait_day(), lang.wait_week()] {
                assert!(g.width(text, Font::Label) + 20.0 <= button.w, "{text}");
            }
            let right = ITEMS.x + ITEMS.w - 60.0 - 12.0;
            assert!(button.x + button.w + 6.0 + g.width("9999GB", Font::Label) <= right);
        }
    }

    #[test]
    fn 이레마다_정리한다() {
        let (last, day) = (Some(Date(2026, 12, 30)), |d: i64| Date(2026, 12, 30).after(d));
        for d in 0..7 {
            assert_eq!(next(last, day(d)), Some(Date(2027, 1, 6)));
        }
        assert_eq!(next(last, day(7)), None);
        assert_eq!(next(last, day(-1)), None); // PC 날짜가 거꾸로 갔다
        assert_eq!(next(None, day(0)), None);
    }

    #[test]
    fn 큰_수는_끊어_적는다() {
        assert_eq!([0, 999, 1000, 199_838, 1_234_567].map(commas), ["0", "999", "1,000", "199,838", "1,234,567"]);
    }

    #[test]
    fn english_cleanup_schedule() {
        let last = Some(Date(2026, 12, 30));
        assert_eq!(plan(Lang::En, true, last, Date(2027, 1, 1)), "Last Dec 30 · Next Jan 6");
        assert_eq!(plan(Lang::En, false, last, Date(2027, 1, 1)), "Temp files and reports · Last Dec 30");
        assert_eq!(name(Lang::En, Kind::Bin), "Recycle Bin");
    }

    #[test]
    fn 정리_계획을_알려_준다() {
        let (last, today) = (Some(Date(2026, 12, 30)), Date(2026, 12, 31));
        assert_eq!(plan(Lang::Ko, true, last, today), "지난번 12월 30일 · 다음 1월 6일");
        assert_eq!(plan(Lang::Ko, true, last, Date(2027, 1, 6)), "임시 파일과 오류 기록만 · 곧 시작해요");
        assert_eq!(plan(Lang::Ko, true, None, today), "임시 파일과 오류 기록만 · 곧 시작해요");
        assert_eq!(plan(Lang::Ko, false, last, today), "임시 파일과 오류 기록만 · 지난번 12월 30일");
        assert_eq!(plan(Lang::Ko, false, None, today), "임시 파일과 오류 기록만");
    }
}
