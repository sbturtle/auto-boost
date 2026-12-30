//! 설정 저장. `%LOCALAPPDATA%\AutoBoost\settings.ini` 에 `이름=값` 으로 둔다.

use crate::boost::Method;
use crate::clean::Wait;
use crate::hooks;
use crate::i18n::Language;
use crate::pet::Pet;
use crate::rules::{Field, Rules};
use crate::sys::Date;
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};

/// 위젯을 줄이고 키울 수 있는 크기(%)
pub const WIDGET_SIZE: RangeInclusive<u32> = 70..=200;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Settings {
    pub language: Language,
    /// 사용자가 마지막으로 고른 켬/끔. 오래 잠잠해서 자동으로 꺼진 것은 여기에 남기지 않는다.
    pub on: bool,
    pub rules: Rules,
    pub method: Method,
    /// 새 버전이 나오면 알아서 바꿀지
    pub update: bool,
    /// 작은 위젯을 띄울지
    pub widget: bool,
    /// 앱을 얼마나 썼는지 모을지. 사용자가 직접 켰을 때만 모은다.
    pub record: bool,
    /// 트레이 아이콘에 메모리만큼 물을 채울지
    pub gauge: bool,
    /// 알아서 부스트했는데도 기준보다 높으면 알릴지
    pub warn: bool,
    /// 부스트할 때 임시 파일도 지울지와, 알아서 부스트하면서 마지막으로 지운 날
    pub along: bool,
    pub along_on: Option<Date>,
    /// 부스트할 때 임시 파일도 지운다는 것을 사용자가 아는지. 1.6.1까지는 지우지 않았으므로, 그때부터 쓰던 사용자에게는
    /// 먼저 알려야 한다. 알리기 전에는 지우지 않고, 껐다 켜도 다시 알릴 수 있게 설정 파일도 예전 모양으로 둔다.
    pub told: bool,
    /// 임시 파일을 얼마나 쓰지 않아야 지울지
    pub wait: Wait,
    /// 임시 파일과 오류 기록을 며칠마다 알아서 지울지
    pub tidy: bool,
    /// 마지막으로 정리한 날
    pub tidied: Option<Date>,
    /// 사용자가 위젯을 옮겨 둔 자리(화면 픽셀). 옮긴 적이 없으면 없다.
    pub widget_at: Option<(i32, i32)>,
    /// 그 자리가 있는 모니터. 모니터를 떼었는지 알아볼 때 쓴다. 1.2.0까지의 설정에는 없다.
    pub widget_screen: Option<u32>,
    /// 위젯의 크기(%)
    pub widget_size: u32,
    /// 위젯에 띄울 캐릭터와, 원래 색 대신 고른 색
    pub pet: Pet,
    pub tint: Option<u32>,
}

/// 쓰다가 끊겨도 기존 파일이 깨지지 않게 다른 이름으로 쓴 뒤 바꾼다
pub fn write(p: &Path, data: &[u8]) -> bool {
    let tmp = p.with_extension("tmp");
    let _ = p.parent().map(std::fs::create_dir_all);
    std::fs::write(&tmp, data).and_then(|_| std::fs::rename(&tmp, p)).is_ok()
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            language: Language::Auto,
            on: false,
            rules: Rules::default(),
            method: Method::Quiet,
            update: true,
            widget: false,
            record: false,
            gauge: true,
            warn: true,
            along: true,
            along_on: None,
            told: true,
            wait: Wait::Hour,
            tidy: false,
            tidied: None,
            widget_at: None,
            widget_screen: None,
            widget_size: 100,
            pet: Pet::Biori,
            tint: None,
        }
    }
}

pub fn path() -> Option<PathBuf> {
    let p = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("AutoBoost").join("settings.ini");
    Some(p).filter(|p| hooks::mine(p))
}

impl Settings {
    /// 저장해 둔 설정. 없으면 기본값이다.
    pub fn load() -> Self {
        let text = path().and_then(|p| std::fs::read_to_string(p).ok());
        text.map_or(Self::default(), |t| Self::parse(&t))
    }

