//! Remembers which text models answer in time, so that a slow model or one at its limit does not delay every phrase.
//!
//! Shared by all dictations while the app runs. Nothing is stored and nothing is sent.

use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::enhancement::first_answer;
use super::types::{ProviderError, ProviderErrorKind};

/// A way to ask: a model, with or without the sound of the phrase.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Way {
    pub model: String,
    pub sound: bool,
}

/// An answer counts as missed when it takes longer than the time another model waits before it joins in, and this.
const SLOW: Duration = Duration::from_millis(1200);
/// After two missed answers one after the other.
const REST: Duration = Duration::from_secs(180);
/// When the provider does not say how long its limit lasts.
const LIMIT: Duration = Duration::from_secs(60);

#[derive(Default)]
struct Record {
    rests_until: Option<Instant>,
    /// It rests because of a limit, not because it was slow.
    limited: bool,
    missed: u32,
}

#[derive(Default)]
pub struct Health {
    records: Mutex<HashMap<Way, Record>>,
    /// When the user was last told that the limits are reached.
    told: Mutex<Option<Instant>>,
}

impl Health {
    pub fn shared() -> Arc<Health> {
        static SHARED: OnceLock<Arc<Health>> = OnceLock::new();
        SHARED.get_or_init(Arc::default).clone()
    }

    fn with<T>(&self, way: &Way, f: impl FnOnce(&mut Record) -> T) -> T {
        let mut records = self.records.lock().unwrap_or_else(|e| e.into_inner());
        f(records.entry(way.clone()).or_default())
    }

    pub fn ready(&self, way: &Way) -> bool {
        self.with(way, |r| r.rests_until.map_or(true, |until| Instant::now() >= until))
    }

    fn rest(&self, way: &Way, time: Duration) {
        let until = Instant::now() + time;
        self.with(way, |r| r.rests_until = Some(r.rests_until.map_or(until, |u| u.max(until))));
    }

    /// The first of `ways` that is in good shape, and another model (text only) that helps when it is slow.
    pub fn plan(&self, ways: &[Way]) -> Option<(Way, Option<Way>)> {
        let mut good = ways.iter().filter(|w| self.ready(w));
        let main = good.next()?.clone();
        let backup = good.clone().find(|w| w.model != main.model && !w.sound).or_else(|| good.find(|w| !w.sound));
        Some((main, backup.cloned()))
    }

    /// A file job reached the limit of a model: the same limit counts for phrases.
    pub fn limited(&self, model: &str, problem: &ProviderError) {
        let way = Way { model: model.to_string(), sound: true };
        self.answered(&way, Duration::ZERO, Duration::MAX, Some(problem));
    }

    /// How long a model is still at its limit.
    pub fn rests(&self, model: &str) -> Option<Duration> {
        let way = Way { model: model.to_string(), sound: true };
        let until = self.with(&way, |r| r.rests_until.filter(|_| r.limited))?;
        until.checked_duration_since(Instant::now()).filter(|d| !d.is_zero())
    }

    fn answered(&self, way: &Way, took: Duration, slow: Duration, problem: Option<&ProviderError>) {
        use ProviderErrorKind::*;
        match problem {
            Some(e) if matches!(e.kind, RateLimited | Quota) => {
                // The limit is one of the model, with or without sound.
                let time = e.wait.unwrap_or(LIMIT);
                for sound in [false, true] {
                    let way = Way { model: way.model.clone(), sound };
                    self.rest(&way, time);
                    self.with(&way, |r| r.limited = true);
                }
            }
            Some(e) if matches!(e.kind, BadRequest | ModelUnavailable) => self.rest(way, Duration::from_secs(3600)),
            None if took < slow => self.with(way, |r| r.missed = 0),
            _ if took >= slow
                && self.with(way, |r| {
                    r.missed += 1;
                    r.missed >= 2
                }) =>
            {
                tracing::info!("text step: {} (sound: {}) is slow and rests for a while", way.model, way.sound);
                self.with(way, |r| r.limited = false);
                self.rest(way, REST);
            }
            _ => {}
        }
    }

    /// True once per hour: the moment to tell the user about the limits.
    pub fn tell(&self) -> bool {
        let mut told = self.told.lock().unwrap_or_else(|e| e.into_inner());
        let now = told.map_or(true, |t| t.elapsed() > Duration::from_secs(3600));
        if now {
            *told = Some(Instant::now());
        }
        now
    }
}

/// Counts an answer that nobody waited for any more as missed.
struct Watch<'a> {
    health: &'a Health,
    way: Way,
    started: Instant,
    slow: Duration,
    done: bool,
}

