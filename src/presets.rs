use crate::gemini::SpeakerConfig;

/// Preset configuration ported from `gemini-tts-color`.
#[derive(Debug, Clone, Copy)]
pub struct Preset {
    pub id: &'static str,
    pub label: &'static str,
    pub model: &'static str,
    pub is_multi_speaker: bool,
    pub voice: &'static str,
    pub speakers: &'static [(&'static str, &'static str)],
    pub director_style: &'static str,
    pub director_pacing: &'static str,
    pub scene: &'static str,
    pub text: &'static str,
}

impl Preset {
    pub fn speaker_configs(&self) -> Vec<SpeakerConfig> {
        self.speakers
            .iter()
            .map(|(speaker, voice)| SpeakerConfig {
                speaker: (*speaker).to_string(),
                voice_name: (*voice).to_string(),
            })
            .collect()
    }
}

pub const PRESETS: &[Preset] = &[
    Preset {
        id: "news",
        label: "ニュース速報",
        model: "gemini-3.1-flash-tts-preview",
        is_multi_speaker: false,
        voice: "Charon",
        speakers: &[],
        director_style: "客観的で明瞭、信頼感のあるニュースキャスター調",
        director_pacing: "テンポよく安定したニュースアナウンス",
        scene: "報道番組のニュースデスクスタジオ",
        text: "[serious] 今日の主なニュースをお伝えいたします。[short pause] 本日未明、最新のAI音声合成技術が公開され、世界中で大きな注目を集めています。専門家は、「感情表現と発話スピードの制御が格段に向上した」と述べています。",
    },
    Preset {
        id: "energetic",
        label: "元気な案内役",
        model: "gemini-3.1-flash-tts-preview",
        is_multi_speaker: false,
        voice: "Zephyr",
        speakers: &[],
        director_style: "元気いっぱい、笑顔が声にあふれるようなトーン",
        director_pacing: "軽快で弾むようなリズム",
        scene: "晴れ渡る青空の下のアウトドアイベント会場",
        text: "[excitedly] みなさん、こんにちは！[laughs] 今日も最高の1日が始まりましたね！[short pause] さあ、思いっきり楽しんでいきましょう！[shouting] レッツゴー！",
    },
    Preset {
        id: "podcast",
        label: "2人の対談Podcast",
        model: "gemini-3.1-flash-tts-preview",
        is_multi_speaker: true,
        voice: "Kore",
        speakers: &[("Anya", "Kore"), ("Liam", "Puck")],
        director_style: "",
        director_pacing: "",
        scene: "カフェの片隅で収録するカジュアルなポッドキャスト",
        text: "Anya: [excitedly] こんにちは、テックトークポッドキャストへようこそ！リアム、今日のテーマは何でしたっけ？\n\nLiam: [laughs] よくぞ聞いてくれました！今日はね、Geminiの新しいTTSモデルについてじっくり語り合いますよ。[whispers] 実はこれ、すごく自然に喋るんですよ。\n\nAnya: 本当にそうですね！[gasp] まるで人間が目の前で話しているみたい！",
    },
    Preset {
        id: "whisper",
        label: "囁き・ホラー怪談",
        model: "gemini-3.1-flash-tts-preview",
        is_multi_speaker: false,
        voice: "Enceladus",
        speakers: &[],
        director_style: "静寂を切り裂くような冷徹で囁くような怪談の語り口",
        director_pacing: "息づかいを強調し、言葉の間に十分な間を取る",
        scene: "深夜1時、街灯の消えた誰もいない古い洋館の廊下",
        text: "[whispers] あなたは...気づいていましたか？[short pause] [sighs] 足音が一つ...増えていることに。[trembling] 振り返ってはいけませんよ...すぐ後ろに...[gasp] います。",
    },
    Preset {
        id: "english",
        label: "英語ナレーション",
        model: "gemini-3.1-flash-tts-preview",
        is_multi_speaker: false,
        voice: "Puck",
        speakers: &[],
        director_style: "Bright, engaging, friendly podcast host with British English tone",
        director_pacing: "Fast-paced, smooth cadence without hesitation",
        scene: "Modern podcast broadcasting studio in London",
        text: "Say cheerfully: [excitedly] Welcome back to the morning show! [laughs] We've got a fantastic lineup for you today. [whispers] Make sure you stay tuned until the very end, because we have a huge announcement coming up!",
    },
];

