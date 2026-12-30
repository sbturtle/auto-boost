//! 앱 기록은 예전부터 비오리가 붙인 이름을 그대로 키로 쓴다. 언어를 바꿔도
//! 같은 앱이 순위에 두 번 나오지 않도록 저장하는 이름은 유지하고 화면에서만 바꾼다.

use super::Lang;

macro_rules! labels {
    ($method:ident, $($key:ident: $ko:literal => $en:literal),+ $(,)?) => {
        $(pub const $key: &str = $ko;)+

        impl Lang {
            pub fn $method(self, name: &str) -> &str {
                match (self, name) {
                    $((Self::En, $key) => $en,)+
                    _ => name,
                }
            }
        }
    };
}

labels! { app_label,
    TOOLS: "개발 도구" => "Developer tools",
    EXPLORER: "파일 탐색기" => "File Explorer",
    TERMINAL: "터미널" => "Terminal",
    SECURITY: "Windows 보안" => "Windows Security",
    EDITOR: "코드 편집기" => "Code editor",
    JETBRAINS: "JetBrains 편집기" => "JetBrains IDE",
    PRODUCT: "자동 부스트" => "Biori",
}

labels! { server_label,
    IDEA_BUILD: "IntelliJ 빌드" => "IntelliJ build",
    JAVA_SERVER: "Java 언어 서버" => "Java language server",
    FILE_SERVER: "파일 서버" => "File server",
    DOCKER: "Docker 컨테이너" => "Docker container",
    WSL: "WSL 안의 서버" => "WSL server",
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translates_only_built_in_labels() {
        assert_eq!(Lang::En.app_label(EXPLORER), "File Explorer");
        assert_eq!(Lang::Ko.app_label(EXPLORER), "파일 탐색기");
        assert_eq!(Lang::En.app_label("나의 앱"), "나의 앱");
        assert_eq!(Lang::En.server_label(FILE_SERVER), "File server");
    }
}
