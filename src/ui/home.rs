//! 처음 보이는 화면. 지금 상태와 「지금 부스트」, 메모리를 많이 쓰는 앱을 보여 준다.

use super::tabs::icon;
use super::view::{bolt, size, W, WHITE};
use super::*;
use crate::apps::Eaters;
use crate::gfx::{mix, rect, Align, Font, Gfx, Rect};

const L: f32 = 24.0;
const R: f32 = W - 24.0;
const LIST: f32 = 380.0;
const ROW: f32 = 40.0;
/// 메모리를 많이 쓰는 앱을 몇 개까지 보일지
const SHOWN: usize = 3;
/// 다른 화면으로 가는 두 줄
const LINK: Rect = rect(16.0, 516.0, W - 32.0, 50.0);
const STEP: f32 = 58.0;
/// 창을 보고 있는 동안 앱을 다시 살펴보는 간격
const EVERY: u64 = 3_000;
/// 부스트한 결과를 크게 보여 주는 시간
const FRESH: u64 = MINUTE;

/// 홈 화면의 상태
#[derive(Default)]
pub struct Home {
    /// 살펴보는 동안에는 다른 스레드가 가져간다
    finder: Option<Eaters>,
    looked_at: u64,
    /// 아직 살펴보지 않았으면 없다
    top: Option<Vec<(String, u64)>>,
}

impl Home {
    pub fn new() -> Self {
        Home { finder: Some(Eaters::default()), ..Default::default() }
    }

    /// 곧바로 다시 살펴보게 한다
    pub fn stale(&mut self) {
        self.looked_at = 0;
    }
}

impl App {
    pub fn home_area(&self, c: Ctl) -> Rect {
        match c {
            Ctl::Now => rect(R - 116.0, 286.0, 116.0, 42.0),
            Ctl::ToServers => LINK,
            Ctl::ToSettings => rect(LINK.x, LINK.y + STEP, LINK.w, LINK.h),
            _ => rect(0.0, 0.0, 0.0, 0.0),
        }
    }

    /// 이 화면을 보고 있는 동안에만 살펴본다
    pub fn look_for_eaters(&mut self) {
        let now = sys::awake_ms();
        let seen = self.sheet == Sheet::Home && self.open() && !win::iconic(self.hwnd);
        let due = seen && (self.home.looked_at == 0 || now >= self.home.looked_at + EVERY);
        let Some(mut finder) = due.then(|| self.home.finder.take()).flatten() else { return };
        self.home.looked_at = now;
        self.behind(move || {
            let top = finder.look(SHOWN);
            News::Eaters(Box::new(finder), top)
        });
    }

    pub fn saw_eaters(&mut self, finder: Eaters, top: Vec<(String, u64)>) {
        self.home.finder = Some(finder);
        if self.home.top.as_ref() != Some(&top) {
            self.home.top = Some(top);
            self.redraw();
        }
    }

    // --- 그리기 ---

    pub fn draw_home(&self, g: &Gfx) {
        self.draw_now(g);
        self.draw_eaters(g);
        let servers = match self.servers.count() {
            None => (self.lang.servers_link().to_string(), "…".to_string()),
            Some((0, _)) => (self.lang.none_running().into(), String::new()),
            Some((n, used)) => (self.lang.server_count(n), if used > 0 { size(used) } else { String::new() }),
        };
        let every = match (&self.watch, &self.stopped_at) {
            (Some(w), _) => {
                let r = &self.s.rules;
                let slow = w.is_slow(sys::awake_ms(), r);
                self.lang.every(if slow { r.slow_every } else { r.every })
            }
            (None, Some(_)) => self.lang.paused().into(),
            _ => self.lang.auto_off().into(),
        };
        self.draw_link(g, Ctl::ToServers, Sheet::Servers, &servers.0, &servers.1);
        self.draw_link(g, Ctl::ToSettings, Sheet::Settings, &every, self.lang.change());
    }

