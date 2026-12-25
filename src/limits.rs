use std::{
    collections::HashMap,
    net::IpAddr,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use tokio::sync::{Semaphore, SemaphorePermit};

/// Lets only so many questions begin within a while, and only so many run at once. The others wait.
pub struct Turnstile {
    starts: Arc<Semaphore>,
    within: Duration,
    running: Semaphore,
}

impl Turnstile {
    pub fn new(starts: usize, within: Duration, running: usize) -> Self {
        Self {
            starts: Arc::new(Semaphore::new(starts)),
            within,
            running: Semaphore::new(running),
        }
    }

    pub async fn enter(&self) -> SemaphorePermit<'_> {
        let turn = self.running.acquire().await.expect("the turnstile never closes");
        let start = self.starts.clone().acquire_owned().await.expect("the turnstile never closes");
        let within = self.within;
        tokio::spawn(async move {
            tokio::time::sleep(within).await;
            drop(start);
        });
        turn
    }
}

const BURST: f64 = 3000.0;
const PER_SECOND: f64 = 30.0;
const MOST_VISITORS: usize = 4096;

/// Keeps one visitor from using up what the databases allow all of them.
#[derive(Default)]
pub struct Visitors(Mutex<HashMap<IpAddr, (f64, Instant)>>);

impl Visitors {
    pub fn admit(&self, visitor: IpAddr, now: Instant) -> bool {
        let refilled = |(left, since): (f64, Instant)| (left + (now - since).as_secs_f64() * PER_SECOND).min(BURST);
        let mut visitors = self.0.lock().unwrap();
        if visitors.len() >= MOST_VISITORS {
            visitors.retain(|_, bucket| refilled(*bucket) < BURST);
        }
        if visitors.len() >= MOST_VISITORS {
            visitors.clear();
        }
        let bucket = visitors.entry(household(visitor)).or_insert((BURST, now));
        let left = refilled(*bucket);
        *bucket = (if left < 1.0 { left } else { left - 1.0 }, now);
        left >= 1.0
    }
}

/// An IPv6 connection owns a whole /64, so that is what counts as one visitor.
fn household(visitor: IpAddr) -> IpAddr {
    match visitor.to_canonical() {
        IpAddr::V6(address) => IpAddr::V6((address.to_bits() & !(u128::MAX >> 64)).into()),
        address => address,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn the_fifth_question_waits_until_the_first_is_a_second_old() {
        let gate = Turnstile::new(4, Duration::from_secs(1), 8);
        let began = tokio::time::Instant::now();
        for _ in 0..4 {
            drop(gate.enter().await);
        }
        assert_eq!(began.elapsed(), Duration::ZERO);
        drop(gate.enter().await);
        assert!(began.elapsed() >= Duration::from_secs(1));
    }

    #[test]
    fn a_visitor_runs_out_and_recovers_while_others_go_on() {
        let (visitors, now) = (Visitors::default(), Instant::now());
        let (greedy, other) = ("203.0.113.7".parse().unwrap(), "203.0.113.8".parse().unwrap());
        assert!((0..BURST as usize).all(|_| visitors.admit(greedy, now)));
        assert!(!visitors.admit(greedy, now));
        assert!(visitors.admit(other, now));
        assert!(visitors.admit(greedy, now + Duration::from_secs(1)));
    }

    #[test]
    fn one_ipv6_network_is_one_visitor() {
        let of = |text: &str| household(text.parse().unwrap());
        assert_eq!(of("2001:db8:1:2:aaaa::1"), of("2001:db8:1:2:bbbb::2"));
        assert_ne!(of("2001:db8:1:2::1"), of("2001:db8:1:3::1"));
        assert_eq!(of("::ffff:203.0.113.7"), of("203.0.113.7"));
    }
}
