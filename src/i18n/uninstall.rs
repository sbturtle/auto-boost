use super::Lang;

messages! {
    remove_title: "비오리 지우기" => "Uninstall Biori",

    remove_ask_title: "비오리를 지울까요?" => "Uninstall Biori?",
    remove_ask_about: "아래 항목을 지우면 되돌릴 수 없어요" => "This can't be undone.",
    remove_busy_title: "지우는 중이에요" => "Uninstalling…",
    remove_busy_about: "잠시만 기다려 주세요" => "Please wait.",
    remove_done_title: "깔끔하게 지웠어요" => "Biori is uninstalled",
    remove_done_about: "이 삭제 프로그램도 이제 지워도 돼요" => "You can delete this uninstaller.",
    remove_left_title: "지우지 못한 것이 있어요" => "Some items remain",
    remove_left_about: "잠시 뒤에 다시 눌러 주세요" => "Try again in a moment.",
    remove_unsure_title: "확인하지 못한 파일이 남았어요" => "Some files couldn't be verified",
    remove_unsure_about: "비오리의 파일이면 직접 지워 주세요" => "Delete them if they're Biori files.",
    remove_running_title: "비오리를 끝내지 못했어요" => "Biori is still running",
    remove_running_about: "트레이 아이콘에서 직접 끝낸 뒤 다시 눌러 주세요" => "Quit it from the tray, then try again.",
    remove_nothing_title: "지울 것이 없어요" => "Nothing to uninstall",
    remove_nothing_about: "이 PC에서 비오리를 찾지 못했어요" => "Biori wasn't found on this PC.",

    remove_none_found: "없어요" => "None found",
    remove_programs_missing: "찾지 못했어요. 남아 있으면 직접 지워 주세요" => "Not found. Remove leftover files manually.",
    remove_settings: "설정" => "Settings",
    remove_partial_records: "쓰다 만 앱 기록" => "Partial app records",
    remove_enabled: "등록되어 있어요" => "Enabled",
    remove_disabled: "등록되어 있지 않아요" => "Not enabled",
    remove_programs: "프로그램" => "App files",
    remove_startup: "Windows 켤 때 같이 시작" => "Start with Windows",
    remove_data: "설정과 앱 기록" => "Settings and app history",
    remove_failed: "지우지 못했어요" => "Couldn't remove",
    remove_removed: "지웠어요" => "Removed",

    remove_busy_button: "지우는 중…" => "Uninstalling…",
    remove_close: "닫기" => "Close",
    remove_cancel: "취소" => "Cancel",
    remove_again: "다시 지우기" => "Try again",
    remove_button: "지우기" => "Uninstall",
}

formats! {
    remove_more(n: usize): " 외 {n}개" => " and {n} more",
    remove_places(n: usize): "{n}곳" => "{n} locations",
    remove_record_one_day(n: usize): "앱 기록 {n}일 치 포함" => "App history: {n} day",
    remove_record_days(n: usize): "앱 기록 {n}일 치 포함" => "App history: {n} days",
}
