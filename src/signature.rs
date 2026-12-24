//! 새 버전 안내가 진짜 만든 사람에게서 왔는지 본다.
//!
//! 서명할 수 있는 비밀 열쇠는 GitHub 에 두지 않는다. 그래서 GitHub 계정을 빼앗겨도 가짜 업데이트는 받아들여지지 않는다.
//! 여기에는 서명을 확인만 할 수 있는 공개 열쇠가 둘 있다. 평소에는 첫 번째로 서명하고, 첫 번째를 잃어버리거나 빼앗기면
//! 두 번째로 서명해 새 열쇠가 든 버전을 내보낸다. 서명은 `tools/sign-update.ps1` 로 한다.

use crate::hooks;
use windows::Win32::Security::Cryptography::*;

/// ECDSA P-256 공개 열쇠(X, Y)
const KEYS: [&str; 2] = [
    "5f073d32d6581893f2e47bd5bbe2719cb75147a6045a6628bef58a4218f7f057df8ad8e323259d5905c0b19798cb7f8a8bf755435ca5ed4dbf34bb2983a52caf",
    "f8ac2f84f026da15998ab522fb01c454a5594518941e58b5101ca08d9d63ce8ae6aac6bc738e9b215d511338d38694a4599db3436e2e9c288e5a481a8fa5005f",
];

/// 이 버전과 실행 파일을 우리가 내보냈는지
pub fn genuine(version: &str, exe: &[u8; 32], signature: &[u8; 64]) -> bool {
    let Some(hash) = sha256(message(version, exe).as_bytes()) else { return false };
    let by = |key: &str| bytes(key).is_some_and(|key| signed(&key, &hash, signature));
    KEYS.into_iter().any(by) || hooks::key().is_some_and(|key| by(&key))
}

/// 서명하는 글. 버전과 파일을 함께 묶어, 예전 파일에 새 번호를 붙이는 일도 막는다.
fn message(version: &str, exe: &[u8; 32]) -> String {
    let exe: String = exe.iter().map(|b| format!("{b:02x}")).collect();
    format!("AutoBoost update\nversion={version}\nsha256={exe}\n")
}

fn signed(key: &[u8; 64], hash: &[u8; 32], signature: &[u8; 64]) -> bool {
    // BCRYPT_ECCKEY_BLOB: 종류, 좌표 하나의 길이, X, Y
    let blob = [&BCRYPT_ECDSA_PUBLIC_P256_MAGIC.to_le_bytes()[..], &32u32.to_le_bytes(), key].concat();
    let mut key = BCRYPT_KEY_HANDLE::default();
    unsafe {
        if BCryptImportKeyPair(BCRYPT_ECDSA_P256_ALG_HANDLE, None, BCRYPT_ECCPUBLIC_BLOB, &mut key, &blob, 0).is_err() {
            return false;
        }
        let good = BCryptVerifySignature(key, None, hash, signature, BCRYPT_FLAGS(0)).is_ok();
        let _ = BCryptDestroyKey(key);
        good
    }
}

pub fn sha256(data: &[u8]) -> Option<[u8; 32]> {
    let mut out = [0; 32];
    unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut out) }.is_ok().then_some(out)
}

/// 16진수로 적힌 것을 읽는다. 길이가 다르면 None.
pub fn bytes<const N: usize>(hex: &str) -> Option<[u8; N]> {
    let read = |i| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok();
    (0..hex.len()).step_by(2).map(read).collect::<Option<Vec<_>>>()?.try_into().ok()
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// "abc" 라는 파일을 0.0.0 으로 내보낸다고 두 열쇠로 서명해 둔 것. 0.0.0 은 어떤 버전보다도 낮아 쓸모가 없다.
    pub const SIGNED: [&str; 2] = [
        "27059e44f7cb53fdb63b6f543bb41ecd85a92c2255716315d84ee56bd7aee22ab5fd1da91f632463e63bb46aa0a03a7e99ba6c6aadacc14c4c7a4cdbaa7e819c",
        "19a062d1dee3ce89c503e85563b94bf752450520bf876f0e5f4c262ecbfa0ccd2975b336bced2918fae6d57f97a001801a557a29c2a2be14ed406068425540e5",
    ];

    #[test]
    fn 두_열쇠로_한_서명을_모두_알아본다() {
        let abc = sha256(b"abc").unwrap();
        for (n, s) in SIGNED.iter().enumerate() {
            assert!(genuine("0.0.0", &abc, &bytes(s).unwrap()), "{n}");
        }
    }

    #[test]
    fn 한_글자라도_다르면_받아들이지_않는다() {
        let (abc, good) = (sha256(b"abc").unwrap(), bytes::<64>(SIGNED[0]).unwrap());
        assert!(!genuine("0.0.1", &abc, &good), "버전만 바꿈");
        assert!(!genuine("0.0.0", &sha256(b"abd").unwrap(), &good), "파일만 바꿈");
        assert!(!genuine("0.0.0", &abc, &[0; 64]), "빈 서명");
        for i in 0..64 {
            let mut bad = good;
            bad[i] ^= 1;
            assert!(!genuine("0.0.0", &abc, &bad), "서명의 {i}번째 바이트");
        }
    }

    #[test]
    fn 길이가_맞는_16진수만_읽는다() {
        assert_eq!(bytes("00fF10"), Some([0, 255, 16]));
        for bad in ["", "00", "00ff1", "00ff1000", "00ffgg", "가ff", "0 ff10"] {
            assert_eq!(bytes::<3>(bad), None, "{bad}");
        }
    }
}
