//! Playing in step with the others: the server's clock, where the music should be now, and what
//! to do about it. Pure logic, so it can be tested without sound or network.

use super::protocol::Playing;

/// The server's clock as seen from here, learned NTP-style from ping/pong.
#[derive(Debug, Default, Clone)]
pub struct Clock {
    /// (round trip, offset) of the last samples; the shortest round trip is the most honest.
    samples: Vec<(i64, i64)>,
}

/// How many samples are kept.
const CLOCK_SAMPLES: usize = 8;

impl Clock {
    /// A pong: `t0` when the ping left, `server` the server's time on arrival, `t1` now.
    pub fn sample(&mut self, t0: i64, server: i64, t1: i64) {
        let trip = (t1 - t0).max(0);
        // The server read its clock about halfway through the trip.
        let offset = server - (t0 + trip / 2);
        if self.samples.len() == CLOCK_SAMPLES {
            self.samples.remove(0);
        }
        self.samples.push((trip, offset));
    }

    /// Enough samples to trust: one alone may have had a slow trip.
    pub fn is_known(&self) -> bool {
        self.samples.len() >= 3
    }

    /// Server time minus local time, in ms.
    pub fn offset(&self) -> i64 {
        self.samples
            .iter()
            .min_by_key(|(trip, _)| *trip)
            .map(|(_, offset)| *offset)
            .unwrap_or(0)
    }

    /// The round trip of the best sample.
    pub fn round_trip(&self) -> Option<i64> {
        self.samples.iter().map(|(trip, _)| *trip).min()
    }

    pub fn server_now(&self, local_now: i64) -> i64 {
        local_now + self.offset()
    }
}

/// Where the jam's track should be at server time `now`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Target {
    /// Position in ms (may be ahead of `now` for a start still to come).
    pub position: i64,
    /// The music is running at `now`.
    pub running: bool,
    /// Ms until the next change (start or pause) the server announced, if one is coming.
    pub change_in: Option<i64>,
}

pub fn target(p: &Playing, now: i64) -> Target {
    let until = p.since - now;
    match (p.paused, until > 0) {
        // A pause announced for `since`: still running until then.
        (true, true) => Target {
            position: p.at - until,
            running: true,
            change_in: Some(until),
        },
        (true, false) => Target {
            position: p.at,
            running: false,
            change_in: None,
        },
        // A start (or resume, or seek) announced for `since`: held at `at` until then.
        (false, true) => Target {
            position: p.at,
            running: false,
            change_in: Some(until),
        },
        (false, false) => Target {
            position: p.at - until,
            running: true,
            change_in: None,
        },
    }
}

/// What this LumiFi's player is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Local {
    /// The jam's track is the one open (or opening).
    pub same_track: bool,
    /// It is still opening (Spotify, in the background).
    pub opening: bool,
    pub running: bool,
    pub position: i64,
    /// It is already playing faster or slower to get in step.
    pub nudged: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Nothing,
    /// Open the jam's track at this position, paused, and wait there for the music to reach it.
    Open(i64),
    Pause,
    Resume,
    /// Resume after this many ms (the music is about to reach the paused spot).
    ResumeIn(i64),
    /// Ahead: stop for this many ms, so the others catch up.
    Wait(i64),
    /// A little out of step: play this many millionths faster (or slower, if negative).
    Nudge(i32),
}

/// Under this the difference is not heard: leave it.
pub const IN_STEP_MS: i64 = 40;
/// Once correcting, go on until this close.
pub const EXACT_MS: i64 = 10;
/// How much faster or slower to play, in millionths: half a percent is not heard, and makes up
/// 5 ms every second.
pub const NUDGE: i32 = 5000;
/// Late by more than this: open again further on rather than play behind.
pub const LATE_MS: i64 = 250;
/// Opening a Spotify track takes about this long: open that far ahead and wait.
pub const OPEN_AHEAD_MS: i64 = 1500;
/// Ahead by more than this: jump back instead of stopping for long.
pub const TOO_FAR_AHEAD_MS: i64 = 3000;