impl Drop for Watch<'_> {
    fn drop(&mut self) {
        if !self.done {
            self.health.answered(&self.way, self.started.elapsed(), self.slow, None);
        }
    }
}

/// Asks `main`, and `backup` too when the answer is not there after `wait` or is no use. The first good answer counts.
pub async fn race<T, Fut>(
    health: &Health,
    (main, backup): (Way, Option<Way>),
    wait: Duration,
    ask: impl Fn(Way) -> Fut,
) -> Result<T, ProviderError>
where
    Fut: Future<Output = Result<T, ProviderError>>,
{
    let ask = &ask;
    let slow = wait + SLOW;
    let watched = |way: Way| async move {
        let mut watch = Watch { health, way: way.clone(), started: Instant::now(), slow, done: false };
        let result = ask(way).await;
        watch.done = true;
        let took = watch.started.elapsed();
        health.answered(&watch.way, took, slow, result.as_ref().err());
        let how = match &result {
            Ok(_) => "ok",
            Err(e) => e.kind.as_str(),
        };
        tracing::info!(
            "text step: {} (sound: {}) {how} after {} ms",
            watch.way.model,
            watch.way.sound,
            took.as_millis()
        );
        result
    };
    match backup {
        Some(backup) => first_answer(watched(main), watched(backup), wait).await.map(|(v, _)| v),
        None => watched(main).await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ways() -> Vec<Way> {
        let way = |m: &str, sound| Way { model: m.into(), sound };
        vec![way("quick", true), way("quick", false), way("big", true), way("big", false)]
    }
    fn err(kind: ProviderErrorKind) -> ProviderError {
        ProviderError::new("gemini", kind, "x")
    }
    const SLOW: Duration = Duration::from_secs(3);

    #[test]
    fn a_limit_reached_by_a_file_counts_for_phrases_too() {
        let (h, w) = (Health::default(), ways());
        assert!(h.rests("quick").is_none());
        h.limited("quick", &ProviderError { wait: Some(Duration::from_secs(1800)), ..err(ProviderErrorKind::Quota) });
        assert!(h.rests("quick").is_some_and(|d| d > Duration::from_secs(1700)) && h.rests("big").is_none());
        assert_eq!(h.plan(&w).unwrap().0.model, "big");
    }

    #[test]
    fn a_slow_or_limited_model_steps_back() {
        let (h, w) = (Health::default(), ways());
        assert_eq!(h.plan(&w), Some((w[0].clone(), Some(w[3].clone()))), "another model helps out");
        h.answered(&w[0], Duration::from_secs(5), SLOW, None);
        assert!(h.ready(&w[0]), "one slow answer is no reason yet");
        h.answered(&w[0], Duration::from_secs(5), SLOW, None);
        assert_eq!(h.plan(&w).unwrap().0, w[1], "without the sound it may be quick");
        h.answered(&w[1], Duration::from_millis(900), SLOW, Some(&err(ProviderErrorKind::Quota)));
        assert_eq!(h.plan(&w), Some((w[2].clone(), Some(w[3].clone()))), "the limit counts for the whole model");
        h.answered(&w[3], Duration::from_millis(900), SLOW, Some(&err(ProviderErrorKind::RateLimited)));
        assert_eq!(h.plan(&w), None);
        assert!(h.tell() && !h.tell(), "said once, not for every phrase");
    }

    #[test]
    fn a_quick_answer_clears_the_count() {
        let (h, w) = (Health::default(), ways());
        for took in [5000, 800, 5000] {
            h.answered(&w[0], Duration::from_millis(took), SLOW, None);
        }
        assert!(h.ready(&w[0]));
    }

    #[tokio::test]
    async fn the_backup_answers_when_the_first_is_slow_or_limited() {
        let (h, w) = (Health::default(), ways());
        let wait = Duration::from_millis(50);
        let plan = || h.plan(&w).unwrap();
        let started = Instant::now();
        let slow = race(&h, plan(), wait, |way: Way| async move {
            if way.sound {
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
            Ok(way.model)
        });
        assert_eq!(slow.await.unwrap(), "big");
        assert!(started.elapsed() < Duration::from_secs(2));
        let limited = race(&h, plan(), Duration::from_secs(5), |way: Way| async move {
            if way.model == "quick" {
                return Err(err(ProviderErrorKind::Quota));
            }
            Ok(way.model)
        });
        assert_eq!(limited.await.unwrap(), "big", "no waiting after a refusal");
        assert_eq!(plan().0.model, "big");
    }
}
