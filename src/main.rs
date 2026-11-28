mod audio;
mod demo;
mod live;
mod provider;
mod scenario;
mod session;
mod ui;

use audio::{Playback, Recording};
use eframe::egui::{self, Color32};
use provider::Provider;
use session::{
    Exchange, InputMode, Partner, Pronunciation, Review, Run, Scene, Settings, TurnClock,
};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

const INK: Color32 = Color32::from_rgb(31, 49, 48);
const MUTED: Color32 = Color32::from_rgb(100, 116, 112);
const ACCENT: Color32 = Color32::from_rgb(25, 112, 96);
const PAPER: Color32 = Color32::from_rgb(246, 247, 242);

type WorkerResult = (u64, Result<Work, String>);

fn main() -> eframe::Result {
    if std::env::args().any(|arg| arg == "--check-audio") {
        match audio::device_summary() {
            Ok(summary) => println!("{summary}"),
            Err(error) => {
                eprintln!("{error}");
                std::process::exit(1);
            }
        }
        return Ok(());
    }
    eframe::run_native(
        "Langout — language practice",
        eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_inner_size([1180.0, 900.0])
                .with_min_inner_size([860.0, 680.0]),
            ..Default::default()
        },
        Box::new(|cc| Ok(Box::new(Langout::new(cc)))),
    )
}

#[derive(PartialEq)]
enum Screen {
    Setup,
    Brief,
    Practice,
    Review,
}

#[derive(Clone)]
enum Task {
    Prepare,
    Reply,
    Review,
    Transcribe(Vec<u8>),
    Pronounce {
        index: usize,
        wav: Vec<u8>,
        transcript: String,
    },
    LivePronounce {
        index: usize,
        wav: Vec<u8>,
        transcript: String,
        continue_review: bool,
    },
    Speak(String),
    Microphone,
    FinishRecording,
    Play {
        wav: Vec<u8>,
        starts_turn: bool,
    },
}
impl Task {
    fn label(&self) -> &'static str {
        match self {
            Self::Prepare => "Preparing your scenario…",
            Self::Reply => "Your partner is replying…",
            Self::Review => "Reviewing your conversation…",
            Self::Transcribe(_) => "Transcribing your reply…",
            Self::Pronounce { .. } => "Listening to your pronunciation…",
            Self::LivePronounce { .. } => "Reviewing your live microphone recording…",
            Self::Speak(_) => "Preparing your partner’s voice…",
            Self::Microphone => "Opening your microphone…",
            Self::FinishRecording => "Finishing your recording…",
            Self::Play { .. } => "Opening your speakers…",
        }
    }
}
enum Work {
    Scene(Scene),
    Partner(Partner),
    Review(Review),
    Transcript(String),
    Pronunciation {
        index: usize,
        result: Result<Pronunciation, String>,
    },
    LivePronunciation {
        index: usize,
        result: Result<Pronunciation, String>,
        continue_review: bool,
    },
    Speech(Vec<u8>),
    Microphone(Recording),
    Recorded(audio::RecordedClip),
    Playback {
        playback: Playback,
        starts_turn: bool,
    },
}
struct Pending {
    id: u64,
    task: Task,
}

struct Langout {
    settings: Settings,
    selected_tags: std::collections::BTreeSet<String>,
    api_key: String,
    screen: Screen,
    run: Option<Run>,
    live_connection: Option<live::Connection>,
    live_closing: bool,
    live_ready: bool,
    clock: TurnClock,
    last_frame: Instant,
    paused: bool,
    ready: bool,
    draft: String,
    draft_wav: Option<Vec<u8>>,
    draft_pronunciation: Option<Pronunciation>,
    draft_pronunciation_error: Option<String>,
    recording: Option<Recording>,
    recording_offset: Duration,
    playback: Option<Playback>,
    audio_output: Option<std::sync::Arc<rodio::MixerDeviceSink>>,
    playback_starts_turn: bool,
    recordings: Vec<Option<Vec<u8>>>,
    live_recordings: Vec<Vec<u8>>,
    recent_variations: Vec<session::ScenarioVariation>,
    pending: Option<Pending>,
    failed_task: Option<Task>,
    sender: Sender<WorkerResult>,
    receiver: Receiver<WorkerResult>,
    next_id: u64,
    error: Option<String>,
    notice: Option<String>,
    show_translation: bool,
    show_hint: bool,
    focus_reply: bool,
    has_cjk_font: bool,
    export_path: String,
    smoke_frames: Option<usize>,
}

