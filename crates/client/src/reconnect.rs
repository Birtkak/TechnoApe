//! Reconnecting to a remote server (`connect=`, the developer's queue 2026-11-30): when the connection is lost the
//! game shows "Connection lost" and tries the server again for some ten minutes, as long as an update of it with its
//! backup and a new map takes; once it lets players in, the game joins again the way the title's Multiplayer does
//! (`start_again` with `connect=` and `name=`), as the same player. Each try is a connection of its own on a worker
//! thread, so the frame thread never waits on the network.

use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::time::Duration;

/// The first waits before a try, seconds after the one before, from the loss; every later one is `LATER`.
/// The first waits 5 s: the server takes the same name over only once the old connection has been silent that
/// long (`GHOST_TICKS`), else the rejoin would come back as a new `name-2`.
const FIRST: [f64; 5] = [5.0, 5.5, 6.0, 6.5, 7.0];
const LATER: f64 = 10.0;
/// Tries in all: ten minutes.
pub const TRIES: usize = 62;
/// The tries a rejoin counts for: a server that lets the game in and closes on it each time is joined five times, not `TRIES`.
pub const REJOIN: usize = 12;

/// The waits left to one who has used `used` tries.
fn waits(used: usize) -> Vec<f64> {
    (used..TRIES).map(|k| FIRST.get(k).copied().unwrap_or(LATER)).collect()
}

/// Whether the server at `addr` lets players in: it says so first (`Welcome`, after its rows if they were reloaded). One still
/// starting may take the connection and say nothing.
fn lets_in(addr: &str, hears: Duration) -> bool {
    use engine::net::{self, ToClient};
    use std::net::ToSocketAddrs;
    let Some(a) = addr.to_socket_addrs().ok().and_then(|mut a| a.next()) else { return false };
    let Some(link) = std::net::TcpStream::connect_timeout(&a, Duration::from_secs(2)).ok().and_then(|s| net::join(s).ok()) else { return false };
    matches!(link.rx.recv_timeout(hears), Ok(ToClient::Welcome { .. } | ToClient::Defs { .. }))
}

/// What a frame should do about a lost connection.
#[derive(Debug, PartialEq)]
pub enum Step {
    /// Still waiting for the next try or its answer.
    Wait,
    /// The server answered: join it again.
    Rejoin,
    /// Every try failed: the screen says so and offers the title.
    GaveUp,
}

pub struct Reconnect {
    /// The server, `host:port`.
    pub addr: String,
    waits: Vec<f64>,
    /// Tries made so far.
    pub tries: usize,
    /// Seconds since the loss when the next try starts.
    next: f64,
    probe: Option<Receiver<bool>>,
    pub gave_up: bool,
}

impl Reconnect {
    /// For one who has used `used` tries already; with none left, given up from the start.
    pub fn new(addr: String, used: usize) -> Reconnect {
        Reconnect::with(addr, &waits(used))
    }

    fn with(addr: String, waits: &[f64]) -> Reconnect {
        Reconnect { addr, waits: waits.to_vec(), tries: 0, next: waits.first().copied().unwrap_or(0.0), probe: None, gave_up: waits.is_empty() }
    }

    /// One frame, `t` seconds after the loss: starts a try when its wait is over, reads a try's answer.
    pub fn tick(&mut self, t: f64) -> Step {
        if self.gave_up {
            return Step::GaveUp;
        }
        if let Some(rx) = &self.probe {
            let ok = match rx.try_recv() {
                Ok(ok) => ok,
                Err(TryRecvError::Empty) => return Step::Wait,
                Err(TryRecvError::Disconnected) => false,
            };
            self.probe = None;
            self.tries += 1;
            if ok {
                return Step::Rejoin;
            }
            match self.waits.get(self.tries) {
                // (counted from the loss, so a try's own wait for its answer does not stretch it)
                Some(w) => self.next = (self.next + w).max(t),
                None => {
                    self.gave_up = true;
                    return Step::GaveUp;
                }
            }
            return Step::Wait;
        }
        if t >= self.next {
            let (tx, rx) = channel();
            let addr = self.addr.clone();
            std::thread::spawn(move || {
                let _ = tx.send(lets_in(&addr, Duration::from_secs(10)));
            });
            self.probe = Some(rx);
        }
        Step::Wait
    }

