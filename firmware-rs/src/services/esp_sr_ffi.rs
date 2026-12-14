//! Safe Rust facade for ESP-SR (WakeNet / MultiNet / VADNet / WebRTC NS)
//! with a pure-Rust RMS VAD fallback (threshold = 180.0 for 60ms 16kHz PCM).

pub const VAD_ENERGY_THRESHOLD: f32 = 180.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpeechEvent {
    Silence,
    Speech,
    WakeWordDetected,
}

pub struct SpeechFrontend {
    noise_floor: f32,
}

impl SpeechFrontend {
    pub fn new() -> Self {
        Self {
            noise_floor: VAD_ENERGY_THRESHOLD,
        }
    }

    /// Process one 60ms 16kHz mono PCM16 frame (960 samples).
    pub fn process_frame(&mut self, pcm16: &[i16]) -> SpeechEvent {
        if pcm16.is_empty() {
            return SpeechEvent::Silence;
        }
        let sum_sq: f64 = pcm16.iter().map(|&s| (s as f64) * (s as f64)).sum();
        let rms = (sum_sq / pcm16.len() as f64).sqrt() as f32;
        if rms >= self.noise_floor {
            SpeechEvent::Speech
        } else {
            SpeechEvent::Silence
        }
    }
}
