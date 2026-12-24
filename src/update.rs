//! 새 버전을 찾아 받아 두고, 실행 파일을 바꿔 다시 켠다.
//!
//! GitHub 릴리스의 `update.txt` 에 적힌 버전이 지금보다 높으면 실행 파일을 지금 파일 옆에 받아 둔다(`find`).
//! 만든 사람의 서명이 없는 안내는 믿지 않는다(`signature.rs`).
//! 바꿀 때가 되면 새 파일로 켜 보고, 제대로 뜨지 않으면 원래대로 되돌린다(`switch`).
//! 사용자나 PC 에 대한 정보는 보내지 않는다. 요청에 담기는 것은 프로그램 이름과 버전뿐이다.

use crate::hooks;
use crate::signature::{bytes, genuine, sha256};
use std::ffi::c_void;
use std::os::windows::io::AsRawHandle;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;
use std::{fmt, fs, io, ptr, thread};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Networking::WinHttp::*;
use windows::Win32::System::Threading::WaitForInputIdle;

const RELEASES: &str = "/sbturtle/auto-boost/releases";

/// 업데이트하면서 켠 프로그램에 붙는 표시. 이전 프로그램이 아직 떠 있어도 그대로 켜진다.
pub const JUST_UPDATED: &str = "--updated";
/// 이전 프로그램이 오래 잠잠해서 스스로 꺼져 있었으면 그 시각을 넘겨준다
pub const STOPPED_AT: &str = "--stopped=";

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Version([u32; 3]);

impl Version {
    pub fn current() -> Self {
        Self::parse(env!("CARGO_PKG_VERSION")).unwrap_or(Version([0; 3]))
    }

    fn parse(s: &str) -> Option<Self> {
        let n: Vec<u32> = s.split('.').map(|p| p.parse().ok()).collect::<Option<_>>()?;
        Some(Version(n.try_into().ok()?))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let [a, b, c] = self.0;
        write!(f, "{a}.{b}.{c}")
    }
}

pub enum Found {
    Latest,
    /// 받아 두었으니 바꾸기만 하면 된다
    Ready(Version),
}

/// 새 버전이 있으면 받아 둔다. 확인하지 못했으면 None. 오래 걸릴 수 있어 별도 스레드에서 부른다.
/// `skip` 은 이미 바꿔 봤지만 제대로 뜨지 않은 버전이다.
pub fn find(skip: Option<Version>) -> Option<Found> {
    let (version, sum) = notice(&String::from_utf8(get("/latest/download/update.txt", 4 << 10)?).ok()?)?;
    if version <= Version::current() || Some(version) == skip {
        return Some(Found::Latest);
    }
    let [new, _, exe] = files()?;
    let is_new = |p| fs::read(p).ok().and_then(|b| sha256(&b)) == Some(sum);
    if is_new(&exe) {
        return Some(Found::Latest); // 번호가 잘못 붙은 릴리스를 받아 끝없이 바꾸는 일을 막는다
    }
    if !is_new(&new) {
        // 저장할 수 없는 폴더라면 받지도 않는다
        fs::write(&new, "").ok()?;
        // 받다가 끊겼거나 내용이 바뀐 파일은 쓰지 않는다
        let exe = get(&format!("/download/v{version}/AutoBoost.exe"), 32 << 20).filter(|b| sha256(b) == Some(sum));
        if !exe.is_some_and(|b| patiently(|| fs::write(&new, &b))) {
            forget();
            return None;
        }
    }
    Some(Found::Ready(version))
}

/// 받아 둔 파일로 바꿔서 켠다. 새 프로그램이 제대로 떴으면 true 이고, 이때 지금 프로그램은 끝내면 된다.
/// 백신이 막거나 켜자마자 꺼지면 원래 파일로 되돌린다.
pub fn switch(stopped_at: Option<String>) -> bool {
    let Some([new, old, exe]) = files() else { return false };
    // 새 파일을 옮길 수 있는지 제자리 이름 바꾸기로 먼저 본다. 지금 파일이 없는 순간을 되도록 짧게 하기 위해서다.
    // 실행 중인 파일은 지울 수는 없어도 이름은 바꿀 수 있다.
    if !patiently(|| fs::rename(&new, &new)) || !patiently(|| fs::rename(&exe, &old)) {
        return false;
    }
    let mut args = vec!["--tray".to_string(), JUST_UPDATED.to_string()];
    args.extend(stopped_at.map(|t| format!("{STOPPED_AT}{t}")));
    if patiently(|| fs::rename(&new, &exe)) && starts(Command::new(&exe).args(args)) {
        return true;
    }
    patiently(|| fs::rename(&old, &exe));
    false
}

/// 바꾸고 남은 이전 실행 파일을 지운다. 이전 프로그램이 끝날 때까지 몇 초 기다려야 한다.
pub fn clean() {
    let Some([_, old, _]) = files() else { return };
    for _ in 0..30 {
        thread::sleep(Duration::from_secs(1));
        if fs::remove_file(&old).is_ok() {
            break;
        }
    }
}

/// 받아 둔 새 버전을 버린다
pub fn forget() {
    if let Some([new, ..]) = files() {
        let _ = fs::remove_file(new);
    }
}

/// 새 실행 파일, 이전 실행 파일, 지금 실행 파일의 자리
fn files() -> Option<[PathBuf; 3]> {
    Some(files_of(std::env::current_exe().ok()?))
}

pub fn files_of(exe: PathBuf) -> [PathBuf; 3] {
    let beside = |end: &str| {
        let mut p = exe.clone().into_os_string();
        p.push(end);
        PathBuf::from(p)
    };
    [beside(".new"), beside(".old"), exe]
}