    /// 저장했으면 true. 백신이나 백업 프로그램이 파일을 잠깐 붙잡고 있으면 실패할 수 있다.
    pub fn save(&self) -> bool {
        let Some(p) = path() else { return true };
        write(&p, self.format().as_bytes())
    }

    fn format(&self) -> String {
        let r = &self.rules;
        let mut s = format!(
            "on={}\nthreshold={}\nevery={}\nslow_on={}\nslow_after={}\nslow_every={}\nstop_on={}\nstop_after={}\nmethod={}\nupdate={}\nwidget={}\nwidget_size={}\npet={}\nrecord={}\ngauge={}\nwarn={}\ntidy={}\ntemp_age={}\n",
            self.on, r.threshold, r.every, r.slow_on, r.slow_after, r.slow_every, r.stop_on, r.stop_after,
            if self.method == Method::PcManager { "pc-manager" } else { "quiet" }, self.update, self.widget,
            self.widget_size, self.pet.key(), self.record, self.gauge, self.warn, self.tidy,
            self.wait.key(),
        );
        s += &format!("language={}\n", self.language.key());
        if self.told {
            s += &format!("boost_temp={}\n", self.along);
        }
        if let Some(d) = self.along_on {
            s += &format!("boost_temp_on={d}\n");
        }
        if let Some(d) = self.tidied {
            s += &format!("tidied={d}\n");
        }
        if let Some(c) = self.tint {
            s += &format!("pet_color={c:06x}\n");
        }
        if let Some((x, y)) = self.widget_at {
            s += &format!("widget_at={x},{y}\n");
            if let Some(id) = self.widget_screen {
                s += &format!("widget_screen={id:08x}\n");
            }
        }
        s
    }

