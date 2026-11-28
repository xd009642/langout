use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample, SizedSample};
use silero::{VadConfig, VadSession, VadTransition};
use std::collections::VecDeque;
use std::io::Cursor;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::JoinHandle;
use std::time::Duration;

pub const MAX_RECORDING_SECONDS: usize = 90;
pub const MAX_LIVE_RECORDING_SECONDS: usize = 30 * 60;
const PCM_RATE: usize = 16000;
const VAD_FRAME: usize = 512;
const PRE_SPEECH_SAMPLES: usize = PCM_RATE * 128 / 1000;
const POST_SPEECH_SAMPLES: usize = PCM_RATE * 160 / 1000;
// Silero confirms a start after >90ms of speech, in 32ms frames. Allow the
// confirmation to arrive before deciding an otherwise unanswered turn timed out.
pub const VAD_START_GRACE: Duration = Duration::from_millis(192);

struct Utterance {
    vad: VadSession,
    samples: Vec<f32>,
    processed: usize,
    onset: Option<Duration>,
    end_sample: Option<usize>,
}
impl Utterance {
    fn new(threshold: f32, silence_ms: u64) -> Result<Self, String> {
        // Keep model timestamps unpadded for the response clock. Padding belongs
        // only to the exported clip, not to when the learner actually started.
        let config = VadConfig {
            positive_speech_threshold: threshold,
            negative_speech_threshold: threshold - 0.15,
            pre_speech_pad: Duration::ZERO,
            post_speech_pad: Duration::ZERO,
            redemption_time: Duration::from_millis(silence_ms),
            sample_rate: PCM_RATE,
            min_speech_time: Duration::from_millis(90),
        };
        let vad = VadSession::new(config)
            .map_err(|e| format!("Cannot load Silero speech detector: {e}"))?;
        Ok(Self {
            vad,
            samples: Vec::new(),
            processed: 0,
            onset: None,
            end_sample: None,
        })
    }

    fn push(&mut self, samples: &[f32]) -> Result<(), String> {
        let remaining = (PCM_RATE * MAX_RECORDING_SECONDS).saturating_sub(self.samples.len());
        self.samples
            .extend_from_slice(&samples[..samples.len().min(remaining)]);
        while self.processed + VAD_FRAME <= self.samples.len() && self.end_sample.is_none() {
            let events = self
                .vad
                .process(&self.samples[self.processed..self.processed + VAD_FRAME])
                .map_err(|e| format!("Speech detection failed: {e}"))?;
            self.processed += VAD_FRAME;
            for event in events {
                match event {
                    VadTransition::SpeechStart { timestamp_ms } => {
                        self.onset = Some(Duration::from_millis(timestamp_ms as u64));
                    }
                    VadTransition::SpeechEnd {
                        end_timestamp_ms, ..
                    } => {
                        self.end_sample = Some(end_timestamp_ms * PCM_RATE / 1000);
                    }
                }
            }
        }
        Ok(())
    }

    fn full(&self) -> bool {
        self.samples.len() == PCM_RATE * MAX_RECORDING_SECONDS
    }

    fn finish(self) -> Result<RecordedClip, String> {
        let onset = self
            .onset
            .ok_or("No speech detected. Try again or adjust speech sensitivity.")?;
        let start =
            (onset.as_millis() as usize * PCM_RATE / 1000).saturating_sub(PRE_SPEECH_SAMPLES);
        // Manual stop retains any unprocessed final syllable. If the model has
        // already heard silence, retain just a short tail instead of the wait.
        let speech_end = self.end_sample.unwrap_or_else(|| {
            if self.vad.current_silence_samples() == 0 {
                self.samples.len()
            } else {
                self.processed - self.vad.current_silence_samples()
            }
        });
        let end = (speech_end + POST_SPEECH_SAMPLES).min(self.samples.len());
        Ok(RecordedClip {
            wav: encode_wav(&self.samples[start..end])?,
            onset,
        })
    }
}