impl Langout {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let ctx = &cc.egui_ctx;
        ctx.set_theme(egui::Theme::Light);
        ctx.set_visuals(egui::Visuals::light());
        ctx.style_mut_of(egui::Theme::Light, |style| {
            style.visuals.panel_fill = PAPER;
            style.visuals.text_edit_bg_color = Some(Color32::from_rgb(234, 239, 233));
            style.visuals.override_text_color = Some(INK);
            style.visuals.selection.bg_fill = Color32::from_rgb(194, 226, 212);
            style.spacing.item_spacing = egui::vec2(12.0, 12.0);
            style.spacing.button_padding = egui::vec2(16.0, 11.0);
            style
                .text_styles
                .insert(egui::TextStyle::Body, egui::FontId::proportional(17.0));
            style
                .text_styles
                .insert(egui::TextStyle::Button, egui::FontId::proportional(16.0));
            style
                .text_styles
                .insert(egui::TextStyle::Heading, egui::FontId::proportional(30.0));
        });
        let has_cjk_font = install_cjk_font(ctx);
        let settings = cc
            .storage
            .and_then(|s| eframe::get_value(s, "preferences"))
            .unwrap_or_default();
        Self::with_settings(settings, has_cjk_font)
    }

    fn with_settings(settings: Settings, has_cjk_font: bool) -> Self {
        let (sender, receiver) = mpsc::channel();
        Self {
            settings,
            selected_tags: std::collections::BTreeSet::new(),
            has_cjk_font,
            api_key: std::env::var("OPENAI_API_KEY").unwrap_or_default(),
            screen: Screen::Setup,
            run: None,
            live_connection: None,
            live_closing: false,
            live_ready: false,
            clock: TurnClock::default(),
            last_frame: Instant::now(),
            paused: false,
            ready: false,
            draft: String::new(),
            draft_wav: None,
            draft_pronunciation: None,
            draft_pronunciation_error: None,
            recording: None,
            recording_offset: Duration::ZERO,
            playback: None,
            audio_output: None,
            playback_starts_turn: false,
            recordings: Vec::new(),
            live_recordings: Vec::new(),
            recent_variations: Vec::new(),
            pending: None,
            failed_task: None,
            sender,
            receiver,
            next_id: 0,
            error: None,
            notice: None,
            show_translation: false,
            show_hint: false,
            focus_reply: false,
            export_path: "langout-session.json".into(),
            smoke_frames: std::env::args().any(|s| s == "--smoke-test").then_some(6),
        }
    }

    fn dispatch(&mut self, task: Task) {
        self.error = None;
        self.failed_task = None;
        self.ready = false;
        let settings = self
            .run
            .as_ref()
            .map(|r| r.settings.clone())
            .unwrap_or_else(|| self.settings.clone());
        let recording = if matches!(task, Task::FinishRecording) {
            self.recording.take()
        } else {
            None
        };
        let output = self.audio_output.clone();
        let recent_variations = self.recent_variations.clone();
        let run = self.run.clone();
        let key = self.api_key.clone();
        let sender = self.sender.clone();
        self.next_id += 1;
        let id = self.next_id;
        self.pending = Some(Pending {
            id,
            task: task.clone(),
        });
        let spawn = std::thread::Builder::new()
            .name("langout-provider".into())
            .spawn(move || {
                let result = (|| {
                    if settings.demo {
                        return match task {
                            Task::Prepare => demo::scene(&settings).map(Work::Scene),
                            Task::Reply => demo::partner(
                                &settings,
                                run.as_ref().ok_or("Missing session")?.exchanges.len(),
                            )
                            .map(Work::Partner),
                            _ => Err("This feature needs live mode and an API connection.".into()),
                        };
                    }
                    if matches!(task, Task::Microphone) {
                        return Recording::start(
                            settings.vad_threshold,
                            settings.utterance_silence_ms,
                        )
                        .map(Work::Microphone);
                    }
                    if matches!(task, Task::FinishRecording) {
                        return recording
                            .ok_or("Recording has already stopped. Please record again.")?
                            .finish()
                            .map(Work::Recorded);
                    }
                    if let Task::Play { wav, starts_turn } = task {
                        return Playback::start(wav, output).map(|playback| Work::Playback {
                            playback,
                            starts_turn,
                        });
                    }
                    if let Task::LivePronounce {
                        index,
                        wav,
                        transcript,
                        continue_review,
                    } = task
                    {
                        return Ok(Work::LivePronunciation {
                            index,
                            continue_review,
                            result: Provider::new(&settings, key).and_then(|provider| {
                                provider.live_pronunciation(&wav, &transcript)
                            }),
                        });
                    }
                    let provider = Provider::new(&settings, key)?;
                    match task {
                        Task::Prepare => provider.prepare(&recent_variations).map(Work::Scene),
                        Task::Reply => provider
                            .reply(run.as_ref().ok_or("Missing session")?)
                            .map(Work::Partner),
                        Task::Review => provider
                            .review(run.as_ref().ok_or("Missing session")?)
                            .map(Work::Review),
                        Task::Transcribe(wav) => provider.transcribe(wav).map(Work::Transcript),
                        Task::Pronounce {
                            index,
                            wav,
                            transcript,
                        } => Ok(Work::Pronunciation {
                            index,
                            result: provider.pronunciation(&wav, &transcript),
                        }),
                        Task::Speak(text) => provider
                            .speak(
                                &text,
                                run.as_ref().and_then(|r| r.scene.voice_profile.as_ref()),
                            )
                            .map(Work::Speech),
                        Task::Microphone
                        | Task::FinishRecording
                        | Task::Play { .. }
                        | Task::LivePronounce { .. } => {
                            unreachable!("local audio tasks return before provider initialization")
                        }
                    }
                })();
                let _ = sender.send((id, result));
            });
        if let Err(error) = spawn {
            self.failed_task = self.pending.take().map(|p| p.task);
            self.error = Some(format!("Could not start the provider worker: {error}"));
        }
    }

    fn poll(&mut self) {
        let live_events: Vec<_> = self
            .live_connection
            .as_ref()
            .map(|connection| connection.events.try_iter().collect())
            .unwrap_or_default();
        for event in live_events {
            self.apply_live(event);
        }
        while let Ok((id, result)) = self.receiver.try_recv() {
            if self.pending.as_ref().map(|p| p.id) != Some(id) {
                continue;
            }
            let pending = self.pending.take();
            match result {
                Err(error) => {
                    self.error = Some(error);
                    self.failed_task = pending.map(|p| p.task);
                }
                Ok(work) => self.apply(work),
            }
        }
    }

    fn apply(&mut self, work: Work) {
        match work {
            Work::Scene(scene) => {
                let mut settings = self.settings.clone();
                if settings.demo {
                    settings.input = InputMode::Text;
                    settings.speech_output = false;
                    settings.max_turns = 3;
                }
                if !scene.variables.is_empty() || scene.voice_profile.is_some() {
                    self.recent_variations.push(session::ScenarioVariation {
                        variables: scene.variables.clone(),
                        voice_profile: scene.voice_profile.clone(),
                    });
                    if self.recent_variations.len() > 6 {
                        self.recent_variations.remove(0);
                    }
                }
                self.run = Some(Run::new(settings, scene));
                self.recordings.clear();
                self.live_recordings.clear();
                self.screen = Screen::Brief;
            }
            Work::Partner(partner) => {
                let done = partner.done;
                if let Some(run) = &mut self.run {
                    run.current = partner;
                }
                if done {
                    self.finish();
                } else {
                    self.present_partner();
                }
            }
            Work::Review(review) => {
                if let Some(run) = &mut self.run {
                    run.review = Some(review);
                }
            }
            Work::LivePronunciation {
                index,
                result,
                continue_review,
            } => {
                let clip = self
                    .run
                    .as_mut()
                    .and_then(|r| r.live.as_mut())
                    .and_then(|t| t.pronunciation.get_mut(index))
                    .expect("live assessment belongs to a retained clip");
                match result {
                    Ok(assessment) => {
                        clip.assessment = Some(assessment);
                        clip.error = None;
                    }
                    Err(error) => {
                        clip.assessment = None;
                        clip.error = Some(error);
                    }
                }
                if continue_review {
                    if index + 1 < self.live_recordings.len() {
                        self.assess_live_clip(index + 1, true);
                    } else {
                        self.dispatch(Task::Review);
                    }
                }
            }
            Work::Recorded(clip) => {
                self.clock
                    .observe_voice(Some(self.recording_offset + clip.onset));
                self.draft_wav = Some(clip.wav.clone());
                self.dispatch(Task::Transcribe(clip.wav));
            }
            Work::Transcript(text) => {
                self.draft = text;
                if let Some(wav) = self.draft_wav.clone() {
                    self.dispatch(Task::Pronounce {
                        index: usize::MAX,
                        wav,
                        transcript: self.draft.clone(),
                    });
                }
            }
            Work::Pronunciation { index, result } => {
                if index == usize::MAX {
                    match result {
                        Ok(value) => self.draft_pronunciation = Some(value),
                        Err(error) => self.draft_pronunciation_error = Some(error),
                    }
                    self.ready = true;
                    let automatic = self.run.as_ref().is_some_and(|run| {
                        run.settings.input == InputMode::Voice && run.settings.auto_submit_speech
                    });
                    self.focus_reply = !automatic;
                    self.notice = if automatic {
                        None
                    } else {
                        Some("Check the transcript, then send your reply. Pronunciation uses the original recording.".into())
                    };
                } else if let Some(exchange) =
                    self.run.as_mut().and_then(|r| r.exchanges.get_mut(index))
                {
                    match result {
                        Ok(value) => {
                            exchange.pronunciation = Some(value);
                            exchange.pronunciation_error = None;
                        }
                        Err(error) => exchange.pronunciation_error = Some(error),
                    }
                }
            }
            Work::Speech(wav) => self.dispatch(Task::Play {
                wav,
                starts_turn: self.screen == Screen::Practice,
            }),
            Work::Microphone(recording) => {
                self.recording = Some(recording);
                self.recording_offset = self.clock.elapsed;
                self.last_frame = Instant::now();
                self.ready = true;
                self.error = None;
            }
            Work::Playback {
                playback,
                starts_turn,
            } => {
                self.audio_output = Some(playback.output());
                self.playback = Some(playback);
                self.playback_starts_turn = starts_turn;
            }
        }
    }

    fn apply_live(&mut self, event: live::Event) {
        match event {
            live::Event::Started => self.live_ready = true,
            live::Event::Fragment(fragment) => {
                if let Some(transcript) = self.run.as_mut().and_then(|r| r.live.as_mut()) {
                    transcript.fragments.push(fragment);
                }
            }
            live::Event::Finished {
                usage,
                error,
                recording,
            } => {
                self.live_connection = None;
                self.live_ready = false;
                self.live_closing = false;
                let mut notices: Vec<String> = error
                    .iter()
                    .map(|e| format!("{e} Available transcript fragments were kept for review."))
                    .collect();
                let recording = match recording {
                    Ok(recording) => recording,
                    Err(error) => {
                        notices.push(error);
                        audio::LiveRecording::default()
                    }
                };
                if let Some(run) = &mut self.run
                    && let Some(transcript) = &mut run.live
                {
                    transcript.finalized = error.is_none();
                    transcript.usage = usage;
                    run.exchanges = transcript.exchanges();
                    self.recordings = vec![None; run.exchanges.len()];
                    transcript.recording_truncated = recording.truncated;
                    transcript.pronunciation = recording
                        .clips
                        .iter()
                        .map(|clip| live::ClipAssessment {
                            start_seconds: clip.start_seconds,
                            end_seconds: clip.end_seconds,
                            assessment: None,
                            error: None,
                        })
                        .collect();
                }
                self.live_recordings = recording.clips.into_iter().map(|clip| clip.wav).collect();
                self.finish();
                if !notices.is_empty() {
                    self.notice = Some(notices.join(" "));
                }
            }
        }
    }

    fn prepare(&mut self) {
        match self.settings.validate() {
            Ok(()) => {
                self.run = None;
                self.recordings.clear();
                self.live_recordings.clear();
                self.notice = None;
                self.dispatch(Task::Prepare);
            }
            Err(error) => self.error = Some(error),
        }
    }

    fn present_partner(&mut self) {
        if self.run.as_ref().is_some_and(|r| r.live.is_some()) {
            self.live_ready = false;
            self.live_closing = false;
            let run = self.run.as_ref().expect("live session exists").clone();
            match live::Connection::start(run, self.api_key.clone()) {
                Ok(connection) => self.live_connection = Some(connection),
                Err(error) => self.error = Some(error),
            }
            return;
        }
        self.draft.clear();
        self.draft_wav = None;
        self.draft_pronunciation = None;
        self.draft_pronunciation_error = None;
        self.recording = None;
        self.clock = TurnClock::default();
        self.paused = false;
        self.ready = false;
        self.show_translation = false;
        self.show_hint = false;
        self.notice = None;
        let Some(run) = &self.run else {
            return;
        };
        if run.settings.speech_output && !run.settings.demo {
            self.dispatch(Task::Speak(run.current.text.clone()));
        } else {
            self.begin_reply();
        }
    }

    fn begin_reply(&mut self) {
        self.failed_task = None;
        self.error = None;
        self.playback = None;
        self.playback_starts_turn = false;
        self.ready = true;
        self.focus_reply = true;
        self.last_frame = Instant::now();
        let Some(run) = &self.run else {
            return;
        };
        if run.settings.input == InputMode::Voice && !run.settings.demo && self.draft_wav.is_none()
        {
            self.arm_microphone();
        }
    }

    fn arm_microphone(&mut self) {
        self.dispatch(Task::Microphone);
    }

    fn stop_recording(&mut self) {
        if let Some(recording) = &self.recording {
            if let Ok(status) = recording.status() {
                self.clock
                    .observe_voice(status.onset.map(|t| self.recording_offset + t));
            }
            self.dispatch(Task::FinishRecording);
        }
    }

    fn submit(&mut self, skipped: bool) {
        if self.pending.is_some() || self.paused || (!skipped && self.draft.trim().is_empty()) {
            return;
        }
        self.recording = None;
        self.playback = None;
        self.ready = false;
        let Some(run) = &mut self.run else {
            return;
        };
        let spoken = !skipped && self.draft_wav.is_some();
        run.exchanges.push(Exchange {
            partner: run.current.clone(),
            answer: if skipped {
                String::new()
            } else {
                self.draft.trim().into()
            },
            started_after: if skipped {
                None
            } else {
                self.clock.started_after
            },
            skipped,
            spoken,
            pronunciation: if skipped {
                None
            } else {
                self.draft_pronunciation.take()
            },
            pronunciation_error: if skipped {
                None
            } else {
                self.draft_pronunciation_error.take()
            },
        });
        self.recordings
            .push(if spoken { self.draft_wav.take() } else { None });
        self.draft.clear();
        if run.exchanges.len() >= run.settings.max_turns
            || (run.settings.demo && run.exchanges.len() == 3)
        {
            self.finish();
        } else {
            self.dispatch(Task::Reply);
        }
    }

    fn assess_live_clip(&mut self, index: usize, continue_review: bool) {
        let transcript = self
            .run
            .as_ref()
            .and_then(|r| r.live.as_ref())
            .expect("live session has a transcript");
        let text: String = transcript
            .fragments
            .iter()
            .filter(|fragment| fragment.speaker == live::Speaker::Learner)
            .map(|fragment| fragment.text.as_str())
            .collect();
        self.dispatch(Task::LivePronounce {
            index,
            wav: self.live_recordings[index].clone(),
            transcript: text,
            continue_review,
        });
    }

    fn finish(&mut self) {
        if let Some(connection) = &self.live_connection {
            if !self.live_closing {
                connection.finish();
                self.live_closing = true;
            }
            return;
        }
        self.recording = None;
        self.playback = None;
        self.ready = false;
        self.paused = false;
        self.screen = Screen::Review;
        self.draft.clear();
        self.draft_wav = None;
        self.draft_pronunciation = None;
        self.draft_pronunciation_error = None;
        self.failed_task = None;
        self.error = None;
        if self.run.as_ref().is_some_and(|r| !r.settings.demo) {
            if !self.live_recordings.is_empty() {
                self.assess_live_clip(0, true);
            } else {
                self.dispatch(Task::Review);
            }
        }
    }

    fn repeat_scene(&mut self) {
        let Some(run) = &self.run else {
            return;
        };
        let settings = run.settings.clone();
        let scene = run.scene.clone();
        self.reset();
        self.run = Some(Run::new(settings, scene));
        self.screen = Screen::Brief;
    }

    fn new_variation(&mut self) {
        let Some(run) = &self.run else {
            return;
        };
        self.settings = run.settings.clone();
        self.reset();
        self.prepare();
    }

    fn reset(&mut self) {
        self.live_connection = None;
        self.live_closing = false;
        self.live_ready = false;
        self.pending = None;
        self.failed_task = None;
        self.run = None;
        self.recording = None;
        self.playback = None;
        self.recordings.clear();
        self.live_recordings.clear();
        self.draft_wav = None;
        self.draft.clear();
        self.error = None;
        self.notice = None;
        self.ready = false;
        self.paused = false;
        self.screen = Screen::Setup;
    }

    fn tick(&mut self) {
        self.poll();
        let now = Instant::now();
        let delta = now.duration_since(self.last_frame);
        self.last_frame = now;
        if self.playback.as_ref().is_some_and(Playback::finished) {
            self.playback = None;
            if self.playback_starts_turn {
                self.begin_reply();
                return;
            }
        }
        if self.run.as_ref().is_some_and(|r| r.live.is_some()) {
            return;
        }
        if self.screen != Screen::Practice || self.paused || !self.ready || self.pending.is_some() {
            return;
        }
        if self.draft_wav.is_some()
            && self.run.as_ref().is_some_and(|run| {
                run.settings.input == InputMode::Voice && run.settings.auto_submit_speech
            })
        {
            self.submit(false);
            return;
        }
        self.clock.elapsed += delta;
        let mut recording_complete = false;
        if let Some(recording) = &self.recording {
            match recording.status() {
                Ok(status) => {
                    self.clock
                        .observe_voice(status.onset.map(|t| self.recording_offset + t));
                    if let Some(error) = status.error {
                        self.error = Some(error);
                        self.recording = None;
                        self.ready = false;
                        return;
                    }
                    recording_complete = status.complete;
                }
                Err(error) => {
                    self.error = Some(error);
                    self.recording = None;
                    self.ready = false;
                    return;
                }
            }
        }
        let voice_detection_pending = self.recording.is_some();
        if let Some(run) = &self.run
            && run.settings.auto_skip
            && if voice_detection_pending {
                self.clock
                    .speech_deadline_expired(run.settings.deadline, audio::VAD_START_GRACE)
            } else {
                self.clock.expired(run.settings.deadline)
            }
        {
            self.notice = Some("Response deadline passed; the unanswered turn was skipped.".into());
            self.submit(true);
            return;
        }
        if recording_complete {
            self.stop_recording();
        }
    }
}

