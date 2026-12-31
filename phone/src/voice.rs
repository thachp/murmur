//! Speech to text, on the phone itself. The sound is never saved or sent.
use crate::{oops, Oops};
use std::{io::Read, sync::Arc};
use tinyasr::{Files, Models, Transcription, DEFAULT_BEAM};

/// Longer than this is more than fits in a message.
const LONGEST: usize = 90 * RATE;
const RATE: usize = 16_000;

/// Takes about 40 MB of memory, so only keep it while it's needed.
#[derive(uniffi::Object)]
pub struct Voice { models: Models }
#[uniffi::export]
impl Voice {
    /// Paths of the two files in `ios/Murmur/Voice/`. Takes a moment.
    #[uniffi::constructor]
    pub fn load(words: String, speech: String) -> Result<Arc<Self>, Oops> {
        let read = |p: &str| -> std::io::Result<Vec<u8>> { let mut v = vec![]; flate2::read::GzDecoder::new(std::fs::File::open(p)?).read_to_end(&mut v)?; Ok(v) };
        let (Ok(w), Ok(s)) = (read(&words), read(&speech)) else { return oops("The files for voice typing are missing.") };
        let mut models = Models::load(Files { asr: &w, vad: &s }).or_else(|e| oops(format!("Voice typing doesn't work here: {e}")))?;
        // Phones have two fast cores; the slow ones only hold those up.
        models.set_threads(2);
        Ok(Arc::new(Voice { models }))
    }
    /// What was said. `sound`: one channel at 16,000 a second, as 16-bit numbers, low byte first.
    /// `language`: like "en". Empty if there were no words in it.
    pub fn text(&self, sound: Vec<u8>, language: String) -> Result<String, Oops> {
        let pcm: Vec<f32> = sound.chunks_exact(2).take(LONGEST).map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0).collect();
        let mut t = Transcription::new(&self.models, &language, DEFAULT_BEAM).or_else(|_| oops("Voice typing doesn't know that language."))?;
        t.push(&pcm);
        t.finish();
        let mut out = String::new();
        for w in t.by_ref().flatten() {
            if !out.is_empty() && !w.join { out.push(' '); }
            out.push_str(&w.text);
        }
        // It ends with dots when it thinks there was more to come.
        Ok(crate::clean(out.trim().trim_end_matches("...").trim_end_matches('\u{2026}')))
    }
}