    fn draw_now(&self, g: &Gfx) {
        let t = &self.theme;
        let head = rect(L, 285.0, 220.0, 24.0);
        let line = |s: &str, c| g.text(s, rect(L, 309.0, 224.0, 20.0), Font::Small, Align::Left, c);
        let sweeping = self.clean.alongside();
        // 임시 파일을 정리하는 동안에는 오래 걸려도 어디까지 했는지 보여 준다
        let fresh = sweeping.is_some() || sys::awake_ms().saturating_sub(self.boosted_at) < FRESH;
        match &self.last {
            _ if self.boosting => {
                g.text(self.lang.boosting(), head, Font::Head, Align::Left, t.text);
                line(
                    match self.s.method {
                        Method::Quiet => self.lang.quiet_work(),
                        Method::PcManager => self.lang.manager_work(),
                    },
                    t.sub,
                );
            }
            Some((_, o @ Outcome { error: None, .. })) if fresh => {
                let big = rect(L, 282.0, 226.0, 28.0);
                let (words, more) = result(self.lang, freed(o, self.mem.total), sweeping, self.clean.also);
                let font = if g.width(&words, Font::Result) > big.w { Font::Head } else { Font::Result };
                g.text(&words, big, font, Align::Left, t.blue_text);
                line(&format!("{:.1}% → {:.1}% · {more}", o.before, o.after), t.sub);
            }
            last => {
                self.draw_next(g, head);
                let (words, color) = match last {
                    None if self.watch.is_none() && self.stopped_at.is_none() => {
                        (self.lang.check_on_start().to_string(), t.sub)
                    }
                    None => (self.lang.no_boost().to_string(), t.sub),
                    Some((at, Outcome { error: Some(e), .. })) => {
                        (self.lang.last_error(at, e.message(self.lang)), t.bad)
                    }
                    Some((at, o)) => (self.lang.last_boost(at, o.before, o.after), t.sub),
                };
                line(&words, color);
            }
        }

        let a = self.area(Ctl::Now);
        let (x, y) = a.mid();
        if self.boosting {
            g.fill(a, 21.0, t.chip);
            return g.text(self.lang.busy(), a, Font::Strong, Align::Center, t.blue_text);
        }
        self.draw_button(g, Ctl::Now, t.blue);
        bolt(g, (x - 39.0, y), 15.0, WHITE);
        g.text(self.lang.boost_now(), rect(x - 27.0, a.y, 80.0, a.h), Font::Strong, Align::Left, WHITE);
    }

    /// 다음 확인까지 남은 시간이나 꺼진 까닭
    fn draw_next(&self, g: &Gfx, at: Rect) {
        let t = &self.theme;
        let mut time = None;
        let state = if let Some(w) = &self.watch {
            let s = w.next.saturating_sub(sys::awake_ms()).div_ceil(1000);
            time = Some(format!("{}:{:02}", s / 60, s % 60));
            self.lang.until_check().to_string()
        } else if let Some(at) = &self.stopped_at {
            self.lang.auto_stopped(at)
        } else {
            self.lang.switched_off().to_string()
        };
        g.text(&state, at, Font::Head, Align::Left, t.text);
        if let Some(time) = time {
            let x = at.x + g.width(&state, Font::Head) + 6.0;
            g.text(&time, rect(x, at.y, 80.0, at.h), Font::Head, Align::Left, t.blue_text);
        }
    }

    fn draw_eaters(&self, g: &Gfx) {
        let t = &self.theme;
        let head = rect(L, 350.0, 300.0, 22.0);
        g.text(self.lang.most_memory(), head, Font::Strong, Align::Left, t.text);
        let Some(top) = &self.home.top else { return }; // 금방 끝나므로 기다리라고 알리지 않는다
        if top.is_empty() {
            return g.text(self.lang.no_apps(), rect(L, LIST, 300.0, 22.0), Font::Small, Align::Left, t.sub);
        }
        let most = top[0].1.max(1) as f32;
        for (i, (name, used)) in top.iter().enumerate() {
            self.draw_bar(g, LIST + ROW * i as f32, i, name, &size(*used), *used as f32 / most);
        }
    }

    /// 순위 한 줄: 몇 번째인지, 이름, 값, 1위에 견준 막대
    pub fn draw_bar(&self, g: &Gfx, y: f32, i: usize, name: &str, value: &str, long: f32) {
        let t = &self.theme;
        let w = g.width(value, Font::Label);
        let ink = if i == 0 { t.blue_text } else { t.sub };
        g.text(&(i + 1).to_string(), rect(L, y, 16.0, 22.0), Font::Label, Align::Left, ink);
        g.name(self.lang.app_label(name), rect(L + 20.0, y, R - L - 32.0 - w, 22.0), Font::Name, t.text);
        g.text(value, rect(R - w - 2.0, y, w + 2.0, 22.0), Font::Label, Align::Right, ink);
        let bar = rect(L + 20.0, y + 23.0, R - L - 20.0, 5.0);
        g.fill(bar, 2.5, t.well);
        let color = if i == 0 { t.blue } else { mix(t.well, t.blue, 0.55) };
        g.fill(rect(bar.x, bar.y, (bar.w * long).max(5.0), bar.h), 2.5, color);
    }