impl eframe::App for Langout {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.tick();
        self.render(ui);
        if self.pending.is_some() || self.playback.is_some() || self.screen == Screen::Practice {
            ui.ctx().request_repaint_after(Duration::from_millis(50));
        }
        if let Some(frames) = &mut self.smoke_frames {
            *frames -= 1;
            if *frames == 0 {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            } else {
                ui.ctx().request_repaint();
            }
        }
    }
    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        if self.smoke_frames.is_none() {
            eframe::set_value(storage, "preferences", &self.settings);
        }
    }
}

fn export_session(run: &Run, path: &str) -> Result<(), String> {
    use std::io::Write;
    let bytes =
        serde_json::to_vec_pretty(run).map_err(|e| format!("Could not encode the session: {e}"))?;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|e| {
            format!(
                "Could not create export: {e}. Choose a new filename; existing files are preserved."
            )
        })?;
    file.write_all(&bytes)
        .map_err(|e| format!("Could not write export: {e}"))
}
/// Egui's bundled fonts omit Japanese. Use an installed font rather than shipping
/// an unlicensed copy; LANGOUT_FONT makes the fallback portable across systems.
fn install_cjk_font(ctx: &egui::Context) -> bool {
    let mut paths = Vec::new();
    if let Some(path) = std::env::var_os("LANGOUT_FONT") {
        paths.push(std::path::PathBuf::from(path));
    }
    paths.extend(
        [
            "/usr/share/fonts/google-droid-sans-fonts/DroidSansFallbackFull.ttf",
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
            "/System/Library/Fonts/ヒラギノ角ゴシック W3.ttc",
            "C:\\Windows\\Fonts\\YuGothR.ttc",
        ]
        .map(std::path::PathBuf::from),
    );
    for path in paths {
        if let Ok(bytes) = std::fs::read(path) {
            let mut fonts = egui::FontDefinitions::default();
            fonts
                .font_data
                .insert("cjk".into(), egui::FontData::from_owned(bytes).into());
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .push("cjk".into());
            ctx.set_fonts(fonts);
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn demo_app() -> Langout {
        Langout::with_settings(
            Settings {
                demo: true,
                target: "French".into(),
                ..Settings::default()
            },
            false,
        )
    }

    fn complete_job(app: &mut Langout) {
        let (id, result) = app
            .receiver
            .recv_timeout(Duration::from_secs(5))
            .expect("local demo worker completes");
        assert_eq!(app.pending.as_ref().map(|p| p.id), Some(id));
        app.pending = None;
        app.apply(result.expect("valid demo task"));
    }

    /// The offline demo must remain usable without a key and must never open the
    /// microphone, even when voice settings were retained from a live session.
    #[test]
    fn offline_flow_finishes_three_turns_without_inventing_a_grade() {
        let mut app = demo_app();
        app.settings.input = InputMode::Voice;
        app.settings.speech_output = true;
        app.api_key.clear();
        app.prepare();
        complete_job(&mut app);
        assert!(app.screen == Screen::Brief);
        app.screen = Screen::Practice;
        app.present_partner();
        assert!(app.pending.is_none());
        assert!(app.recording.is_none());
        for i in 0..3 {
            app.clock.elapsed = Duration::from_secs(2);
            app.clock.observe_text("Bonjour");
            app.draft = "Bonjour".into();
            app.submit(false);
            if i < 2 {
                complete_job(&mut app);
            }
        }
        assert!(app.screen == Screen::Review);
        let run = app.run.as_ref().expect("finished session");
        assert_eq!(run.exchanges.len(), 3);
        assert_eq!(run.on_time(), 3);
        assert!(run.review.is_none());
        assert!(app.pending.is_none());
    }

    /// Waiting for the partner and pausing are not learner thinking time. A real
    /// unanswered deadline consumes just one turn and resets the next turn clock.
    #[test]
    fn timer_excludes_waits_and_pauses_and_timeout_advances_once() {
        let mut app = demo_app();
        app.prepare();
        complete_job(&mut app);
        app.screen = Screen::Practice;
        app.present_partner();
        app.clock.elapsed = Duration::from_secs(2);
        app.paused = true;
        app.last_frame = Instant::now() - Duration::from_secs(30);
        app.tick();
        assert_eq!(app.clock.elapsed, Duration::from_secs(2));
        app.paused = false;
        app.ready = false;
        app.last_frame = Instant::now() - Duration::from_secs(30);
        app.tick();
        assert_eq!(app.clock.elapsed, Duration::from_secs(2));
        app.ready = true;
        app.clock.elapsed = Duration::from_secs(app.settings.deadline);
        app.last_frame = Instant::now();
        app.tick();
        assert_eq!(app.run.as_ref().expect("session").exchanges.len(), 1);
        assert!(app.run.as_ref().expect("session").exchanges[0].skipped);
        complete_job(&mut app);
        assert_eq!(app.clock.elapsed, Duration::ZERO);
        assert_eq!(app.clock.started_after, None);
    }

    /// A cancelled request can finish after the next request; its response must
    /// not replace the new session. The current response must still be accepted.
    #[test]
    fn late_cancelled_responses_cannot_replace_current_session() {
        let mut app = demo_app();
        app.pending = Some(Pending {
            id: 2,
            task: Task::Prepare,
        });
        let mut old = demo::scene(&app.settings).expect("scene");
        old.title = "Old scene".into();
        let mut current = old.clone();
        current.title = "Current scene".into();
        app.sender
            .send((1, Ok(Work::Scene(old))))
            .expect("stale response queued");
        app.poll();
        assert!(app.run.is_none());
        assert_eq!(app.pending.as_ref().map(|p| p.id), Some(2));
        app.sender
            .send((2, Ok(Work::Scene(current))))
            .expect("current response queued");
        app.poll();
        assert_eq!(
            app.run.as_ref().expect("current scene").scene.title,
            "Current scene"
        );
    }

    /// The main pane is a vertical document beside the sidebar. This catches the
    /// observed inherited-horizontal-layout bug while allowing spacing/font edits.
    #[test]
    fn setup_heading_and_fields_are_stacked_inside_the_viewport() {
        for width in [860.0, 1180.0] {
            let mut app = demo_app();
            let ctx = egui::Context::default();
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 900.0),
                )),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| app.render(ui));
            output.textures_delta.clear();
            let texts: Vec<_> = output
                .shapes
                .iter()
                .filter_map(|shape| {
                    if let egui::epaint::Shape::Text(text) = &shape.shape {
                        Some((text.galley.text(), text.pos, text.galley.size()))
                    } else {
                        None
                    }
                })
                .collect();
            let find = |needle: &str| {
                *texts
                    .iter()
                    .find(|(text, _, _)| *text == needle)
                    .expect("expected setup content rendered")
            };
            let (_, kicker, _) = find("01 / MAKE IT YOURS");
            let (_, heading, size) = find("Real situations. Your words.");
            let (_, field, _) = find("Target language");
            assert!(heading.y > kicker.y);
            assert!(field.y > heading.y + size.y);
            assert!(heading.x + size.x <= width);
        }
    }

    /// Exporting must preserve an existing file and omit credentials/raw audio.
    /// Export paths are user-selected and JSON roundtrips preserve the assessment.
    #[test]
    fn session_export_preserves_files_and_contains_no_secret_or_audio() {
        let app = demo_app();
        let scene = demo::scene(&app.settings).expect("demo scene");
        let run = Run::new(app.settings.clone(), scene);
        let path =
            std::env::temp_dir().join(format!("langout-export-test-{}.json", std::process::id()));
        let path_str = path.to_str().expect("test path is UTF-8");
        export_session(&run, path_str).expect("create fresh export");
        let bytes = std::fs::read(&path).expect("read export");
        let saved: Run = serde_json::from_slice(&bytes).expect("read exported session");
        assert_eq!(saved.scene.title, run.scene.title);
        assert!(!String::from_utf8_lossy(&bytes).contains("api_key"));
        assert!(!String::from_utf8_lossy(&bytes).contains("draft_wav"));
        assert!(export_session(&run, path_str).is_err());
        assert_eq!(std::fs::read(&path).expect("existing export"), bytes);
        std::fs::remove_file(path).expect("remove test export");
    }

    /// Trimming a recording must not reset or move the measured speech onset.
    /// A completed capture starts transcription without doing network work on the UI.
    #[test]
    fn finalised_clip_preserves_the_original_response_onset() {
        let mut app = demo_app();
        app.recording_offset = Duration::from_millis(250);
        app.clock.elapsed = Duration::from_secs(8);
        let wav = include_bytes!("../tests/fixtures/speech.wav").to_vec();
        app.apply(Work::Recorded(audio::RecordedClip {
            wav: wav.clone(),
            onset: Duration::from_millis(1750),
        }));
        assert_eq!(app.clock.started_after, Some(Duration::from_secs(2)));
        assert_eq!(app.draft_wav, Some(wav));
        assert!(matches!(
            app.pending.as_ref().map(|p| &p.task),
            Some(Task::Transcribe(_))
        ));
    }

    fn transcribed_voice_reply(automatic: bool) -> Langout {
        let mut app = demo_app();
        let scene = demo::scene(&app.settings).expect("French scenario fixture");
        // State-transition tests need no paid API access: the next request will
        // fail credential validation before it can contact the remote provider.
        let settings = Settings {
            demo: false,
            input: InputMode::Voice,
            auto_submit_speech: automatic,
            base_url: "https://api.openai.com/v1".into(),
            ..app.settings.clone()
        };
        app.api_key.clear();
        app.run = Some(Run::new(settings, scene));
        app.screen = Screen::Practice;
        app.draft = "Je suis allergique au gluten.".into();
        app.draft_wav = Some(include_bytes!("../tests/fixtures/speech.wav").to_vec());
        app.clock.started_after = Some(Duration::from_secs(2));
        app
    }

    /// An opted-in spoken reply advances without Send, preserving its transcript,
    /// recording and onset. Optional pronunciation failures must not block it.
    #[test]
    fn automatic_speech_submission_preserves_the_completed_reply() {
        for result in [
            Ok(Pronunciation {
                score: Some(80),
                feedback: "Clear speech".into(),
                practice: vec![],
            }),
            Err("Pronunciation service unavailable".into()),
        ] {
            let expected_error = result.as_ref().err().cloned();
            let mut app = transcribed_voice_reply(true);
            let wav = app.draft_wav.clone();
            app.apply(Work::Pronunciation {
                index: usize::MAX,
                result,
            });
            app.tick();
            let run = app.run.as_ref().expect("active conversation");
            assert_eq!(run.exchanges.len(), 1);
            let answer = &run.exchanges[0];
            assert_eq!(answer.answer, "Je suis allergique au gluten.");
            assert!(answer.spoken);
            assert_eq!(answer.started_after, Some(Duration::from_secs(2)));
            assert_eq!(answer.pronunciation_error, expected_error);
            if expected_error.is_none() {
                assert_eq!(
                    answer
                        .pronunciation
                        .as_ref()
                        .expect("speech feedback")
                        .score,
                    Some(80)
                );
            }
            assert_eq!(app.recordings[0], wav);
            assert!(matches!(
                app.pending.as_ref().map(|p| &p.task),
                Some(Task::Reply)
            ));
            app.tick();
            assert_eq!(app.run.as_ref().expect("conversation").exchanges.len(), 1);
        }
    }

    /// Opting out retains transcript editing; enabling speech automation must not
    /// turn ordinary typed replies into automatically sent messages.
    #[test]
    fn manual_and_typed_replies_still_wait_for_send() {
        let mut manual = transcribed_voice_reply(false);
        manual.apply(Work::Pronunciation {
            index: usize::MAX,
            result: Err("Assessment unavailable".into()),
        });
        manual.tick();
        assert!(
            manual
                .run
                .as_ref()
                .expect("manual session")
                .exchanges
                .is_empty()
        );
        assert_eq!(manual.draft, "Je suis allergique au gluten.");
        assert!(manual.ready);
        assert!(manual.pending.is_none());

        let mut typed = transcribed_voice_reply(true);
        typed.run.as_mut().expect("typed session").settings.input = InputMode::Text;
        typed.draft_wav = None;
        typed.ready = true;
        typed.tick();
        assert!(
            typed
                .run
                .as_ref()
                .expect("typed session")
                .exchanges
                .is_empty()
        );
        assert_eq!(typed.draft, "Je suis allergique au gluten.");
        assert!(typed.pending.is_none());
    }

    /// Retrying is a repeat of the same exercise; a new variation retains the
    /// template and recent-choice history but asks the planner for new choices.
    #[test]
    fn repeat_and_new_variation_have_distinct_session_semantics() {
        let mut app = demo_app();
        app.settings.demo = false;
        app.settings.speech_output = true;
        app.settings.scenario = crate::scenario::RESTAURANT.into();
        app.settings.base_url = "https://api.openai.com/v1".into();
        app.api_key.clear();
        let variables = std::collections::BTreeMap::from([
            ("ALLERGY".into(), "milk".into()),
            ("RESTAURANT_TYPE".into(), "French".into()),
        ]);
        let profile = session::VoiceProfile {
            voice: "onyx".into(),
            age_impression: session::AgeImpression::OlderAdult,
            gender_presentation: session::GenderPresentation::Masculine,
            delivery: "Measured and warm".into(),
        };
        let scene = Scene { title:"Dinner out".into(), brief_native:"You have a milk allergy. Explain it, ask about suitable food and order.".into(),
            brief_target:"Vous avez une allergie au lait. Expliquez-la et passez commande après avoir posé vos questions.".into(),
            partner_context:"You are a waiter. Soup contains milk; salad contains vegetables and olive oil.".into(),
            resolved_scenario:crate::scenario::resolve(&app.settings.scenario,&variables).expect("resolved template"),variables:variables.clone(),voice_profile:Some(profile),
            goals:vec!["Explain your milk allergy".into(),"Ask about dishes".into(),"Order a dish".into()],
            opening:Partner { text:"Bonsoir.".into(),translation:"Good evening.".into(),hint:"Bonsoir.".into(),completed_goals:vec![],done:false } };
        app.apply(Work::Scene(scene));
        let selected = serde_json::to_value(&app.run.as_ref().expect("prepared session").scene)
            .expect("selected variation");
        assert_eq!(app.recent_variations.len(), 1);
        app.screen = Screen::Review;
        app.repeat_scene();
        assert!(app.screen == Screen::Brief);
        assert_eq!(
            serde_json::to_value(&app.run.as_ref().expect("repeated session").scene)
                .expect("repeated details"),
            selected
        );
        assert_eq!(app.recent_variations.len(), 1);
        assert!(app.pending.is_none());
        app.new_variation();
        assert!(app.screen == Screen::Setup);
        assert!(app.run.is_none());
        assert_eq!(app.settings.scenario, crate::scenario::RESTAURANT);
        assert_eq!(app.recent_variations[0].variables, variables);
        assert!(matches!(
            app.pending.as_ref().map(|p| &p.task),
            Some(Task::Prepare)
        ));
    }

    /// Hiding live captions is a display preference, not permission to discard
    /// either speaker's transcript. The retrospective must show both, and live
    /// mode must not invoke standard-mode skip/VAD/transcription jobs.
    #[test]
    fn live_caption_visibility_preserves_the_retrospective_and_bypasses_turn_jobs() {
        let mut app = demo_app();
        let scene = demo::scene(&app.settings).expect("French scenario");
        app.settings.demo = false;
        app.settings.live_voice = true;
        app.settings.show_live_transcripts = false;
        app.settings.base_url = "https://api.openai.com/v1".into();
        app.api_key.clear();
        app.run = Some(Run::new(app.settings.clone(), scene));
        app.screen = Screen::Practice;
        app.ready = true;
        app.clock.elapsed = Duration::from_secs(200);
        for (speaker, text, start_ms, end_ms) in [
            (live::Speaker::Partner, "CAPTION_PARTNER_ß", 100.0, 700.0),
            (live::Speaker::Learner, "CAPTION_LEARNER_é", 800.0, 1700.0),
        ] {
            app.apply_live(live::Event::Fragment(live::Fragment {
                speaker,
                text: text.into(),
                start_ms,
                end_ms,
            }));
        }
        app.tick();
        assert!(app.pending.is_none());
        assert!(app.recording.is_none());
        assert_eq!(app.clock.elapsed, Duration::from_secs(200));
        let rendered = |app: &mut Langout| {
            let ctx = egui::Context::default();
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1400.0, 1800.0),
                    )),
                    ..Default::default()
                },
                |ui| app.render(ui),
            );
            output.textures_delta.clear();
            output
                .shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    egui::epaint::Shape::Text(text) => Some(text.galley.text().to_owned()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join("\n")
        };
        assert!(!rendered(&mut app).contains("CAPTION_"));
        app.run
            .as_mut()
            .expect("live session")
            .settings
            .show_live_transcripts = true;
        let visible = rendered(&mut app);
        assert!(visible.contains("CAPTION_PARTNER_ß"));
        assert!(visible.contains("CAPTION_LEARNER_é"));
        app.run
            .as_mut()
            .expect("live session")
            .settings
            .show_live_transcripts = false;
        app.apply_live(live::Event::Finished {
            usage: None,
            error: Some("connection interrupted".into()),
            recording: Ok(audio::LiveRecording::default()),
        });
        assert!(app.screen == Screen::Review);
        let run = app.run.as_ref().expect("retained session");
        assert!(!run.live.as_ref().expect("retained transcript").finalized);
        assert_eq!(
            run.live
                .as_ref()
                .expect("retained transcript")
                .fragments
                .len(),
            2
        );
        assert_eq!(run.exchanges[0].answer, "CAPTION_LEARNER_é");
        let retrospective = rendered(&mut app);
        assert!(retrospective.contains("CAPTION_PARTNER_ß"));
        assert!(retrospective.contains("CAPTION_LEARNER_é"));
        assert!(retrospective.contains("transcript may be incomplete"));
    }

    /// Pronunciation runs only after Live finishes. A failed clip must not lose
    /// its recording or block later clips and grammar review. Retrying a clip
    /// must preserve earlier feedback and not start another language review.
    #[test]
    fn live_pronunciation_reviews_recordings_after_finish_and_retains_them_for_retry() {
        let mut app = demo_app();
        let scene = demo::scene(&app.settings).expect("scenario fixture");
        app.settings.demo = false;
        app.settings.live_voice = true;
        app.settings.base_url = "https://api.openai.com/v1".into();
        app.api_key.clear(); // Worker jobs fail locally before any network request.
        app.run = Some(Run::new(app.settings.clone(), scene));
        app.screen = Screen::Practice;
        app.apply_live(live::Event::Fragment(live::Fragment {
            speaker: live::Speaker::Learner,
            text: "Bonjour".into(),
            start_ms: 0.0,
            end_ms: 0.125,
        }));
        app.apply_live(live::Event::Fragment(live::Fragment {
            speaker: live::Speaker::Partner,
            text: "PRIVATE_PARTNER_TEXT".into(),
            start_ms: 1.0,
            end_ms: 2.0,
        }));
        assert!(
            app.pending.is_none(),
            "do not interrupt the live conversation"
        );
        let mut capture = audio::LiveCapture::default();
        capture.push(&[0, 0, 0, 64]);
        let mut recording = capture.finish().expect("retained PCM");
        let first = &recording.clips[0];
        let original_wav = first.wav.clone();
        recording.clips.push(audio::LiveClip {
            wav: original_wav.clone(),
            start_seconds: first.end_seconds,
            end_seconds: first.end_seconds * 2.0,
        });
        app.apply_live(live::Event::Finished {
            usage: Some(serde_json::json!({})),
            error: None,
            recording: Ok(recording),
        });
        assert!(app.screen == Screen::Review);
        assert!(
            matches!(&app.pending.as_ref().expect("automatic assessment").task,Task::LivePronounce {index:0,transcript,continue_review:true,..} if transcript=="Bonjour")
        );
        app.pending = None;
        app.apply(Work::LivePronunciation {
            index: 0,
            result: Err("temporary provider error".into()),
            continue_review: true,
        });
        assert!(matches!(
            app.pending.as_ref().map(|p| &p.task),
            Some(Task::LivePronounce { index: 1, .. })
        ));
        app.pending = None;
        app.apply(Work::LivePronunciation {
            index: 1,
            result: Ok(Pronunciation {
                score: Some(81),
                feedback: "Audible consonants.".into(),
                practice: vec!["Practise the vowel.".into()],
            }),
            continue_review: true,
        });
        assert!(matches!(
            app.pending.as_ref().map(|p| &p.task),
            Some(Task::Review)
        ));
        assert_eq!(
            app.live_recordings,
            vec![original_wav.clone(), original_wav]
        );
        let clips = &app
            .run
            .as_ref()
            .expect("retrospective")
            .live
            .as_ref()
            .expect("live transcript")
            .pronunciation;
        assert!(
            clips[0]
                .error
                .as_ref()
                .expect("saved failure")
                .contains("provider error")
        );
        assert_eq!(
            clips[1]
                .assessment
                .as_ref()
                .expect("second assessment")
                .score,
            Some(81)
        );
        app.pending = None;
        app.assess_live_clip(0, false);
        assert!(matches!(
            app.pending.as_ref().map(|p| &p.task),
            Some(Task::LivePronounce {
                index: 0,
                continue_review: false,
                ..
            })
        ));
        app.pending = None;
        app.apply(Work::LivePronunciation {
            index: 0,
            result: Ok(Pronunciation {
                score: None,
                feedback: "No clear speech in this excerpt.".into(),
                practice: vec![],
            }),
            continue_review: false,
        });
        assert!(
            app.pending.is_none(),
            "retry does not repeat grammar review"
        );
        let run = app.run.as_ref().expect("retained session");
        let clips = &run.live.as_ref().expect("transcript").pronunciation;
        assert!(clips[0].error.is_none());
        assert_eq!(
            clips[0]
                .assessment
                .as_ref()
                .expect("honest unscorable result")
                .score,
            None
        );
        assert_eq!(
            clips[1]
                .assessment
                .as_ref()
                .expect("preserved result")
                .score,
            Some(81)
        );
        let export = serde_json::to_string(run).expect("exportable session");
        assert!(export.contains("Audible consonants."));
        assert!(
            !export.contains("[82,73,70,70"),
            "raw WAV must not enter exports"
        );
        app.repeat_scene();
        assert!(app.live_recordings.is_empty());
        assert!(
            app.run
                .as_ref()
                .expect("repeated scene")
                .live
                .as_ref()
                .expect("new transcript")
                .pronunciation
                .is_empty()
        );
    }

    /// Replaying a retained recording in Live review must release the finished
    /// player so Hear my recording becomes usable again. Silent real-device
    /// playback checks the application/device boundary without a microphone.
    #[test]
    #[ignore = "requires a working default audio output device"]
    fn live_review_releases_finished_recording_playback() {
        let mut app = demo_app();
        let scene = demo::scene(&app.settings).expect("scenario fixture");
        app.settings.demo = false;
        app.settings.live_voice = true;
        app.run = Some(Run::new(app.settings.clone(), scene));
        app.screen = Screen::Review;
        let mut capture = audio::LiveCapture::default();
        capture.push(&vec![0; 3200]);
        let wav = capture
            .finish()
            .expect("silent recording")
            .clips
            .remove(0)
            .wav;
        let playback = Playback::start(wav, None).expect("real default output device");
        app.apply(Work::Playback {
            playback,
            starts_turn: false,
        });
        let deadline = Instant::now() + Duration::from_secs(3);
        while !app.playback.as_ref().expect("owned playback").finished() {
            assert!(
                Instant::now() < deadline,
                "silent playback finishes promptly"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        app.tick();
        assert!(
            app.playback.is_none(),
            "finished replay must release its player"
        );
        assert!(
            app.audio_output.is_some(),
            "keep the device open for later replay"
        );
        assert!(
            app.pending.is_none(),
            "replay does not make a provider call"
        );
    }
}
