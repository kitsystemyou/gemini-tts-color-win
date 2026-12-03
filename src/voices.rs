/// Metadata for an official Gemini TTS prebuilt voice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VoiceInfo {
    pub name: &'static str,
    pub trait_en: &'static str,
    pub category: &'static str,
    pub gender_hint: &'static str,
    pub desc: &'static str,
}

/// Filter category for the 30 official voices.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VoiceCategory {
    #[default]
    All,
    Energetic,
    Professional,
    Gentle,
    Casual,
    Expressive,
}

impl VoiceCategory {
    pub const ALL_VARIANTS: &'static [VoiceCategory] = &[
        VoiceCategory::All,
        VoiceCategory::Energetic,
        VoiceCategory::Professional,
        VoiceCategory::Gentle,
        VoiceCategory::Casual,
        VoiceCategory::Expressive,
    ];

    pub fn label(self) -> &'static str {
        match self {
            VoiceCategory::All => "すべて",
            VoiceCategory::Energetic => "Energetic",
            VoiceCategory::Professional => "Professional",
            VoiceCategory::Gentle => "Gentle",
            VoiceCategory::Casual => "Casual",
            VoiceCategory::Expressive => "Expressive",
        }
    }

    pub fn category_key(self) -> Option<&'static str> {
        match self {
            VoiceCategory::All => None,
            VoiceCategory::Energetic => Some("Energetic"),
            VoiceCategory::Professional => Some("Professional"),
            VoiceCategory::Gentle => Some("Gentle"),
            VoiceCategory::Casual => Some("Casual"),
            VoiceCategory::Expressive => Some("Expressive"),
        }
    }
}

/// All 30 official Gemini TTS prebuilt voices ported from `gemini-tts-color`.
pub const VOICE_LIST: &[VoiceInfo] = &[
    VoiceInfo {
        name: "Zephyr",
        trait_en: "Bright",
        category: "Energetic",
        gender_hint: "Neutral/Higher",
        desc: "明るく快活な響き",
    },
    VoiceInfo {
        name: "Puck",
        trait_en: "Upbeat",
        category: "Energetic",
        gender_hint: "Male/Playful",
        desc: "軽快で陽気、親しみやすい",
    },
    VoiceInfo {
        name: "Charon",
        trait_en: "Informative",
        category: "Professional",
        gender_hint: "Male/Deep",
        desc: "落ち着きがあり情報伝達に最適",
    },
    VoiceInfo {
        name: "Kore",
        trait_en: "Firm",
        category: "Professional",
        gender_hint: "Female/Clear",
        desc: "芯があり明瞭で聞き取りやすい",
    },
    VoiceInfo {
        name: "Fenrir",
        trait_en: "Excitable",
        category: "Energetic",
        gender_hint: "Male/Energetic",
        desc: "エネルギッシュで感情表現豊か",
    },
    VoiceInfo {
        name: "Leda",
        trait_en: "Youthful",
        category: "Gentle",
        gender_hint: "Female/Youthful",
        desc: "若々しく透明感のある声",
    },
    VoiceInfo {
        name: "Orus",
        trait_en: "Firm",
        category: "Professional",
        gender_hint: "Male/Firm",
        desc: "力強く安定感のあるアナウンス向け",
    },
    VoiceInfo {
        name: "Aoede",
        trait_en: "Breezy",
        category: "Gentle",
        gender_hint: "Female/Breezy",
        desc: "爽やかで軽やかな語り口",
    },
    VoiceInfo {
        name: "Callirrhoe",
        trait_en: "Easy-going",
        category: "Casual",
        gender_hint: "Female/Relaxed",
        desc: "おおらかでリラックスした雰囲気",
    },
    VoiceInfo {
        name: "Autonoe",
        trait_en: "Bright",
        category: "Energetic",
        gender_hint: "Female/Bright",
        desc: "華やかで明るいトーン",
    },
    VoiceInfo {
        name: "Enceladus",
        trait_en: "Breathy",
        category: "Expressive",
        gender_hint: "Male/Breathy",
        desc: "息遣いが感じられる繊細な声",
    },
    VoiceInfo {
        name: "Iapetus",
        trait_en: "Clear",
        category: "Professional",
        gender_hint: "Male/Clear",
        desc: "明瞭で筋道の通ったクリアな響き",
    },
    VoiceInfo {
        name: "Umbriel",
        trait_en: "Easy-going",
        category: "Casual",
        gender_hint: "Male/Relaxed",
        desc: "気さくで落ち着いた自然体な語り",
    },
    VoiceInfo {
        name: "Algieba",
        trait_en: "Smooth",
        category: "Gentle",
        gender_hint: "Female/Smooth",
        desc: "滑らかで耳馴染みの良い声色",
    },
    VoiceInfo {
        name: "Despina",
        trait_en: "Smooth",
        category: "Gentle",
        gender_hint: "Female/Smooth",
        desc: "上品で柔らかくスムーズな語り",
    },
    VoiceInfo {
        name: "Erinome",
        trait_en: "Clear",
        category: "Professional",
        gender_hint: "Female/Clear",
        desc: "透き通った明瞭なトーン",
    },
    VoiceInfo {
        name: "Algenib",
        trait_en: "Gravelly",
        category: "Expressive",
        gender_hint: "Male/Gravelly",
        desc: "ハスキーで渋みのある魅力的な声",
    },
    VoiceInfo {
        name: "Rasalgethi",
        trait_en: "Informative",
        category: "Professional",
        gender_hint: "Male/Intellectual",
        desc: "知的で解説・ナレーション向け",
    },
    VoiceInfo {
        name: "Laomedeia",
        trait_en: "Upbeat",
        category: "Energetic",
        gender_hint: "Female/Upbeat",
        desc: "前向きで朗らかなトーン",
    },
    VoiceInfo {
        name: "Achernar",
        trait_en: "Soft",
        category: "Gentle",
        gender_hint: "Female/Soft",
        desc: "柔らかく包み込むような語り口",
    },
    VoiceInfo {
        name: "Alnilam",
        trait_en: "Firm",
        category: "Professional",
        gender_hint: "Male/Firm",
        desc: "堂々とした落ち着きのある声",
    },
    VoiceInfo {
        name: "Schedar",
        trait_en: "Even",
        category: "Professional",
        gender_hint: "Neutral/Calm",
        desc: "フラットで安定した聞きやすいトーン",
    },
    VoiceInfo {
        name: "Gacrux",
        trait_en: "Mature",
        category: "Professional",
        gender_hint: "Male/Mature",
        desc: "成熟した深みと重厚感のある響き",
    },
    VoiceInfo {
        name: "Pulcherrima",
        trait_en: "Forward",
        category: "Energetic",
        gender_hint: "Female/Forward",
        desc: "はつらつとして前向きなトーン",
    },
    VoiceInfo {
        name: "Achird",
        trait_en: "Friendly",
        category: "Casual",
        gender_hint: "Male/Friendly",
        desc: "親しみやすく温かい語り口",
    },
    VoiceInfo {
        name: "Zubenelgenubi",
        trait_en: "Casual",
        category: "Casual",
        gender_hint: "Male/Casual",
        desc: "気軽でカジュアルな日常会話向け",
    },
    VoiceInfo {
        name: "Vindemiatrix",
        trait_en: "Gentle",
        category: "Gentle",
        gender_hint: "Female/Gentle",
        desc: "優しく穏やかな癒し系の声",
    },
    VoiceInfo {
        name: "Sadachbia",
        trait_en: "Lively",
        category: "Energetic",
        gender_hint: "Female/Lively",
        desc: "躍動感があり生き生きとしたトーン",
    },
    VoiceInfo {
        name: "Sadaltager",
        trait_en: "Knowledgeable",
        category: "Professional",
        gender_hint: "Male/Scholarly",
        desc: "博識で説得力のある解説トーン",
    },
    VoiceInfo {
        name: "Sulafat",
        trait_en: "Warm",
        category: "Gentle",
        gender_hint: "Female/Warm",
        desc: "温もりがあり親密な印象の声",
    },
];

