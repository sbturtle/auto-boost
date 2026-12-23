//! 자동 시험용 장치. `--features test-hooks` 로 빌드했을 때만 동작하고, 배포용에서는 아무 일도 하지 않는다.
//! `AUTOBOOST_TEST` 가 가리키는 폴더의 `memory` 파일을 메모리 사용률로 쓰고, 한 일을 `log` 에 적는다.

#[cfg(feature = "test-hooks")]
mod on {
    use std::{fs, io::Write, path::PathBuf, time::Duration};

    fn dir() -> Option<PathBuf> {
        std::env::var_os("AUTOBOOST_TEST").map(PathBuf::from)
    }
    pub fn memory() -> Option<f64> {
        fs::read_to_string(dir()?.join("memory")).ok()?.trim().parse().ok()
    }
    pub fn dark() -> Option<bool> {
        Some(dir()?.join("dark").exists())
    }
    pub fn dpi() -> Option<u32> {
        fs::read_to_string(dir()?.join("dpi")).ok()?.trim().parse().ok()
    }
    /// 진짜로 정리하는 대신 기다리기만 한다. `slow` 파일이 있으면 2초 걸리고, `fail` 파일이 있으면 그 글로 실패한다.
    pub fn boost() -> Option<(Duration, Option<&'static str>)> {
        memory()?;
        let d = dir()?;
        let fail = fs::read_to_string(d.join("fail")).ok().map(|s| &*s.leak());
        Some((Duration::from_millis(if d.join("slow").exists() { 2_000 } else { 300 }), fail))
    }
    /// 시험 창은 앞으로 나오지 않으므로 `front` 파일이 있으면 쓰는 중으로 본다
    pub fn front() -> Option<bool> {
        Some(dir()?.join("front").exists())
    }
    /// 시험하는 동안 사용자가 누른 Shift 에 흔들리지 않게 `shift` 파일이 있는지만 본다
    pub fn shift() -> Option<bool> {
        Some(dir()?.join("shift").exists())
    }
    /// GitHub 대신 `server` 파일에 적힌 포트로 이 PC 에 새 버전을 물어본다
    pub fn server() -> Option<u16> {
        fs::read_to_string(dir()?.join("server")).ok()?.trim().parse().ok()
    }
    /// 시험을 동시에 여러 개 돌릴 수 있게 한다
    pub fn many() -> bool {
        dir().is_some()
    }
    /// 누를 수 있는 것들의 자리를 적어 둔다. 배치가 바뀌어도 시험이 이름으로 찾아 누를 수 있다.
    pub fn areas(list: impl FnOnce() -> Vec<(String, crate::gfx::Rect)>) {
        let Some(d) = dir() else { return };
        let lines: Vec<String> = list().iter().map(|(n, r)| format!("{n} {} {} {} {}", r.x, r.y, r.w, r.h)).collect();
        let _ = fs::write(d.join("areas"), lines.join("\n"));
    }
    pub fn log(what: &str) {
        let Some(d) = dir() else { return };
        if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(d.join("log")) {
            let _ = f.write_all(format!("{} {what}\n", crate::sys::awake_ms()).as_bytes());
        }
    }
}

#[cfg(not(feature = "test-hooks"))]
mod on {
    pub fn memory() -> Option<f64> {
        None
    }
    pub fn dark() -> Option<bool> {
        None
    }
    pub fn dpi() -> Option<u32> {
        None
    }
    pub fn boost() -> Option<(std::time::Duration, Option<&'static str>)> {
        None
    }
    pub fn front() -> Option<bool> {
        None
    }
    pub fn shift() -> Option<bool> {
        None
    }
    pub fn server() -> Option<u16> {
        None
    }
    pub fn many() -> bool {
        false
    }
    pub fn areas(_: impl FnOnce() -> Vec<(String, crate::gfx::Rect)>) {}
    pub fn log(_: &str) {}
}

pub use on::*;
