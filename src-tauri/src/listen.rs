//! Microphone. It is opened when the user holds the shortcut. Between two recordings, while it is still open, the
//! recorder throws the sound away as it comes: nothing here receives it.

use crate::microphones;
use handy_recorder::{AudioChunk, Recorder, RecorderConfig, Sink};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

pub const RATE: usize = 16_000;

/// Loudest moment of a muted microphone; a quiet voice is fifty times louder.
pub const MUTED: f32 = 0.0005;

/// Volume of the last 30 ms, for the page.
static VOLUME: AtomicU32 = AtomicU32::new(0);

/// How loud the user speaks, from 0 (-50 dB) to 1 (-20 dB).
pub fn level() -> f32 {
    level_of(f32::from_bits(VOLUME.load(Ordering::Relaxed)))
}

fn level_of(volume: f32) -> f32 {
    ((20.0 * volume.max(1e-6).log10() + 50.0) / 30.0).clamp(0.0, 1.0)
}

fn volume(samples: &[f32]) -> f32 {
    (samples.iter().map(|s| s * s).sum::<f32>() / samples.len().max(1) as f32).sqrt()
}

/// Splits a stream into short phrases on silence, from the volume alone. Used for the spoken commands in a game.
pub struct Segmenter {
    /// The least volume that can be speech.
    least: f32,
    /// Kept for the log: how long it listened, the loudest sound, and the phrases found.
    heard: usize,
    loudest: f32,
    found: u32,
    floor: f32,
    speech: Vec<f32>,
    before: Vec<f32>,
    loud: usize,
    quiet: usize,
}

const BEFORE: usize = RATE * 3 / 10;
const END_SILENCE: usize = RATE * 6 / 10;
const MIN_LOUD: usize = RATE * 15 / 100;
const MAX_SPEECH: usize = RATE * 6;

impl Segmenter {
    /// Microphones differ a lot, so what counts as speech comes from the volume of the dictation that has just ended. A
    /// single word is often said more softly than a sentence.
    pub fn new(voice: f32) -> Self {
        let least = (voice * 0.2).clamp(0.0015, 0.01);
        Self {
            least,
            heard: 0,
            loudest: 0.0,
            found: 0,
            floor: least / 3.0,
            speech: Vec::new(),
            before: Vec::new(),
            loud: 0,
            quiet: 0,
        }
    }

    /// Feeds one chunk; returns a phrase once it is followed by a silence.
    pub fn feed(&mut self, chunk: &[f32]) -> Option<Vec<f32>> {
        if chunk.is_empty() {
            return None;
        }
        let volume = volume(chunk);
        self.heard += chunk.len();
        self.loudest = self.loudest.max(volume);
        let is_loud = volume > (self.floor * 3.0).max(self.least);
        // The background follows quickly downwards and slowly upwards, so speech does not raise it much.
        self.floor += (volume - self.floor) * if volume < self.floor { 0.2 } else { 0.005 };
        if self.speech.is_empty() && !is_loud {
            self.before.extend_from_slice(chunk);
            let extra = self.before.len().saturating_sub(BEFORE);
            self.before.drain(..extra);
            return None;
        }
        self.speech.append(&mut self.before);
        self.speech.extend_from_slice(chunk);
        if is_loud {
            self.loud += chunk.len();
            self.quiet = 0;
        } else {
            self.quiet += chunk.len();
        }
        if self.quiet < END_SILENCE && self.speech.len() < MAX_SPEECH {
            return None;
        }
        let loud = std::mem::take(&mut self.loud);
        self.quiet = 0;
        let phrase = std::mem::take(&mut self.speech);
        if loud < MIN_LOUD {
            return None;
        }
        self.found += 1;
        Some(phrase)
    }

    /// Never the words, only what tells why a command was not heard.
    pub fn report(&self) -> String {
        format!(
            "{:.1} s, loudest {:.4}, speech from {:.4}, {} phrases",
            self.heard as f32 / RATE as f32,
            self.loudest,
            self.least,
            self.found
        )
    }
}

pub enum Ear {
    /// Keeps everything until the shortcut is released, and says when the sound starts to come in.
    Hold(Vec<f32>, Option<Box<dyn FnOnce() + Send>>),
    /// Hands over each phrase as it ends, with the time it started.
    Phrases(Segmenter, Box<dyn FnMut(Vec<f32>, Instant) + Send>),
}

impl Sink for Ear {
    fn process_chunk(&mut self, chunk: AudioChunk<'_>) {
        let samples = &chunk.samples[..chunk.valid_frames.min(chunk.samples.len())];
        VOLUME.store(volume(samples).to_bits(), Ordering::Relaxed);
        match self {
            Ear::Hold(all, ready) => {
                // A microphone that wakes up first gives a second of exact silence: what is said then is lost.
                if samples.iter().any(|s| *s != 0.0)
                    && let Some(ready) = ready.take()
                {
                    ready();
                }
                all.extend_from_slice(samples);
            }
            Ear::Phrases(segmenter, done) => {
                if let Some(phrase) = segmenter.feed(samples) {
                    let spoken = phrase.len().saturating_sub(BEFORE) as f32 / RATE as f32;
                    done(phrase, Instant::now() - Duration::from_secs_f32(spoken));
                }
            }
        }
    }
}

/// Volume of the loudest 30 ms, then how long the sound is exactly null: at the start in ms, and overall in percent.
pub fn levels(pcm: &[f32]) -> (f32, usize, usize) {
    let start = pcm.iter().take_while(|s| **s == 0.0).count();
    let null = pcm.iter().filter(|s| **s == 0.0).count();
    (
        pcm.chunks(480).map(volume).fold(0.0, f32::max),
        start * 1000 / RATE,
        null * 100 / pcm.len().max(1),
    )
}

