# Langout MVP

Langout is a Rust/egui desktop app for practising quick language production through roleplay. Live mode generates a scenario, responds to the learner’s words, tracks conversation goals, and reviews the completed conversation. Both the target and native language are editable; the interface itself is in English.

## Run

```sh
cargo run
```

Use a current stable Rust toolchain. The project uses edition 2024; dependencies are locked in `Cargo.lock`. On Linux, building the desktop and audio dependencies needs the platform development libraries, including ALSA (`alsa-lib-devel` on Fedora or `libasound2-dev` on Debian/Ubuntu), a C/C++ toolchain, CMake, and pkg-config. A working graphical session is required to open the app. The pinned Silero dependency embeds its model; its ONNX Runtime dependency may fetch native binaries during the first build. Packaged binaries also need the ONNX Runtime shared libraries that Cargo copies beside the executable.

Enter an API key under **Connection settings**, or set `OPENAI_API_KEY` before launching. The key is kept in memory and excluded from saved preferences and exports. The default connection is OpenAI at `https://api.openai.com/v1`. API calls incur usage charges with the configured provider.

The connection uses these editable model defaults:

| Purpose | Model | Endpoint |
| --- | --- | --- |
| Scenario, partner replies, grammar and goal review | `gpt-4.1-mini` | `/chat/completions`, JSON object output |
| Recorded speech transcription | `gpt-transcribe` | `/audio/transcriptions`, multipart WAV upload |
| Pronunciation feedback | `gpt-audio-1.5` | `/chat/completions`, audio input |
| Partner speech synthesis | `gpt-4o-mini-tts` | `/audio/speech`, displayed text as `input`, binary WAV output |
| Optional continuous speech-to-speech | `gpt-live-1.1` | WebSocket `/live/sessions`, streaming PCM and both transcript streams |

