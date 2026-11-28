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
const PCM_RATE: usize = 16000;
const VAD_FRAME: usize = 512;
const PRE_SPEECH_SAMPLES: usize = PCM_RATE * 128 / 1000;
const POST_SPEECH_SAMPLES: usize = PCM_RATE * 160 / 1000;
// Silero confirms a start after >96ms of speech, in 32ms frames. Allow the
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
            min_speech_time: Duration::from_millis(96),
        };
        let vad = VadSession::new(config).map_err(|e|format!("Cannot load Silero speech detector: {e}"))?;
        Ok(Self { vad, samples: Vec::new(), processed: 0, onset: None, end_sample: None })
    }

    fn push(&mut self, samples: &[f32]) -> Result<(), String> {
        let remaining = (PCM_RATE * MAX_RECORDING_SECONDS).saturating_sub(self.samples.len());
        self.samples.extend_from_slice(&samples[..samples.len().min(remaining)]);
        while self.processed + VAD_FRAME <= self.samples.len() && self.end_sample.is_none() {
            let events = self.vad.process(&self.samples[self.processed..self.processed + VAD_FRAME])
                .map_err(|e|format!("Speech detection failed: {e}"))?;
            self.processed += VAD_FRAME;
            for event in events {
                match event {
                    VadTransition::SpeechStart { timestamp_ms } => {
                        self.onset = Some(Duration::from_millis(timestamp_ms as u64));
                    }
                    VadTransition::SpeechEnd { end_timestamp_ms, .. } => {
                        self.end_sample = Some(end_timestamp_ms * PCM_RATE / 1000);
                    }
                }
            }
        }
        Ok(())
    }

    fn full(&self) -> bool { self.samples.len() == PCM_RATE * MAX_RECORDING_SECONDS }

    fn finish(self) -> Result<RecordedClip, String> {
        let onset = self.onset.ok_or("No speech detected. Try again or adjust speech sensitivity.")?;
        let start = (onset.as_millis() as usize * PCM_RATE / 1000).saturating_sub(PRE_SPEECH_SAMPLES);
        // Manual stop retains any unprocessed final syllable. If the model has
        // already heard silence, retain just a short tail instead of the wait.
        let speech_end = self.end_sample.unwrap_or_else(|| {
            if self.vad.current_silence_samples() == 0 { self.samples.len() }
            else { self.processed - self.vad.current_silence_samples() }
        });
        let end = (speech_end + POST_SPEECH_SAMPLES).min(self.samples.len());
        Ok(RecordedClip { wav: encode_wav(&self.samples[start..end])?, onset })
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
        Self { rate, buffer: VecDeque::new(), base: 0, received: 0, output_index: 0 }
    }
    fn process(&mut self, input: &[f32]) -> Vec<f32> {
        let mut output = Vec::with_capacity(input.len() * PCM_RATE / self.rate + 1);
        for &sample in input {
            self.buffer.push_back(sample);
            self.received += 1;
            loop {
                let begin = self.output_index * self.rate / PCM_RATE;
                let end = ((self.output_index + 1) * self.rate / PCM_RATE).max(begin + 1);
                if end > self.received { break; }
                let sum = self.buffer.range(begin - self.base..end - self.base).sum::<f32>();
                output.push(sum / (end - begin) as f32);
                self.output_index += 1;
            }
            let next_begin = self.output_index * self.rate / PCM_RATE;
            while self.base < next_begin { self.buffer.pop_front(); self.base += 1; }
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
        let device = cpal::default_host().default_input_device().ok_or("No microphone is available. Connect one or use typed replies.")?;
        let supported = device.default_input_config().map_err(|e|format!("Cannot configure microphone: {e}"))?;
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
        let worker = std::thread::Builder::new().name("langout-vad".into()).spawn(move || {
            let result = analyse_recording(utterance, config.sample_rate as usize, receiver, &worker_status, &worker_cancel, &overrun);
            if let Ok(mut status) = worker_status.lock() {
                status.complete = true;
                if let Err(error) = &result { status.error = Some(error.clone()); }
            }
            result
        }).map_err(|e|format!("Cannot start speech detection: {e}"))?;
        let recording = Self { stream: Some(stream), status, cancel, worker: Some(worker) };
        recording.stream.as_ref().expect("stream was just constructed").play().map_err(|e|format!("Cannot start microphone: {e}"))?;
        Ok(recording)
    }

    pub fn status(&self) -> Result<RecordingStatus, String> {
        self.status.lock().map(|s|s.clone()).map_err(|_|"Microphone capture failed. Please start a new recording.".into())
    }
    pub fn pause(&self, paused: bool) -> Result<(), String> {
        let stream = self.stream.as_ref().expect("an active recording owns its stream");
        let result = if paused { stream.pause() } else { stream.play() };
        result.map_err(|e|format!("Cannot change microphone state: {e}"))
    }
    /// Called on a worker: drain captured audio before finalising a manual stop.
    pub fn finish(mut self) -> Result<RecordedClip, String> {
        drop(self.stream.take());
        self.worker.take().expect("recording worker is joined only once").join()
            .map_err(|_|"Speech detection worker stopped unexpectedly.".to_owned())?
    }
}
impl Drop for Recording {
    fn drop(&mut self) { self.cancel.store(true, Ordering::Relaxed); }
}