    fn draw_link(&self, g: &Gfx, c: Ctl, to: Sheet, name: &str, value: &str) {
        let (t, a) = (&self.theme, self.area(c));
        g.fill(a, 16.0, if self.hover == Some(c) { t.well } else { t.panel });
        icon(g, to, (a.x + 16.0, a.y + 15.0), t.sub);
        g.text(name, rect(a.x + 46.0, a.y, 220.0, a.h), Font::Body, Align::Left, t.text);
        g.text(value, rect(a.x + 200.0, a.y, a.w - 232.0, a.h), Font::Label, Align::Right, t.blue_text);
        page::chevron(g, (a.x + a.w - 18.0, a.mid().1), 1.0, t.sub);
    }
}

/// 부스트해서 비운 양. 거의 그대로면 없다.
pub fn freed(o: &Outcome, total: u64) -> Option<u64> {
    let bytes = ((o.before - o.after) / 100.0 * total as f64) as u64; // 늘었으면 0 이 된다
    Some(bytes).filter(|b| b >> 20 >= 50)
}

/// 부스트한 결과를 크게 적는 말과, 사용률 옆에 적는 말. 임시 파일은 정리하는 중(`now`)이거나 다 했다(`also`).
pub fn result(lang: Lang, freed: Option<u64>, now: Option<u64>, also: u64) -> (String, String) {
    let small = match (now, also) {
        (Some(0), _) => lang.temp_work().into(),
        (Some(n), _) => lang.temp_progress(&size(n)),
        (None, n) if n > 0 && freed.is_some() => lang.temp_done(&size(n)),
        _ => lang.just_now().into(),
    };
    let big = match freed {
        Some(n) => lang.freed(&size(n)),
        None if now.is_none() && also > 0 => lang.temp_freed(&size(also)),
        None => lang.no_more().into(),
    };
    (big, small)
}

/// 알아서 부스트해도 기준보다 높을 때의 알림. 제목과 내용이다.
pub fn warning(lang: Lang, after: f64, top: &[(String, u64)]) -> (String, String) {
    let apps: Vec<_> = top.iter().map(|(name, used)| format!("{} {}", lang.app_label(name), size(*used))).collect();
    let text = match apps.is_empty() {
        true => lang.close_apps().into(),
        false => lang.top_apps(&apps.join(", ")),
    };
    (lang.high_memory(after), text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_results_and_alerts() {
        let gb = 1 << 30;
        assert_eq!(result(Lang::En, Some(gb), Some(0), 0), ("Freed 1.0GB".into(), "Clearing temp files…".into()));
        assert_eq!(
            warning(Lang::En, 85.2, &[("개발 도구".into(), gb)]).1,
            "Top memory users: Developer tools 1.0GB. Try closing unused apps."
        );
        assert_eq!(boost::BoostError::Open.message(Lang::En), "Can't open PC Manager");
    }

    #[test]
    fn 함께_정리한_임시_파일도_알려_준다() {
        let (gb, told) = (1 << 30, |freed, now, also| {
            let (big, small) = result(Lang::Ko, freed, now, also);
            format!("{big} / {small}")
        });
        assert_eq!(told(Some(gb), Some(0), 0), "1.0GB 비웠어요 / 임시 파일 정리 중…");
        assert_eq!(told(Some(gb), Some(gb), 0), "1.0GB 비웠어요 / 임시 파일 1.0GB 비움…");
        assert_eq!(told(Some(gb), None, gb), "1.0GB 비웠어요 / 임시 파일 1.0GB 비움");
        assert_eq!(told(Some(gb), None, 0), "1.0GB 비웠어요 / 방금");
        // 메모리는 거의 그대로인데 임시 파일을 비웠을 때
        assert_eq!(told(None, None, gb), "임시 파일 1.0GB 비웠어요 / 방금");
        assert_eq!(told(None, None, 0), "더 비울 것이 없었어요 / 방금");
    }

    #[test]
    fn 비운_양을_알려_준다() {
        let words =
            |before, after| result(Lang::Ko, freed(&Outcome { before, after, error: None }, 32 << 30), None, 0).0;
        assert_eq!(words(62.0, 57.0), "1.6GB 비웠어요");
        assert_eq!(words(62.0, 61.0), "328MB 비웠어요");
        // 거의 그대로거나 그사이 다른 앱이 더 썼을 때
        let top = [("크롬".to_string(), 4300 << 20), ("카카오톡".into(), 710 << 20)];
        let told = "크롬 4.2GB, 카카오톡 710MB를 쓰고 있어요. 안 쓰는 앱을 닫아 보세요";
        assert_eq!(warning(Lang::Ko, 82.4, &top), ("부스트해도 메모리가 82%예요".into(), told.into()));
        assert_eq!(warning(Lang::Ko, 82.4, &[]).1, "안 쓰는 앱을 닫아 보세요");
        assert_eq!((words(62.0, 61.95), words(62.0, 70.0)), (words(1.0, 1.0), "더 비울 것이 없었어요".into()));
    }
}
