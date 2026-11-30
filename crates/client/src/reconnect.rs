//! Reconnecting to a remote server (`connect=`, the developer's queue 2026-11-30): when the connection is lost the
//! game shows "Connection lost" and tries the server again a few times, each after a longer wait; once it answers,
//! the game joins again the way the title's Multiplayer does (`start_again` with `connect=` and `name=`), as the same
//! player. Each try is a TCP connect on a worker thread, so the frame thread never waits on the network.

use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::time::Duration;

/// The waits before each try, seconds after the one before, from the loss: five tries over 30 s, each wait longer.
/// The first waits 5 s: the server takes the same name over only once the old connection has been silent that
/// long (`GHOST_TICKS`), else the rejoin would come back as a new `name-2`.
pub const WAITS: [f64; 5] = [5.0, 5.5, 6.0, 6.5, 7.0];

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
    /// No waits: given up from the start (a rejoin whose server kept closing on it used them all).
    pub fn new(addr: String, waits: &[f64]) -> Reconnect {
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
                // (counted from the loss, so a try's own wait for its answer does not stretch the 30 s)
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
                use std::net::ToSocketAddrs;
                let ok = addr.to_socket_addrs().ok().and_then(|mut a| a.next()).is_some_and(|a| std::net::TcpStream::connect_timeout(&a, Duration::from_secs(2)).is_ok());
                let _ = tx.send(ok);
            });
            self.probe = Some(rx);
        }
        Step::Wait
    }

    /// The screen's line under "Connection lost".
    pub fn text(&self, t: f64) -> String {
        if self.gave_up {
            format!("The server at {} did not answer {} tries. Back to the title, or try again later.", self.addr, self.tries)
        } else if self.probe.is_some() {
            format!("Reconnecting: try {} of {}...", self.tries + 1, self.waits.len())
        } else {
            format!("Reconnecting: try {} of {} in {:.0} s.", self.tries + 1, self.waits.len(), (self.next - t).max(0.0).ceil())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Five tries over 30 s, each wait longer than the one before.
    #[test]
    fn five_tries_over_thirty_seconds_each_wait_longer() {
        assert_eq!(WAITS.len(), 5);
        assert!(WAITS.windows(2).all(|w| w[1] > w[0]) && (WAITS.iter().sum::<f64>() - 30.0).abs() < 1e-9);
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

    /// A server stopped and started again on its port: the tries fail while it is down and the first after it is up
    /// rejoins; one that never comes back gives up after the last try.
    #[test]
    fn a_server_stopped_and_started_again_is_rejoined_and_one_gone_is_given_up() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap().to_string();
        drop(l);
        let mut r = Reconnect::new(addr.clone(), &[0.05, 0.1, 0.2, 0.4, 0.8]);
        // (until the first try has failed: a refused connect on Windows takes about 2 s)
        let mut t = 0.0;
        while r.tries == 0 && t < 30.0 {
            assert_eq!(r.tick(t), Step::Wait, "nothing listens: no rejoin");
            std::thread::sleep(Duration::from_millis(5));
            t += 0.005;
        }
        assert!(r.tries >= 1 && !r.gave_up, "it tried and goes on: {} tries", r.tries);
        assert!(r.text(t).starts_with("Reconnecting"), "{}", r.text(t));
        let _up = std::net::TcpListener::bind(&addr).unwrap();
        assert_eq!(run(&mut r, t, 5.0).0, Step::Rejoin, "up again: rejoined");
        let mut gone = Reconnect::new(addr_free(), &[0.01, 0.02, 0.03, 0.04, 0.05]);
        let (s, t) = run(&mut gone, 0.0, 20.0);
        assert_eq!((s, gone.tries), (Step::GaveUp, 5));
        assert!(gone.text(t).contains("did not answer 5 tries"), "{}", gone.text(t));
        // a rejoined run whose server closed on it again has the tries left over only: none left, none made
        assert_eq!(Reconnect::new(addr_free(), &WAITS[WAITS.len()..]).tick(100.0), Step::GaveUp);
    }

    fn addr_free() -> String {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().to_string()
    }
}