/// 켜서 메시지를 기다리는 데까지 가고, 그 뒤로도 잠시 살아 있는지 본다
fn starts(c: &mut Command) -> bool {
    let Ok(mut new) = c.spawn() else { return false };
    let ready = unsafe { WaitForInputIdle(HANDLE(new.as_raw_handle()), 10_000) } == 0;
    thread::sleep(Duration::from_secs(2));
    if ready && matches!(new.try_wait(), Ok(None)) {
        return true;
    }
    let _ = new.kill();
    let _ = new.wait();
    false
}

/// 백신이 새 파일을 살펴보는 동안에는 쓰거나 이름을 바꾸지 못할 수 있어서, 잠깐씩 쉬며 다시 해 본다
pub fn patiently(mut f: impl FnMut() -> io::Result<()>) -> bool {
    (0..20).any(|n| {
        thread::sleep(Duration::from_millis(if n == 0 { 0 } else { 100 }));
        f().is_ok()
    })
}

/// `update.txt` 의 버전과 실행 파일 SHA-256. 서명이 맞지 않으면 None.
fn notice(text: &str) -> Option<(Version, [u8; 32])> {
    let value = |name| Some(text.lines().filter_map(|l| l.split_once('=')).find(|(k, _)| k.trim() == name)?.1.trim());
    let (version, sum) = (Version::parse(value("version")?)?, bytes(value("sha256")?)?);
    genuine(&version.to_string(), &sum, &bytes(value("signature")?)?).then_some((version, sum))
}

// ---------------------------------------------------------------- 내려받기

/// 놓으면 닫히는 WinHTTP 핸들
struct Net(*mut c_void);

impl Net {
    fn new(h: *mut c_void) -> Option<Self> {
        (!h.is_null()).then_some(Net(h))
    }
}

impl Drop for Net {
    fn drop(&mut self) {
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

/// 릴리스 주소 아래의 파일을 받는다. `limit` 바이트를 넘으면 그만둔다.
fn get(path: &str, limit: usize) -> Option<Vec<u8>> {
    let agent = HSTRING::from(format!("AutoBoost/{}", Version::current()));
    let path = HSTRING::from(format!("{RELEASES}{path}"));
    let (host, port, flags) = match hooks::server() {
        Some(port) => (w!("127.0.0.1"), port, WINHTTP_OPEN_REQUEST_FLAGS(0)),
        None => (w!("github.com"), 443, WINHTTP_FLAG_SECURE),
    };
    unsafe {
        let session = Net::new(WinHttpOpen(&agent, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, None, None, 0))?;
        let server = Net::new(WinHttpConnect(session.0, host, port, 0))?;
        let r = Net::new(WinHttpOpenRequest(server.0, w!("GET"), &path, None, None, ptr::null(), flags))?;
        WinHttpSendRequest(r.0, None, None, 0, 0, 0).ok()?;
        WinHttpReceiveResponse(r.0, ptr::null_mut()).ok()?;
        let (mut status, mut size) = (0u32, 4u32);
        let what = WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER;
        let into = Some(&mut status as *mut _ as _);
        WinHttpQueryHeaders(r.0, what, PCWSTR::null(), into, &mut size, ptr::null_mut()).ok()?;
        if status != 200 {
            return None;
        }
        let (mut all, mut part, mut n) = (vec![], [0u8; 16 << 10], 0u32);
        loop {
            WinHttpReadData(r.0, part.as_mut_ptr() as _, part.len() as u32, &mut n).ok()?;
            if n == 0 {
                return Some(all);
            }
            all.extend(&part[..n as usize]);
            if all.len() > limit {
                return None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 버전은_숫자로_비교한다() {
        let v = |s| Version::parse(s).unwrap();
        assert!(v("1.10.0") > v("1.9.9") && v("2.0.0") > v("1.99.99") && v("1.0.1") > v("1.0.0"));
        assert_eq!(v("1.2.3").to_string(), "1.2.3");
        for bad in ["", "1", "1.2", "1.2.3.4", "1.2.x", "v1.2.3", "1.2.-3", "../1.2.3"] {
            assert_eq!(Version::parse(bad), None, "{bad}");
        }
        assert_eq!(Version::current().to_string(), env!("CARGO_PKG_VERSION"));
    }

    #[test]
    fn 서명이_맞는_안내만_읽는다() {
        let sum = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        let [sign, spare] = crate::signature::tests::SIGNED;
        let good = format!("version=0.0.0\r\nsha256={sum}\r\nsignature={sign}\r\n");
        let read = Some((Version([0; 3]), sha256(b"abc").unwrap()));
        assert_eq!(notice(&good), read);
        assert_eq!(notice(&good.replace(sign, spare)), read);
        assert_eq!(notice(&good.replace(sum, &sum.to_uppercase())), read);
        for bad in [
            "".to_string(),
            "<html>Not Found</html>".into(),
            format!("version=0.0.0\nsha256={sum}"),
            format!("version=0.0.0\nsha256={sum}\nsignature="),
            good.replace("version=0.0.0", ""),
            good.replace("0.0.0", "9.9.9"),
            good.replace("0.0.0", "latest"),
            good.replace(sum, ""),
            good.replace(sum, &sum[2..]),
            good.replace(sum, &format!("{sum}00")),
            good.replace(sum, &format!("가{}", &sum[3..])),
            good.replace(sum, &sum.replace("ba", "bb")),
            good.replace(sign, &sign[2..]),
            good.replace(sign, &sign.replace("27", "28")),
        ] {
            assert_eq!(notice(&bad), None, "{bad}");
        }
    }
}