    /// 모르는 줄은 무시하고, 범위를 벗어난 값은 범위 안으로 맞춘다.
    fn parse(text: &str) -> Self {
        let mut s = Self { told: false, ..Self::default() };
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let (k, v) = (k.trim(), v.trim());
            let field = match k {
                "threshold" => Some(Field::Threshold),
                "every" => Some(Field::Every),
                "slow_after" => Some(Field::SlowAfter),
                "slow_every" => Some(Field::SlowEvery),
                "stop_after" => Some(Field::StopAfter),
                _ => None,
            };
            if let (Some(f), Ok(n)) = (field, v.parse()) {
                s.rules.set(f, n);
            }
            match (k, v.parse::<bool>()) {
                ("on", Ok(b)) => s.on = b,
                ("slow_on", Ok(b)) => s.rules.slow_on = b,
                ("stop_on", Ok(b)) => s.rules.stop_on = b,
                ("update", Ok(b)) => s.update = b,
                ("widget", Ok(b)) => s.widget = b,
                ("record", Ok(b)) => s.record = b,
                ("gauge", Ok(b)) => s.gauge = b,
                ("warn", Ok(b)) => s.warn = b,
                ("tidy", Ok(b)) => s.tidy = b,
                ("boost_temp", Ok(b)) => (s.along, s.told) = (b, true),
                _ => {}
            }
            if k == "language" {
                s.language = Language::parse(v);
            }
            if k == "method" {
                s.method = if v == "pc-manager" { Method::PcManager } else { Method::Quiet };
            }
            if let ("pet", Some(p)) = (k, Pet::ALL.into_iter().find(|p| p.key() == v)) {
                s.pet = p;
            }
            if let ("temp_age", Some(w)) = (k, Wait::ALL.into_iter().find(|w| w.key() == v)) {
                s.wait = w;
            }
            if k == "tidied" {
                s.tidied = Date::parse(v);
            }
            if k == "boost_temp_on" {
                s.along_on = Date::parse(v);
            }
            if k == "pet_color" {
                s.tint = u32::from_str_radix(v, 16).ok().filter(|c| *c <= 0xFFFFFF);
            }
            if let ("widget_size", Ok(n)) = (k, v.parse::<u32>()) {
                s.widget_size = n.clamp(*WIDGET_SIZE.start(), *WIDGET_SIZE.end());
            }
            if k == "widget_screen" {
                s.widget_screen = u32::from_str_radix(v, 16).ok();
            }
            if k == "widget_at" {
                s.widget_at =
                    v.split_once(',').and_then(|(x, y)| Some((x.trim().parse().ok()?, y.trim().parse().ok()?)));
            }
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 저장한_그대로_읽는다() {
        let rules = Rules {
            threshold: 73,
            every: 7,
            slow_on: false,
            slow_after: 45,
            slow_every: 12,
            stop_on: false,
            stop_after: 90,
        };
        let mut s = Settings {
            language: Language::English,
            on: true,
            rules,
            method: Method::PcManager,
            update: false,
            widget: true,
            record: true,
            gauge: false,
            warn: false,
            along: false,
            along_on: Some(Date(2026, 12, 3)),
            told: true,
            wait: Wait::Day,
            tidy: true,
            tidied: Some(Date(2026, 12, 4)),
            widget_at: Some((-2100, 40)), // 왼쪽 모니터는 좌표가 음수다
            widget_screen: Some(0x00C0FFEE),
            widget_size: 135,
            pet: Pet::Whale,
            tint: Some(0x00A0FF),
        };
        assert_eq!(Settings::parse(&s.format()), s);
        s.widget_screen = None;
        assert_eq!(Settings::parse(&s.format()), s);
        s.widget_at = None;
        assert_eq!(Settings::parse(&s.format()), s);
        assert_eq!(Settings::parse(&Settings::default().format()), Settings::default());
        // 알리기 전에 저장하면, 다음에 켤 때도 알리지 않은 것을 알 수 있어야 한다
        let old = Settings { told: false, ..Settings::default() };
        assert_eq!(Settings::parse(&old.format()), old);
        // 손으로 고치면서 띄어 썼어도 사용자가 정한 것이다
        let off = Settings::parse("boost_temp = false");
        assert_eq!((off.along, off.told), (false, true));
        assert_eq!(Settings::parse(&off.format()), off);
    }

    #[test]
    fn language_is_optional_and_independent_of_boost_settings() {
        for (value, want) in [
            ("", Language::Auto),
            ("language=fr", Language::Auto),
            ("language = ko", Language::Korean),
            ("language=en", Language::English),
        ] {
            let s = Settings::parse(&format!("threshold=75\nboost_temp=false\n{value}"));
            assert_eq!(s.language, want);
            assert_eq!((s.rules.threshold, s.told, s.along), (75, true, false));
            assert_eq!(Settings::parse(&s.format()), s);
        }
    }

    #[test]
    fn 깨진_설정은_기본값이나_범위_안으로_고친다() {
        let plain = Settings { told: false, ..Settings::default() };
        assert_eq!(Settings::parse(""), plain);
        assert_eq!(Settings::parse("쓰레기\n=\nthreshold=abc\non=maybe\nmethod=?\n"), plain);
        let s = Settings::parse("threshold=300\nevery=0\r\nslow_every=99999\r\non = true\r\n");
        assert_eq!((s.rules.threshold, s.rules.every, s.rules.slow_every, s.on), (95, 1, 240, true));
        for (text, want) in [("5", 70), ("99999", 200), ("-3", 100), ("크게", 100), ("", 100)] {
            assert_eq!(Settings::parse(&format!("widget_size={text}")).widget_size, want, "{text}");
        }
        for bad in [
            "pet=dog",
            "pet=",
            "pet_color=",
            "pet_color=red",
            "pet_color=1000000",
            "pet_color=-1",
            "temp_age=",
            "temp_age=0",
        ] {
            assert_eq!(Settings::parse(bad), plain, "{bad}");
        }
        for bad in ["widget_at=", "widget_at=3", "widget_at=a,b", "widget_at=1,2,3", "widget_at=99999999999,0"] {
            assert_eq!(Settings::parse(bad), plain, "{bad}");
        }
        for bad in ["widget_screen=", "widget_screen=화면", "widget_screen=123456789"] {
            assert_eq!(Settings::parse(bad), plain, "{bad}");
        }
    }
}
