//! From microphone audio to the text of a task.

use std::io::Read;
use std::path::Path;

use tinyasr::{DEFAULT_BEAM, Files, Models, SAMPLE_RATE, Transcription, Vad, VadState};

const CHUNK: usize = 512; // samples the VAD hears at a time
const fn chunks(ms: u32) -> u32 {
    ms * SAMPLE_RATE / 1000 / CHUNK as u32
}
/// Silence after speech that ends the task: long enough to think between two sentences.
const END_SILENCE: u32 = chunks(2000);
/// Nothing said for this long after the key press: give up.
const NO_SPEECH: u32 = chunks(8000);
const MAX: u32 = chunks(120_000);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Heard {
    More,
    Done,
    Nothing,
}

/// Decides when the speaker has finished.
#[derive(Default)]
struct Endpoint {
    total: u32,
    speech: u32,
    quiet: u32,
}

impl Endpoint {
    fn push(&mut self, p: f32) -> Heard {
        self.total += 1;
        if p >= 0.5 {
            self.speech += 1;
            self.quiet = 0;
        } else {
            self.quiet += 1;
        }
        // under 0.1 s in all is a click, not a word
        let spoke = self.speech >= 3;
        if spoke && (self.quiet >= END_SILENCE || self.total >= MAX) {
            Heard::Done
        } else if !spoke && self.total >= NO_SPEECH {
            Heard::Nothing
        } else {
            Heard::More
        }
    }
}

pub struct Recognizer {
    models: Models,
    vad: Vad,
    langs: Vec<String>,
}

/// A model file, or its `.gz` as kept in the repository.
fn read_model(dir: &Path, name: &str) -> Result<Vec<u8>, String> {
    if let Ok(b) = std::fs::read(dir.join(name)) {
        return Ok(b);
    }
    let path = dir.join(format!("{name}.gz"));
    let err = |e| format!("{}: {e}", path.display());
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(std::fs::File::open(&path).map_err(err)?).read_to_end(&mut out).map_err(err)?;
    Ok(out)
}

impl Recognizer {
    pub fn load(dir: &Path, model: &str, lang: &str) -> Result<Recognizer, String> {
        let (asr, vad) = (read_model(dir, model)?, read_model(dir, "silero_vad.onnx")?);
        let mut models = Models::load(Files { asr: &asr, vad: &vad })?;
        models.set_threads(std::thread::available_parallelism().map_or(1, |n| n.get().min(4)));
        let langs: Vec<String> = lang.split(',').map(|l| l.trim().to_string()).collect();
        // the library would quietly use every language instead
        if let Some(l) = langs.iter().find(|l| !models.langs().iter().any(|m| m.eq_ignore_ascii_case(l))) {
            return Err(format!("{model} modelida \"{l}\" tili yo'q. Borlari: {}", models.langs().join(", ")));
        }
        Ok(Recognizer { models, vad: Vad::from_onnx(&vad)?, langs })
    }

    pub fn listen(&self) -> Listener<'_> {
        Listener { r: self, vad: VadState::new(), end: Endpoint::default(), audio: Vec::new(), heard: 0 }
    }
}

/// One spoken task.
pub struct Listener<'r> {
    r: &'r Recognizer,
    vad: VadState,
    end: Endpoint,
    audio: Vec<f32>,
    heard: usize,
}

impl Listener<'_> {
    pub fn push(&mut self, pcm: &[i16]) -> Heard {
        self.audio.extend(pcm.iter().map(|&x| x as f32 / 32768.0));
        while self.heard + CHUNK <= self.audio.len() {
            let p = self.r.vad.chunk(&mut self.vad, &self.audio[self.heard..self.heard + CHUNK]);
            self.heard += CHUNK;
            let h = self.end.push(p);
            if h != Heard::More {
                return h;
            }
        }
        Heard::More
    }

    pub fn text(self) -> String {
        let langs: Vec<&str> = self.r.langs.iter().map(String::as_str).collect();
        let mut t = Transcription::new(&self.r.models, &langs, DEFAULT_BEAM);
        t.push(&self.audio);
        t.finish();
        let mut s = String::new();
        for w in t.flatten() {
            if !s.is_empty() && !w.join {
                s.push(' ');
            }
            s += &w.text;
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(ps: impl IntoIterator<Item = (f32, u32)>) -> (Heard, u32) {
        let mut e = Endpoint::default();
        for (p, n) in ps {
            for _ in 0..n {
                let h = e.push(p);
                if h != Heard::More {
                    return (h, e.total);
                }
            }
        }
        (Heard::More, e.total)
    }

    #[test]
    fn ends_after_silence() {
        assert_eq!(run([(0.0, 50), (0.9, 30), (0.0, 1000)]), (Heard::Done, 80 + END_SILENCE));
    }

    #[test]
    fn a_pause_does_not_end_it() {
        assert_eq!(run([(0.9, 30), (0.0, END_SILENCE - 1), (0.9, 5), (0.0, 10)]).0, Heard::More);
    }

    #[test]
    fn silence_or_a_click_is_nothing() {
        assert_eq!(run([(0.0, 1000)]), (Heard::Nothing, NO_SPEECH));
        assert_eq!(run([(0.9, 2), (0.0, 1000)]), (Heard::Nothing, NO_SPEECH));
    }

    #[test]
    fn endless_speech_is_cut() {
        assert_eq!(run([(0.9, 100_000)]), (Heard::Done, MAX));
    }
}
