//! 우리 릴리스에 올라온 파일을 받는다. 사용자나 PC 에 대한 정보는 보내지 않는다.

use crate::hooks;
use std::ffi::c_void;
use std::ptr;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Networking::WinHttp::*;

const RELEASES: &str = "/sbturtle/auto-boost/releases";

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
pub fn get(path: &str, limit: usize) -> Option<Vec<u8>> {
    let agent = HSTRING::from(format!("AutoBoost/{}", env!("CARGO_PKG_VERSION")));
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