pub fn open(choice: &str, failed: impl FnOnce(String) + Send + 'static) -> Result<Recorder<Ear>, String> {
    let mut config = RecorderConfig::speech();
    config.device = microphones::pick(choice, &microphones::list()).map(|m| m.id.clone());
    let recorder = Recorder::open_with_failure_handler(config, move |e| failed(e.to_string())).map_err(|e| e.to_string())?;
    eprintln!("microphone: {}", recorder.info().device.name);
    Ok(recorder)
}

pub fn start(microphone: &Recorder<Ear>, ear: Ear) -> Result<(), String> {
    VOLUME.store(0, Ordering::Relaxed);
    microphone.start(ear).map_err(|e| e.to_string())
}

/// Samples of a 16 kHz mono 16-bit wav file.
pub fn read_wav(wav: &[u8]) -> Option<Vec<f32>> {
    let data = wav.windows(4).position(|w| w == b"data")? + 8;
    Some(
        wav.get(data..)?
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| f32::from(i16::from_le_bytes(*b)) / 32768.0)
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sound(seconds: f32, volume: f32) -> Vec<f32> {
        (0..(RATE as f32 * seconds) as usize).map(|i| (i as f32 * 0.17).sin() * volume).collect()
    }

    fn phrases(audio: &[f32]) -> Vec<f32> {
        let mut s = Segmenter::new(0.2);
        audio
            .chunks(480)
            .filter_map(|c| s.feed(c))
            .map(|p| p.len() as f32 / RATE as f32)
            .collect()
    }

    #[test]
    fn two_words_apart_make_two_phrases() {
        let audio = [sound(0.5, 0.002), sound(0.4, 0.2), sound(1.0, 0.002), sound(0.6, 0.2), sound(1.0, 0.002)].concat();
        let found = phrases(&audio);
        assert_eq!(found.len(), 2);
        assert!(found[0] > 1.0 && found[0] < 1.5, "{found:?}");
    }

    #[test]
    fn silence_a_click_and_steady_noise_make_none() {
        assert!(phrases(&sound(4.0, 0.002)).is_empty());
        assert!(phrases(&[sound(0.5, 0.0), sound(0.05, 0.5), sound(1.5, 0.0)].concat()).is_empty());
        let mut s = Segmenter::new(0.2);
        let noise = sound(20.0, 0.03);
        let count = noise.chunks(480).filter(|c| s.feed(c).is_some()).count();
        assert!(count <= 3, "a steady noise must end up in the background, got {count}");
    }

    #[test]
    fn a_filtered_microphone_is_recognised_by_its_exact_silence() {
        let pcm = [vec![0.0; RATE / 2], sound(0.5, 0.1)].concat();
        let (_, start, muted) = levels(&pcm);
        assert!((500..502).contains(&start) && (50..52).contains(&muted), "{start} {muted}");
    }

    #[test]
    fn the_level_goes_from_a_quiet_room_to_a_clear_voice() {
        assert_eq!((level_of(0.0), level_of(0.002), level_of(0.5)), (0.0, 0.0, 1.0));
        assert!((0.4..0.6).contains(&level_of(volume(&sound(0.03, 0.025)))));
    }

    #[test]
    fn a_soft_word_is_heard_by_someone_who_speaks_softly() {
        let audio = [sound(0.5, 0.001), sound(0.4, 0.012), sound(1.0, 0.001)].concat();
        let count = |voice| {
            let mut s = Segmenter::new(voice);
            audio.chunks(480).filter_map(|c| s.feed(c)).count()
        };
        assert_eq!((count(0.018), count(0.2)), (1, 0));
        let mut s = Segmenter::new(0.018);
        assert!(sound(4.0, 0.002).chunks(480).all(|c| s.feed(c).is_none()), "background noise");
    }

    /// Synthetic words brought down to a given level: `SAY=<folder of wav files> cargo test words_at -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn words_at_every_level() {
        let folder = std::path::PathBuf::from(std::env::var("SAY").unwrap());
        for word in ["envoie", "execution", "annule", "annuler", "cancel", "stop"] {
            let pcm = read_wav(&std::fs::read(folder.join(format!("{word}.wav"))).unwrap()).unwrap();
            let top = levels(&pcm).0;
            for level in [0.1_f32, 0.04, 0.025, 0.018, 0.012] {
                let mut seed = 1u32;
                let mut noise = || {
                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    (seed as f32 / u32::MAX as f32 - 0.5) * 0.0035
                };
                let quiet = vec![0.0; RATE];
                let audio: Vec<f32> = [quiet.clone(), pcm.iter().map(|s| s * level / top).collect(), quiet].concat();
                let audio: Vec<f32> = audio.into_iter().map(|s| s + noise()).collect();
                let over = audio.chunks(480).filter(|c| volume(c) > 0.01).count() * 30;
                let mut s = Segmenter::new(0.018);
                let phrases: Vec<Vec<f32>> = audio.chunks(480).filter_map(|c| s.feed(c)).collect();
                let found = phrases.len();
                if let Some(phrase) = phrases.first() {
                    let data: Vec<u8> = phrase.iter().flat_map(|s| ((s * 32768.0) as i16).to_le_bytes()).collect();
                    let wav = [&b"data"[..], &(data.len() as u32).to_le_bytes(), &data].concat();
                    std::fs::write(folder.join(format!("cut-{word}-{level}.raw")), wav).unwrap();
                }
                println!("{word} at {level}: {over} ms above 0.01, phrases found: {found}");
            }
        }
    }
}
