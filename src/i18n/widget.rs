use super::Lang;

messages! {
    small: "작게" => "Small",
    normal: "보통" => "Medium",
    large: "크게" => "Large",
    extra_large: "아주 크게" => "XL",
    widget_title: "비오리 위젯" => "Biori widget",
    hide_widget: "위젯 숨기기" => "Hide widget",
    resize: "끌어서 크기 조절" => "Drag to resize",
    boost_failed: "부스트하지 못했어요" => "Boost failed",
    widget_off: "꺼져 있어요" => "Auto-boost off",
    loading_image: "그림을 가져오는 중이에요" => "Loading image…",
    unreadable: "이 그림은 열지 못했어요. 다른 그림을 골라 주세요" => "Can't open this image. Choose another one.",
    unsaved: "그림을 저장하지 못했어요. 한 번 더 골라 주세요" => "Can't save this image. Please try again.",
    color: "색" => "Color",
    size: "크기" => "Size",
    choose_again: "「내 그림」을 다시 누르면 다른 그림을 고를 수 있어요" => "Select My image again to choose a different image.",
    water_only: "캐릭터 없이 물만 보여요" => "Only the water will be shown.",
    resize_hint: "위젯의 양옆을 끌어도 크기를 바꿀 수 있어요" => "You can also drag either edge to resize the widget.",
    duck: "오리" => "Duck",
    penguin: "펭귄" => "Penguin",
    frog: "개구리" => "Frog",
    cat: "고양이" => "Cat",
    whale: "고래" => "Whale",
    boat: "종이배" => "Boat",
    octopus: "문어" => "Octopus",
    own: "내 그림" => "My image",
    none: "없음" => "None",
    pictures: "그림" => "Images",
    pick_picture: "위젯에 띄울 그림 고르기" => "Choose a widget image",
}

formats! {
    resizing(percent: u32): "크기 {percent}%" => "Size {percent}%",
    check_in(minutes: u64): "{minutes}분 뒤 확인" => "Check in {minutes} min",
    stopped(at: &str): "{at}에 껐어요" => "Off since {at}",
}
