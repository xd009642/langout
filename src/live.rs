use crate::session::{Exchange, Partner, Run};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::time::{Duration, Instant};
use tungstenite::{Message, WebSocket, client::IntoClientRequest, stream::MaybeTlsStream};

pub const VOICES: &[&str] = &[
    "marin",
    "cedar",
    "harema",
    "shida",
    "brise",
    "sillage",
    "nuri",
    "juni",
    "flitz",
    "halo",
    "vesper",
    "calandria",
    "compas",
    "luciernaga",
    "destello",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Speaker {
    Learner,
    Partner,
}
impl Speaker {
    pub fn label(self) -> &'static str {
        match self {
            Self::Learner => "You",
            Self::Partner => "Partner",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Fragment {
    pub speaker: Speaker,
    pub text: String,
    pub start_ms: f64,
    pub end_ms: f64,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Transcript {
    pub fragments: Vec<Fragment>,
    pub finalized: bool,
    pub usage: Option<Value>,
    #[serde(default)]
    pub pronunciation: Vec<ClipAssessment>,
    #[serde(default)]
    pub recording_truncated: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ClipAssessment {
    pub start_seconds: f64,
    pub end_seconds: f64,
    pub assessment: Option<crate::session::Pronunciation>,
    pub error: Option<String>,
}
impl Transcript {
    /// GPT-Live has no completed-turn event. Caption blocks use a 1.5s gap in
    /// each speaker's own timeline. Text follows that speaker's delivery order; the other
    /// speaker's acknowledgments never split it. Raw fragments remain the review/export record.
    pub fn captions(&self) -> Vec<Fragment> {
        let mut captions = Vec::new();
        for speaker in [Speaker::Learner, Speaker::Partner] {
            let fragments: Vec<_> = self
                .fragments
                .iter()
                .filter(|f| f.speaker == speaker)
                .collect();
            let mut current: Option<Fragment> = None;
            for fragment in fragments {
                if let Some(block) = &mut current
                    && fragment.start_ms <= block.end_ms + 1500.0
                {
                    block.text.push_str(&fragment.text);
                    block.start_ms = block.start_ms.min(fragment.start_ms);
                    block.end_ms = block.end_ms.max(fragment.end_ms);
                } else {
                    if let Some(block) = current.take() {
                        captions.push(block);
                    }
                    current = Some(fragment.clone());
                }
            }
            if let Some(block) = current {
                captions.push(block);
            }
        }
        captions.sort_by(|a, b| a.start_ms.total_cmp(&b.start_ms));
        captions
    }

    pub fn exchanges(&self) -> Vec<Exchange> {
        let captions = self.captions();
        let mut partner = String::new();
        let mut exchanges = Vec::new();
        for caption in captions {
            match caption.speaker {
                Speaker::Partner => partner.push_str(&caption.text),
                Speaker::Learner => exchanges.push(Exchange {
                    partner: Partner {
                        text: std::mem::take(&mut partner),
                        translation: String::new(),
                        hint: String::new(),
                        completed_goals: Vec::new(),
                        done: false,
                    },
                    answer: caption.text,
                    started_after: None,
                    skipped: false,
                    spoken: true,
                    pronunciation: None,
                    pronunciation_error: None,
                }),
            }
        }
        exchanges
    }
}

pub enum Event {
    Started,
    Fragment(Fragment),
    Finished {
        usage: Option<Value>,
        error: Option<String>,
        recording: Result<crate::audio::LiveRecording, String>,
    },
}

/// A receiver belongs to exactly one session. Dropping it cancels its worker;
/// late events therefore cannot cross into a repeated or replacement exercise.
pub struct Connection {
    pub events: mpsc::Receiver<Event>,
    close: mpsc::Sender<()>,
    abort: Arc<AtomicBool>,
}
impl Connection {
    pub fn start(run: Run, key: String) -> Result<Self, String> {
        let (sender, events) = mpsc::channel();
        let (close, commands) = mpsc::channel();
        let abort = Arc::new(AtomicBool::new(false));
        let worker_abort = abort.clone();
        std::thread::Builder::new()
            .name("langout-live".into())
            .spawn(move || {
                let mut audio = Devices(None);
                let mut capture = crate::audio::LiveCapture::default();
                let result = session(
                    &run,
                    &key,
                    &commands,
                    &worker_abort,
                    &sender,
                    &mut audio,
                    &mut capture,
                );
                audio.stop();
                if worker_abort.load(Ordering::Relaxed) {
                    return;
                }
                let (usage, error) = match result {
                    Ok(usage) => (Some(usage), None),
                    Err(error) => (None, Some(error)),
                };
                let _ = sender.send(Event::Finished {
                    usage,
                    error,
                    recording: capture.finish(),
                });
            })
            .map_err(|e| format!("Could not start GPT-Live: {e}"))?;
        Ok(Self {
            events,
            close,
            abort,
        })
    }
    pub fn finish(&self) {
        let _ = self.close.send(());
    }
}
impl Drop for Connection {
    fn drop(&mut self) {
        self.abort.store(true, Ordering::Relaxed);
    }
}

fn start_event(run: &Run) -> Value {
    let profile = run
        .scene
        .voice_profile
        .as_ref()
        .map(|p| {
            format!(
                "Fictional adult performance: {}, {}; {}.",
                p.age_impression.label(),
                p.gender_presentation.label(),
                p.delivery
            )
        })
        .unwrap_or_default();
    json!({"type":"session.start","session":{
        "model":run.settings.live_model,"store":false,
        "instructions":format!("Act as the conversation partner in a language-learning roleplay. Speak {} at {} level. Stay in character, keep replies concise, and leave disclosures, enquiries and decisions to the learner. Do not coach or reveal hidden learner constraints. Never assume an allergy or other private fact before the learner says it. Respond naturally to their speech; do not grade them or delegate work. {} Role and independently known world facts: {}",run.settings.target,run.settings.level,profile,run.scene.partner_context),
        "audio":{"format":{"type":"audio/pcm","rate":16000},"output":{"voice":run.scene.voice_profile.as_ref().map(|p| &p.voice).unwrap_or(&run.settings.live_voice_name)}},
        "input":[{"type":"message","role":"developer","content":[{"type":"input_text","text":format!("Begin now in {} with this opening, then listen: {}",run.settings.target,run.scene.opening.text)}]}]
    }})
}

trait Audio {
    fn start(&mut self) -> Result<(), String>;
    fn input(&mut self) -> Result<Option<Vec<u8>>, String>;
    fn output(&mut self, bytes: &[u8]) -> Result<(), String>;
    fn stop(&mut self);
}
struct Devices(Option<crate::audio::LiveAudio>);
impl Audio for Devices {
    fn start(&mut self) -> Result<(), String> {
        self.0 = Some(crate::audio::LiveAudio::start()?);
        Ok(())
    }
    fn input(&mut self) -> Result<Option<Vec<u8>>, String> {
        self.0
            .as_mut()
            .expect("audio starts after session.started")
            .input()
    }
    fn output(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.0
            .as_mut()
            .expect("audio starts after session.started")
            .output(bytes);
        Ok(())
    }
    fn stop(&mut self) {
        self.0 = None;
    }
}

type Socket = WebSocket<MaybeTlsStream<TcpStream>>;
fn connect(run: &Run, key: &str) -> Result<Socket, String> {
    // Share the existing remote HTTPS/local HTTP and credential validation.
    crate::provider::Provider::new(&run.settings, key.into())?;
    let mut url = reqwest::Url::parse(&run.settings.base_url).map_err(|_| "Invalid API URL.")?;
    let host = url
        .host_str()
        .ok_or("API URL needs a hostname.")?
        .trim_matches(['[', ']'])
        .to_owned();
    let port = url.port_or_known_default().ok_or("API URL needs a port.")?;
    let scheme = if url.scheme() == "https" { "wss" } else { "ws" };
    url.set_scheme(scheme)
        .map_err(|_| "Invalid WebSocket URL.")?;
    url.set_path(&format!(
        "{}/live/sessions",
        url.path().trim_end_matches('/')
    ));
    let mut request = url
        .as_str()
        .into_client_request()
        .map_err(|_| "Invalid WebSocket request.")?;
    request.headers_mut().insert(
        "Authorization",
        format!("Bearer {key}")
            .parse()
            .map_err(|_| "Invalid API key header.")?,
    );
    let addresses = (host.as_str(), port)
        .to_socket_addrs()
        .map_err(|e| format!("Cannot resolve API host: {e}"))?;
    let mut connection = None;
    for address in addresses {
        match TcpStream::connect_timeout(&address, Duration::from_secs(10)) {
            Ok(stream) => {
                connection = Some(stream);
                break;
            }
            Err(_) => continue,
        }
    }
    let stream = connection.ok_or("Cannot connect to GPT-Live. Check the API host and network.")?;
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .map_err(|e| e.to_string())?;
    stream
        .set_write_timeout(Some(Duration::from_secs(5)))
        .map_err(|e| e.to_string())?;
    let (mut socket, _) = tungstenite::client_tls(request, stream)
        .map_err(|e| format!("GPT-Live handshake failed: {e}"))?;
    let tcp = match socket.get_mut() {
        MaybeTlsStream::Plain(tcp) => tcp,
        MaybeTlsStream::Rustls(tls) => &mut tls.sock,
        _ => return Err("Unsupported WebSocket transport.".into()),
    };
    tcp.set_read_timeout(Some(Duration::from_millis(10)))
        .map_err(|e| e.to_string())?;
    tcp.set_nodelay(true).map_err(|e| e.to_string())?;
    Ok(socket)
}
fn send(socket: &mut Socket, event: Value) -> Result<(), String> {
    socket
        .send(Message::Text(event.to_string().into()))
        .map_err(|e| format!("GPT-Live send failed: {e}"))
}
fn session(
    run: &Run,
    key: &str,
    close: &mpsc::Receiver<()>,
    abort: &AtomicBool,
    events: &mpsc::Sender<Event>,
    audio: &mut impl Audio,
    capture: &mut crate::audio::LiveCapture,
) -> Result<Value, String> {
    let mut socket = connect(run, key)?;
    if abort.load(Ordering::Relaxed) {
        return Err("GPT-Live cancelled.".into());
    }
    send(&mut socket, start_event(run))?;
    let mut started = false;
    let mut closing = false;
    let mut finish_requested = false;
    let mut deadline = Some(Instant::now() + Duration::from_secs(30));
    loop {
        if abort.load(Ordering::Relaxed) {
            return Err("GPT-Live cancelled.".into());
        }
        if deadline.is_some_and(|d| Instant::now() > d) {
            return Err(if closing {
                "GPT-Live did not finalize within 15 seconds; the transcript may be incomplete."
            } else {
                "GPT-Live session startup timed out."
            }
            .into());
        }
        finish_requested |= close.try_recv().is_ok();
        if started && !closing && finish_requested {
            audio.stop();
            send(&mut socket, json!({"type":"session.close"}))?;
            closing = true;
            deadline = Some(Instant::now() + Duration::from_secs(15));
        }
        if started && !closing {
            for _ in 0..8 {
                let Some(bytes) = audio.input()? else {
                    break;
                };
                capture.push(&bytes);
                send(
                    &mut socket,
                    json!({"type":"session.input_audio.append","audio":STANDARD.encode(bytes)}),
                )?;
            }
        }
        let message = match socket.read() {
            Ok(message) => message,
            Err(tungstenite::Error::Io(e))
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                continue;
            }
            Err(e) => return Err(format!("GPT-Live disconnected before finalization: {e}")),
        };
        let Message::Text(text) = message else {
            if matches!(message, Message::Close(_)) {
                return Err(
                    "GPT-Live closed without session.closed; the transcript may be incomplete."
                        .into(),
                );
            }
            continue;
        };
        let event: Value =
            serde_json::from_str(&text).map_err(|e| format!("Invalid GPT-Live event: {e}"))?;
        match event["type"].as_str() {
            Some("session.started") => {
                if started {
                    return Err("GPT-Live started the same session twice.".into());
                }
                started = true;
                if !finish_requested {
                    audio.start()?;
                    deadline = None;
                }
                let _ = events.send(Event::Started);
            }
            Some("session.input_transcript.delta" | "session.output_transcript.delta") => {
                let fragment = parse_fragment(&event)?;
                let _ = events.send(Event::Fragment(fragment));
            }
            Some("session.output_audio.delta") if started && !closing => {
                let bytes = STANDARD
                    .decode(
                        event["delta"]
                            .as_str()
                            .ok_or("Missing GPT-Live audio delta.")?,
                    )
                    .map_err(|e| format!("Invalid GPT-Live PCM: {e}"))?;
                audio.output(&bytes)?;
            }
            Some("session.closed") => {
                audio.stop();
                if !started {
                    return Err("GPT-Live closed before session.started.".into());
                }
                let _ = socket.close(None);
                return Ok(event["usage"].clone());
            }
            Some("error") => {
                return Err(format!(
                    "GPT-Live: {}",
                    event["error"]["message"]
                        .as_str()
                        .unwrap_or("The provider rejected the session.")
                ));
            }
            _ => {}
        }
    }
}

fn parse_fragment(event: &Value) -> Result<Fragment, String> {
    let speaker = match event["type"].as_str() {
        Some("session.input_transcript.delta") => Speaker::Learner,
        Some("session.output_transcript.delta") => Speaker::Partner,
        _ => return Err("Not a GPT-Live transcript event.".into()),
    };
    let text = event["delta"]
        .as_str()
        .ok_or("Missing transcript text.")?
        .to_owned();
    let start_ms = event["start_ms"]
        .as_f64()
        .ok_or("Missing transcript start timestamp.")?;
    let end_ms = event["end_ms"]
        .as_f64()
        .ok_or("Missing transcript end timestamp.")?;
    if !start_ms.is_finite() || !end_ms.is_finite() || start_ms < 0.0 || end_ms < start_ms {
        return Err("Invalid transcript interval.".into());
    }
    Ok(Fragment {
        speaker,
        text,
        start_ms,
        end_ms,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::{AgeImpression, GenderPresentation, Settings, VoiceProfile};
    use std::net::TcpListener;

    fn run(base_url: String) -> Run {
        let settings = Settings {
            live_voice: true,
            base_url,
            auto_voice_profile: false,
            ..Settings::default()
        };
        let mut scene = crate::demo::scene(&settings).expect("restaurant fixture");
        scene.brief_native = "UNDISCLOSED_LEARNER_SECRET".into();
        scene.brief_target = "UNDISCLOSED_LEARNER_SECRET".into();
        scene.resolved_scenario = "UNDISCLOSED_LEARNER_SECRET".into();
        scene.goals = vec!["UNDISCLOSED_LEARNER_SECRET".into()];
        scene.opening.text = "いらっしゃいませ。".into();
        Run::new(settings, scene)
    }
    fn delta(speaker: Speaker, text: &str, start: u64, end: u64) -> Value {
        json!({"type":if speaker==Speaker::Learner {"session.input_transcript.delta"} else {"session.output_transcript.delta"},"delta":text,"start_ms":start,"end_ms":end})
    }

    /// Official GPT-Live transcript deltas are independent timestamped streams,
    /// with no completed-turn markers. Late delivery and overlapping speech
    /// must retain every space and repeated word for both captions and export.
    #[test]
    fn overlapping_transcripts_preserve_exact_text_and_timeline() {
        let mut transcript = Transcript::default();
        for event in [
            delta(Speaker::Learner, "I'd like", 1000, 1300),
            delta(Speaker::Partner, "はい", 1200, 1400),
            delta(Speaker::Learner, " tea.", 1900, 2400),
            delta(Speaker::Learner, " like", 1400, 1800),
            delta(Speaker::Partner, "。どうぞ。", 1500, 2500),
            delta(Speaker::Learner, "ありがとう。", 6000, 6800),
        ] {
            transcript
                .fragments
                .push(parse_fragment(&event).expect("documented transcript delta"));
        }
        let captions = transcript.captions();
        assert_eq!(captions.len(), 3);
        assert_eq!(captions[0].text, "I'd like tea. like");
        assert_eq!((captions[0].start_ms, captions[0].end_ms), (1000.0, 2400.0));
        assert_eq!(captions[1].text, "はい。どうぞ。");
        assert_eq!(captions[2].text, "ありがとう。");
        let exchanges = transcript.exchanges();
        assert_eq!(exchanges.len(), 2);
        assert_eq!(exchanges[0].answer, "I'd like tea. like");
        assert!(exchanges[0].started_after.is_none());
        assert!(exchanges[0].pronunciation.is_none());
        let exported: Transcript =
            serde_json::from_value(serde_json::to_value(&transcript).expect("export fragments"))
                .expect("read export");
        assert_eq!(exported.fragments.len(), 6);
        assert_eq!(exported.fragments[2].start_ms, 1900.0);
        assert_eq!(exported.fragments[3].text, " like");
        assert!(parse_fragment(&json!({"type":"session.input_transcript.delta","delta":"text","start_ms":200,"end_ms":100})).is_err());
        let fractional = parse_fragment(&json!({"type":"session.input_transcript.delta","delta":" oui","start_ms":0.25,"end_ms":0.5})).expect("numeric timestamps can be fractional milliseconds");
        assert_eq!((fractional.start_ms, fractional.end_ms), (0.25, 0.5));
    }

    /// Voice performance and the restricted actor context may reach the live
    /// model; the learner brief, objectives and resolved secrets must not.
    /// A different configured voice/model is a supported change.
    #[test]
    fn live_configuration_preserves_the_partner_knowledge_boundary() {
        let mut run = run("https://api.openai.com/v1".into());
        run.settings.live_model = "configured-live-model".into();
        run.settings.live_voice_name = "shida".into();
        for voice in [None, Some("marin")] {
            run.scene.voice_profile = voice.map(|voice| VoiceProfile {
                voice: voice.into(),
                age_impression: AgeImpression::OlderAdult,
                gender_presentation: GenderPresentation::Androgynous,
                delivery: "Warm and measured".into(),
            });
            let event = start_event(&run);
            let text = event.to_string();
            assert!(!text.contains("UNDISCLOSED_LEARNER_SECRET"));
            assert_eq!(event["session"]["model"], "configured-live-model");
            assert_eq!(
                event["session"]["audio"]["output"]["voice"],
                voice.unwrap_or("shida")
            );
            assert_eq!(
                event["session"]["audio"]["format"],
                json!({"type":"audio/pcm","rate":16000})
            );
            assert_eq!(event["session"]["store"], false);
            assert!(!text.contains("server_vad"));
            assert!(!text.contains("silero"));
        }
    }

    struct FixtureAudio {
        started: bool,
        input: Option<Vec<u8>>,
        output: Vec<u8>,
        close_after_audio: mpsc::Sender<()>,
    }

    /// Finishing while connecting must wait for session.started before sending
    /// session.close, and must never briefly activate the microphone.
    #[test]
    fn finish_during_startup_obeys_the_handshake_without_opening_audio() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("startup fixture");
        let base = format!(
            "http://{}/v1",
            listener.local_addr().expect("fixture address")
        );
        let server = std::thread::spawn(move || {
            let (tcp, _) = listener.accept().expect("fixture connection");
            tcp.set_read_timeout(Some(Duration::from_secs(5)))
                .expect("fixture timeout");
            let mut socket = tungstenite::accept(tcp).expect("fixture handshake");
            let _ = socket.read().expect("session start");
            socket
                .send(Message::Text(
                    json!({"type":"session.started"}).to_string().into(),
                ))
                .expect("started");
            let event: Value = serde_json::from_str(
                socket
                    .read()
                    .expect("close after started")
                    .to_text()
                    .expect("close JSON"),
            )
            .expect("close event");
            assert_eq!(event["type"], "session.close");
            socket
                .send(Message::Text(
                    json!({"type":"session.closed","usage":{}})
                        .to_string()
                        .into(),
                ))
                .expect("closed");
        });
        let (close, commands) = mpsc::channel();
        close.send(()).expect("early finish");
        let (sender, _) = mpsc::channel();
        let mut audio = FixtureAudio {
            started: false,
            input: Some(vec![0, 0]),
            output: Vec::new(),
            close_after_audio: close,
        };
        session(
            &run(base),
            "fixture-key",
            &commands,
            &AtomicBool::new(false),
            &sender,
            &mut audio,
            &mut crate::audio::LiveCapture::default(),
        )
        .expect("finalized without audio");
        server.join().expect("fixture assertions");
        assert_eq!(audio.input, Some(vec![0, 0]), "never read microphone PCM");
        assert!(audio.output.is_empty());
        assert!(!audio.started);
    }
    impl Audio for FixtureAudio {
        fn start(&mut self) -> Result<(), String> {
            self.started = true;
            Ok(())
        }
        fn input(&mut self) -> Result<Option<Vec<u8>>, String> {
            assert!(self.started, "microphone must wait for session.started");
            Ok(self.input.take())
        }
        fn output(&mut self, bytes: &[u8]) -> Result<(), String> {
            assert!(self.started);
            self.output.extend_from_slice(bytes);
            self.close_after_audio.send(()).expect("finish request");
            Ok(())
        }
        fn stop(&mut self) {
            self.started = false;
        }
    }

    /// A real WebSocket fixture exercises the documented Live protocol, not the
    /// legacy Realtime event names. Final transcripts can arrive after close is
    /// requested; losing them would silently truncate the retrospective. Device
    /// IO uses known PCM here so this requires no microphone or paid API call.
    #[test]
    #[allow(clippy::result_large_err)] // Tungstenite fixes the handshake callback's error type.
    fn websocket_streams_pcm_and_drains_final_transcripts() {
        for finalize in [true, false] {
            let listener = TcpListener::bind("127.0.0.1:0").expect("local WebSocket fixture");
            let base = format!(
                "http://{}/v1",
                listener.local_addr().expect("fixture address")
            );
            let server = std::thread::spawn(move || {
                let (tcp, _) = listener.accept().expect("fixture connection");
                tcp.set_read_timeout(Some(Duration::from_secs(5)))
                    .expect("fixture read timeout");
                let mut socket = tungstenite::accept_hdr(
                    tcp,
                    |request: &tungstenite::handshake::server::Request, response| {
                        assert_eq!(request.uri().path(), "/v1/live/sessions");
                        assert!(request.uri().query().is_none());
                        assert_eq!(request.headers()["Authorization"], "Bearer fixture-key");
                        Ok(response)
                    },
                )
                .expect("fixture handshake");
                let start: Value = serde_json::from_str(
                    socket
                        .read()
                        .expect("session.start")
                        .to_text()
                        .expect("JSON start"),
                )
                .expect("session JSON");
                assert_eq!(start["type"], "session.start");
                socket
                    .send(Message::Text(
                        json!({"type":"session.started","session":{"id":"fixture"}})
                            .to_string()
                            .into(),
                    ))
                    .expect("start acknowledgment");
                let input: Value = serde_json::from_str(
                    socket
                        .read()
                        .expect("input audio")
                        .to_text()
                        .expect("JSON input"),
                )
                .expect("input JSON");
                assert_eq!(input["type"], "session.input_audio.append");
                assert_eq!(
                    STANDARD
                        .decode(input["audio"].as_str().expect("base64 input"))
                        .expect("raw PCM"),
                    vec![0, 0, 0, 64]
                );
                for event in [
                    delta(Speaker::Learner, "お茶", 1000, 1500),
                    json!({"type":"session.output_audio.delta","delta":STANDARD.encode([0u8,128,0,64])}),
                ] {
                    socket
                        .send(Message::Text(event.to_string().into()))
                        .expect("stream event");
                }
                let close: Value = serde_json::from_str(
                    socket
                        .read()
                        .expect("session close")
                        .to_text()
                        .expect("JSON close"),
                )
                .expect("close JSON");
                assert_eq!(close["type"], "session.close");
                for event in [
                    delta(Speaker::Partner, "はい。", 1200, 1700),
                    delta(Speaker::Learner, "をください。", 1600, 2500),
                ] {
                    socket
                        .send(Message::Text(event.to_string().into()))
                        .expect("final transcript");
                }
                if finalize {
                    socket
                        .send(Message::Text(
                            json!({"type":"session.closed","usage":{"input_audio_seconds":2.5}})
                                .to_string()
                                .into(),
                        ))
                        .expect("session finalization");
                } else {
                    socket.close(None).expect("early disconnect");
                }
            });
            let (close, commands) = mpsc::channel();
            let (sender, events) = mpsc::channel();
            let mut audio = FixtureAudio {
                started: false,
                input: Some(vec![0, 0, 0, 64]),
                output: Vec::new(),
                close_after_audio: close,
            };
            let mut capture = crate::audio::LiveCapture::default();
            let result = session(
                &run(base),
                "fixture-key",
                &commands,
                &AtomicBool::new(false),
                &sender,
                &mut audio,
                &mut capture,
            );
            server.join().expect("fixture checks");
            if finalize {
                assert_eq!(
                    result.expect("finalized session")["input_audio_seconds"],
                    2.5
                );
            } else {
                assert!(
                    result
                        .expect_err("disconnect must not report finalization")
                        .contains("without session.closed")
                );
            }
            assert!(!audio.started, "finishing stops local audio");
            assert_eq!(audio.output, vec![0, 128, 0, 64]);
            let recording = capture.finish().expect("retained microphone audio");
            assert_eq!(recording.clips.len(), 1);
            let mut wav = hound::WavReader::new(std::io::Cursor::new(&recording.clips[0].wav))
                .expect("microphone WAV");
            assert_eq!(wav.spec().sample_rate, 16000);
            assert_eq!(
                wav.samples::<i16>()
                    .collect::<Result<Vec<_>, _>>()
                    .expect("mic samples"),
                vec![0, 16384],
                "only input PCM is retained, including on disconnect"
            );
            let mut transcript = Transcript::default();
            for event in events.try_iter() {
                if let Event::Fragment(fragment) = event {
                    transcript.fragments.push(fragment);
                }
            }
            assert_eq!(
                transcript.fragments.len(),
                3,
                "drain transcript after requesting close"
            );
            assert_eq!(transcript.captions()[0].text, "お茶をください。");
            assert_eq!(transcript.captions()[1].text, "はい。");
        }
    }
}