/// Preserve resampling phase across callbacks. Binning source intervals rather
/// than dropping samples keeps the same speech energy as the WAV conversion.
struct PcmResampler {
    rate: usize,
    buffer: VecDeque<f32>,
    base: usize,
    received: usize,
    output_index: usize,
}
impl PcmResampler {
    fn new(rate: usize) -> Self {
        Self {
            rate,
            buffer: VecDeque::new(),
            base: 0,
            received: 0,
            output_index: 0,
        }
    }
    fn process(&mut self, input: &[f32]) -> Vec<f32> {
        let mut output = Vec::with_capacity(input.len() * PCM_RATE / self.rate + 1);
        for &sample in input {
            self.buffer.push_back(sample);
            self.received += 1;
            loop {
                let begin = self.output_index * self.rate / PCM_RATE;
                let end = ((self.output_index + 1) * self.rate / PCM_RATE).max(begin + 1);
                if end > self.received {
                    break;
                }
                let sum = self
                    .buffer
                    .range(begin - self.base..end - self.base)
                    .sum::<f32>();
                output.push(sum / (end - begin) as f32);
                self.output_index += 1;
            }
            let next_begin = self.output_index * self.rate / PCM_RATE;
            while self.base < next_begin {
                self.buffer.pop_front();
                self.base += 1;
            }
        }
        output
    }
}

#[derive(Clone, Default)]
pub struct RecordingStatus {
    pub onset: Option<Duration>,
    pub rms: f32,
    pub complete: bool,
    pub error: Option<String>,
}

pub struct RecordedClip {
    pub wav: Vec<u8>,
    pub onset: Duration,
}

pub struct Recording {
    stream: Option<cpal::Stream>,
    status: Arc<Mutex<RecordingStatus>>,
    cancel: Arc<AtomicBool>,
    worker: Option<JoinHandle<Result<RecordedClip, String>>>,
}

impl Recording {
    pub fn start(threshold: f32, silence_ms: u64) -> Result<Self, String> {
        let utterance = Utterance::new(threshold, silence_ms)?;
        let device = cpal::default_host()
            .default_input_device()
            .ok_or("No microphone is available. Connect one or use typed replies.")?;
        let supported = device
            .default_input_config()
            .map_err(|e| format!("Cannot configure microphone: {e}"))?;
        let config = supported.config();
        if config.sample_rate < 8000 || config.sample_rate > 192000 || config.channels == 0 {
            return Err("Microphone needs 8–192 kHz audio with at least one channel.".into());
        }
        let (sender, receiver) = mpsc::sync_channel(32);
        let status = Arc::new(Mutex::new(RecordingStatus::default()));
        let overrun = Arc::new(AtomicBool::new(false));
        let cancel = Arc::new(AtomicBool::new(false));
        let stream = match supported.sample_format() {
            cpal::SampleFormat::F32 => input_stream::<f32>(&device, config, sender, status.clone(), overrun.clone()),
            cpal::SampleFormat::F64 => input_stream::<f64>(&device, config, sender, status.clone(), overrun.clone()),
            cpal::SampleFormat::I16 => input_stream::<i16>(&device, config, sender, status.clone(), overrun.clone()),
            cpal::SampleFormat::I32 => input_stream::<i32>(&device, config, sender, status.clone(), overrun.clone()),
            cpal::SampleFormat::U16 => input_stream::<u16>(&device, config, sender, status.clone(), overrun.clone()),
            other => return Err(format!("Unsupported microphone sample format: {other}. Use another input device or typed replies.")),
        }.map_err(|e|format!("Cannot open microphone: {e}"))?;
        let worker_status = status.clone();
        let worker_cancel = cancel.clone();
        let worker = std::thread::Builder::new()
            .name("langout-vad".into())
            .spawn(move || {
                let result = analyse_recording(
                    utterance,
                    config.sample_rate as usize,
                    receiver,
                    &worker_status,
                    &worker_cancel,
                    &overrun,
                );
                if let Ok(mut status) = worker_status.lock() {
                    status.complete = true;
                    if let Err(error) = &result {
                        status.error = Some(error.clone());
                    }
                }
                result
            })
            .map_err(|e| format!("Cannot start speech detection: {e}"))?;
        let recording = Self {
            stream: Some(stream),
            status,
            cancel,
            worker: Some(worker),
        };
        recording
            .stream
            .as_ref()
            .expect("stream was just constructed")
            .play()
            .map_err(|e| format!("Cannot start microphone: {e}"))?;
        Ok(recording)
    }

