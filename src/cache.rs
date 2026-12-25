use std::{
    future::Future,
    time::{Duration, Instant},
};

use hyper::StatusCode;
use quick_cache::Weighter;

use crate::answer::Answer;

const OUTAGE: Duration = Duration::from_secs(60);
const NOT_THERE: Duration = Duration::from_secs(3600);

#[derive(Clone)]
struct Kept {
    answer: Answer,
    fresh_until: Instant,
}

#[derive(Clone)]
struct Size;

impl Weighter<String, Kept> for Size {
    fn weight(&self, question: &String, kept: &Kept) -> u64 {
        (question.len() + kept.answer.body.len() + 200) as u64
    }
}

/// Keeps answers in memory up to a size. Whoever asks what is being asked already waits for that answer.
pub struct Cache(quick_cache::sync::Cache<String, Kept, Size>);

impl Cache {
    pub fn new(bytes: u64) -> Self {
        Self(quick_cache::sync::Cache::with_weighter((bytes / 4096) as usize, bytes, Size))
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn size(&self) -> u64 {
        self.0.weight()
    }

    /// The answer, and whether it was here already. An outdated one still beats none while a database is down.
    pub async fn answer(&self, question: String, lifetime: Duration, ask: impl Future<Output = Answer>) -> (Answer, bool) {
        let outdated = self.0.peek(&question).filter(|kept| kept.fresh_until <= Instant::now());
        if outdated.is_some() {
            self.0.remove_if(&question, |kept| kept.fresh_until <= Instant::now());
        }
        let place = match self.0.get_value_or_guard_async(&question).await {
            Ok(kept) => return (kept.answer, true),
            Err(place) => place,
        };
        let answer = ask.await;
        let (answer, lifetime) = match (answer.status, outdated) {
            (StatusCode::OK, _) => (answer, lifetime),
            (StatusCode::NOT_FOUND, _) => (answer, NOT_THERE.min(lifetime)),
            (status, Some(outdated)) if status.is_server_error() || status == StatusCode::TOO_MANY_REQUESTS => (outdated.answer, OUTAGE),
            _ => return (answer, false),
        };
        let _ = place.insert(Kept {
            answer: answer.clone(),
            fresh_until: Instant::now() + lifetime,
        });
        (answer, false)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    const DAY: Duration = Duration::from_secs(86_400);

    fn says(status: u16, text: &str) -> Answer {
        Answer::new(StatusCode::from_u16(status).unwrap(), text.into())
    }

    async fn ask(cache: &Cache, lifetime: Duration, answer: Answer) -> (String, bool) {
        let (answer, was_here) = cache.answer("q".into(), lifetime, async { answer }).await;
        (String::from_utf8(answer.plain().unwrap()).unwrap(), was_here)
    }

    #[tokio::test]
    async fn an_answer_is_kept_and_a_failure_is_not() {
        let cache = Cache::new(1 << 20);
        assert_eq!(ask(&cache, DAY, says(502, "down")).await, ("down".into(), false));
        assert_eq!(ask(&cache, DAY, says(200, "one")).await, ("one".into(), false));
        assert_eq!(ask(&cache, DAY, says(200, "two")).await, ("one".into(), true));
    }

    #[tokio::test]
    async fn an_outdated_answer_is_replaced_but_survives_an_outage() {
        let cache = Cache::new(1 << 20);
        ask(&cache, Duration::ZERO, says(200, "old")).await;
        assert_eq!(ask(&cache, Duration::ZERO, says(200, "new")).await, ("new".into(), false));
        assert_eq!(ask(&cache, DAY, says(503, "down")).await, ("new".into(), false));
        assert_eq!(ask(&cache, DAY, says(200, "newer")).await, ("new".into(), true));
    }

    #[tokio::test]
    async fn the_same_question_at_the_same_time_is_asked_once() {
        let (cache, asked) = (Cache::new(1 << 20), Cell::new(0));
        let one = || async {
            let slow = async {
                asked.set(asked.get() + 1);
                tokio::time::sleep(Duration::from_millis(20)).await;
                says(200, "shared")
            };
            cache.answer("q".into(), DAY, slow).await.0.body
        };
        let (a, b, c) = tokio::join!(one(), one(), one());
        assert!(a == b && b == c);
        assert_eq!(asked.get(), 1);
    }

    #[tokio::test]
    async fn it_never_grows_past_its_size() {
        let cache = Cache::new(256 << 10);
        for number in 0..2000 {
            cache.answer(number.to_string(), DAY, async { says(200, &"x".repeat(900)) }).await;
        }
        assert!(cache.size() <= 256 << 10, "{}", cache.size());
        assert!(cache.len() > 50);
    }
}
