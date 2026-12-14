use domos_protocol::AppId;
use regex::Regex;
use std::sync::OnceLock;
use unicode_normalization::UnicodeNormalization;

pub fn app_confirmation(app: AppId) -> &'static str {
    match app {
        AppId::TrackingStatus => "Đã mở ứng dụng Tracking Status rồi nhé!",
        AppId::CodexCredit => "Đã mở thông tin hạn mức Codex rồi nhé!",
        AppId::ManUtd => "Đã mở lịch thi đấu Manchester United rồi nhé!",
        AppId::Wallpaper => "Đã mở ứng dụng hình nền rồi nhé!",
        AppId::MyPhotos => "Đã mở ứng dụng My Photos rồi nhé!",
        AppId::Clock => "Đã mở ứng dụng đồng hồ rồi nhé!",
        _ => "Đã mở ứng dụng rồi nhé!",
    }
}

pub fn normalize_command(input: &str) -> String {
    let lowered = input.to_lowercase().replace('đ', "d");
    let ascii: String = lowered
        .nfkd()
        .filter(|c| !unicode_normalization::char::is_combining_mark(*c))
        .map(|c| if c.is_ascii_alphanumeric() { c } else { ' ' })
        .collect();
    ascii.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn non_command_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"\b(?:dung (?:mo|bat|khoi dong|chuyen|hien thi|kiem tra|xem)|khong (?:mo|bat|can|muon|duoc|kiem tra|xem)|chua|do not|don t|not|never|tai sao|vi sao|la gi|nhu the nao|huong dan|how to|why|cach (?:de )?(?:mo|bat))\b",
        )
        .unwrap()
    })
}

fn action_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"\b(?:mo|bat|khoi dong|chuyen sang|chuyen qua|chuyen den|hien thi|xem|kiem tra|check|checking|track|tracking|open|launch|show)\b",
        )
        .unwrap()
    })
}

const APP_PATTERNS: &[(AppId, &str)] = &[
    (
        AppId::TrackingStatus,
        r"\b(?:tracking status|trang thai theo doi|theo doi trang thai)\b",
    ),
    (
        AppId::CodexCredit,
        r"\b(?:codex|co dex|code x)(?: credit(?: checking)?| usage| han muc| gioi han)?|code credit(?: checking)?\b",
    ),
    (
        AppId::ManUtd,
        r"\b(?:manchester(?: united)?|man utd|mu thi dau)\b",
    ),
    (AppId::Wallpaper, r"\b(?:wallpaper|hinh nen)\b"),
    (
        AppId::MyPhotos,
        r"\b(?:my photos?|anh cua toi|thu vien anh|album anh)\b",
    ),
    (AppId::Clock, r"\b(?:clock|dong ho)\b"),
];

pub fn requested_app(transcript: &str) -> Option<AppId> {
    let text = normalize_command(transcript);
    if non_command_re().is_match(&text) {
        return None;
    }

    let mut matched = Vec::new();
    for (app, pat) in APP_PATTERNS {
        if Regex::new(pat).unwrap().is_match(&text) {
            matched.push(*app);
        }
    }
    if matched.len() != 1 {
        return None;
    }

    let app = matched[0];
    if action_re().is_match(&text) || text.split_whitespace().count() <= 4 {
        Some(app)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_my_photos_commands() {
        assert_eq!(requested_app("Mở My Photos"), Some(AppId::MyPhotos));
        assert_eq!(requested_app("mở ảnh của tôi"), Some(AppId::MyPhotos));
        assert_eq!(requested_app("đừng mở My Photos"), None);
        assert_eq!(requested_app("mở đồng hồ"), Some(AppId::Clock));
    }
}
