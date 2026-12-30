use serde::{Deserialize, Serialize};

macro_rules! modules {
    ($($variant:ident, $id:literal, $label:literal, $stage:literal;)*) => {
        /// Optional feature modules. Every module is off until the user turns it on.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        pub enum ModuleId { $(#[serde(rename = $id)] $variant,)* }
        impl ModuleId {
            pub const ALL: &'static [ModuleId] = &[$(ModuleId::$variant,)*];
            pub fn as_str(self) -> &'static str { match self { $(Self::$variant => $id,)* } }
            pub fn label(self) -> &'static str { match self { $(Self::$variant => $label,)* } }
            /// Development stage that delivers the module.
            pub fn stage(self) -> u8 { match self { $(Self::$variant => $stage,)* } }
            pub fn from_id(id: &str) -> Option<Self> { match id { $($id => Some(Self::$variant),)* _ => None } }
        }
    };
}

modules! {
    Window, "window", "창과 Slide Over", 2;
    Keys, "keys", "Backspace로 삭제", 3;
    System, "system", "음량·밝기와 검색", 4;
    File, "file", "파일 변환", 5;
    Shot, "shot", "스크린샷", 5;
    Media, "media", "음악 배경화면", 6;
    Remote, "remote", "휴대폰 리모컨", 7;
    Share, "share", "기기 함께 쓰기", 7;
    Agent, "agent", "AI 작업 알림", 7;
    Focus, "focus", "오늘", 8;
    // Stage 9 is retired. Later modules retain their original numbers.
    Context, "context", "프로젝트", 10;
    Flow, "flow", "폴더 자동 정리", 11;
    Recall, "recall", "복사 기록", 12;
    Atlas, "atlas", "보관함", 13;
    Operator, "operator", "자동 실행", 14;
    Bureau, "bureau", "문서 도구", 15;
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ids_round_trip() {
        for m in ModuleId::ALL {
            assert_eq!(ModuleId::from_id(m.as_str()), Some(*m));
            assert_eq!(serde_json::to_value(m).unwrap(), m.as_str());
        }
        assert_eq!(ModuleId::from_id("nope"), None);
        assert_eq!(ModuleId::from_id("games"), None);
        assert_eq!(ModuleId::Context.stage(), 10);
    }
}