The implementation follows the provider’s [file transcription](https://developers.openai.com/api/docs/guides/speech-to-text) and [audio chat completion](https://developers.openai.com/api/docs/guides/audio-chat-completions) protocols. A compatible provider must support the endpoints and model capabilities used by the selected mode. Text-only use needs only the chat endpoint. A local provider can use an HTTP localhost URL without an API key; remote providers require HTTPS.

Environment overrides set defaults for fresh preferences: `LANGOUT_API_BASE`, `LANGOUT_CHAT_MODEL`, `LANGOUT_AUDIO_MODEL`, `LANGOUT_TTS_MODEL`, `LANGOUT_TRANSCRIPTION_MODEL`, and `LANGOUT_LIVE_MODEL`. Saved preferences take precedence on subsequent launches. Connection settings can be changed during a session; click **Apply connection settings** before retrying a failed request.

## Practise

1. Choose your target language, native language and comfort level. Presets are Japanese, Spanish, French, German, Italian and Dutch. Type another language name if it is not in the presets.
2. Choose from the 10 roleplays, filter them by tags, or write your own situation. Include the facts you should know and the things you want to achieve.
3. Choose the response deadline, maximum conversation length, input mode and optional partner audio. Prepare the scenario.
4. Read the generated brief and goals, then start the conversation. The brief can be in your native or target language. Partner translations and possible replies are optional aids.
5. Answer each partner turn. The partner uses the conversation history and evaluates which goals you have covered. It can finish naturally once every goal is complete; the turn limit prevents an endless session. You can finish early for a partial review.
6. Review your grade, goal evidence, grammar corrections, pronunciation feedback and transcript. Repeat the same scene, choose a new variation, or choose another practice.

### Roleplays and variations

The catalogue contains restaurant dietary needs, hotel bookings, shop returns, station tickets, directions, café orders, appointments, neighbour favours, work meetings and lost property. Tags cover Food, Travel, Shopping, Everyday, Services, Social, Work, Problem solving and Planning. Selecting several tags matches all of them; **All roleplays** clears the filters. Selecting a roleplay loads its editable template.

Templates use uppercase placeholders such as `{ALLERGY}`, `{RESTAURANT_TYPE}` and `{BOOKING_PROBLEM}`. When preparing, the LLM chooses concrete values, then the app substitutes them before creating the brief, goals and world facts. Repeated placeholders use the same value. Missing, extra or unresolved values are rejected. Literal facts in a custom prompt stay fixed: a written wheat allergy remains wheat unless replaced with a placeholder.

The resolved scenario and chosen variables are stored with the session and included in exports. **Practise this scene again** keeps the same details; **New variation** returns to the original template and asks for fresh choices. A fresh request marker and up to six recent variations are supplied to encourage variety. These are model-selected choices, not a guarantee of uniform randomness, and recent history lasts for the current app launch.

With partner audio enabled, **Choose a partner voice profile for each new variation** selects a base voice, adult age impression, gender presentation and delivery appropriate to the role. The profile is selected once, shown with the brief, stored in the session and reused for every readout and for a repeat of the same scene. A new variation can choose a new profile. Turn it off to use the fixed voice in Connection settings. These are fictional performance directions; exact age and gender impressions depend on the chosen voice and synthesis model. Automatic profiles require a TTS model supporting voice-style instructions, such as the current default.

The generated scenario separates the learner’s private brief and objectives from `partner_context`: the interlocutor’s role and independently known world facts, such as a menu, prices or availability. The opening and subsequent partner replies receive only this context and the public conversation. Private learner circumstances and intended questions are withheld from those requests. The partner is instructed to leave disclosures and enquiries to the learner, rather than anticipating them or steering with leading questions.

Goal progress is assessed in a separate request using the private brief, objectives and transcript. A partner volunteering an answer does not satisfy a goal requiring the learner to ask or disclose something. Only the resulting permission to conclude reaches the partner, not the hidden objectives. Preparation resolves variables and a voice profile when requested, then uses separate planning and opening requests; each subsequent turn uses a progress-assessment request followed by the partner reply. This separation adds a model request per turn.

The learner’s text is treated as roleplay data in the prompts. Model outputs are checked for valid goal and turn references, complete goal coverage, valid grades, and correction quotes that actually occur in the learner transcript. These checks catch malformed assessments; they cannot establish that a model’s linguistic judgement is correct.

### Timing

The response clock starts after the partner’s audio ends, or as soon as its text is ready. It does not count provider latency, audio-device setup, or pauses. The first non-whitespace typed input stops the start deadline. Time to finish and submit the answer is unrestricted in text mode.

In voice mode, the microphone arms automatically after the partner finishes. [Silero VAD](https://github.com/emotechlab/silero-rs/tree/d169126ad412f8c4e47562a84e8ed1748ff3c826) runs locally on 16 kHz mono audio in 32 ms frames. The speech probability threshold defaults to 0.5, with 0.35 as the silence threshold. A start requires more than 90 ms of detected speech. The response clock uses the model’s original onset timestamp, allowing 192 ms for confirmation without extending the allowed start time. Each recording is limited to 90 seconds.

Recording ends automatically after about 800 ms of silence following speech. The end-of-utterance pause is adjustable from 300 to 2000 ms; raise it if you need longer pauses while forming a sentence. The speech probability threshold is also adjustable: higher values require stronger speech evidence. Existing preferences acquire these defaults automatically.

The saved in-memory clip retains 128 ms before the detected onset and 160 ms after the detected end. Thinking time and the rest of the endpointing wait are omitted from replay, transcription and pronunciation assessment. Pauses shorter than the end threshold remain inside the utterance; manual stop remains available. Resampling preserves phase across microphone callbacks. Inference, resampling and clip finalisation run on worker threads, not the audio callback or UI thread.

If automatic skipping is enabled, an unanswered deadline consumes a skipped turn and the partner is asked to rephrase or prompt again. Otherwise, the app shows that the target passed and still accepts the reply. Skips earn no pace credit. The final pace result is separate from the language grade.

### GPT-Live speech-to-speech

Enable **Use GPT-Live speech-to-speech** in setup for a continuous conversation. The live model and fixed voice are editable under Connection settings; the default model is `gpt-live-1.1` and the default fixed voice is `marin`. Automatic voice profiles choose from the Live voice catalogue and remain fixed for the scene. The mode is optional and defaults off, including when loading older preferences. Offline demo mode never opens a Live connection.

Starting the conversation opens the microphone and speakers after the server acknowledges the session. Microphone audio streams continuously, including silence, as 16 kHz mono PCM16. Returned PCM plays as it arrives. During the conversation this path bypasses local Silero detection, file transcription, pronunciation requests and TTS. It follows the provider's [GPT-Live WebSocket protocol](https://developers.openai.com/api/docs/guides/voice-websockets?api=live); compatible providers must implement `/live/sessions` rather than the older `/realtime` protocol. Use headphones: the desktop capture path does not implement acoustic echo cancellation.

**Show both speakers’ transcripts live** displays captions for your speech and the partner's speech. It defaults off and can be changed during the conversation. Both streams are retained whether captions are visible or hidden. Their original text, speaker identity and session-relative timestamps appear in the retrospective and JSON export. Text fragments are appended exactly in each speaker's delivery order, preserving spaces and repetitions; captions are arranged by timestamps. Overlapping speech remains separate. Caption blocks use a 1.5 second gap in each speaker's timeline, so blocks and grammar-reference indices are approximate rather than authoritative conversational turns.

The Live protocol has no completed-turn events or output-audio completion event on its primary WebSocket. Consequently this mode runs until **Finish & review**, without turn deadlines, automatic skips or an automatic turn limit. It does not award pace scores. Goal achievement and grammar are assessed retrospectively using the transcript. Pronunciation is assessed separately from retained microphone audio, never inferred from transcript accuracy. Captions describe generated speech, not a guarantee of exactly what reached the speakers before finishing or a device error.

Live microphone audio is retained in memory and assessed automatically after **Finish & review**. The app first reviews microphone clips through the configured audio-capable pronunciation model, then generates the transcript-based language review. Each clip has informal pronunciation feedback, practice suggestions and a score when scorable. Silence, noise or indistinguishable learner speech may produce no score. An assessment failure is recorded per clip without blocking later clips or the language review; replay and retry controls are available in the retrospective. Cancelling the assessment sequence offers **Continue to language review**; unassessed clips can still be reviewed later.

Retention is limited to the first 30 minutes of microphone audio; a longer conversation continues streaming and the retrospective discloses that limit. Audio is split losslessly into clips of up to 90 seconds without local VAD or silence removal. Clip times are relative to the retained microphone recording, not Live's session timeline. Because transcript timestamps do not establish exact local audio boundaries, the full learner transcript is supplied only as unaligned context. The coach is instructed to ignore clipped words at excerpt boundaries and partner speech or speaker echo. Audio is excluded from JSON exports and discarded when leaving or repeating the session. Assessment results and clip intervals are included in exports.

The live partner receives only the public role context, performance directions and a planned opening. Private learner briefs and objectives remain with the planner and retrospective assessor. The displayed retrospective uses actual streamed speech, not that planned opening. The existing chat model still prepares the scenario and generates the final language review.

Finishing stops local capture and playback, sends `session.close`, and keeps receiving final transcript fragments until `session.closed`. The app retains final usage and marks the transcript finalized only after that event. It allows up to 15 seconds for finalization; errors or disconnects preserve available fragments and mark the record incomplete. Finishing during connection waits for `session.started` before sending commands and never briefly opens the microphone. Closing the app cancels its worker. No automatic reconnection starts a second conversation or merges unrelated transcripts.

### Speech

Choose **Speak** for your replies and optionally **Hear the partner speak**. Recordings stay local until automatic or manual stop starts transcription. By default, check the resulting transcript before sending it to the partner. Enable **Automatically send transcribed replies** in the voice settings to continue without this manual step. Automatic sending happens after transcription and pronunciation processing; a failed pronunciation assessment does not prevent it. Transcription failures still require retry or typed input. The preference is saved between launches and does not apply to typed replies. Editing a transcript in manual mode changes the text used for the conversation and grammar review; pronunciation feedback still uses the original recording.

Pronunciation is assessed from the WAV recording by the audio-capable model. The app shows an informal AI score, heard examples and practice suggestions. It is not a calibrated phoneme score or proficiency certification. Unscorable recordings have no score, rather than a fabricated zero. Failed pronunciation assessments do not prevent sending the transcript and can be retried from the review.

Partner audio is AI-generated. The speech-synthesis request uses the displayed partner line as its `input`; the pronunciation model is configured separately. The current OpenAI Speech API models have an [announced retirement on January 6, 2027](https://developers.openai.com/api/docs/guides/text-to-speech). The optional GPT-Live mode above supplies a separate streaming workflow; changing the TTS model name alone does not enable it. Microphone and speaker errors are shown in the app; you can retry or continue with typed replies. The app uses the operating system’s default audio devices and keeps the output device open for subsequent playback. Replay is local and does not make API calls. Recording buffers are copied only when requested, not on every review-screen redraw. Inspect their configuration without recording or playback with:

```sh
cargo run -- --check-audio
```

Japanese needs a font with the appropriate glyphs. The app searches common system font paths on Linux, macOS and Windows. Set `LANGOUT_FONT` to a `.ttf`, `.otf` or `.ttc` file for another installation or script. Font files are not bundled with the project.

## Review and export

The language grade is an AI assessment out of 100: conversation goals contribute 40 points, grammar 40, and vocabulary/appropriateness 20. The reviewer receives the transcript and checks the goals again. Grammar corrections include a learner quote, suggested replacement and explanation in the native language. Timing and pronunciation do not affect this grade.

Export from the review to save a JSON file with settings, scenario, transcript and assessments. Exports include the selected scenario variables and voice profile but exclude the API key and audio data, and refuse to overwrite an existing file. Sessions are not automatically saved. Preferences persist using eframe’s platform app storage. Recordings are held in memory for the current session and are not written to disk.

Provider work runs on background threads with a 90-second request timeout. Cancelling invalidates the result locally; an already submitted request may still finish at the provider. A late response cannot overwrite a later session. Errors preserve the transcript so you can retry, change connection settings, export, or start again.

## Offline demo

Enable **Try the offline scripted demo** to explore the local flow without a key. It supports Japanese, Spanish or French with English briefs and either the restaurant or hotel scenario. It has three fixed turns and does not interpret the learner’s answers, open the microphone, call a provider, or invent an assessment. Custom scenarios and other native/target languages need live mode.

## Validation and handover

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo run -- --smoke-test
```

Tests cover template resolution, tag-filter intersection, catalogue completeness, fixed voice-profile reuse, repeat/new-variation semantics, first-input timing and VAD confirmation latency, skips and pauses, goal validation, transcript-grounded corrections, pronunciation aggregation, real Silero inference, automatic endpointing and silence clipping, manual-stop tails, recording limits, resampling across callback sizes, WAV duration and signal preservation, preference migration, session transitions, late cancelled responses, export behaviour, and the observed layout regression. The speech fixture comes from the pinned silero-rs revision; its source is recorded in the test and its MIT licence is retained alongside it. Local HTTP contract tests exercise the real request serialization for scenario creation, replies, review, transcription, pronunciation and speech generation. They use a localhost fixture and require permission to bind a local socket; they do not use an external model.

An opt-in hardware test verifies reuse of the real default output device using silent playback:

```sh
cargo test playback_reuses_the_open_output_device -- --ignored --nocapture
```

A second opt-in hardware test verifies that finishing a retained Live recording replay releases the player while preserving the open output device:

```sh
cargo test live_review_releases_finished_recording_playback -- --ignored --nocapture
```

This test reproduced the finished-player retention bug and passed after fixing playback cleanup. It plays silent audio and does not capture microphone input.

On the development machine, first playback setup took about 18 ms and cached replay setup about 0.13 ms. These measure device/decoder setup and enqueue time, not acoustic latency or transcription latency.

The native `--smoke-test` currently encounters an existing frame-counter underflow after requesting window close. Normal startup works; that unrelated harness defect was left unchanged.

Local WebSocket fixtures also verify Live authentication and configuration, PCM streaming, microphone-only audio retention, both transcript streams, final fragments after close, startup cancellation and incomplete disconnects. Tests check exact text preservation, overlapping captions, fractional timestamps, caption visibility, retrospective retention and standard-turn bypass. Audio tests check lossless clip boundaries and retention limits; assessment tests check waveform upload, unscorable results, failure continuation, retry and export exclusion. These validate the transport and state contracts without a paid provider or physical audio devices.

The native app was launched and its setup and briefing layouts inspected. A setup screenshot is retained at `docs/screenshots/setup.png`. The ignored `target/` directory is retained as the Cargo build cache for fast reruns; disposable test files and recordings are not retained. No provider API key was available during implementation, so live model behaviour, real microphone speech and end-to-end audio quality still need assessment with your credentials and audio hardware. The offline demo, audio conversion and HTTP contracts do not substitute for that check.

Useful ownership boundaries:

- `src/main.rs`: background jobs, cancellation, persistence and session orchestration.
- `src/ui.rs`: egui screens and controls.
- `src/session.rs`: settings, voice profiles, scenario/transcript/review data, timing and assessment validation.
- `src/scenario.rs`: the tagged roleplay catalogue and placeholder validation/substitution.
- `src/provider.rs`: HTTP requests, prompts and provider response handling.
- `src/audio.rs`: microphone capture, onset detection, WAV conversion, streaming PCM and playback.
- `src/live.rs`: GPT-Live WebSocket lifecycle, transcript fragments, caption grouping and continuous audio orchestration.
- `src/demo.rs`: explicitly scripted offline examples.