/// Category of inline audio performance tags.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AudioTagCategory {
    #[default]
    Emotion,
    Action,
    Tempo,
}

impl AudioTagCategory {
    pub fn label(self) -> &'static str {
        match self {
            AudioTagCategory::Emotion => "感情 (9)",
            AudioTagCategory::Action => "動作・音 (7)",
            AudioTagCategory::Tempo => "テンポ・間 (3)",
        }
    }
}

/// Inline audio tag definition.
#[derive(Debug, Clone, Copy)]
pub struct AudioTag {
    pub category: AudioTagCategory,
    pub tag: &'static str,
    pub label: &'static str,
}

pub const AUDIO_TAGS: &[AudioTag] = &[
    // Emotion (9)
    AudioTag {
        category: AudioTagCategory::Emotion,
        tag: "[excitedly]",
        label: "[excitedly] 興奮",
    },
    AudioTag {
        category: AudioTagCategory::Emotion,
        tag: "[bored]",
        label: "[bored] 退屈",
    },
    AudioTag {
        category: AudioTagCategory::Emotion,
        tag: "[reluctantly]",
        label: "[reluctantly] 気乗り薄",
    },
    AudioTag {
        category: AudioTagCategory::Emotion,
        tag: "[amazed]",
        label: "[amazed] 感嘆",
    },
    AudioTag {
        category: AudioTagCategory::Emotion,
        tag: "[crying]",
        label: "[crying] 泣き声",
    },
    AudioTag {
        category: AudioTagCategory::Emotion,
        tag: "[curious]",
        label: "[curious] 好奇心",
    },
    AudioTag {
        category: AudioTagCategory::Emotion,
        tag: "[panicked]",
        label: "[panicked] 慌てふためき",
    },
    AudioTag {
        category: AudioTagCategory::Emotion,
        tag: "[serious]",
        label: "[serious] 真剣",
    },
    AudioTag {
        category: AudioTagCategory::Emotion,
        tag: "[sarcastic]",
        label: "[sarcastic] 皮肉",
    },
    // Action (7)
    AudioTag {
        category: AudioTagCategory::Action,
        tag: "[whispers]",
        label: "[whispers] 囁き",
    },
    AudioTag {
        category: AudioTagCategory::Action,
        tag: "[shouting]",
        label: "[shouting] 叫び",
    },
    AudioTag {
        category: AudioTagCategory::Action,
        tag: "[sighs]",
        label: "[sighs] ため息",
    },
    AudioTag {
        category: AudioTagCategory::Action,
        tag: "[gasp]",
        label: "[gasp] 息を呑む",
    },
    AudioTag {
        category: AudioTagCategory::Action,
        tag: "[giggles]",
        label: "[giggles] クスクス",
    },
    AudioTag {
        category: AudioTagCategory::Action,
        tag: "[laughs]",
        label: "[laughs] 笑い",
    },
    AudioTag {
        category: AudioTagCategory::Action,
        tag: "[cough]",
        label: "[cough] 咳",
    },
    // Tempo (3)
    AudioTag {
        category: AudioTagCategory::Tempo,
        tag: "[short pause]",
        label: "[short pause] 短い間",
    },
    AudioTag {
        category: AudioTagCategory::Tempo,
        tag: "[very fast]",
        label: "[very fast] 早口",
    },
    AudioTag {
        category: AudioTagCategory::Tempo,
        tag: "[very slow]",
        label: "[very slow] ゆっくり",
    },
];

pub fn tags_for_category(category: AudioTagCategory) -> Vec<&'static AudioTag> {
    AUDIO_TAGS
        .iter()
        .filter(|t| t.category == category)
        .collect()
}

pub fn find_preset(id: &str) -> Option<&'static Preset> {
    PRESETS.iter().find(|p| p.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_and_audio_tags_complete() {
        assert_eq!(PRESETS.len(), 5);
        assert_eq!(AUDIO_TAGS.len(), 19);
        assert_eq!(tags_for_category(AudioTagCategory::Emotion).len(), 9);
        assert_eq!(tags_for_category(AudioTagCategory::Action).len(), 7);
        assert_eq!(tags_for_category(AudioTagCategory::Tempo).len(), 3);
        let podcast = find_preset("podcast").expect("podcast preset");
        assert!(podcast.is_multi_speaker);
        assert_eq!(podcast.speakers.len(), 2);
    }
}