    pub fn status(&self) -> Result<RecordingStatus, String> {
        self.status
            .lock()
            .map(|s| s.clone())
            .map_err(|_| "Microphone capture failed. Please start a new recording.".into())
    }
    pub fn pause(&self, paused: bool) -> Result<(), String> {
        let stream = self
            .stream
            .as_ref()
            .expect("an active recording owns its stream");
        let result = if paused {
            stream.pause()
        } else {
            stream.play()
        };
        result.map_err(|e| format!("Cannot change microphone state: {e}"))
    }
    /// Called on a worker: drain captured audio before finalising a manual stop.
    pub fn finish(mut self) -> Result<RecordedClip, String> {
        drop(self.stream.take());
        self.worker
            .take()
            .expect("recording worker is joined only once")
            .join()
            .map_err(|_| "Speech detection worker stopped unexpectedly.".to_owned())?
    }
}
impl Drop for Recording {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

fn analyse_recording(
    mut utterance: Utterance,
    rate: usize,
    receiver: mpsc::Receiver<Vec<f32>>,
    status: &Mutex<RecordingStatus>,
    cancel: &AtomicBool,
    overrun: &AtomicBool,
) -> Result<RecordedClip, String> {
    let mut resampler = PcmResampler::new(rate);
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("Recording cancelled.".into());
        }
        if overrun.load(Ordering::Relaxed) {
            return Err(
                "Speech detection could not keep up with the microphone. Please try again.".into(),
            );
        }
        let samples = match receiver.recv_timeout(Duration::from_millis(20)) {
            Ok(samples) => samples,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        };
        let pcm = resampler.process(&samples);
        utterance.push(&pcm)?;
        let rms = if pcm.is_empty() {
            0.0
        } else {
            (pcm.iter().map(|s| s * s).sum::<f32>() / pcm.len() as f32).sqrt()
        };
        let mut status = status.lock().map_err(|_| "Microphone status failed.")?;
        if let Some(error) = &status.error {
            return Err(error.clone());
        }
        status.rms = rms;
        status.onset = utterance.onset;
        if utterance.end_sample.is_some() || utterance.full() {
            break;
        }
    }
    utterance.finish()
}

fn input_stream<T>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    sender: mpsc::SyncSender<Vec<f32>>,
    status: Arc<Mutex<RecordingStatus>>,
    overrun: Arc<AtomicBool>,
) -> Result<cpal::Stream, cpal::Error>
where
    T: SizedSample + Sample,
    f32: FromSample<T>,
{
    let channels = usize::from(config.channels);
    device.build_input_stream(
        config,
        move |data: &[T], _| {
            let mono = data
                .chunks_exact(channels)
                .map(|frame| {
                    frame.iter().map(|&s| f32::from_sample(s)).sum::<f32>() / channels as f32
                })
                .collect();
            // Inference and resampling never run on CPAL's real-time callback. A full
            // bounded queue is an explicit failure, not silently dropped speech.
            if let Err(mpsc::TrySendError::Full(_)) = sender.try_send(mono) {
                overrun.store(true, Ordering::Relaxed);
            }
        },
        move |error| {
            if let Ok(mut status) = status.lock() {
                status.error = Some(format!("Microphone stream failed: {error}"));
            }
        },
        Some(Duration::from_secs(5)),
    )
}

