use crate::scenario::{ROLEPLAYS, TAGS};
use crate::{ACCENT, InputMode, Langout, MUTED, PAPER, Screen, Task, export_session};
use eframe::egui::{self, Color32, RichText};
use std::time::Instant;

impl Langout {
    fn sidebar(&mut self, ui: &mut egui::Ui) {
        ui.label(RichText::new("langout.").size(34.0).strong().color(ACCENT));
        ui.label(RichText::new("Find your words.\nThen make them yours.").color(MUTED));
        ui.add_space(18.0);
        let stage = match self.screen {
            Screen::Setup => "01  Set up",
            Screen::Brief => "02  Get ready",
            Screen::Practice => "03  Conversation",
            Screen::Review => "04  Reflect",
        };
        ui.label(RichText::new(stage).strong().color(ACCENT));
        if let Some(run) = &self.run {
            ui.label(format!(
                "{} to {}",
                run.settings.native, run.settings.target
            ));
            ui.label(&run.settings.level);
            if run.live.is_some() {
                ui.label("GPT-Live · continuous conversation");
            } else {
                ui.label(format!(
                    "{}s to start · up to {} turns",
                    run.settings.deadline, run.settings.max_turns
                ));
            }
            ui.separator();
            ui.label(RichText::new("YOUR MISSION").small().strong().color(MUTED));
            for (i, goal) in run.scene.goals.iter().enumerate() {
                let met = run
                    .review
                    .as_ref()
                    .map(|r| r.goals.iter().any(|g| g.goal_index == i && g.met))
                    .unwrap_or_else(|| run.current.completed_goals.contains(&i));
                ui.label(
                    RichText::new(format!("{}  {goal}", if met { "[x]" } else { "[ ]" }))
                        .color(if met { ACCENT } else { MUTED }),
                );
            }
            if !run.settings.demo {
                ui.label(RichText::new(if run.live.is_some() { "Goals are assessed in the retrospective." } else { "Goal progress is an AI estimate; the final review checks the whole transcript." }).small().color(MUTED));
            }
        }
        ui.add_space(16.0);
        egui::CollapsingHeader::new("Connection settings")
            .default_open(self.screen == Screen::Setup && self.api_key.is_empty())
            .show(ui, |ui| {
                ui.label("API key");
                ui.add(
                    egui::TextEdit::singleline(&mut self.api_key)
                        .password(true)
                        .desired_width(210.0)
                        .hint_text("OPENAI_API_KEY or paste here"),
                );
                ui.label(
                    RichText::new("Kept in memory; never saved in preferences or exports.")
                        .small()
                        .color(MUTED),
                );
                ui.add_enabled_ui(self.pending.is_none(), |ui| {
                    ui.label("API base URL (includes /v1)");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.settings.base_url)
                            .desired_width(210.0),
                    );
                    ui.label("Chat model");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.settings.chat_model)
                            .desired_width(210.0),
                    );
                    ui.label("Audio model · pronunciation");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.settings.audio_model)
                            .desired_width(210.0),
                    );
                    ui.label("Speech synthesis model");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.settings.tts_model)
                            .desired_width(210.0),
                    );
                    ui.label("Transcription model");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.settings.transcription_model)
                            .desired_width(210.0),
                    );
                    ui.add_enabled_ui(self.live_connection.is_none(), |ui| {
                        ui.label("GPT-Live model");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.settings.live_model)
                                .desired_width(210.0),
                        );
                        ui.label("GPT-Live voice (automatic profiles off)");
                        egui::ComboBox::from_id_salt("live_voice")
                            .selected_text(&self.settings.live_voice_name)
                            .show_ui(ui, |ui| {
                                for &voice in crate::live::VOICES {
                                    ui.selectable_value(
                                        &mut self.settings.live_voice_name,
                                        voice.into(),
                                        voice,
                                    );
                                }
                            });
                    });
                    ui.label("Fixed voice (when automatic profiles are off)");
                    ui.add_enabled_ui(!self.settings.auto_voice_profile, |ui| {
                        egui::ComboBox::from_id_salt("voice")
                            .selected_text(&self.settings.voice)
                            .show_ui(ui, |ui| {
                                for &voice in crate::session::VOICES {
                                    ui.selectable_value(
                                        &mut self.settings.voice,
                                        voice.into(),
                                        voice,
                                    );
                                }
                            });
                    });
                    if self.run.is_some() && ui.button("Apply connection settings").clicked() {
                        if let Some(run) = &mut self.run {
                            run.settings.base_url.clone_from(&self.settings.base_url);
                            run.settings
                                .chat_model
                                .clone_from(&self.settings.chat_model);
                            run.settings
                                .audio_model
                                .clone_from(&self.settings.audio_model);
                            run.settings
                                .transcription_model
                                .clone_from(&self.settings.transcription_model);
                            run.settings.tts_model.clone_from(&self.settings.tts_model);
                            run.settings.voice.clone_from(&self.settings.voice);
                            run.settings
                                .live_model
                                .clone_from(&self.settings.live_model);
                            run.settings
                                .live_voice_name
                                .clone_from(&self.settings.live_voice_name);
                        }
                        self.notice = Some(
                            "Connection settings updated. You can retry the failed request.".into(),
                        );
                    }
                });
            });
        ui.add_space(10.0);
        ui.separator();
        let demo = self
            .run
            .as_ref()
            .map(|r| r.settings.demo)
            .unwrap_or(self.settings.demo);
        ui.label(
            RichText::new(if demo {
                "OFFLINE DEMO"
            } else {
                "LIVE PRACTICE"
            })
            .small()
            .strong()
            .color(ACCENT),
        );
        ui.label(RichText::new(if demo {
            "Scripted replies only. No AI assessment, microphone, or network calls."
        } else {
            "Scenario and conversation text go to your configured provider. Voice modes also send microphone audio; GPT-Live streams continuously while connected. API usage is billed by your provider."
        }).small().color(MUTED));
        ui.label(RichText::new("Partner audio is AI-generated. Recordings stay in memory until you leave the session; exports contain text and reviews only.").small().color(MUTED));
        if !self.has_cjk_font {
            ui.label(RichText::new("For Japanese or Chinese glyphs, set LANGOUT_FONT to a suitable font file if characters are missing.").small().color(MUTED));
        }
    }

    fn setup(&mut self, ui: &mut egui::Ui) {
        ui.label(
            RichText::new("01 / MAKE IT YOURS")
                .small()
                .strong()
                .color(ACCENT),
        );
        ui.heading("Real situations. Your words.");
        ui.label(
            RichText::new("Practise producing language when the moment calls for it.").color(MUTED),
        );
        ui.add_space(12.0);
        ui.add_enabled_ui(self.pending.is_none(), |ui| {
            card().show(ui, |ui| {
                full_width(ui);
                ui.columns(2, |columns| {
                    columns[0].label("Target language");
                    columns[0].add(egui::TextEdit::singleline(&mut self.settings.target).desired_width(f32::INFINITY));
                    columns[1].label("Native language");
                    columns[1].add(egui::TextEdit::singleline(&mut self.settings.native).desired_width(f32::INFINITY));
                });
                ui.horizontal_wrapped(|ui| {
                    for language in ["Japanese", "Spanish", "French", "German", "Italian", "Dutch"] {
                        if ui.small_button(language).clicked() { self.settings.target = language.into(); }
                    }
                });
                ui.label("Comfort level");
                egui::ComboBox::from_id_salt("level").selected_text(&self.settings.level).show_ui(ui, |ui| {
                    for level in ["A1 · beginner", "A2 · elementary", "B1 · intermediate", "B2 · upper intermediate", "C1 · advanced"] {
                        ui.selectable_value(&mut self.settings.level, level.into(), level);
                    }
                });
            });
            card().show(ui, |ui| {
                full_width(ui);
                ui.label(RichText::new("Choose a roleplay").strong());
                ui.horizontal_wrapped(|ui| {
                    if ui.add(egui::Button::new("All roleplays").selected(self.selected_tags.is_empty()).min_size(egui::vec2(0.0,40.0))).clicked() { self.selected_tags.clear(); }
                    for &tag in TAGS {
                        let selected = self.selected_tags.contains(tag);
                        if ui.add(egui::Button::new(tag).selected(selected).min_size(egui::vec2(0.0,40.0))).clicked() {
                            if selected { self.selected_tags.remove(tag); }
                            else { self.selected_tags.insert(tag.into()); }
                        }
                    }
                });
                let matching: Vec<_> = ROLEPLAYS.iter().filter(|r|r.matches_tags(&self.selected_tags)).collect();
                ui.label(RichText::new(format!("{} roleplays · matches all selected tags",matching.len())).small().color(MUTED));
                egui::ScrollArea::vertical().id_salt("roleplay_catalogue").max_height(240.0).show(ui, |ui| {
                    for roleplay in &matching {
                        let available = !self.settings.demo || matches!(roleplay.id,"restaurant" | "hotel");
                        if ui.add_enabled(available, egui::Button::new(roleplay.title)
                            .selected(self.settings.scenario == roleplay.template)
                            .min_size(egui::vec2(ui.available_width(),40.0))).clicked() {
                            self.settings.scenario = roleplay.template.into();
                        }
                        ui.label(RichText::new(roleplay.tags.join(" · ")).small().color(MUTED));
                    }
                    if matching.is_empty() { ui.label("No roleplays match all these tags. Clear a tag or choose All roleplays."); }
                });
                ui.label(RichText::new("Edit the scenario or write your own").strong());
                ui.add(egui::TextEdit::multiline(&mut self.settings.scenario).desired_width(f32::INFINITY).desired_rows(4)
                    .hint_text("Describe a situation, facts you need to know, and what you need to achieve…"));
                ui.label(RichText::new("Use placeholders such as {ALLERGY} or {BOOKING_PROBLEM}. Preparing a new variation chooses concrete details; fixed facts stay fixed.").small().color(MUTED));
                ui.checkbox(&mut self.settings.target_brief, "Read the brief in my target language");
                ui.label(RichText::new("Preparing creates a brief with concrete conversation goals for this variation.").small().color(MUTED));
            });
            card().show(ui, |ui| {
                full_width(ui);
                ui.add_enabled_ui(!self.settings.demo, |ui| {
                    ui.checkbox(&mut self.settings.live_voice,"Use GPT-Live speech-to-speech");
                });
                if self.settings.live_voice && !self.settings.demo {
                    ui.checkbox(&mut self.settings.show_live_transcripts,"Show both speakers’ transcripts live");
                    ui.checkbox(&mut self.settings.auto_voice_profile,"Choose a partner voice profile for each new variation");
                    ui.label(RichText::new("Continuous microphone streaming and partner audio. Your microphone recording stays in memory for pronunciation feedback after you finish. Use headphones to avoid speaker echo. Transcripts are always kept for the retrospective. Finish manually; turn deadlines, automatic skips and recording controls apply to standard mode.").small().color(MUTED));
                }
                ui.checkbox(&mut self.settings.demo, "Try the offline scripted demo");
                if !self.settings.live_voice || self.settings.demo {
                ui.label(RichText::new("Choose your pace").strong());
                ui.horizontal(|ui| {
                    ui.label("Time to begin each reply");
                    ui.add(egui::Slider::new(&mut self.settings.deadline, 3..=120).suffix(" s"));
                });
                ui.horizontal(|ui| {
                    ui.label("Conversation limit");
                    ui.add(egui::Slider::new(&mut self.settings.max_turns, 3..=30).suffix(" turns"));
                });
                ui.checkbox(&mut self.settings.auto_skip, "Skip unanswered turns when the deadline passes");

                if self.settings.demo {
                    ui.label(RichText::new("Three turns. Restaurant or hotel; Japanese, Spanish or French; English native language. No assessment.").color(MUTED));
                }
                ui.add_enabled_ui(!self.settings.demo, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Your replies");
                        ui.selectable_value(&mut self.settings.input, InputMode::Text, "Type");
                        ui.selectable_value(&mut self.settings.input, InputMode::Voice, "Speak");
                    });
                    ui.checkbox(&mut self.settings.speech_output, "Hear the partner speak");
                    if self.settings.speech_output {
                        ui.checkbox(&mut self.settings.auto_voice_profile, "Choose a partner voice profile for each new variation");
                        ui.label(RichText::new("Varies adult age impression, gender presentation and delivery. The same profile is used throughout the scene; exact vocal characteristics depend on the speech model.").small().color(MUTED));
                    }
                    if self.settings.input == InputMode::Voice {
                        ui.checkbox(&mut self.settings.auto_submit_speech, "Automatically send transcribed replies");
                        ui.label(RichText::new(if self.settings.auto_submit_speech {
                            "Your spoken replies will be sent without waiting for transcript edits."
                        } else { "Review and edit each transcript before sending." }).small().color(MUTED));
                        ui.label(RichText::new("Silero detects your speech locally. After a pause, recording stops automatically. You can also stop manually.").small().color(MUTED));
                        ui.add(egui::Slider::new(&mut self.settings.vad_threshold, 0.3..=0.9).text("Speech probability"));
                        ui.add(egui::Slider::new(&mut self.settings.utterance_silence_ms, 300..=2000).suffix(" ms").text("End after silence"));
                        ui.label(RichText::new("Default: 800 ms of silence, with 128 ms before speech and 160 ms after it kept in the clip. Raise the pause for more thinking time. Maximum recording: 90 seconds.").small().color(MUTED));
                    }
                });
                }
            });
            if primary(ui, "Prepare my scenario").clicked() { self.prepare(); }
        });
    }

    fn brief(&mut self, ui: &mut egui::Ui) {
        let Some(run) = &self.run else {
            return;
        };
        ui.label(
            RichText::new("02 / GET READY")
                .small()
                .strong()
                .color(ACCENT),
        );
        ui.heading(&run.scene.title);
        card().show(ui, |ui| {
            full_width(ui);
            ui.label(if run.settings.target_brief {
                &run.scene.brief_target
            } else {
                &run.scene.brief_native
            });
            ui.add_space(8.0);
            ui.label(RichText::new("Your mission").strong());
            for (i, goal) in run.scene.goals.iter().enumerate() {
                ui.label(format!("{}   {goal}", i + 1));
            }
        });
        if let Some(profile) = &run.scene.voice_profile {
            ui.label(
                RichText::new(format!(
                    "Partner voice: {} · {} · {}",
                    profile.age_impression.label(),
                    profile.gender_presentation.label(),
                    profile.delivery
                ))
                .color(MUTED),
            );
        }
        if run.live.is_some() {
            ui.label(RichText::new("GPT-Live listens and speaks continuously. Starting opens your microphone and speakers. Finish manually when you are ready for your retrospective.").color(MUTED));
        } else {
            ui.label(format!(
                "{} · {} seconds to begin replying",
                run.settings.target, run.settings.deadline
            ));
            ui.label(RichText::new("The clock starts when your partner finishes. Once you begin, take your time finishing your thought. Grammar feedback comes at the end.").color(MUTED));
        }
        ui.horizontal(|ui| {
            if primary(ui, "Start conversation").clicked() {
                self.screen = Screen::Practice;
                self.present_partner();
            }
            if ui.button("New variation").clicked() {
                self.new_variation();
            }
            if ui.button("Change setup").clicked() {
                self.reset();
            }
        });
    }

    fn toggle_pause(&mut self) {
        let next = !self.paused;
        if let Some(recording) = &self.recording
            && let Err(error) = recording.pause(next)
        {
            self.error = Some(error);
            return;
        }
        if let Some(playback) = &self.playback {
            playback.pause(next);
        }
        self.paused = next;
        self.last_frame = Instant::now();
    }

    fn live_practice(&mut self, ui: &mut egui::Ui) {
        ui.label(
            RichText::new("03 / LIVE CONVERSATION")
                .small()
                .color(ACCENT),
        );
        let Some(run) = &mut self.run else {
            return;
        };
        ui.heading(&run.scene.title);
        ui.label(if self.live_closing {
            "Finishing the stream and collecting final transcripts…"
        } else if self.live_ready {
            "Microphone live · speak naturally with your partner"
        } else {
            "Connecting to GPT-Live and opening audio devices…"
        });
        ui.checkbox(
            &mut run.settings.show_live_transcripts,
            "Show both speakers’ transcripts live",
        );
        self.settings.show_live_transcripts = run.settings.show_live_transcripts;
        if run.settings.show_live_transcripts {
            show_live_transcript(
                ui,
                run.live.as_ref().expect("live practice owns a transcript"),
            );
        } else {
            ui.label(
                RichText::new(
                    "Listen and speak. Both transcripts will appear in your retrospective.",
                )
                .color(MUTED),
            );
        }
        if ui
            .add_enabled(!self.live_closing, egui::Button::new("Finish & review"))
            .clicked()
        {
            self.finish();
        }
    }

    fn practice(&mut self, ui: &mut egui::Ui) {
        if self.run.as_ref().is_some_and(|r| r.live.is_some()) {
            self.live_practice(ui);
            return;
        }
        let Some(run) = &self.run else {
            return;
        };
        let title = run.scene.title.clone();
        let turn_number = run.exchanges.len() + 1;
        let limit = if run.settings.demo {
            3
        } else {
            run.settings.max_turns
        };
        let partner = run.current.clone();
        let input = if run.settings.demo {
            InputMode::Text
        } else {
            run.settings.input
        };
        let deadline = run.settings.deadline;
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(format!(
                    "03 / CONVERSATION     ·     TURN {turn_number} / {limit}"
                ))
                .small()
                .color(ACCENT),
            );
            if self.pending.is_none()
                && ui
                    .button(if self.paused { "Resume" } else { "Pause" })
                    .clicked()
            {
                self.toggle_pause();
            }
            if ui
                .add_enabled(self.pending.is_none(), egui::Button::new("Finish & review"))
                .clicked()
            {
                self.notice = Some(
                    "Unsent text and the current recording were not included in the review.".into(),
                );
                self.finish();
            }
        });
        ui.heading(title);
        card().show(ui, |ui| {
            full_width(ui);
            ui.label(
                RichText::new(if self.run.as_ref().is_some_and(|r| r.settings.demo) {
                    "SCRIPTED PARTNER"
                } else {
                    "YOUR PARTNER"
                })
                .small()
                .color(MUTED),
            );
            ui.label(RichText::new(&partner.text).size(24.0));
            ui.checkbox(&mut self.show_translation, "Show translation");
            if self.show_translation {
                ui.label(RichText::new(&partner.translation).color(MUTED));
            }
        });
        if self.playback.is_some() {
            ui.label(RichText::new("Your partner is speaking…").color(ACCENT));
            if ui.button("Stop audio & begin reply").clicked() {
                self.begin_reply();
            }
        } else if !self.ready && self.pending.is_none() && self.failed_task.is_none() {
            ui.horizontal_wrapped(|ui| {
                if ui.button("Continue without audio").clicked() {
                    self.begin_reply();
                }
                if input == InputMode::Voice && ui.button("Switch to typing").clicked() {
                    self.switch_to_text();
                }
            });
        }
        if self.paused {
            ui.label(RichText::new("Paused · take a breath").color(ACCENT));
        } else if let Some(started) = self.clock.started_after {
            ui.label(
                RichText::new(format!(
                    "Started in {:.1}s · finish your thought",
                    started.as_secs_f32()
                ))
                .monospace()
                .color(ACCENT),
            );
        } else if self.ready {
            let remaining = (deadline as f32 - self.clock.elapsed.as_secs_f32()).max(0.0);
            ui.label(
                RichText::new(if remaining > 0.0 {
                    format!("{remaining:.1}s to begin your reply")
                } else {
                    "Time target passed · keep practising".into()
                })
                .monospace()
                .color(ACCENT),
            );
            ui.add(egui::ProgressBar::new(remaining / deadline as f32).fill(ACCENT));
        }
        ui.add_enabled_ui(self.ready && !self.paused && self.pending.is_none(), |ui| {
            if input == InputMode::Voice && self.draft_wav.is_none() {
                if let Some(recording) = &self.recording {
                    let rms = recording.status().map(|s| s.rms).unwrap_or(0.0);
                    ui.label(RichText::new("Microphone is recording").color(ACCENT));
                    ui.add(
                        egui::ProgressBar::new((rms / 0.15).min(1.0))
                            .text("Microphone level")
                            .fill(ACCENT),
                    );
                    if primary(ui, "Stop recording & transcribe").clicked() {
                        self.stop_recording();
                    }
                }
                if ui.button("Use typed reply instead").clicked() {
                    self.switch_to_text();
                }
            } else {
                let response = ui.add(
                    egui::TextEdit::multiline(&mut self.draft)
                        .desired_rows(4)
                        .desired_width(f32::INFINITY)
                        .hint_text(if input == InputMode::Voice {
                            "Check your transcript…"
                        } else {
                            "Reply in your target language…"
                        }),
                );
                if self.focus_reply {
                    response.request_focus();
                    self.focus_reply = false;
                }
                if response.changed() && input == InputMode::Text {
                    self.clock.observe_text(&self.draft);
                }
                ui.horizontal_wrapped(|ui| {
                    let send = primary(ui, "Send reply").clicked();
                    let shortcut = response.has_focus()
                        && ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Enter));
                    if send || shortcut {
                        self.submit(false);
                    }
                    ui.label(RichText::new("Ctrl / ⌘ + Enter").small().color(MUTED));
                });
                if input == InputMode::Voice
                    && self.draft_wav.is_some()
                    && ui.button("Record again").clicked()
                {
                    self.draft_wav = None;
                    self.draft.clear();
                    self.draft_pronunciation = None;
                    self.draft_pronunciation_error = None;
                    self.arm_microphone();
                }
            }
            if self.pending.is_none()
                && self.screen == Screen::Practice
                && ui.button("Skip this turn").clicked()
            {
                self.submit(true);
            }
            ui.checkbox(&mut self.show_hint, "Need a hand? Show a possible reply");
            if self.show_hint {
                ui.label(RichText::new(&partner.hint).color(ACCENT));
            }
        });
        if self.draft_pronunciation_error.is_some() {
            ui.label(RichText::new("Pronunciation assessment was unavailable. You can still send your reply and retry the assessment in the review.").small().color(MUTED));
        }
        if let Some(run) = &self.run {
            egui::CollapsingHeader::new("Conversation so far").show(ui, |ui| {
                for (i, exchange) in run.exchanges.iter().enumerate() {
                    ui.label(
                        RichText::new(format!("{} · {}", i + 1, exchange.partner.text))
                            .color(ACCENT),
                    );
                    ui.label(if exchange.skipped {
                        "[No reply · skipped]"
                    } else {
                        &exchange.answer
                    });
                    ui.separator();
                }
            });
        }
    }

    fn switch_to_text(&mut self) {
        self.recording = None;
        self.draft_wav = None;
        self.draft_pronunciation = None;
        self.draft_pronunciation_error = None;
        if let Some(run) = &mut self.run {
            run.settings.input = InputMode::Text;
        }
        self.ready = true;
        self.focus_reply = true;
        self.error = None;
        self.failed_task = None;
        self.last_frame = Instant::now();
    }

    fn review(&mut self, ui: &mut egui::Ui) {
        let Some(run) = self.run.clone() else {
            return;
        };
        ui.label(RichText::new("04 / REFLECT & REPEAT").small().color(ACCENT));
        ui.heading("Make the next conversation easier.");
        if run.current.done {
            card().show(ui, |ui| {
                full_width(ui);
                ui.label(RichText::new("YOUR PARTNER").small().color(MUTED));
                ui.label(&run.current.text);
                ui.label(RichText::new(&run.current.translation).color(MUTED));
                if run.settings.speech_output
                    && self.pending.is_none()
                    && self.playback.is_none()
                    && ui.button("Hear the closing reply").clicked()
                {
                    self.dispatch(Task::Speak(run.current.text.clone()));
                }
            });
        }
        card().show(ui, |ui| {
            full_width(ui);
            if run.live.is_some() {
                ui.label(RichText::new("GPT-Live retrospective").size(23.0).strong());
                ui.label("Continuous speech has no exact turn boundaries, so pace is not scored. Pronunciation feedback uses your microphone recording after the conversation; the language review uses transcripts.");
            } else {
            ui.label(RichText::new(format!("{} / {} replies started within {}s", run.on_time(), run.exchanges.len(), run.settings.deadline)).size(23.0).strong());
            let answered = run.exchanges.iter().filter(|e|!e.skipped).count();
            ui.label(format!("{answered} replies · {} skipped turns", run.exchanges.len() - answered));
            ui.label(RichText::new("Pace measures the first typed words or detected microphone sound. It is separate from the language grade.").small().color(MUTED));
            if let Some(score) = run.pronunciation_score() {
                ui.label(RichText::new(format!("Pronunciation: {score:.0} / 100 · AI estimate")).strong().color(ACCENT));
            } else {
                ui.label(RichText::new("Pronunciation: no scored recording available").color(MUTED));
            }
            }
        });
        if let Some(transcript) = &run.live {
            ui.label(
                RichText::new("Pronunciation · your microphone recording")
                    .size(23.0)
                    .strong(),
            );
            ui.label(RichText::new("Feedback uses the audio, not transcript accuracy. Times below are relative to your microphone recording. Audio stays in memory and is excluded from exports.").small().color(MUTED));
            if transcript.recording_truncated {
                ui.colored_label(
                    Color32::DARK_RED,
                    "Only the first 30 minutes were retained for pronunciation review.",
                );
            }
            if transcript.pronunciation.is_empty() {
                ui.label("No microphone recording is available for pronunciation assessment.");
            }
            for (index, clip) in transcript.pronunciation.iter().enumerate() {
                card().show(ui, |ui| {
                    full_width(ui);
                    ui.label(
                        RichText::new(format!(
                            "Recording {} · {:.1}–{:.1}s",
                            index + 1,
                            clip.start_seconds,
                            clip.end_seconds
                        ))
                        .strong(),
                    );
                    if let Some(assessment) = &clip.assessment {
                        ui.label(
                            RichText::new(
                                assessment
                                    .score
                                    .map(|score| {
                                        format!("Pronunciation: {score} / 100 · AI estimate")
                                    })
                                    .unwrap_or_else(|| "Pronunciation: not scorable".into()),
                            )
                            .strong()
                            .color(ACCENT),
                        );
                        ui.label(&assessment.feedback);
                        for exercise in &assessment.practice {
                            ui.label(format!("• {exercise}"));
                        }
                    } else if let Some(error) = &clip.error {
                        ui.colored_label(
                            Color32::DARK_RED,
                            format!("Pronunciation unavailable: {error}"),
                        );
                    } else {
                        ui.label("Pronunciation assessment not completed yet.");
                    }
                    ui.horizontal_wrapped(|ui| {
                        if index < self.live_recordings.len() {
                            if ui
                                .add_enabled(
                                    self.pending.is_none() && self.playback.is_none(),
                                    egui::Button::new("Hear my recording"),
                                )
                                .clicked()
                            {
                                self.dispatch(Task::Play {
                                    wav: self.live_recordings[index].clone(),
                                    starts_turn: false,
                                });
                            }
                            if clip.assessment.is_none()
                                && ui
                                    .add_enabled(
                                        self.pending.is_none(),
                                        egui::Button::new(if clip.error.is_some() {
                                            "Retry pronunciation review"
                                        } else {
                                            "Assess pronunciation"
                                        }),
                                    )
                                    .clicked()
                            {
                                self.assess_live_clip(index, false);
                            }
                        }
                    });
                });
            }
        }
        if run.settings.demo {
            ui.label(RichText::new("This was the scripted demo. Switch off demo mode for a conversation partner that responds to your words, goal assessment, and grammar feedback.").color(MUTED));
        } else if let Some(review) = &run.review {
            card().show(ui, |ui| {
                full_width(ui);
                ui.label(RichText::new(format!("Language grade: {} / 100", review.grade)).size(26.0).strong().color(ACCENT));
                ui.label(&review.summary);
                ui.label(RichText::new("AI assessment · goals 40%, grammar 40%, vocabulary & appropriateness 20%. Not a proficiency certification.").small().color(MUTED));
                ui.add_space(8.0);
                ui.label(RichText::new("Your mission").strong());
                for goal in &review.goals {
                    ui.label(RichText::new(format!("{}  {}", if goal.met { "Met:" } else { "To do:" }, run.scene.goals[goal.goal_index])).strong());
                    ui.label(RichText::new(&goal.evidence).color(MUTED));
                }
                if !review.strengths.is_empty() {
                    ui.label(RichText::new("Keep doing this").strong());
                    for strength in &review.strengths { ui.label(format!("• {strength}")); }
                }
                if !review.next_steps.is_empty() {
                    ui.label(RichText::new("Next time").strong());
                    for step in &review.next_steps { ui.label(format!("• {step}")); }
                }
            });
            ui.label(RichText::new("Grammar & word choice").size(23.0).strong());
            if review.corrections.is_empty() {
                ui.label("The reviewer found no corrections to suggest.");
            }
            for correction in &review.corrections {
                card().show(ui, |ui| {
                    full_width(ui);
                    ui.label(
                        RichText::new(format!("TURN {}", correction.turn_index + 1))
                            .small()
                            .color(MUTED),
                    );
                    ui.label(format!("You said: {}", correction.original));
                    ui.label(
                        RichText::new(format!("Try: {}", correction.corrected))
                            .strong()
                            .color(ACCENT),
                    );
                    ui.label(&correction.explanation);
                });
            }
        } else if self.pending.is_none()
            && self.failed_task.is_none()
            && primary(ui, "Generate language review").clicked()
        {
            self.dispatch(Task::Review);
        }
        ui.add_space(8.0);
        ui.label(RichText::new("Your conversation").size(23.0).strong());
        if let Some(transcript) = &run.live {
            if !transcript.finalized {
                ui.colored_label(
                    Color32::DARK_RED,
                    "The connection did not finalize. This transcript may be incomplete.",
                );
            }
            show_live_transcript(ui, transcript);
            ui.label(RichText::new("Learner blocks used for grammar references").strong());
            ui.label(RichText::new("Blocks group each speaker’s fragments using a 1.5 second gap. They are approximate; overlapping speech and original timestamps are retained in the export.").small().color(MUTED));
        }
        for (i, exchange) in run.exchanges.iter().enumerate() {
            card().show(ui, |ui| {
                full_width(ui);
                ui.label(
                    RichText::new(format!("TURN {}", i + 1))
                        .small()
                        .color(MUTED),
                );
                if run.live.is_none() {
                    ui.label(RichText::new(&exchange.partner.text).color(ACCENT));
                }
                ui.label(if exchange.skipped {
                    "[Skipped · no response]"
                } else {
                    &exchange.answer
                });
                if let Some(time) = exchange.started_after {
                    ui.label(
                        RichText::new(format!("Started after {:.1}s", time.as_secs_f32()))
                            .small()
                            .color(MUTED),
                    );
                }
                if let Some(pronunciation) = &exchange.pronunciation {
                    ui.separator();
                    ui.label(
                        RichText::new(
                            pronunciation
                                .score
                                .map(|score| format!("Pronunciation: {score} / 100 · AI estimate"))
                                .unwrap_or_else(|| "Pronunciation: not scorable".into()),
                        )
                        .strong(),
                    );
                    ui.label(&pronunciation.feedback);
                    for exercise in &pronunciation.practice {
                        ui.label(format!("• {exercise}"));
                    }
                }
                if let Some(error) = &exchange.pronunciation_error {
                    ui.colored_label(
                        Color32::DARK_RED,
                        format!("Pronunciation unavailable: {error}"),
                    );
                }
                if self.recordings.get(i).is_some_and(Option::is_some) {
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add_enabled(
                                self.playback.is_none() && self.pending.is_none(),
                                egui::Button::new("Hear my recording"),
                            )
                            .clicked()
                        {
                            self.dispatch(Task::Play {
                                wav: self.recordings[i]
                                    .clone()
                                    .expect("this turn has a recording"),
                                starts_turn: false,
                            });
                        }
                        if exchange.pronunciation.is_none()
                            && self.pending.is_none()
                            && ui.button("Retry pronunciation review").clicked()
                        {
                            self.dispatch(Task::Pronounce {
                                index: i,
                                wav: self.recordings[i]
                                    .clone()
                                    .expect("this turn has a recording"),
                                transcript: exchange.answer.clone(),
                            });
                        }
                    });
                }
            });
        }
        if self.playback.is_some() && ui.button("Stop recording playback").clicked() {
            self.playback = None;
        }
        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| {
            if primary(ui, "Practise this scene again").clicked() {
                self.repeat_scene();
            }
            if ui.button("New variation").clicked() {
                self.new_variation();
            }
            if ui.button("Choose another practice").clicked() {
                self.reset();
            }
        });
        egui::CollapsingHeader::new("Export session for later").show(ui, |ui| {
            ui.label("Save the transcript and review as JSON (no API key or recordings).");
            ui.add(egui::TextEdit::singleline(&mut self.export_path).desired_width(f32::INFINITY));
            if ui.button("Save export").clicked() {
                match export_session(&run, &self.export_path) {
                    Ok(()) => self.notice = Some(format!("Session saved to {}", self.export_path)),
                    Err(error) => self.error = Some(error),
                }
            }
        });
    }

    fn status(&mut self, ui: &mut egui::Ui) {
        if let Some(pending) = &self.pending {
            let label = pending.task.label();
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(label);
                if ui.button("Cancel request").clicked() {
                    self.failed_task = self.pending.take().map(|p| p.task);
                    self.error = Some(
                        "Request cancelled locally. You can retry or leave this session.".into(),
                    );
                }
            });
        }
        if let Some(error) = self.error.clone() {
            card().show(ui, |ui| {
                full_width(ui);
                ui.colored_label(Color32::DARK_RED, error);
                ui.horizontal_wrapped(|ui| {
                    if self
                        .failed_task
                        .as_ref()
                        .is_some_and(|task| !matches!(task, Task::FinishRecording))
                        && self.pending.is_none()
                        && ui.button("Retry request").clicked()
                        && let Some(task) = self.failed_task.take()
                    {
                        self.dispatch(task);
                    }
                    if matches!(
                        self.failed_task,
                        Some(Task::Pronounce {
                            index: usize::MAX,
                            ..
                        })
                    ) && ui.button("Continue without pronunciation").clicked()
                    {
                        self.failed_task = None;
                        self.error = None;
                        self.draft_pronunciation_error =
                            Some("Pronunciation assessment was not completed.".into());
                        self.ready = true;
                        self.last_frame = Instant::now();
                    }
                    if matches!(
                        self.failed_task,
                        Some(Task::LivePronounce {
                            continue_review: true,
                            ..
                        })
                    ) && self.pending.is_none()
                        && ui.button("Continue to language review").clicked()
                    {
                        self.dispatch(Task::Review);
                    }
                    let speech_failed = matches!(
                        self.failed_task,
                        Some(
                            Task::Speak(_)
                                | Task::Play {
                                    starts_turn: true,
                                    ..
                                }
                        )
                    );
                    if speech_failed && ui.button("Continue without audio").clicked() {
                        if self.screen == Screen::Practice {
                            self.begin_reply();
                        } else {
                            self.failed_task = None;
                            self.error = None;
                        }
                    }
                    let voice_failed = self.screen == Screen::Practice
                        && self.pending.is_none()
                        && (matches!(
                            self.failed_task,
                            Some(Task::Transcribe(_) | Task::Microphone | Task::FinishRecording)
                        ) || self.failed_task.is_none());
                    if voice_failed {
                        if ui.button("Switch to typing").clicked() {
                            self.switch_to_text();
                        }
                        if self
                            .run
                            .as_ref()
                            .is_some_and(|r| r.settings.input == InputMode::Voice)
                            && ui.button("Record again").clicked()
                        {
                            self.draft_wav = None;
                            self.draft.clear();
                            self.failed_task = None;
                            self.arm_microphone();
                        }
                    }
                    if ui.button("Back to setup").clicked() {
                        self.reset();
                    }
                });
            });
        }
        if let Some(notice) = &self.notice {
            ui.label(RichText::new(notice).small().color(ACCENT));
        }
    }

    pub(super) fn render(&mut self, ui: &mut egui::Ui) {
        egui::Frame::new()
            .fill(PAPER)
            .inner_margin(24)
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    ui.allocate_ui_with_layout(
                        egui::vec2(250.0, ui.available_height()),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_max_width(250.0);
                            egui::ScrollArea::vertical()
                                .id_salt("sidebar")
                                .show(ui, |ui| self.sidebar(ui));
                        },
                    );
                    ui.separator();
                    egui::ScrollArea::vertical().id_salt("main").show(ui, |ui| {
                        ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                            ui.set_width(ui.available_width());
                            ui.add_space(8.0);
                            match self.screen {
                                Screen::Setup => self.setup(ui),
                                Screen::Brief => self.brief(ui),
                                Screen::Practice => self.practice(ui),
                                Screen::Review => self.review(ui),
                            }
                            self.status(ui);
                            ui.add_space(16.0);
                        });
                    });
                });
            });
    }
}