/// What to do so `local` plays like `target`. `remote` tracks take a while to open.
pub fn plan(target: Target, local: Local, remote: bool) -> Action {
    let ahead = if remote { OPEN_AHEAD_MS } else { 200 };
    let open_at = |t: Target| {
        if t.running {
            t.position + ahead
        } else {
            t.position.max(0)
        }
    };
    if !local.same_track {
        return Action::Open(open_at(target));
    }
    if local.opening {
        return Action::Nothing;
    }
    let lead = local.position - target.position;
    match (target.running, local.running) {
        (false, true) => Action::Pause,
        (false, false) => {
            if lead.abs() > LATE_MS {
                Action::Open(target.position.max(0))
            } else {
                Action::Nothing
            }
        }
        (true, false) => {
            if !(-LATE_MS..=TOO_FAR_AHEAD_MS).contains(&lead) {
                Action::Open(open_at(target))
            } else if lead > 0 {
                Action::ResumeIn(lead)
            } else {
                Action::Resume
            }
        }
        (true, true) => {
            if lead.abs() <= if local.nudged { EXACT_MS } else { IN_STEP_MS } {
                Action::Nothing
            } else if lead.abs() <= LATE_MS {
                Action::Nudge(if lead > 0 { -NUDGE } else { NUDGE })
            } else if !(-LATE_MS..=TOO_FAR_AHEAD_MS).contains(&lead) {
                Action::Open(open_at(target))
            } else {
                Action::Wait(lead)
            }
        }
    }
}

// Soloist ---------------------------------------------------------------------------------------

/// What Soloist (Spotify's own player, for the accounts LumiFi can't play) is doing. It has no
/// finer controls than play, pause and seek.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Far {
    pub same_track: bool,
    pub paused: bool,
    /// Playing, but the music has not started moving yet.
    pub waiting: bool,
    pub position: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FarAction {
    Nothing,
    /// Put the jam's track on.
    Play,
    Pause,
    Resume,
    Seek(i64),
}

/// Out of step by more than this, Soloist jumps to the right place.
pub const FAR_STEP_MS: i64 = 80;
/// After a few jumps in a row that did not get closer: good enough.
pub const FAR_LOOSE_MS: i64 = 400;