fn encode_wav(samples: &[f32]) -> Result<Vec<u8>, String> {
    let mut bytes = Cursor::new(Vec::new());
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: PCM_RATE as u32,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::new(&mut bytes, spec).map_err(|e| e.to_string())?;
    for &value in samples {
        writer
            .write_sample((value.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16)
            .map_err(|e| e.to_string())?;
    }
    writer.finalize().map_err(|e| e.to_string())?;
    Ok(bytes.into_inner())
}
pub struct Playback {
    player: rodio::Player,
    output: Arc<rodio::MixerDeviceSink>,
}

/// Bounded in-memory retention of the PCM sent to GPT-Live for later coaching.
#[derive(Default)]
pub struct LiveCapture {
    pcm: Vec<u8>,
    truncated: bool,
}
pub struct LiveClip {
    pub wav: Vec<u8>,
    pub start_seconds: f64,
    pub end_seconds: f64,
}
#[derive(Default)]
pub struct LiveRecording {
    pub clips: Vec<LiveClip>,
    pub truncated: bool,
}
impl LiveCapture {
    /// Retain only outgoing microphone PCM, never the generated partner audio.
    /// Bound retention without interrupting a longer conversation's stream.
    pub fn push(&mut self, bytes: &[u8]) {
        debug_assert_eq!(
            bytes.len() % 2,
            0,
            "microphone supplies complete PCM16 samples"
        );
        let available = MAX_LIVE_RECORDING_SECONDS * PCM_RATE * 2 - self.pcm.len();
        let retained = bytes.len().min(available);
        self.pcm.extend_from_slice(&bytes[..retained]);
        self.truncated |= retained < bytes.len();
    }

    pub fn finish(self) -> Result<LiveRecording, String> {
        let mut clips = Vec::new();
        let clip_bytes = MAX_RECORDING_SECONDS * PCM_RATE * 2;
        for (index, pcm) in self.pcm.chunks(clip_bytes).enumerate() {
            let mut wav = Cursor::new(Vec::new());
            let mut writer = hound::WavWriter::new(
                &mut wav,
                hound::WavSpec {
                    channels: 1,
                    sample_rate: PCM_RATE as u32,
                    bits_per_sample: 16,
                    sample_format: hound::SampleFormat::Int,
                },
            )
            .map_err(|e| format!("Could not encode live recording: {e}"))?;
            for sample in pcm.as_chunks::<2>().0 {
                writer
                    .write_sample(i16::from_le_bytes(*sample))
                    .map_err(|e| format!("Could not encode live recording: {e}"))?;
            }
            writer
                .finalize()
                .map_err(|e| format!("Could not encode live recording: {e}"))?;
            let start_seconds = (index * MAX_RECORDING_SECONDS) as f64;
            clips.push(LiveClip {
                wav: wav.into_inner(),
                start_seconds,
                end_seconds: start_seconds + pcm.len() as f64 / (PCM_RATE * 2) as f64,
            });
        }
        Ok(LiveRecording {
            clips,
            truncated: self.truncated,
        })
    }
}

/// Continuous PCM transport for GPT-Live. The existing resampler supplies 16 kHz
/// mono; no local utterance detector or silence clipping belongs in this path.
pub struct LiveAudio {
    _stream: cpal::Stream,
    input: mpsc::Receiver<Vec<f32>>,
    status: Arc<Mutex<RecordingStatus>>,
    overrun: Arc<AtomicBool>,
    resampler: PcmResampler,
    player: rodio::Player,
    _output: rodio::MixerDeviceSink,
    decoder: PcmDecoder,
}
impl LiveAudio {
    pub fn start() -> Result<Self, String> {
        let device = cpal::default_host()
            .default_input_device()
            .ok_or("No microphone is available.")?;
        let supported = device
            .default_input_config()
            .map_err(|e| format!("Cannot configure microphone: {e}"))?;
        let config = supported.config();
        if !(8000..=192000).contains(&config.sample_rate) || config.channels == 0 {
            return Err("Microphone needs 8–192 kHz audio with at least one channel.".into());
        }
        let (sender, input) = mpsc::sync_channel(32);
        let status = Arc::new(Mutex::new(RecordingStatus::default()));
        let overrun = Arc::new(AtomicBool::new(false));
        let stream = match supported.sample_format() {
            cpal::SampleFormat::F32 => {
                input_stream::<f32>(&device, config, sender, status.clone(), overrun.clone())
            }
            cpal::SampleFormat::F64 => {
                input_stream::<f64>(&device, config, sender, status.clone(), overrun.clone())
            }
            cpal::SampleFormat::I16 => {
                input_stream::<i16>(&device, config, sender, status.clone(), overrun.clone())
            }
            cpal::SampleFormat::I32 => {
                input_stream::<i32>(&device, config, sender, status.clone(), overrun.clone())
            }
            cpal::SampleFormat::U16 => {
                input_stream::<u16>(&device, config, sender, status.clone(), overrun.clone())
            }
            other => return Err(format!("Unsupported microphone sample format: {other}.")),
        }
        .map_err(|e| format!("Cannot open microphone: {e}"))?;
        let output = rodio::DeviceSinkBuilder::open_default_sink()
            .map_err(|e| format!("Cannot open speakers: {e}"))?;
        let player = rodio::Player::connect_new(output.mixer());
        stream
            .play()
            .map_err(|e| format!("Cannot start microphone: {e}"))?;
        Ok(Self {
            _stream: stream,
            input,
            status,
            overrun,
            resampler: PcmResampler::new(config.sample_rate as usize),
            player,
            _output: output,
            decoder: PcmDecoder::default(),
        })
    }

    pub fn input(&mut self) -> Result<Option<Vec<u8>>, String> {
        if self.overrun.load(Ordering::Relaxed) {
            return Err(
                "GPT-Live could not keep up with the microphone. Finish and reconnect.".into(),
            );
        }
        if let Some(error) = &self
            .status
            .lock()
            .map_err(|_| "Microphone status failed.")?
            .error
        {
            return Err(error.clone());
        }
        match self.input.try_recv() {
            Ok(samples) => Ok(Some(
                self.resampler
                    .process(&samples)
                    .into_iter()
                    .flat_map(|sample| {
                        ((sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16).to_le_bytes()
                    })
                    .collect(),
            )),
            Err(mpsc::TryRecvError::Empty) => Ok(None),
            Err(mpsc::TryRecvError::Disconnected) => Err("Microphone disconnected.".into()),
        }
    }

    pub fn output(&mut self, bytes: &[u8]) {
        let pcm = self.decoder.decode(bytes);
        if !pcm.is_empty() {
            self.player.append(rodio::buffer::SamplesBuffer::new(
                std::num::NonZeroU16::MIN,
                std::num::NonZeroU32::new(PCM_RATE as u32).expect("PCM rate is nonzero"),
                pcm,
            ));
        }
    }
}

#[derive(Default)]
struct PcmDecoder {
    pending_byte: Option<u8>,
}
impl PcmDecoder {
    fn decode(&mut self, bytes: &[u8]) -> Vec<f32> {
        let mut pcm = Vec::with_capacity(bytes.len() / 2 + 1);
        let mut bytes = bytes.iter().copied();
        if let Some(first) = self.pending_byte.take() {
            if let Some(second) = bytes.next() {
                pcm.push(f32::from(i16::from_le_bytes([first, second])) / 32768.0);
            } else {
                self.pending_byte = Some(first);
            }
        }
        while let Some(first) = bytes.next() {
            if let Some(second) = bytes.next() {
                pcm.push(f32::from(i16::from_le_bytes([first, second])) / 32768.0);
            } else {
                self.pending_byte = Some(first);
            }
        }
        pcm
    }
}

impl Playback {
    pub fn start(
        wav: Vec<u8>,
        output: Option<Arc<rodio::MixerDeviceSink>>,
    ) -> Result<Self, String> {
        let sink = match output {
            Some(sink) => sink,
            None => Arc::new(
                rodio::DeviceSinkBuilder::open_default_sink()
                    .map_err(|e| format!("Cannot open speakers: {e}"))?,
            ),
        };
        let player = rodio::play(sink.mixer(), Cursor::new(wav))
            .map_err(|e| format!("Cannot decode audio: {e}"))?;
        Ok(Self {
            player,
            output: sink,
        })
    }
    pub fn output(&self) -> Arc<rodio::MixerDeviceSink> {
        self.output.clone()
    }
    pub fn finished(&self) -> bool {
        self.player.empty()
    }
    pub fn pause(&self, paused: bool) {
        if paused {
            self.player.pause();
        } else {
            self.player.play();
        }
    }
}

/// Inspect device configuration without starting a recording or playing sound.
pub fn device_summary() -> Result<String, String> {
    let host = cpal::default_host();
    let input = host
        .default_input_device()
        .ok_or("No default microphone is configured.")?;
    let output = host
        .default_output_device()
        .ok_or("No default speakers are configured.")?;
    let input_config = input
        .default_input_config()
        .map_err(|e| format!("Microphone configuration: {e}"))?;
    let output_config = output
        .default_output_config()
        .map_err(|e| format!("Speaker configuration: {e}"))?;
    Ok(format!(
        "Microphone: {input_config:?}\nSpeakers: {output_config:?}\nDevice discovery only; no recording or playback was started."
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Continuous recordings retain thinking silence and exact sample values.
    /// Splitting long recordings for assessment must neither drop nor duplicate
    /// samples; callback size and a short final clip are valid variations.
    #[test]
    fn live_recordings_split_into_lossless_bounded_wav_clips() {
        let boundary = MAX_RECORDING_SECONDS * PCM_RATE;
        let mut expected = vec![0i16; boundary + 3];
        expected[0] = i16::MIN;
        expected[boundary - 1] = -1234;
        expected[boundary] = i16::MAX;
        expected[boundary + 2] = 4321;
        let bytes: Vec<_> = expected
            .iter()
            .flat_map(|sample| sample.to_le_bytes())
            .collect();
        for size in [14, 8192] {
            let mut capture = LiveCapture::default();
            for chunk in bytes.chunks(size) {
                capture.push(chunk);
            }
            let recording = capture.finish().expect("microphone clips");
            assert!(!recording.truncated);
            assert_eq!(recording.clips.len(), 2);
            assert_eq!(recording.clips[0].start_seconds, 0.0);
            assert_eq!(recording.clips[0].end_seconds, MAX_RECORDING_SECONDS as f64);
            assert_eq!(
                recording.clips[1].start_seconds,
                MAX_RECORDING_SECONDS as f64
            );
            assert_eq!(
                recording.clips[1].end_seconds,
                MAX_RECORDING_SECONDS as f64 + 3.0 / PCM_RATE as f64
            );
            let mut actual = Vec::new();
            for clip in recording.clips {
                let mut wav =
                    hound::WavReader::new(Cursor::new(clip.wav)).expect("real WAV decoder");
                assert_eq!(wav.spec().sample_rate, 16000);
                assert_eq!(wav.spec().channels, 1);
                actual.extend(
                    wav.samples::<i16>()
                        .collect::<Result<Vec<_>, _>>()
                        .expect("signed PCM"),
                );
            }
            assert_eq!(actual, expected);
        }
        assert!(
            LiveCapture::default()
                .finish()
                .expect("empty capture")
                .clips
                .is_empty()
        );
    }

    /// Long conversations may continue streaming once retention is full, but
    /// retained memory must stop growing and the retrospective must disclose it.
    #[test]
    fn live_capture_discloses_retention_limit_without_overwriting_earlier_audio() {
        let limit = MAX_LIVE_RECORDING_SECONDS * PCM_RATE * 2;
        let mut capture = LiveCapture {
            pcm: vec![0; limit - 2],
            truncated: false,
        };
        capture.push(&[0xff, 0x7f, 0, 0]);
        assert_eq!(capture.pcm.len(), limit);
        assert!(capture.truncated);
        assert_eq!(&capture.pcm[limit - 2..], &[0xff, 0x7f]);
        capture.push(&[0, 0]);
        assert_eq!(capture.pcm.len(), limit);
        assert_eq!(&capture.pcm[limit - 2..], &[0xff, 0x7f]);
    }

    /// Streaming PCM can split a signed sample across packets, including empty
    /// packets. Playback must retain byte alignment without clipping or losing
    /// full-scale negative values. Different packet sizes are equally valid.
    #[test]
    fn live_pcm_preserves_samples_across_packet_boundaries() {
        let bytes = [0x00, 0x80, 0xff, 0x7f, 0x00, 0x00, 0x00, 0x40];
        for size in 1..=bytes.len() {
            let mut decoder = PcmDecoder::default();
            let mut actual = Vec::new();
            for chunk in bytes.chunks(size) {
                actual.extend(decoder.decode(chunk));
                assert!(decoder.decode(&[]).is_empty());
            }
            assert_eq!(actual, vec![-1.0, 32767.0 / 32768.0, 0.0, 0.5]);
            assert!(decoder.pending_byte.is_none());
        }
    }

    // Speech fixture: emotechlab/silero-rs tests/audio/sample_1_trimmed.wav,
    // revision d169126ad412f8c4e47562a84e8ed1748ff3c826. Upstream's trimmed human
    // speech fixture supplies a real positive example; adjacent MIT licence kept.
    fn speech() -> Vec<f32> {
        let mut reader =
            hound::WavReader::new(Cursor::new(include_bytes!("../tests/fixtures/speech.wav")))
                .expect("speech fixture WAV");
        assert_eq!(reader.spec().sample_rate, PCM_RATE as u32);
        assert_eq!(reader.spec().channels, 1);
        reader
            .samples::<i16>()
            .map(|s| f32::from(s.expect("speech PCM")) / f32::from(i16::MAX))
            .collect()
    }
    fn decode(wav: Vec<u8>) -> Vec<i16> {
        hound::WavReader::new(Cursor::new(wav))
            .expect("recorded WAV")
            .samples()
            .collect::<Result<_, _>>()
            .expect("valid PCM")
    }

    /// CPAL can split audio anywhere. Changing callback size must not reset the
    /// resampler phase, alter the signal, or change the duration of the WAV.
    #[test]
    fn resampling_preserves_signal_duration_and_callback_independence() {
        for rate in [8000, 16000, 44100, 48000, 96000] {
            let input: Vec<_> = (0..rate)
                .map(|i| if i < rate / 2 { -0.5 } else { 0.5 })
                .collect();
            let expected = PcmResampler::new(rate).process(&input);
            for chunk_size in [1, 127, 512, 1024] {
                let mut resampler = PcmResampler::new(rate);
                let output: Vec<_> = input
                    .chunks(chunk_size)
                    .flat_map(|c| resampler.process(c))
                    .collect();
                assert_eq!(output, expected);
                let wav = encode_wav(&output).expect("encode resampled PCM");
                let mut reader =
                    hound::WavReader::new(Cursor::new(wav)).expect("decode WAV independently");
                assert_eq!(reader.spec().sample_rate, 16000);
                assert_eq!(reader.spec().channels, 1);
                assert_eq!(reader.duration(), 16000);
                let decoded: Vec<i16> = reader
                    .samples()
                    .collect::<Result<_, _>>()
                    .expect("signed PCM");
                assert!(decoded[100] < -16000);
                assert!(decoded[15000] > 16000);
            }
        }
    }

    /// Replay/upload should exclude the thinking time and endpointing wait but
    /// preserve a brief pause within the same reply. Larger silence settings
    /// are valid; chunk boundaries must not change the extracted utterance.
    #[test]
    fn real_silero_trims_silence_and_keeps_internal_pauses() {
        let speech = speech();
        let leading = 2 * PCM_RATE;
        let pause = PCM_RATE * 256 / 1000;
        let mut input = vec![0.0; leading];
        input.extend_from_slice(&speech);
        input.extend(vec![0.0; pause]);
        input.extend_from_slice(&speech);
        input.extend(vec![0.0; 2 * PCM_RATE]);
        for silence_ms in [800, 1300] {
            let mut expected = None;
            for chunk_size in [377, 512, 2048] {
                let mut utterance =
                    Utterance::new(0.5, silence_ms).expect("load bundled Silero model");
                for chunk in input.chunks(chunk_size) {
                    utterance.push(chunk).expect("real inference");
                    if utterance.end_sample.is_some() {
                        break;
                    }
                }
                assert!(utterance.end_sample.is_some(), "silence must end the reply");
                let clip = utterance.finish().expect("extract detected speech");
                assert!(clip.onset >= Duration::from_millis(1900));
                assert!(clip.onset < Duration::from_millis(2350));
                let decoded = decode(clip.wav);
                assert!(
                    decoded.len() > speech.len() * 2 + pause - PCM_RATE / 4,
                    "keep the second phrase after a brief pause"
                );
                assert!(
                    decoded.len() < speech.len() * 2 + pause + PCM_RATE / 2,
                    "trim the leading silence and the endpointing wait"
                );
                if let Some((onset, samples)) = &expected {
                    assert_eq!(&clip.onset, onset);
                    assert_eq!(&decoded, samples);
                } else {
                    expected = Some((clip.onset, decoded));
                }
            }
        }
    }

    /// A manual stop can occur between model frames. Preserve the final samples
    /// rather than truncating them to the last 32ms inference boundary.
    #[test]
    fn manual_stop_keeps_the_unprocessed_speech_tail() {
        let mut utterance = Utterance::new(0.5, 800).expect("Silero model");
        let input = speech();
        let prefix = &input[..6000];
        utterance.push(prefix).expect("process speech");
        assert!(utterance.onset.is_some());
        assert_eq!(utterance.vad.current_silence_samples(), 0);
        let clip = utterance.finish().expect("manual stop during speech");
        let decoded = decode(clip.wav);
        let tail = decode(encode_wav(&prefix[prefix.len() - 64..]).expect("reference PCM tail"));
        assert_eq!(&decoded[decoded.len() - 64..], tail);
    }

    /// A long unattended recording stays bounded and silence never becomes an
    /// uploadable or pace-scoring utterance just because its duration is large.
    #[test]
    fn silence_is_bounded_and_does_not_become_speech() {
        let mut utterance = Utterance::new(0.5, 800).expect("Silero model");
        let mut input = vec![0.0; PCM_RATE * (MAX_RECORDING_SECONDS + 1)];
        input[PCM_RATE] = 0.8;
        utterance.push(&input).expect("silence and one click");
        assert!(utterance.full());
        assert_eq!(utterance.samples.len(), PCM_RATE * MAX_RECORDING_SECONDS);
        assert_eq!(utterance.onset, None);
        assert!(utterance.finish().is_err());
    }

    /// Device-opening latency must not be paid again on every replay. This uses
    /// real silent output, so it is opt-in on hosts with an audio device.
    #[test]
    #[ignore = "requires a working default audio output device"]
    fn playback_reuses_the_open_output_device() {
        let wav = encode_wav(&vec![0.0; 1600]).expect("silent WAV");
        let start = std::time::Instant::now();
        let first = Playback::start(wav.clone(), None).expect("open default audio device");
        let first_time = start.elapsed();
        let output = first.output();
        drop(first);
        let start = std::time::Instant::now();
        let second = Playback::start(wav, Some(output.clone())).expect("replay on existing device");
        let replay_time = start.elapsed();
        assert!(Arc::ptr_eq(&output, &second.output()));
        eprintln!(
            "First playback setup: {first_time:?}; cached replay setup: {replay_time:?}. These measure enqueue/setup, not acoustic latency."
        );
    }
}
