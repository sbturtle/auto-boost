//! 설정에는 사용자가 고른 값을, 화면에는 실제로 표시할 언어를 둔다.
//! 각 문구는 두 언어를 함께 선언한다. 서식과 인수는 컴파일할 때 양쪽 모두 검사한다.

use crate::sys;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Language {
    Auto,
    Korean,
    English,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Lang {
    Ko,
    En,
}

impl Language {
    pub const ALL: [Self; 3] = [Self::Auto, Self::Korean, Self::English];

    pub fn key(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Korean => "ko",
            Self::English => "en",
        }
    }

    pub fn parse(value: &str) -> Self {
        Self::ALL.into_iter().find(|v| v.key() == value).unwrap_or(Self::Auto)
    }

    pub fn resolve(self) -> Lang {
        match self {
            Self::Auto => Lang::from_windows(sys::ui_language()),
            Self::Korean => Lang::Ko,
            Self::English => Lang::En,
        }
    }

    /// 다른 언어로 잘못 바꿔도 자신의 언어를 알아볼 수 있게 한다.
    pub fn label(self, lang: Lang) -> &'static str {
        match self {
            Self::Auto => lang.automatic(),
            Self::Korean => "한국어",
            Self::English => "English",
        }
    }
}

impl Lang {
    fn from_windows(id: u16) -> Self {
        // LANGID의 하위 10비트가 기본 언어다. 지원하지 않는 언어는 영어로 표시한다.
        match id & 0x03ff {
            0x12 => Self::Ko,
            _ => Self::En,
        }
    }

    pub fn month_day(self, month: u16, day: u16) -> String {
        const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
        match self {
            Self::Ko => format!("{month}월 {day}일"),
            Self::En => match MONTHS.get(month.wrapping_sub(1) as usize) {
                Some(name) => format!("{name} {day}"),
                None => format!("{month}/{day}"),
            },
        }
    }
}

macro_rules! messages {
    ($($name:ident: $ko:literal => $en:literal),+ $(,)?) => {
        impl Lang {
            $(pub fn $name(self) -> &'static str {
                match self {
                    Self::Ko => $ko,
                    Self::En => $en,
                }
            })+
        }
    };
}

macro_rules! formats {
    ($($name:ident($($arg:ident: $ty:ty),+): $ko:literal => $en:literal),+ $(,)?) => {
        impl Lang {
            $(pub fn $name(self, $($arg: $ty),+) -> String {
                match self {
                    Self::Ko => format!($ko, $($arg = $arg),+),
                    Self::En => format!($en, $($arg = $arg),+),
                }
            })+
        }
    };
}

mod clean;
mod home;
pub mod names;
mod records;
mod servers;
mod settings;
mod uninstall;
mod widget;

messages! {
    app_name: "비오리" => "Biori",
    on: "켜짐" => "On",
    off: "꺼짐" => "Off",
    tab_home: "홈" => "Home",
    tab_servers: "서버" => "Servers",
    tab_clean: "정리" => "Cleanup",
    tab_records: "기록" => "History",
    settings: "설정" => "Settings",
    automatic: "자동" => "System",
    language: "언어" => "Language",
    turn_off: "끄기" => "Turn off",
    turn_on: "켜기" => "Turn on",
    boost_now: "지금 부스트" => "Boost now",
    boosting: "부스트하는 중…" => "Boosting…",
    open_app: "비오리 열기" => "Open Biori",
    show_widget: "작은 위젯 보이기" => "Show widget",
    widget_size: "위젯 크기" => "Widget size",
    customize_widget: "위젯 꾸미기" => "Customize widget",
    quit: "프로그램 끝내기" => "Quit Biori",
    temp_notice: "이제 부스트할 때 임시 파일도 정리해요" => "Boost now clears temporary files too",
    temp_notice_body: "열려 있거나 1시간 안에 쓴 파일은 건드리지 않아요. 디스크 정리에서 끌 수 있어요" => "Files in use or used in the last hour are kept. You can turn this off in Cleanup.",
    just_now: "방금" => "Just now",
}

formats! {
    tray_tip(state: &str, used: f64, limit: u32): "비오리 {state}\n메모리 {used:.0}% · {limit}% 넘으면 부스트" => "Biori {state}\nMemory {used:.0}% · Boost above {limit}%",
    freed(size: &str): "{size} 비웠어요" => "Freed {size}",
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_language_and_override() {
        assert_eq!(Lang::from_windows(0x0412), Lang::Ko);
        assert_eq!(Lang::from_windows(0x0812), Lang::Ko);
        for id in [0, 0x0409, 0x0809, 0x0411, 0x040c] {
            assert_eq!(Lang::from_windows(id), Lang::En);
        }
        assert_eq!(Language::English.resolve(), Lang::En);
        assert_eq!(Language::Korean.resolve(), Lang::Ko);
        assert_eq!(Language::Auto.resolve(), Lang::from_windows(sys::ui_language()));
    }

    #[test]
    fn date_labels_and_tray() {
        assert_eq!(Lang::Ko.month_day(12, 30), "12월 30일");
        assert_eq!(Lang::En.month_day(1, 6), "Jan 6");
        assert_eq!(Lang::En.tray_tip(Lang::En.on(), 75.7, 80), "Biori On\nMemory 76% · Boost above 80%");
    }
}
