//! A check with the real service: how well a sound file is recognised, and how long it takes. It asks Gemini with the
//! saved key, so it is ignored unless somebody starts it, and it must only get computer-made speech.
//!
//! `VOIS_WAV` (16 kHz mono PCM16), `VOIS_MODEL`, `VOIS_OLD=1` for the pauses of version 1.5.0, `VOIS_EARLY=1` for the
//! second hearing as in the app, `VOIS_EARS` (models) to compare others.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::sync::mpsc;

use super::*;

struct Heard {
    text: String,
    sound: Vec<u8>,
    at: Duration,
    early: Option<tokio::task::JoinHandle<(Option<String>, Duration)>>,
}

struct CheckHost {
    ear: Ear,
    started: Instant,
    phrases: Arc<Mutex<Vec<Heard>>>,
    says: Mutex<Vec<String>>,
}

impl Host for CheckHost {
    fn state(&self, _: &'static str, _: LiveStage, _: Option<u64>) {}
    fn notice(&self, _: &'static str, m: &str) {
        self.says.lock().unwrap().push(m.into());
    }
    fn partial(&self, _: &str, _: &str) {}
    fn listening(&self) {}
    fn elapsed_ms(&self) -> u64 {
        self.started.elapsed().as_millis() as u64
    }
    fn wants_sound(&self) -> bool {
        true
    }
    fn hear(&self, before: &str, pcm: &[u8], rate: u32) -> Option<Hearing> {
        // Counted: every hearing is a request.
        std::env::var("VOIS_EARLY").ok()?;
        self.ear.start(before, pcm, rate)
    }
    async fn flush(&self, t: &mut Transcript, finishing: bool) {
        let ready = t.take_ready(finishing);
        if ready.is_empty() {
            return;
        }
        let sound = t.sound.take().map(|s| s.0).unwrap_or_default();
        let fits = t.hearing.as_ref().is_some_and(|h| h.is_of(&sound));
        let (at, started) = (self.started.elapsed(), self.started);
        let early = t.hearing.take().filter(|_| fits);
        let early = early.map(|h| tokio::spawn(async move { (h.words().await.map(|w| w.text), started.elapsed()) }));
        let text = ready.into_iter().map(|(_, p)| p).collect::<Vec<_>>().join(" | ");
        self.phrases.lock().unwrap().push(Heard { text, sound, at, early });
    }
}

#[tokio::test]
#[ignore = "asks Gemini with the saved key"]
async fn recognises_a_sound_file() {
    let env = |n: &str| std::env::var(n).unwrap_or_default();
    let key = security::require_key(SecretProvider::Gemini).unwrap();
    let wav = std::fs::read(env("VOIS_WAV")).unwrap();
    let pcm = crate::audio::wav::pcm_of(&wav).to_vec();
    let old = env("VOIS_OLD") == "1";
    let mut p = GeminiLive::new(key.clone(), env("VOIS_MODEL"), &TranscriptionOptions::default());
    let mut vad = Vad::pauses(16_000);
    if old {
        p.own_pauses = false;
        (vad.end_silence_ms, vad.patience_ms) = (600, 9_000);
        vad.max_utterance_ms = u32::MAX;
    }
    let ear = Ear::new(&key, &[], "", &[]);
    let host = CheckHost { ear: ear.clone(), started: Instant::now(), phrases: Arc::default(), says: Mutex::default() };
    let (tx, mut rx) = mpsc::channel(AUDIO_QUEUE_FRAMES);
    let (_c, mut crx) = mpsc::channel(1);
    let speaking = tokio::spawn(async move {
        let mut next = tokio::time::Instant::now();
        for frame in pcm.chunks(3200) {
            let samples: Vec<f32> =
                frame.chunks_exact(2).map(|b| f32::from(i16::from_le_bytes([b[0], b[1]])) / 32768.0).collect();
            let commit = !vad.process(&samples).is_empty();
            let _ = tx.send(AudioMsg::Pcm(frame.to_vec())).await;
            if commit {
                let _ = tx.send(AudioMsg::Commit).await;
            }
            next += Duration::from_millis(100);
            tokio::time::sleep_until(next).await;
        }
        let _ = tx.send(AudioMsg::End { pending_speech: vad.has_pending_speech() }).await;
    });
    let (mut t, mut m) = (Transcript::new(), LatencyMetrics::default());
    let mut d = LiveDiagnostics::new("gemini", &env("VOIS_MODEL"), "dictation", 16_000);
    let r = session_loop(&host, &mut p, &mut rx, &mut crx, &mut m, &mut t, &mut d, Timeouts::default()).await;
    speaking.abort();
    host.flush(&mut t, true).await;
    println!(
        "\n== {} old={old} result {:?} ready {:?} ms",
        env("VOIS_MODEL"),
        r.map_err(|e| e.to_string()),
        m.socket_ready_ms
    );
    let phrases = std::mem::take(&mut *host.phrases.lock().unwrap());
    for h in phrases {
        println!("[{:>6} ms, {:.1} s] {}", h.at.as_millis(), h.sound.len() as f64 / 32_000.0, h.text);
        if let Some(early) = h.early {
            let (text, at) = early.await.unwrap();
            println!(
                "      early  {:>5} ms after  {}",
                at.saturating_sub(h.at).as_millis(),
                text.unwrap_or("-".into())
            );
        }
        for model in env("VOIS_EARS").split(',').filter(|m| !m.is_empty() && !h.sound.is_empty()) {
            let from = Instant::now();
            let text = ear.ask(model, "", &crate::audio::wav::wav_bytes(&h.sound, 16_000)).await;
            let text = text.unwrap_or_else(|e| format!("error {}", e.kind.as_str()));
            println!("      {:>5} ms {model}: {text}", from.elapsed().as_millis());
        }
    }
    println!("notices {:?}", host.says.lock().unwrap());
}
