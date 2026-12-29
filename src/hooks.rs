//! 자동 시험용 장치. `--features test-hooks` 로 빌드했을 때만 동작하고, 배포용에서는 아무 일도 하지 않는다.
//! `AUTOBOOST_TEST` 가 가리키는 폴더의 `memory` 파일을 메모리 사용률로 쓰고, 한 일을 `log` 에 적는다.

#[cfg(feature = "test-hooks")]
mod on {
    use crate::gfx::Buffer;
    use crate::servers::{By, Seen, Server};
    use std::{fs, io::Write, path::PathBuf, time::Duration};
    use windows::Win32::Foundation::RECT;
    use windows::Win32::Graphics::Gdi::{GdiFlush, GetObjectW, DIBSECTION};

    fn dir() -> Option<PathBuf> {
        std::env::var_os("AUTOBOOST_TEST").map(PathBuf::from)
    }
    pub fn memory() -> Option<f64> {
        fs::read_to_string(dir()?.join("memory")).ok()?.trim().parse().ok()
    }
    pub fn cpu() -> Option<f64> {
        fs::read_to_string(dir()?.join("cpu")).ok()?.trim().parse().ok()
    }
    /// `today` 파일에 적힌 날(년 월 일)로 여긴다
    pub fn today() -> Option<crate::sys::Date> {
        let text = fs::read_to_string(dir()?.join("today")).ok()?;
        let n: Vec<u16> = text.split_whitespace().map(|n| n.parse().ok()).collect::<Option<_>>()?;
        let [y, m, d] = n[..] else { return None };
        Some(crate::sys::Date(y, m, d))
    }
    /// 파일을 고르는 창 대신 `pick` 파일에 적힌 그림을 고른 것으로 본다
    pub fn picked() -> Option<String> {
        fs::read_to_string(dir()?.join("pick")).ok().map(|s| s.trim().to_string())
    }
    /// 느린 공유 폴더에 있는 그림처럼, `heavy` 파일이 있는 동안 그림을 읽지 못하고 기다린다
    pub fn heavy() {
        while dir().is_some_and(|d| d.join("heavy").exists()) {
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    /// 정리할 것이 아주 많을 때처럼, `clog` 파일이 있는 동안 정리를 시작하지 못하고 기다린다
    pub fn clog() {
        while dir().is_some_and(|d| d.join("clog").exists()) {
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    /// 막 로그인해서 작업 표시줄이 준비되지 않은 것처럼, `trayless` 파일이 있는 동안 트레이에 아이콘을 두지 못한다
    pub fn trayless() -> bool {
        dir().is_some_and(|d| d.join("trayless").exists())
    }
    /// 색을 고르는 창 대신 `tint` 파일에 적힌 색을 고른 것으로 본다
    pub fn tint() -> Option<u32> {
        u32::from_str_radix(fs::read_to_string(dir()?.join("tint")).ok()?.trim(), 16).ok()
    }
    /// 사용자가 쓰고 있는 앱 대신 `app` 파일에 적힌 앱을 쓰는 것으로 본다. 파일이 없으면 아무 앱도 쓰지 않는 것이다.
    pub fn front_app() -> Option<Option<String>> {
        Some(fs::read_to_string(dir()?.join("app")).ok().map(|s| s.trim().to_string()))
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
    /// Windows 설정에서 애니메이션을 끈 것처럼 움직인다
    pub fn still() -> bool {
        dir().is_some_and(|d| d.join("still").exists())
    }
    /// 화면이 잠겨서 위젯을 내보내지 못한 것으로 친다
    pub fn locked() -> bool {
        dir().is_some_and(|d| d.join("locked").exists())
    }
    /// 시험하는 동안 사용자가 누른 Shift 에 흔들리지 않게 `shift` 파일이 있는지만 본다
    pub fn shift() -> Option<bool> {
        Some(dir()?.join("shift").exists())
    }
    /// GitHub 대신 `server` 파일에 적힌 포트로 이 PC 에 새 버전을 물어본다
    pub fn server() -> Option<u16> {
        fs::read_to_string(dir()?.join("server")).ok()?.trim().parse().ok()
    }
    /// 진짜 열쇠 없이도 서명해 볼 수 있게, `key` 파일에 적힌 공개 열쇠로 한 서명도 받아들인다
    pub fn key() -> Option<String> {
        fs::read_to_string(dir()?.join("key")).ok().map(|s| s.trim().to_string())
    }
    /// 시험이 사용자의 서버를 보거나 끄지 않게, `ports` 파일에 적힌 번호(pid)의 프로그램만 본다
    pub fn may_see(pid: u32) -> bool {
        let Some(d) = dir() else { return true };
        let text = fs::read_to_string(d.join("ports")).unwrap_or_default();
        text.split_whitespace().any(|n| n.parse() == Ok(pid))
    }
    /// 소개 그림을 찍을 때 쓰는 지어낸 서버들. 한 줄에 `포트|이름|종류|켠 앱|켜진 지 몇 분|메모리(MB)` 를 적는다.
    pub fn servers() -> Option<Seen> {
        let text = fs::read_to_string(dir()?.join("servers")).ok()?;
        let mut servers = vec![];
        for (i, line) in text.lines().enumerate() {
            let [ports, name, kind, by, minutes, memory] = line.split('|').collect::<Vec<_>>()[..] else { continue };
            let ports: Vec<u16> = ports.split(',').filter_map(|n| n.parse().ok()).collect();
            let Some(first) = ports.first() else { continue };
            servers.push(Server {
                pid: i as u32,
                born: 0,
                link: (!kind.is_empty()).then(|| format!("http://localhost:{first}")),
                ports,
                name: name.into(),
                kind: (!kind.is_empty()).then(|| &*kind.to_string().leak()),
                by: match by {
                    "" => By::Shell,
                    "service" => By::Service,
                    "docker" => By::Docker,
                    app => By::App(app.into()),
                },
                age: minutes.parse::<u64>().unwrap_or(0) * 60,
                memory: memory.parse::<u64>().ok().map(|mb| mb << 20),
            });
        }
        servers.sort_by_key(|s| std::cmp::Reverse(s.memory));
        Some(Seen { servers, hidden: 4 })
    }
    /// 사용자가 켜 둔 앱이 시험이나 소개 그림에 나오지 않게, `eaters` 파일에 적힌 앱만 있는 것으로 본다. 한 줄에 `이름|메모리(MB)` 를 적는다.
    pub fn eaters() -> Option<Vec<(String, u64)>> {
        let text = fs::read_to_string(dir()?.join("eaters")).unwrap_or_default();
        let lines = text.lines().filter_map(|l| l.split_once('|'));
        Some(lines.filter_map(|(name, mb)| Some((name.to_string(), mb.parse::<u64>().ok()? << 20))).collect())
    }
    /// 진짜 휴지통 대신 `bin` 파일에 적힌 용량을 쓴다
    pub fn bin() -> Option<u64> {
        let text = fs::read_to_string(dir()?.join("bin")).unwrap_or_default();
        Some(text.trim().parse().unwrap_or(0))
    }
    pub fn empty_bin() -> Option<bool> {
        Some(fs::remove_file(dir()?.join("bin")).is_ok())
    }
    /// 페이징 파일의 크기와, 맡아 둔 메모리의 비율(%)
    pub fn paging() -> Option<(u64, f64)> {
        let text = fs::read_to_string(dir()?.join("paging")).ok()?;
        let (size, promised) = text.trim().split_once(' ')?;
        Some((size.parse().ok()?, promised.parse().ok()?))
    }
    pub fn free_space() -> Option<u64> {
        fs::read_to_string(dir()?.join("free")).ok()?.trim().parse().ok()
    }
    /// 시험을 동시에 여러 개 돌릴 수 있게 한다
    pub fn many() -> bool {
        dir().is_some()
    }
    /// 시험이 사용자가 쓰는 프로그램이나 설정, 기록을 건드리지 않게, 시험 폴더 안의 것만 우리 것으로 본다
    pub fn mine(path: &std::path::Path) -> bool {
        let low = |p: &std::path::Path| p.to_string_lossy().to_lowercase().replace('/', "\\");
        dir().is_some_and(|d| low(path).starts_with(&(low(&d) + "\\")))
    }
    /// 시험 창이 사용자의 화면에 나오지 않게, 화면 밖의 한 곳(왼쪽 위 오른쪽 아래)을 모니터로 여긴다
    pub fn screen() -> Option<RECT> {
        let text = fs::read_to_string(dir()?.join("screen")).ok()?;
        let n: Vec<i32> = text.split_whitespace().map(|n| n.parse().ok()).collect::<Option<_>>()?;
        let [left, top, right, bottom] = n[..] else { return None };
        Some(RECT { left, top, right, bottom })
    }
    /// 어느 모니터에 있는 것으로 할지
    pub fn monitor() -> Option<u32> {
        fs::read_to_string(dir()?.join("monitor")).ok()?.trim().parse().ok()
    }
    /// 위젯은 투명한 창이라 밖에서 화면을 읽을 수 없다. `pictures` 파일이 있으면 그린 그림을 그대로 적어 둔다(너비, 높이, 픽셀).
    pub fn picture(name: &str, of: Option<&Buffer>) {
        let (Some(d), Some(of)) = (dir().filter(|d| d.join("pictures").exists()), of) else { return };
        let mut s = DIBSECTION::default();
        unsafe {
            let _ = GdiFlush();
            GetObjectW(of.bmp.into(), size_of::<DIBSECTION>() as i32, Some(&mut s as *mut _ as _));
        }
        let b = &s.dsBm;
        let pixels =
            unsafe { std::slice::from_raw_parts(b.bmBits as *const u8, (b.bmWidthBytes * b.bmHeight) as usize) };
        let head = [b.bmWidth.to_le_bytes(), b.bmHeight.to_le_bytes()].concat();
        let new = d.join(format!("{name}.new"));
        let _ = fs::write(&new, [&head, pixels].concat());
        let _ = fs::rename(new, d.join(format!("{name}.bgra")));
    }
    /// 누를 수 있는 것들의 자리를 적어 둔다. 배치가 바뀌어도 시험이 이름으로 찾아 누를 수 있다.
    pub fn areas(list: impl FnOnce() -> Vec<(String, crate::gfx::Rect)>) {
        let Some(d) = dir() else { return };
        let lines: Vec<String> = list().iter().map(|(n, r)| format!("{n} {} {} {} {}", r.x, r.y, r.w, r.h)).collect();
        let _ = fs::write(d.join("areas"), lines.join("\n"));
    }
    /// 시험할 때는 사용자의 트레이에 아이콘을 더하지 않고, 무엇을 보일지만 적어 둔다
    pub fn tray(what: &str, icon: usize) {
        let _ = dir().map(|d| (fs::write(d.join("tray-icon"), icon.to_string()), fs::write(d.join("tray"), what)));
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
    use crate::gfx::Buffer;
    use windows::Win32::Foundation::RECT;

    pub fn memory() -> Option<f64> {
        None
    }
    pub fn cpu() -> Option<f64> {
        None
    }
    pub fn today() -> Option<crate::sys::Date> {
        None
    }
    pub fn picked() -> Option<String> {
        None
    }
    pub fn heavy() {}
    pub fn clog() {}
    pub fn trayless() -> bool {
        false
    }
    pub fn tint() -> Option<u32> {
        None
    }
    pub fn front_app() -> Option<Option<String>> {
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
    pub fn still() -> bool {
        false
    }
    pub fn locked() -> bool {
        false
    }
    pub fn shift() -> Option<bool> {
        None
    }
    pub fn server() -> Option<u16> {
        None
    }
    pub fn key() -> Option<String> {
        None
    }
    pub fn bin() -> Option<u64> {
        None
    }
    pub fn empty_bin() -> Option<bool> {
        None
    }
    pub fn paging() -> Option<(u64, f64)> {
        None
    }
    pub fn free_space() -> Option<u64> {
        None
    }
    pub fn may_see(_: u32) -> bool {
        true
    }
    pub fn servers() -> Option<crate::servers::Seen> {
        None
    }
    pub fn eaters() -> Option<Vec<(String, u64)>> {
        None
    }
    pub fn many() -> bool {
        false
    }
    pub fn mine(_: &std::path::Path) -> bool {
        true
    }
    pub fn screen() -> Option<RECT> {
        None
    }
    pub fn monitor() -> Option<u32> {
        None
    }
    pub fn picture(_: &str, _: Option<&Buffer>) {}
    pub fn areas(_: impl FnOnce() -> Vec<(String, crate::gfx::Rect)>) {}
    pub fn tray(_: &str, _: usize) {}
    pub fn log(_: &str) {}
}

pub use on::*;
