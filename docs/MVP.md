# Langout MVP

Langout is a Rust/egui desktop app for practising quick language production through roleplay. Live mode generates a scenario, responds to the learner’s words, tracks conversation goals, and reviews the completed conversation. Both the target and native language are editable; the interface itself is in English.

## Run

```sh
cargo run
```

Use a current stable Rust toolchain. The project uses edition 2024; dependencies are locked in `Cargo.lock`. On Linux, building the desktop and audio dependencies needs the platform development libraries, including ALSA (`alsa-lib-devel` on Fedora or `libasound2-dev` on Debian/Ubuntu), a C/C++ toolchain, CMake, and pkg-config. A working graphical session is required to open the app.

Enter an API key under **Connection settings**, or set `OPENAI_API_KEY` before launching. The key is kept in memory and excluded from saved preferences and exports. The default connection is OpenAI at `https://api.openai.com/v1`. API calls incur usage charges with the configured provider.

The connection uses these editable model defaults:

| Purpose | Model | Endpoint |
| --- | --- | --- |
| Scenario, partner replies, grammar and goal review | `gpt-4.1-mini` | `/chat/completions`, JSON object output |
| Recorded speech transcription | `gpt-transcribe` | `/audio/transcriptions`, multipart WAV upload |
| Partner speech and pronunciation feedback | `gpt-audio-1.5` | `/chat/completions`, audio input/output |

The implementation follows the provider’s [file transcription](https://developers.openai.com/api/docs/guides/speech-to-text) and [audio chat completion](https://developers.openai.com/api/docs/guides/audio-chat-completions) protocols. A compatible provider must support the endpoints and model capabilities used by the selected mode. Text-only use needs only the chat endpoint. A local provider can use an HTTP localhost URL without an API key; remote providers require HTTPS.

Environment overrides set defaults for fresh preferences: `LANGOUT_API_BASE`, `LANGOUT_CHAT_MODEL`, `LANGOUT_AUDIO_MODEL`, and `LANGOUT_TRANSCRIPTION_MODEL`. Saved preferences take precedence on subsequent launches. Connection settings can be changed during a session; click **Apply connection settings** before retrying a failed request.

## Practise

1. Choose your target language, native language and comfort level. Type another language name if it is not in the presets.
2. Pick a restaurant or hotel scenario, or write your own situation. Include the facts you should know and the things you want to achieve.
3. Choose the response deadline, maximum conversation length, input mode and optional partner audio. Prepare the scenario.
4. Read the generated brief and goals, then start the conversation. The brief can be in your native or target language. Partner translations and possible replies are optional aids.
5. Answer each partner turn. The partner uses the conversation history and evaluates which goals you have covered. It can finish naturally once every goal is complete; the turn limit prevents an endless session. You can finish early for a partial review.
6. Review your grade, goal evidence, grammar corrections, pronunciation feedback and transcript. Repeat the same scene or choose another practice.

The learner’s text is treated as roleplay data in the prompts. Model outputs are checked for valid goal and turn references, complete goal coverage, valid grades, and correction quotes that actually occur in the learner transcript. These checks catch malformed assessments; they cannot establish that a model’s linguistic judgement is correct.

### Timing

The response clock starts after the partner’s audio ends, or as soon as its text is ready. It does not count provider latency, audio-device setup, or pauses. The first non-whitespace typed input stops the start deadline. Time to finish and submit the answer is unrestricted in text mode.

In voice mode, the microphone arms automatically after the partner finishes. Three consecutive 20 ms windows above the configured RMS threshold count as an onset; the timestamp is the beginning of that sound. This is an energy detector, so background speech or sustained noise can trigger it. Adjust the threshold for your microphone and room. Each recording is limited to 90 seconds.

If automatic skipping is enabled, an unanswered deadline consumes a skipped turn and the partner is asked to rephrase or prompt again. Otherwise, the app shows that the target passed and still accepts the reply. Skips earn no pace credit. The final pace result is separate from the language grade.

### Speech

Choose **Speak** for your replies and optionally **Hear the partner speak**. Recordings stay local until you stop and transcribe. Check the resulting transcript before sending it to the partner. Editing it changes the text used for the conversation and grammar review; pronunciation feedback still uses the original recording.

Pronunciation is assessed from the WAV recording by the audio-capable model. The app shows an informal AI score, heard examples and practice suggestions. It is not a calibrated phoneme score or proficiency certification. Unscorable recordings have no score, rather than a fabricated zero. Failed pronunciation assessments do not prevent sending the transcript and can be retried from the review.

Partner audio is AI-generated. Microphone and speaker errors are shown in the app; you can retry or continue with typed replies. The app uses the operating system’s default audio devices. Inspect their configuration without recording or playback with:

```sh
cargo run -- --check-audio
```

Japanese needs a font with the appropriate glyphs. The app searches common system font paths on Linux, macOS and Windows. Set `LANGOUT_FONT` to a `.ttf`, `.otf` or `.ttc` file for another installation or script. Font files are not bundled with the project.

## Review and export

The language grade is an AI assessment out of 100: conversation goals contribute 40 points, grammar 40, and vocabulary/appropriateness 20. The reviewer receives the transcript and checks the goals again. Grammar corrections include a learner quote, suggested replacement and explanation in the native language. Timing and pronunciation do not affect this grade.

Export from the review to save a JSON file with settings, scenario, transcript and assessments. Exports exclude the API key and audio data, and refuse to overwrite an existing file. Sessions are not automatically saved. Preferences persist using eframe’s platform app storage. Recordings are held in memory for the current session and are not written to disk.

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

Tests cover first-input timing, skips and pauses, goal validation, transcript-grounded corrections, pronunciation aggregation, audio onset detection, recording limits, WAV duration and signal preservation, session transitions, late cancelled responses, export behaviour, and the observed layout regression. Local HTTP contract tests exercise the real request serialization for scenario creation, replies, review, transcription, pronunciation and speech generation. They use a localhost fixture and require permission to bind a local socket; they do not use an external model.

The native app was launched and its setup and briefing layouts inspected. A setup screenshot is retained at `docs/screenshots/setup.png`. The ignored `target/` directory is retained as the Cargo build cache for fast reruns; disposable test files and recordings are not retained. No provider API key was available during implementation, so live model behaviour, real microphone speech and end-to-end audio quality still need assessment with your credentials and audio hardware. The offline demo, audio conversion and HTTP contracts do not substitute for that check.

Useful ownership boundaries:

- `src/main.rs`: background jobs, cancellation, persistence and session orchestration.
- `src/ui.rs`: egui screens and controls.
- `src/session.rs`: settings, scenario/transcript/review data, timing and assessment validation.
- `src/provider.rs`: HTTP requests, prompts and provider response handling.
- `src/audio.rs`: microphone capture, onset detection, WAV conversion and playback.
- `src/demo.rs`: explicitly scripted offline examples.
