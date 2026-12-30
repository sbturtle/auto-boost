use super::Lang;
use crate::update::Version;

messages! {
    check_every: "마다 확인" => "Check every",
    quiet_for: "동안 안 넘으면" => "within limit → every",
    interval: "마다" => "",
    stop_later: "더 안 넘으면 끄기" => "more within limit → turn off",
    stop_after: "동안 안 넘으면 끄기" => "within limit → turn off",
    minute_unit: "분" => "min",
    boost_method: "부스트 방법" => "Boost method",
    quiet_about: "창 없이 바로 정리해요" => "Runs in the background",
    manager_about: "버튼을 대신 눌러요" => "Clicks Boost for you",
    quiet: "조용히" => "Quiet",
    start_windows: "Windows 켤 때 같이 시작" => "Start with Windows",
    auto_update: "자동 업데이트" => "Auto-update",
    gauge: "트레이 아이콘에 물 높이" => "Show memory level in tray",
    warn: "부스트로 안 풀리면 알려 주기" => "Alert me if memory stays high",
    warn_about: "무엇이 메모리를 쓰는지 알림으로 보여 줘요" => "See which apps use the most memory.",
    customize: "꾸미기" => "Style",
    widget_remains: "창을 닫으면 작은 위젯만 남아요" => "The widget stays visible when you close this window.",
    tray_remains: "창을 닫아도 트레이에서 계속 돌아요" => "Biori keeps running in the system tray when closed.",
}

formats! {
    timer_value(n: u32): "{n}분" => "{n}m",
    latest(now: Version): "{now} · 최신이에요" => "{now} · Up to date",
    check_failed(now: Version): "{now} · 확인하지 못했어요" => "{now} · Check failed",
    reverted(now: Version): "{now} · 업데이트하지 못했어요" => "{now} · Update failed",
    update_ready(new: Version): "창을 닫으면 새 버전({new})으로 바뀌어요" => "Close this window to update to {new}.",
}
