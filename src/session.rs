use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum InputMode {
    #[default]
    Text,
    Voice,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub target: String,
    pub native: String,
    pub level: String,
    pub scenario: String,
    pub target_brief: bool,
    pub deadline: u64,
    pub max_turns: usize,
    pub auto_skip: bool,
    pub input: InputMode,
    pub speech_output: bool,
    pub auto_submit_speech: bool,
    pub vad_threshold: f32,
    pub utterance_silence_ms: u64,
    pub base_url: String,
    pub chat_model: String,
    pub audio_model: String,
    pub tts_model: String,
    pub transcription_model: String,
    pub voice: String,
    pub auto_voice_profile: bool,
    pub live_voice: bool,
    pub live_model: String,
    pub live_voice_name: String,
    pub show_live_transcripts: bool,
    pub demo: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            target: "Japanese".into(),
            native: "English".into(),
            level: "A2 · elementary".into(),
            scenario: crate::scenario::RESTAURANT.into(),
            target_brief: false,
            deadline: 15,
            max_turns: 12,
            auto_skip: true,
            input: InputMode::Text,
            speech_output: false,
            auto_submit_speech: false,
            vad_threshold: 0.5,
            utterance_silence_ms: 800,
            base_url: std::env::var("LANGOUT_API_BASE")
                .unwrap_or_else(|_| "https://api.openai.com/v1".into()),
            chat_model: std::env::var("LANGOUT_CHAT_MODEL")
                .unwrap_or_else(|_| "gpt-4.1-mini".into()),
            audio_model: std::env::var("LANGOUT_AUDIO_MODEL")
                .unwrap_or_else(|_| "gpt-audio-1.5".into()),
            tts_model: std::env::var("LANGOUT_TTS_MODEL")
                .unwrap_or_else(|_| "gpt-4o-mini-tts".into()),
            transcription_model: std::env::var("LANGOUT_TRANSCRIPTION_MODEL")
                .unwrap_or_else(|_| "gpt-transcribe".into()),
            voice: "alloy".into(),
            auto_voice_profile: true,
            live_voice: false,
            live_model: std::env::var("LANGOUT_LIVE_MODEL")
                .unwrap_or_else(|_| "gpt-live-1.1".into()),
            live_voice_name: "marin".into(),
            show_live_transcripts: false,
            demo: false,
        }
    }
}

impl Settings {
    pub fn validate(&self) -> Result<(), String> {
        for (name, value) in [
            ("Target language", &self.target),
            ("Native language", &self.native),
            ("Level", &self.level),
            ("Scenario", &self.scenario),
            ("Chat model", &self.chat_model),
            ("Audio model", &self.audio_model),
            ("Speech synthesis model", &self.tts_model),
            ("Transcription model", &self.transcription_model),
        ] {
            if value.trim().is_empty() {
                return Err(format!("{name} is required."));
            }
        }
        if !(3..=120).contains(&self.deadline) || !(3..=30).contains(&self.max_turns) {
            return Err("Choose a deadline of 3–120 seconds and 3–30 turns.".into());
        }
        if !self.vad_threshold.is_finite() || !(0.3..=0.9).contains(&self.vad_threshold) {
            return Err("Choose a speech probability threshold between 0.3 and 0.9.".into());
        }
        if !(300..=2000).contains(&self.utterance_silence_ms) {
            return Err("Choose an end-of-utterance pause between 300 and 2000 ms.".into());
        }
        crate::scenario::variables(&self.scenario)?;
        if self.live_voice
            && (self.live_model.trim().is_empty() || self.live_voice_name.trim().is_empty())
        {
            return Err("Choose a GPT-Live model and voice.".into());
        }
        Ok(())
    }
}