/// Finds a voice entry by its exact name.
pub fn find_voice(name: &str) -> Option<&'static VoiceInfo> {
    VOICE_LIST.iter().find(|v| v.name == name)
}

/// Filters voices by keyword query (name, English trait, Japanese description) and category.
pub fn filter_voices(query: &str, category: VoiceCategory) -> Vec<&'static VoiceInfo> {
    let q = query.trim().to_lowercase();
    let cat_filter = category.category_key();

    VOICE_LIST
        .iter()
        .filter(|v| {
            let matches_cat = cat_filter.is_none_or(|c| v.category == c);
            let matches_query = q.is_empty()
                || v.name.to_lowercase().contains(&q)
                || v.trait_en.to_lowercase().contains(&q)
                || v.desc.to_lowercase().contains(&q);
            matches_cat && matches_query
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voice_list_has_expected_counts() {
        assert_eq!(VOICE_LIST.len(), 30);
        assert_eq!(filter_voices("", VoiceCategory::Energetic).len(), 7);
        assert_eq!(filter_voices("", VoiceCategory::Professional).len(), 10);
        assert_eq!(filter_voices("", VoiceCategory::Gentle).len(), 7);
        assert_eq!(filter_voices("", VoiceCategory::Casual).len(), 4);
        assert_eq!(filter_voices("", VoiceCategory::Expressive).len(), 2);
    }

    #[test]
    fn voice_search_matches_name_trait_and_desc() {
        let by_name = filter_voices("kore", VoiceCategory::All);
        assert_eq!(by_name.len(), 1);
        assert_eq!(by_name[0].name, "Kore");

        let by_trait = filter_voices("breathy", VoiceCategory::All);
        assert_eq!(by_trait.len(), 1);
        assert_eq!(by_trait[0].name, "Enceladus");

        let by_desc = filter_voices("アナウンス", VoiceCategory::Professional);
        assert_eq!(by_desc.len(), 1);
        assert_eq!(by_desc[0].name, "Orus");
    }
}