    /// The screen's line under "Connection lost".
    pub fn text(&self, t: f64) -> String {
        if self.gave_up {
            format!("The server at {} does not answer.", self.addr)
        } else if self.probe.is_some() {
            "You join again by yourself. Trying now...".into()
        } else {
            format!("You join again by yourself. Next try in {:.0} s.", (self.next - t).max(0.0).ceil())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ten minutes of tries, no wait shorter than the one before; one who has used some has the rest.
    #[test]
    fn it_tries_for_ten_minutes() {
        let w = waits(0);
        let all = w.iter().sum::<f64>();
        assert!(w.windows(2).all(|w| w[1] >= w[0]) && (590.0..=610.0).contains(&all), "{all} s");
        assert_eq!((waits(TRIES - 1).len(), waits(TRIES).len(), waits(TRIES + REJOIN).len()), (1, 0, 0));
    }

    /// Runs `r` on the clock until it answers other than Wait, or `secs` pass.
    fn run(r: &mut Reconnect, from: f64, secs: f64) -> (Step, f64) {
        let mut t = from;
        while t < from + secs {
            match r.tick(t) {
                Step::Wait => {}
                s => return (s, t),
            }
            std::thread::sleep(Duration::from_millis(5));
            t += 0.005;
        }
        (Step::Wait, t)
    }

    /// A server stopped and started again on its port: the tries fail while it is down, and while it only takes connections, and the first
    /// after it lets players in rejoins; one that never comes back gives up after the last try.
    #[test]
    fn a_server_stopped_and_started_again_is_rejoined_and_one_gone_is_given_up() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap().to_string();
        drop(l);
        let mut r = Reconnect::with(addr.clone(), &[0.05, 0.1, 0.2, 0.4, 0.8]);
        // (until the first try has failed: a refused connect on Windows takes about 2 s)
        let mut t = 0.0;
        while r.tries == 0 && t < 30.0 {
            assert_eq!(r.tick(t), Step::Wait, "nothing listens: no rejoin");
            std::thread::sleep(Duration::from_millis(5));
            t += 0.005;
        }
        assert!(r.tries >= 1 && !r.gave_up, "it tried and goes on: {} tries", r.tries);
        assert!(r.text(t).starts_with("You join again by yourself"), "{}", r.text(t));
        let up = std::net::TcpListener::bind(&addr).unwrap();
        assert!(!lets_in(&addr, Duration::from_millis(200)), "it takes the connection and says nothing");
        drop(up.accept().unwrap());
        std::thread::spawn(move || {
            for c in up.incoming().flatten() {
                let l: engine::net::Link<engine::net::ToClient, engine::net::ToServer> = engine::net::tcp(c).unwrap();
                l.send(engine::net::ToClient::Welcome { version: engine::net::PROTOCOL, id: 1, seed: 7, bodies: Vec::new(), blocks: 9, items: 8, gen: 2 });
                std::thread::sleep(Duration::from_secs(1));
            }
        });
        assert_eq!(run(&mut r, t, 5.0).0, Step::Rejoin, "up again: rejoined");
        let mut gone = Reconnect::with(addr_free(), &[0.01, 0.02, 0.03, 0.04, 0.05]);
        let (s, t) = run(&mut gone, 0.0, 20.0);
        assert_eq!((s, gone.tries), (Step::GaveUp, 5));
        assert!(gone.text(t).contains("does not answer"), "{}", gone.text(t));
        // a rejoined run whose server closed on it again has the tries left over only: none left, none made
        assert_eq!(Reconnect::new(addr_free(), TRIES).tick(100.0), Step::GaveUp);
    }

    fn addr_free() -> String {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().to_string()
    }
}