fn show_live_transcript(ui: &mut egui::Ui, transcript: &crate::live::Transcript) {
    egui::ScrollArea::vertical()
        .id_salt("live_transcript")
        .max_height(380.0)
        .stick_to_bottom(true)
        .show(ui, |ui| {
            full_width(ui);
            let captions = transcript.captions();
            if captions.is_empty() {
                ui.label("Waiting for speech transcripts…");
            }
            for caption in captions {
                card().show(ui, |ui| {
                    full_width(ui);
                    ui.label(
                        RichText::new(format!(
                            "{} · {:.1}–{:.1}s",
                            caption.speaker.label(),
                            caption.start_ms / 1000.0,
                            caption.end_ms / 1000.0
                        ))
                        .small()
                        .color(MUTED),
                    );
                    ui.label(RichText::new(caption.text).color(
                        if caption.speaker == crate::live::Speaker::Partner {
                            ACCENT
                        } else {
                            crate::INK
                        },
                    ));
                });
            }
        });
}

fn card() -> egui::Frame {
    egui::Frame::new()
        .fill(Color32::WHITE)
        .corner_radius(14)
        .inner_margin(22)
}
fn primary(ui: &mut egui::Ui, label: &str) -> egui::Response {
    ui.add(egui::Button::new(RichText::new(label).color(Color32::WHITE)).fill(ACCENT))
}
fn full_width(ui: &mut egui::Ui) {
    ui.set_min_width(ui.available_width());
}
