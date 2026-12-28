//! 디스크를 정리하는 화면. 무엇을 지울지는 `clean.rs` 가 정한다.

use super::page::chevron;
use super::view::{size, W, WHITE};
use super::*;
use crate::clean::{survey, sweep, Kind, Survey, Swept};
use crate::gfx::{rect, rgb, Align, Font, Gfx, Rect};
use crate::sys::Date;

const L: f32 = 24.0;
const R: f32 = W - 24.0;
/// 정리한 결과를 알려 주는 말풍선
const SAYS: Rect = rect(L + 64.0, 102.0, R - L - 64.0, 54.0);
const ITEMS: Rect = rect(16.0, 172.0, W - 32.0, 212.0);
const ROW: f32 = 50.0;
const REGULAR: Rect = rect(16.0, 394.0, W - 32.0, 58.0);
const PAGING: Rect = rect(16.0, 462.0, W - 32.0, 58.0);
const LINKS: Rect = rect(16.0, 532.0, (W - 40.0) / 2.0, 34.0);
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
    pub sweeping: bool,
    chosen: [bool; 4],
    /// 휴지통을 정말 비울지 다시 확인하는 중
    sure: bool,
    /// 방금 종류마다 비운 용량과, 남긴 것이 있으면 그 까닭
    said: Option<([u64; 4], String)>,
}

impl Clean {
    pub fn chosen(&self, kind: Kind) -> bool {
        self.chosen[kind as usize]
    }

    /// 단추 자리에 크게 보여 줄 결과. 브라우저를 닫고 다시 정리할 수 있게, 비울 것이 남았으면 곧 물러난다.
    fn result(&self) -> Option<[u64; 4]> {
        let fresh = self.weighed_at.is_some_and(|at| sys::awake_ms().saturating_sub(at) < PROUD);
        self.said.as_ref().filter(|_| !self.sweeping && (fresh || self.sum() == 0)).map(|s| s.0)
    }

    /// 고른 것들의 용량
    fn sum(&self) -> u64 {
        let of = |s: &Survey| Kind::ALL.iter().filter(|k| self.chosen(**k)).map(|k| s.of(*k)).sum();
        self.survey.as_ref().map_or(0, of)
    }
}

impl App {
    pub fn clean_area(&self, c: Ctl) -> Rect {
        let switch = |p: Rect, mid: f32| rect(p.x + p.w - 60.0, mid - 13.0, 44.0, 26.0);
        match c {
            Ctl::Sweep => rect(R - 116.0, 106.0, 116.0, 42.0),
            Ctl::Pick(k) => switch(ITEMS, ITEMS.y + 6.0 + ROW * (k as usize as f32 + 0.5)),
            Ctl::Tidy => switch(REGULAR, REGULAR.mid().1),
            Ctl::Startup => LINKS,
            Ctl::Storage => rect(LINKS.x + LINKS.w + 8.0, LINKS.y, LINKS.w, LINKS.h),
            _ => rect(0.0, 0.0, 0.0, 0.0),
        }
    }

    pub fn clean_enabled(&self, c: Ctl) -> bool {
        self.sheet == Sheet::Clean
            && match c {
                Ctl::Sweep => !self.clean.sweeping && self.clean.result().is_none() && self.clean.sum() > 0,
                Ctl::Pick(_) => !self.clean.sweeping,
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
            self.behind(|| News::Weighed(survey(false), true));
        }
    }

    /// 창에 보이는 임시 파일의 용량은 한나절에 한 번만 잰다
    pub fn weigh_temp(&mut self) {
        let now = sys::awake_ms();
        if self.clean.weighed_at.is_none_or(|at| now - at > 12 * 60 * MINUTE) {
            self.clean.weighed_at = Some(now);
            self.behind(|| News::Weighed(survey(true), false));
        }
    }

    pub fn weighed(&mut self, survey: Survey, waited: bool) {
        self.clean.survey = Some(survey);
        self.clean.weighing &= !waited;
        self.redraw();
    }

    fn sweep(&mut self, kinds: Vec<Kind>, quiet: bool) {
        self.clean.sweeping = true;
        self.clean.said = None;
        self.behind(move || {
            let done = sweep(&kinds, quiet);
            News::Swept(done, survey(quiet))
        });
    }