pub const VOICES: &[&str] = &[
    "alloy", "ash", "ballad", "coral", "echo", "fable", "nova", "onyx", "sage", "shimmer", "verse",
    "marin", "cedar",
];

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgeImpression {
    YoungAdult,
    MiddleAged,
    OlderAdult,
}
impl AgeImpression {
    pub fn label(&self) -> &'static str {
        match self {
            Self::YoungAdult => "younger adult",
            Self::MiddleAged => "middle-aged adult",
            Self::OlderAdult => "older adult",
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GenderPresentation {
    Feminine,
    Masculine,
    Androgynous,
}
impl GenderPresentation {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Feminine => "feminine",
            Self::Masculine => "masculine",
            Self::Androgynous => "androgynous",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct VoiceProfile {
    pub voice: String,
    pub age_impression: AgeImpression,
    pub gender_presentation: GenderPresentation,
    pub delivery: String,
}
impl VoiceProfile {
    pub fn validate(&self) -> Result<(), String> {
        if !(VOICES.contains(&self.voice.as_str())
            || crate::live::VOICES.contains(&self.voice.as_str()))
            || self.delivery.trim().is_empty()
        {
            return Err("The generator returned an invalid voice profile. Please retry.".into());
        }
        Ok(())
    }
    pub fn instructions(&self, language: &str) -> String {
        format!(
            "Read the supplied input verbatim in {language}. Fictional adult speaker: {} age impression; {} voice presentation. Delivery: {}. These are voice performance directions only. Do not add dialogue, answer the input, translate it, or change its words.",
            self.age_impression.label(),
            self.gender_presentation.label(),
            self.delivery
        )
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ScenarioVariation {
    pub variables: std::collections::BTreeMap<String, String>,
    pub voice_profile: Option<VoiceProfile>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Partner {
    pub text: String,
    pub translation: String,
    pub hint: String,
    pub completed_goals: Vec<usize>,
    pub done: bool,
}

impl Partner {
    pub fn validate(&self, goals: usize) -> Result<(), String> {
        if self.text.trim().is_empty() || self.translation.trim().is_empty() {
            return Err("The partner returned an empty reply or translation. Please retry.".into());
        }
        validate_completed_goals(&self.completed_goals, goals)?;
        if self.done && self.completed_goals.len() != goals {
            return Err(
                "The partner tried to finish before all goals were covered. Please retry.".into(),
            );
        }
        Ok(())
    }
}

pub fn validate_completed_goals(completed: &[usize], goals: usize) -> Result<(), String> {
    let mut seen = std::collections::HashSet::new();
    if completed.iter().any(|&i| i >= goals || !seen.insert(i)) {
        return Err("The assessment returned invalid goal references. Please retry.".into());
    }
    Ok(())
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Scene {
    pub title: String,
    pub brief_native: String,
    pub brief_target: String,
    pub partner_context: String,
    pub resolved_scenario: String,
    pub variables: std::collections::BTreeMap<String, String>,
    pub voice_profile: Option<VoiceProfile>,
    pub goals: Vec<String>,
    pub opening: Partner,
}

impl Scene {
    pub fn validate(&self) -> Result<(), String> {
        if self.title.trim().is_empty()
            || self.brief_native.trim().is_empty()
            || self.brief_target.trim().is_empty()
            || self.partner_context.trim().is_empty()
            || self.resolved_scenario.trim().is_empty()
            || !(1..=8).contains(&self.goals.len())
            || self.goals.iter().any(|g| g.trim().is_empty())
        {
            return Err("The generated scenario is incomplete. Please retry.".into());
        }
        if let Some(profile) = &self.voice_profile {
            profile.validate()?;
        }
        self.opening.validate(self.goals.len())?;
        if self.opening.done || !self.opening.completed_goals.is_empty() {
            return Err("A new scenario cannot have completed goals. Please retry.".into());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Pronunciation {
    pub score: Option<u8>,
    pub feedback: String,
    pub practice: Vec<String>,
}

impl Pronunciation {
    pub fn validate(&self) -> Result<(), String> {
        if self.score.is_some_and(|s| s > 100) || self.feedback.trim().is_empty() {
            return Err("Invalid pronunciation assessment. Please retry.".into());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Exchange {
    pub partner: Partner,
    pub answer: String,
    pub started_after: Option<Duration>,
    pub skipped: bool,
    pub spoken: bool,
    pub pronunciation: Option<Pronunciation>,
    pub pronunciation_error: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GoalReview {
    pub goal_index: usize,
    pub met: bool,
    pub evidence: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Correction {
    pub turn_index: usize,
    pub original: String,
    pub corrected: String,
    pub explanation: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Review {
    pub grade: u8,
    pub summary: String,
    pub goals: Vec<GoalReview>,
    pub corrections: Vec<Correction>,
    pub strengths: Vec<String>,
    pub next_steps: Vec<String>,
}

impl Review {
    pub fn validate(&self, scene: &Scene, exchanges: &[Exchange]) -> Result<(), String> {
        if self.grade > 100
            || self.summary.trim().is_empty()
            || self.goals.len() != scene.goals.len()
        {
            return Err("The review is incomplete or has an invalid grade. Please retry.".into());
        }
        if exchanges
            .iter()
            .all(|e| e.skipped || e.answer.trim().is_empty())
            && (self.grade != 0 || self.goals.iter().any(|g| g.met))
        {
            return Err("The reviewer credited an unanswered conversation. Please retry.".into());
        }
        let mut seen = std::collections::HashSet::new();
        if self.goals.iter().any(|g| {
            g.goal_index >= scene.goals.len()
                || !seen.insert(g.goal_index)
                || g.evidence.trim().is_empty()
        }) {
            return Err("The review contains invalid or duplicate goals. Please retry.".into());
        }
        for correction in &self.corrections {
            let Some(exchange) = exchanges.get(correction.turn_index) else {
                return Err("The review references an unknown turn. Please retry.".into());
            };
            if exchange.skipped
                || correction.original.trim().is_empty()
                || !exchange.answer.contains(&correction.original)
                || correction.corrected.trim().is_empty()
                || correction.explanation.trim().is_empty()
            {
                return Err("The review contains a correction unsupported by your transcript. Please retry.".into());
            }
        }
        Ok(())
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Run {
    pub settings: Settings,
    pub scene: Scene,
    pub current: Partner,
    pub exchanges: Vec<Exchange>,
    pub review: Option<Review>,
    #[serde(default)]
    pub live: Option<crate::live::Transcript>,
}

impl Run {
    pub fn new(settings: Settings, scene: Scene) -> Self {
        let live = (settings.live_voice && !settings.demo).then(crate::live::Transcript::default);
        Self {
            settings,
            current: scene.opening.clone(),
            scene,
            exchanges: Vec::new(),
            review: None,
            live,
        }
    }
    pub fn on_time(&self) -> usize {
        self.exchanges
            .iter()
            .filter(|e| {
                !e.skipped
                    && e.started_after
                        .is_some_and(|t| t <= Duration::from_secs(self.settings.deadline))
            })
            .count()
    }
    pub fn pronunciation_score(&self) -> Option<f32> {
        let scores: Vec<_> = self
            .exchanges
            .iter()
            .filter_map(|e| e.pronunciation.as_ref()?.score)
            .collect();
        if scores.is_empty() {
            None
        } else {
            Some(scores.iter().map(|&s| f32::from(s)).sum::<f32>() / scores.len() as f32)
        }
    }
}

#[derive(Default)]
pub struct TurnClock {
    pub elapsed: Duration,
    pub started_after: Option<Duration>,
}
impl TurnClock {
    pub fn observe_text(&mut self, text: &str) {
        if !text.trim().is_empty() && self.started_after.is_none() {
            self.started_after = Some(self.elapsed);
        }
    }
    pub fn observe_voice(&mut self, onset: Option<Duration>) {
        if self.started_after.is_none() {
            self.started_after = onset;
        }
    }
    pub fn expired(&self, deadline: u64) -> bool {
        self.started_after.is_none() && self.elapsed >= Duration::from_secs(deadline)
    }
    pub fn speech_deadline_expired(&self, deadline: u64, confirmation_delay: Duration) -> bool {
        let deadline = Duration::from_secs(deadline);
        self.elapsed >= deadline + confirmation_delay
            && self.started_after.is_none_or(|start| start > deadline)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// VAD confirmation arrives after onset. Allow confirmation latency without
    /// extending the allowed speech-start time; another deadline remains valid.
    #[test]
    fn speech_confirmation_does_not_penalise_on_time_starts_or_credit_late_ones() {
        let confirmation = Duration::from_millis(192);
        for deadline in [3, 15, 60, 120] {
            let mut clock = TurnClock {
                elapsed: Duration::from_secs(deadline),
                started_after: None,
            };
            assert!(!clock.speech_deadline_expired(deadline, confirmation));
            clock.elapsed += confirmation;
            assert!(clock.speech_deadline_expired(deadline, confirmation));
            clock.observe_voice(Some(Duration::from_secs(deadline)));
            assert!(!clock.speech_deadline_expired(deadline, confirmation));
            clock.started_after = Some(Duration::from_secs(deadline) + Duration::from_millis(1));
            assert!(clock.speech_deadline_expired(deadline, confirmation));
        }
    }

    /// The product brief measures response onset, allowing a longer completed reply.
    #[test]
    fn first_words_stop_the_start_deadline() {
        let mut clock = TurnClock {
            elapsed: Duration::from_secs(4),
            ..TurnClock::default()
        };
        clock.observe_text(" \n ");
        assert_eq!(clock.started_after, None);
        clock.observe_text("Bonjour");
        clock.elapsed = Duration::from_secs(30);
        clock.observe_text("Bonjour, je voudrais une chambre.");
        assert_eq!(clock.started_after, Some(Duration::from_secs(4)));
        assert!(!clock.expired(5));
        clock = TurnClock::default();
        clock.elapsed = Duration::from_secs(5);
        assert!(clock.expired(5));
        clock.observe_voice(Some(Duration::from_secs(5)));
        assert!(!clock.expired(5));
    }

    /// A skipped reply must not earn pace credit, while a changed deadline is valid.
    #[test]
    fn pace_uses_the_configured_deadline_and_excludes_skips() {
        let settings = Settings {
            target: "Spanish".into(),
            demo: true,
            ..Settings::default()
        };
        let scene = crate::demo::scene(&settings).expect("valid demo fixture");
        let mut run = Run::new(settings, scene);
        for (skipped, start) in [(false, Some(15)), (false, Some(16)), (true, None)] {
            run.exchanges.push(Exchange {
                partner: run.current.clone(),
                answer: "Hola".into(),
                started_after: start.map(Duration::from_secs),
                skipped,
                spoken: false,
                pronunciation: None,
                pronunciation_error: None,
            });
        }
        assert_eq!(run.on_time(), 1);
        run.settings.deadline = 20;
        assert_eq!(run.on_time(), 2);
    }

    /// A partner may only conclude when the learner has covered every mission point.
    #[test]
    fn partial_or_invalid_goals_cannot_end_the_roleplay() {
        let mut partner = Partner {
            text: "Merci !".into(),
            translation: "Thank you!".into(),
            hint: String::new(),
            completed_goals: vec![0],
            done: true,
        };
        assert!(partner.validate(2).is_err());
        partner.completed_goals.push(1);
        assert!(partner.validate(2).is_ok());
        partner.completed_goals = vec![0, 0];
        assert!(partner.validate(2).is_err());
        partner.done = false;
        partner.completed_goals = vec![2];
        assert!(partner.validate(2).is_err());
    }

    /// Model feedback must quote a real learner utterance, not a partner's line.
    /// Valid alternative corrections are accepted without hardcoding one phrasing.
    #[test]
    fn review_corrections_are_grounded_in_learner_transcript() {
        let settings = Settings {
            target: "French".into(),
            ..Settings::default()
        };
        let scene = crate::demo::scene(&settings).expect("valid French fixture");
        let exchange = Exchange {
            partner: scene.opening.clone(),
            answer: "Je suis allergique à gluten.".into(),
            started_after: None,
            skipped: false,
            spoken: false,
            pronunciation: None,
            pronunciation_error: None,
        };
        let mut review = Review {
            grade: 65,
            summary: "Clear intent; revise the preposition.".into(),
            goals: (0..scene.goals.len())
                .map(|i| GoalReview {
                    goal_index: i,
                    met: false,
                    evidence: "Not yet established".into(),
                })
                .collect(),
            corrections: vec![Correction {
                turn_index: 0,
                original: "à gluten".into(),
                corrected: "au gluten".into(),
                explanation: "Use the contraction au.".into(),
            }],
            strengths: vec![],
            next_steps: vec![],
        };
        assert!(
            review
                .validate(&scene, std::slice::from_ref(&exchange))
                .is_ok()
        );
        review.corrections[0].corrected = "au gluten, notamment au blé".into();
        assert!(
            review
                .validate(&scene, std::slice::from_ref(&exchange))
                .is_ok()
        );
        review.corrections[0].original = scene.opening.text.clone();
        assert!(
            review
                .validate(&scene, std::slice::from_ref(&exchange))
                .is_err()
        );
        review.corrections[0].original = "à gluten".into();
        review.corrections[0].turn_index = 1;
        assert!(
            review
                .validate(&scene, std::slice::from_ref(&exchange))
                .is_err()
        );
        review.corrections.clear();
        review.goals[1].goal_index = 0;
        assert!(review.validate(&scene, &[exchange]).is_err());
    }

    /// Typed sessions have no pronunciation score; unscorable audio is not a zero.
    #[test]
    fn pronunciation_average_only_includes_audible_assessments() {
        let settings = Settings::default();
        let scene = crate::demo::scene(&settings).expect("valid demo fixture");
        let mut run = Run::new(settings, scene);
        assert_eq!(run.pronunciation_score(), None);
        for score in [Some(70), None, Some(90)] {
            run.exchanges.push(Exchange {
                partner: run.current.clone(),
                answer: "Bonjour".into(),
                started_after: None,
                skipped: false,
                spoken: true,
                pronunciation: Some(Pronunciation {
                    score,
                    feedback: "Audible assessment".into(),
                    practice: vec![],
                }),
                pronunciation_error: None,
            });
        }
        assert_eq!(run.pronunciation_score(), Some(80.0));
    }

    /// Existing RMS-era preferences retain the learner's languages and acquire
    /// sensible Silero defaults, instead of interpreting RMS as a probability.
    #[test]
    fn old_audio_preferences_migrate_to_speech_detection_defaults() {
        let settings: Settings = serde_json::from_str(
            r#"{"target":"French","native":"Spanish","voice_threshold":0.015}"#,
        )
        .expect("existing preferences");
        assert_eq!(settings.target, "French");
        assert_eq!(settings.native, "Spanish");
        assert!(!settings.auto_submit_speech);
        assert!(!settings.live_voice);
        assert!(!settings.show_live_transcripts);
        assert_eq!(settings.tts_model, "gpt-4o-mini-tts");
        assert_eq!(settings.vad_threshold, 0.5);
        assert_eq!(settings.utterance_silence_ms, 800);
        assert!(settings.validate().is_ok());
    }
}