/// What to ask of Soloist. `lag` is how long a jump takes to be heard; `jumps` how many were
/// already made for this stretch of music.
pub fn plan_far(target: Target, far: Far, lag: i64, jumps: u32) -> FarAction {
    if !far.same_track {
        return match (target.running, far.paused) {
            (true, _) => FarAction::Play,
            // The jam is still: whatever plays there stops.
            (false, false) => FarAction::Pause,
            (false, true) => FarAction::Nothing,
        };
    }
    let lead = far.position - target.position;
    match (target.running, far.paused) {
        (false, false) => FarAction::Pause,
        (false, true) if lead.abs() > FAR_STEP_MS => FarAction::Seek(target.position.max(0)),
        (false, true) => FarAction::Nothing,
        (true, true) => FarAction::Resume,
        (true, false) if far.waiting => FarAction::Nothing,
        (true, false) => {
            let allowed = if jumps < 4 { FAR_STEP_MS } else { FAR_LOOSE_MS };
            if lead.abs() > allowed {
                FarAction::Seek((target.position + lag).max(0))
            } else {
                FarAction::Nothing
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::protocol::Track;
    use super::*;

    fn playing(at: i64, since: i64, paused: bool) -> Playing {
        Playing {
            item: "i".into(),
            track: Track {
                title: "t".into(),
                artists: vec![],
                duration: 200_000,
                isrc: None,
                spotify: Some("x".into()),
            },
            by: "a".into(),
            at,
            since,
            paused,
        }
    }

    #[test]
    fn clock_trusts_the_shortest_trip() {
        let mut clock = Clock::default();
        // Server 1000 ms ahead; a slow trip with an uneven path, then a quick one.
        clock.sample(0, 1300, 400);
        clock.sample(1000, 2010, 1020);
        assert_eq!(clock.offset(), 1000);
        assert_eq!(clock.round_trip(), Some(20));
        assert_eq!(clock.server_now(5000), 6000);
    }

    #[test]
    fn targets() {
        // Starts at 10 000.
        let p = playing(0, 10_000, false);
        assert_eq!(
            target(&p, 9_600),
            Target {
                position: 0,
                running: false,
                change_in: Some(400)
            }
        );
        assert_eq!(target(&p, 12_000).position, 2_000);
        assert!(target(&p, 12_000).running);
        // Pauses at 10 000 at 30 s.
        let p = playing(30_000, 10_000, true);
        let before = target(&p, 9_000);
        assert!(before.running);
        assert_eq!(before.position, 29_000);
        assert!(!target(&p, 11_000).running);
        assert_eq!(target(&p, 11_000).position, 30_000);
    }

    #[test]
    fn plans_for_soloist() {
        let target = |position, running| Target {
            position,
            running,
            change_in: None,
        };
        let far = |position, paused| Far {
            same_track: true,
            paused,
            waiting: false,
            position,
        };
        let other = Far {
            same_track: false,
            ..far(0, false)
        };
        let plan = |t, f, jumps| plan_far(t, f, 150, jumps);
        assert_eq!(plan(target(5_000, true), other, 0), FarAction::Play);
        // Paused jam: the user's own music stops, the jam's track waits its turn.
        assert_eq!(plan(target(5_000, false), other, 0), FarAction::Pause);
        assert_eq!(
            plan(target(5_000, true), far(5_050, false), 0),
            FarAction::Nothing
        );
        assert_eq!(
            plan(target(5_000, true), far(4_000, false), 0),
            FarAction::Seek(5_150)
        );
        // Enough jumps: a small difference stays, a big one does not.
        assert_eq!(
            plan(target(5_000, true), far(4_800, false), 4),
            FarAction::Nothing
        );
        assert_eq!(
            plan(target(5_000, true), far(3_000, false), 4),
            FarAction::Seek(5_150)
        );
        // Someone paused, then resumed.
        assert_eq!(
            plan(target(5_000, false), far(5_000, false), 0),
            FarAction::Pause
        );
        assert_eq!(
            plan(target(5_000, false), far(5_300, true), 0),
            FarAction::Seek(5_000)
        );
        assert_eq!(
            plan(target(5_000, true), far(5_000, true), 0),
            FarAction::Resume
        );
        // Buffering: jumping now would only make it start over.
        let waiting = Far {
            waiting: true,
            ..far(0, false)
        };
        assert_eq!(plan(target(5_000, true), waiting, 0), FarAction::Nothing);
    }

    #[test]
    fn plans() {
        let running = |position| Target {
            position,
            running: true,
            change_in: None,
        };
        let local = |position, running| Local {
            same_track: true,
            opening: false,
            running,
            position,
            nudged: false,
        };
        // Another track: open ahead of where the music is, to wait for it there.
        let other = Local {
            same_track: false,
            ..local(0, false)
        };
        assert_eq!(plan(running(5_000), other, true), Action::Open(6_500));
        // Waiting before the start: open at the start.
        let soon = Target {
            position: 0,
            running: false,
            change_in: Some(300),
        };
        assert_eq!(plan(soon, other, true), Action::Open(0));
        // Paused at 6 500 and the music is at 6 000: start in half a second.
        assert_eq!(
            plan(running(6_000), local(6_500, false), true),
            Action::ResumeIn(500)
        );
        // In step.
        assert_eq!(
            plan(running(6_000), local(6_040, true), true),
            Action::Nothing
        );
        // A little ahead or behind: a little slower or faster, until it is exact.
        assert_eq!(
            plan(running(6_000), local(6_200, true), true),
            Action::Nudge(-NUDGE)
        );
        assert_eq!(
            plan(running(6_000), local(5_800, true), true),
            Action::Nudge(NUDGE)
        );
        let nudged = |position| Local {
            nudged: true,
            ..local(position, true)
        };
        assert_eq!(
            plan(running(6_000), nudged(6_030), true),
            Action::Nudge(-NUDGE)
        );
        assert_eq!(plan(running(6_000), nudged(6_008), true), Action::Nothing);
        // Ahead by half a second: stop that long.
        assert_eq!(
            plan(running(6_000), local(6_500, true), true),
            Action::Wait(500)
        );
        // Late by a second: open again further on.
        assert_eq!(
            plan(running(6_000), local(5_000, true), true),
            Action::Open(7_500)
        );
        // The others paused.
        let paused = Target {
            position: 6_000,
            running: false,
            change_in: None,
        };
        assert_eq!(plan(paused, local(6_010, true), true), Action::Pause);
        assert_eq!(plan(paused, local(6_010, false), true), Action::Nothing);
    }
}