fn analyse_recording(
    mut utterance: Utterance, rate: usize, receiver: mpsc::Receiver<Vec<f32>>,
    status: &Mutex<RecordingStatus>, cancel: &AtomicBool, overrun: &AtomicBool,
) -> Result<RecordedClip, String> {
    let mut resampler = PcmResampler::new(rate);
    loop {
        if cancel.load(Ordering::Relaxed) { return Err("Recording cancelled.".into()); }
        if overrun.load(Ordering::Relaxed) { return Err("Speech detection could not keep up with the microphone. Please try again.".into()); }
        let samples = match receiver.recv_timeout(Duration::from_millis(20)) {
            Ok(samples) => samples,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        };
        let pcm = resampler.process(&samples);
        utterance.push(&pcm)?;
        let rms = if pcm.is_empty() { 0.0 } else { (pcm.iter().map(|s|s*s).sum::<f32>() / pcm.len() as f32).sqrt() };
        let mut status = status.lock().map_err(|_|"Microphone status failed.")?;
        if let Some(error) = &status.error { return Err(error.clone()); }
        status.rms = rms;
        status.onset = utterance.onset;
        if utterance.end_sample.is_some() || utterance.full() { break; }
    }
    utterance.finish()
}

fn input_stream<T>(
    device: &cpal::Device, config: cpal::StreamConfig, sender: mpsc::SyncSender<Vec<f32>>,
    status: Arc<Mutex<RecordingStatus>>, overrun: Arc<AtomicBool>,
) -> Result<cpal::Stream, cpal::Error>
where T: SizedSample + Sample, f32: FromSample<T> {
    let channels = usize::from(config.channels);
    device.build_input_stream(config, move |data: &[T], _| {
        let mono = data.chunks_exact(channels).map(|frame|frame.iter().map(|&s|f32::from_sample(s)).sum::<f32>() / channels as f32).collect();
        // Inference and resampling never run on CPAL's real-time callback. A full
        // bounded queue is an explicit failure, not silently dropped speech.
        if let Err(mpsc::TrySendError::Full(_)) = sender.try_send(mono) { overrun.store(true, Ordering::Relaxed); }
    }, move |error| {
        if let Ok(mut status) = status.lock() { status.error = Some(format!("Microphone stream failed: {error}")); }
    }, Some(Duration::from_secs(5)))
}

fn encode_wav(samples: &[f32]) -> Result<Vec<u8>, String> {
    let mut bytes = Cursor::new(Vec::new());
    let spec = hound::WavSpec { channels: 1, sample_rate: PCM_RATE as u32, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
    let mut writer = hound::WavWriter::new(&mut bytes, spec).map_err(|e|e.to_string())?;
    for &value in samples {
        writer.write_sample((value.clamp(-1.0,1.0) * f32::from(i16::MAX)) as i16).map_err(|e|e.to_string())?;
    }
    writer.finalize().map_err(|e|e.to_string())?;
    Ok(bytes.into_inner())
}
pub struct Playback {
    player: rodio::Player,
    _sink: rodio::MixerDeviceSink,
}
impl Playback {
    pub fn start(wav: Vec<u8>) -> Result<Self, String> {
        let sink = rodio::DeviceSinkBuilder::open_default_sink()
            .map_err(|e| format!("Cannot open speakers: {e}"))?;
        let player = rodio::play(sink.mixer(), Cursor::new(wav))
            .map_err(|e| format!("Cannot decode audio: {e}"))?;
        Ok(Self {
            player,
            _sink: sink,
        })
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