    pub fn swept(&mut self, done: Vec<(Kind, Swept)>, survey: Survey) {
        hooks::log(&format!("swept {done:?}"));
        self.clean.sweeping = false;
        self.clean.survey = Some(survey);
        self.clean.weighed_at = Some(sys::awake_ms());
        let tried = |kind| done.iter().any(|d| d.0 == kind);
        // 브라우저가 켜져 있으면 캐시를 쥐고 있다
        let browser = tried(Kind::Browser) && survey.of(Kind::Browser) > 0;
        let left = match done.iter().map(|d| d.1.busy).sum::<usize>() {
            0 => String::new(),
            _ if browser => "브라우저를 닫으면 캐시도 비울 수 있어요".into(),
            n => format!("쓰는 중인 {n}개는 남겼어요"),
        };
        let mut freed = [0; 4];
        for (kind, swept) in &done {
            freed[*kind as usize] = swept.freed;
        }
        self.clean.said = Some((freed, left));
        // 하나만 정리했는데 날짜를 적으면, 알아서 정리할 때 나머지까지 함께 미뤄진다
        if Kind::SAFE.into_iter().all(tried) {
            self.s.tidied = Some(sys::today());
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

    /// 휴지통을 비울지 묻는 중에 다른 곳을 누르면 없던 일로 한다
    pub fn calm_clean(&mut self, pressed: Option<Ctl>) {
        self.clean.sure &= pressed == Some(Ctl::Sweep);
    }

    // --- 그리기 ---

    pub fn draw_clean(&self, g: &Gfx) {
        let (t, c) = (&self.theme, &self.clean);
        let free = sys::free_space().map(|(drive, free)| format!("{drive} 드라이브에 {} 남았어요", size(free)));
        let free = free.unwrap_or_default();
        let done = c.result();
        if let Some(freed) = done.map(|d| d.iter().sum::<u64>()) {
            self.draw_host(g, SAYS, true);
            let words =
                if freed > 0 { format!("{} 비웠어요", size(freed)) } else { "비울 것이 없었어요".into() };
            let inside = rect(SAYS.x + 14.0, SAYS.y + 3.0, SAYS.w - 28.0, 28.0);
            g.text(&words, inside, Font::Result, Align::Left, t.blue_text);
            g.text(&free, rect(inside.x, SAYS.y + 29.0, inside.w, 19.0), Font::Small, Align::Left, t.sub);
        } else {
            let head = match (c.sweeping, &c.survey) {
                (true, _) => "정리하는 중…".to_string(),
                (_, None) => "살펴보는 중…".to_string(),
                _ if c.sum() == 0 => "비울 것이 없어요".to_string(),
                _ => format!("{} 비울 수 있어요", size(c.sum())),
            };
            g.text(&head, rect(L, 105.0, 220.0, 24.0), Font::Head, Align::Left, t.text);
            g.text(&free, rect(L, 129.0, 224.0, 20.0), Font::Small, Align::Left, t.sub);
            self.draw_sweep(g);
        }

        g.fill(ITEMS, 18.0, t.panel);
        let all = c
            .survey
            .map_or("7일 넘게 안 쓴 것만".into(), |s| format!("7일 넘게 안 쓴 것만 · 전체 {}", size(s.temp)));
        for (k, name, about) in [
            (Kind::Temp, "임시 파일", all.as_str()),
            (Kind::Reports, "오류 기록", "앱이 멈췄을 때 남은 것, 7일 지난 것만"),
            (Kind::Browser, "브라우저 캐시", "로그인과 방문 기록은 그대로예요"),
            (Kind::Bin, "휴지통", "비우면 되돌릴 수 없어요"),
        ] {
            let a = self.area(Ctl::Pick(k));
            self.draw_item(g, a.mid().1, name, (about, t.sub));
            // 방금 비웠으면 원래 없던 것과 다르게 적는다
            let none = if done.is_some_and(|freed| freed[k as usize] > 0) { "비움" } else { "없음" };
            let value = c.survey.map_or("…".into(), |s| if s.of(k) == 0 { none.into() } else { size(s.of(k)) });
            let ink = if c.chosen(k) && c.survey.is_some_and(|s| s.of(k) > 0) { t.blue_text } else { t.sub };
            let w = g.width(&value, Font::Label);
            g.text(&value, rect(a.x - 12.0 - w, a.y, w + 2.0, a.h), Font::Label, Align::Left, ink);
            self.draw_switch(g, Ctl::Pick(k), self.knobs[7 + k as usize]);
        }

        g.fill(REGULAR, 18.0, t.panel);
        let plan = plan(self.s.tidy, self.s.tidied, sys::today());
        self.draw_item(g, REGULAR.mid().1, &format!("{EVERY}일마다 알아서 정리"), (&plan, t.sub));
        self.draw_switch(g, Ctl::Tidy, self.knobs[11]);

        g.fill(PAGING, 18.0, t.panel);
        let name = |size_of: u64| format!("페이징 파일 {}", size(size_of));
        let (name, about) = match sys::paging() {
            None => ("페이징 파일".to_string(), ("지금은 크기를 알 수 없어요", t.sub)),
            Some(p) if p.size == 0 => {
                ("페이징 파일 꺼짐".to_string(), ("메모리가 모자라면 앱이 꺼질 수 있어요. 켜 두세요", t.bad))
            }
            Some(p) if p.promised >= 90.0 => {
                // 껐다 켜면 Windows 는 속의 메모리를 그대로 이어 쓸 수 있다(빠른 시작). 다시 시작해야 모두 비워진다.
                (name(p.size), ("메모리 한도에 가까워요. 앱을 닫거나 PC를 다시 시작해 주세요", t.bad))
            }
            Some(p) => (name(p.size), ("메모리가 모자랄 때 써요. 그대로 두는 것이 좋아요", t.sub)),
        };
        self.draw_item(g, PAGING.mid().1, &name, about);

        for (c, name) in [(Ctl::Startup, "시작할 때 켜지는 앱"), (Ctl::Storage, "Windows 저장소 설정")] {
            let a = self.area(c);
            g.fill(a, 11.0, if self.hover == Some(c) { t.chip_hot } else { t.chip });
            let (w, (x, y)) = (g.width(name, Font::Label), a.mid());
            g.text(name, rect(x - w / 2.0 - 5.0, a.y, w + 2.0, a.h), Font::Label, Align::Left, t.blue_text);
            chevron(g, (x + w / 2.0 + 4.0, y + 0.5), 1.0, t.blue_text);
        }

        let (foot, color) = match &c.said {
            _ if c.sure => ("휴지통에 든 것까지 지워요. 되돌릴 수 없어요", t.bad),
            Some((_, left)) if !c.sweeping && !left.is_empty() => (left.as_str(), t.text),
            _ => ("쓰는 중인 파일은 건드리지 않아요", t.sub),
        };
        g.text(foot, rect(0.0, 582.0, W, 20.0), Font::Small, Align::Center, color);
    }

    /// 이름과, 그 아래의 작은 설명. `mid` 는 두 줄의 가운데 높이.
    fn draw_item(&self, g: &Gfx, mid: f32, name: &str, (about, ink): (&str, crate::gfx::Color)) {
        let x = ITEMS.x + 16.0;
        g.text(name, rect(x, mid - 20.0, 240.0, 22.0), Font::Body, Align::Left, self.theme.text);
        g.text(about, rect(x, mid + 0.5, 300.0, 19.0), Font::Small, Align::Left, ink);
    }

    fn draw_sweep(&self, g: &Gfx) {
        let (t, a) = (&self.theme, self.area(Ctl::Sweep));
        if !self.enabled(Ctl::Sweep) {
            let (words, ink) = if self.clean.sweeping { ("정리 중", t.blue_text) } else { ("정리하기", t.off) };
            g.fill(a, 21.0, if self.clean.sweeping { t.chip } else { t.chip_off });
            return g.text(words, a, Font::Strong, Align::Center, ink);
        }
        let (words, back) =
            if self.clean.sure { ("정말 비울까요?", rgb(0xD93A2B)) } else { ("정리하기", t.blue) };
        self.draw_button(g, Ctl::Sweep, back);
        g.text(words, a, Font::Strong, Align::Center, WHITE);
    }
}

/// 다음에 알아서 정리할 날. 정리할 때가 됐으면 없다.
fn next(last: Option<Date>, today: Date) -> Option<Date> {
    let last = last?;
    // 지난번이 오늘보다 뒤면 PC 날짜가 바뀐 것이니 기다리지 않는다
    (0..EVERY).contains(&(today.number() - last.number())).then(|| last.after(EVERY))
}

/// 알아서 정리하기 아래에 적는 설명
fn plan(on: bool, last: Option<Date>, today: Date) -> String {
    let day = |d: Date| format!("{}월 {}일", d.1, d.2);
    match (last, next(last, today)) {
        (Some(last), Some(next)) if on => format!("지난번 {} · 다음 {}", day(last), day(next)),
        _ if on => "임시 파일과 오류 기록만 · 곧 시작해요".into(),
        (Some(last), _) => format!("임시 파일과 오류 기록만 · 지난번 {}", day(last)),
        _ => "임시 파일과 오류 기록만".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn 정리_계획을_알려_준다() {
        let (last, today) = (Some(Date(2026, 12, 30)), Date(2026, 12, 31));
        assert_eq!(plan(true, last, today), "지난번 12월 30일 · 다음 1월 6일");
        assert_eq!(plan(true, last, Date(2027, 1, 6)), "임시 파일과 오류 기록만 · 곧 시작해요");
        assert_eq!(plan(true, None, today), "임시 파일과 오류 기록만 · 곧 시작해요");
        assert_eq!(plan(false, last, today), "임시 파일과 오류 기록만 · 지난번 12월 30일");
        assert_eq!(plan(false, None, today), "임시 파일과 오류 기록만");
    }
}
