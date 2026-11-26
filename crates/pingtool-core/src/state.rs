//! State machine of a host.
//!
//! The functions do not read a clock and do not keep data. The caller gives all inputs.

use std::fmt;

use crate::model::StateSettings;

/// The state of one host.
///
/// The order of the variants is the order of the summary bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum State {
    /// The host replies, and loss and RTT are below the thresholds.
    Up,
    /// The host replies, but the loss or the RTT is at or above a threshold.
    Degraded,
    /// The host did not reply to `state.down_after` consecutive probes.
    Down,
    /// The forward lookup of the hostname failed.
    Unresolved,
    /// No probe is completed since the host was added or reset.
    Pending,
    /// The user paused the host.
    Paused,
    /// The host is not paused, but the engine has no new result. This shows a fault in the
    /// engine or the backend.
    Stale,
}

impl State {
    /// Number of states.
    pub const COUNT: usize = 7;

    /// All states, in the order of the summary bar.
    pub const ALL: [State; State::COUNT] = [
        State::Up,
        State::Degraded,
        State::Down,
        State::Unresolved,
        State::Pending,
        State::Paused,
        State::Stale,
    ];

    /// Returns the position of the state in [`State::ALL`].
    pub fn index(self) -> usize {
        self as usize
    }

    /// Returns the name of the state in uppercase, for example `DOWN`.
    pub fn as_str(self) -> &'static str {
        match self {
            State::Up => "UP",
            State::Degraded => "DEGRADED",
            State::Down => "DOWN",
            State::Unresolved => "UNRESOLVED",
            State::Pending => "PENDING",
            State::Paused => "PAUSED",
            State::Stale => "STALE",
        }
    }

    /// Returns the sort key of the state. 0 is the state that needs the most attention.
    ///
    /// The order is DOWN, STALE, UNRESOLVED, DEGRADED, PENDING, UP, PAUSED.
    pub fn severity(self) -> u8 {
        match self {
            State::Down => 0,
            State::Stale => 1,
            State::Unresolved => 2,
            State::Degraded => 3,
            State::Pending => 4,
            State::Up => 5,
            State::Paused => 6,
        }
    }
}

impl fmt::Display for State {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The values of one host that give its state.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Inputs {
    /// `config.paused`.
    pub paused: bool,
    /// The forward lookup failed.
    pub unresolved: bool,
    /// The last result is older than `3 * interval + timeout`.
    pub stale: bool,
    /// At least one probe is completed since the host was added or reset.
    pub completed: bool,
    /// The result of [`is_down`] after the last completed probe.
    pub down: bool,
    /// Loss window in percent.
    pub loss_pct: Option<f32>,
    /// Average 10 in microseconds.
    pub avg10_us: Option<u32>,
}

/// Reports whether a host is down after a completed probe.
///
/// A host goes down after `down_after` consecutive lost probes. A host that was down stays
/// down until `up_after` consecutive replies. Call the function after each completed probe
/// and keep the result for the next call as `was_down`.
pub fn is_down(
    was_down: bool,
    consecutive_lost: u32,
    consecutive_ok: u32,
    settings: &StateSettings,
) -> bool {
    consecutive_lost >= settings.down_after.max(1)
        || (was_down && consecutive_ok < settings.up_after.max(1))
}

/// Returns the state for `inputs`.
///
/// The first condition that is true gives the state:
///
/// 1. `PAUSED`: the host is paused.
/// 2. `UNRESOLVED`: the forward lookup failed.
/// 3. `STALE`: the last result is too old.
/// 4. `PENDING`: no probe is completed.
/// 5. `DOWN`: [`is_down`] returned true.
/// 6. `DEGRADED`: the loss window is at or above `loss_warn_pct` and not zero, or
///    `rtt_warn_ms` is not zero and the average 10 is at or above it.
/// 7. `UP`.
pub fn evaluate(inputs: &Inputs, settings: &StateSettings) -> State {
    if inputs.paused {
        return State::Paused;
    }
    if inputs.unresolved {
        return State::Unresolved;
    }
    if inputs.stale {
        return State::Stale;
    }
    if !inputs.completed {
        return State::Pending;
    }
    if inputs.down {
        return State::Down;
    }
    let loss_high = inputs
        .loss_pct
        .is_some_and(|loss| loss > 0.0 && loss >= settings.loss_warn_pct);
    let rtt_high = settings.rtt_warn_ms > 0.0
        && inputs
            .avg10_us
            .is_some_and(|avg| avg as f32 / 1000.0 >= settings.rtt_warn_ms);
    if loss_high || rtt_high {
        return State::Degraded;
    }
    State::Up
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stats::HostStats;

    fn settings() -> StateSettings {
        StateSettings::default()
    }

    /// A host that feeds results into the statistics and the state machine, as the engine does.
    struct Host {
        stats: HostStats,
        down: bool,
        settings: StateSettings,
    }

    impl Host {
        fn new(settings: StateSettings) -> Self {
            Self {
                stats: HostStats::new(),
                down: false,
                settings,
            }
        }

        fn probe(&mut self, rtt_us: Option<u32>) -> State {
            match rtt_us {
                Some(rtt) => self.stats.record_reply(rtt, 0, None),
                None => self.stats.record_lost(0, None),
            }
            self.down = is_down(
                self.down,
                self.stats.consecutive_lost,
                self.stats.consecutive_ok,
                &self.settings,
            );
            self.state()
        }

        fn state(&self) -> State {
            evaluate(
                &Inputs {
                    completed: self.stats.completed() > 0,
                    down: self.down,
                    loss_pct: self.stats.loss_pct(self.settings.loss_window),
                    avg10_us: self.stats.avg10_us(),
                    ..Default::default()
                },
                &self.settings,
            )
        }

        fn probes(&mut self, results: &[Option<u32>]) -> Vec<State> {
            results.iter().map(|r| self.probe(*r)).collect()
        }
    }

    use State::*;
    const OK: Option<u32> = Some(400);
    const LOST: Option<u32> = None;

    #[test]
    fn all_has_each_state_at_its_index() {
        for (i, state) in State::ALL.iter().enumerate() {
            assert_eq!(state.index(), i);
        }
        assert_eq!(State::ALL.len(), State::COUNT);
    }

    #[test]
    fn severity_order() {
        let mut states = State::ALL;
        states.sort_by_key(|s| s.severity());
        assert_eq!(
            states,
            [Down, Stale, Unresolved, Degraded, Pending, Up, Paused]
        );
    }

    #[test]
    fn names_are_uppercase() {
        assert_eq!(Degraded.to_string(), "DEGRADED");
        for state in State::ALL {
            assert_eq!(state.as_str(), state.as_str().to_uppercase());
        }
    }

    #[test]
    fn pending_until_the_first_completed_probe() {
        let mut host = Host::new(settings());
        assert_eq!(host.state(), Pending);
        assert_eq!(host.probe(OK), Up);
    }

    #[test]
    fn pending_to_degraded_then_down_without_a_reply() {
        // The first lost probes give a loss window of 100 %. The third one gives DOWN.
        let mut host = Host::new(settings());
        assert_eq!(host.probes(&[LOST, LOST, LOST]), [Degraded, Degraded, Down]);
    }

    #[test]
    fn up_to_down_after_three_lost_probes() {
        let mut host = Host::new(settings());
        host.probes(&[OK; 100]);
        assert_eq!(host.probes(&[LOST, LOST, LOST]), [Up, Up, Down]);
        assert_eq!(host.probe(LOST), Down);
    }

    #[test]
    fn down_to_degraded_then_up_when_the_loss_window_clears() {
        let mut host = Host::new(settings());
        host.probes(&[OK; 100]);
        host.probes(&[LOST; 5]);
        // One reply ends DOWN (up_after = 1). The loss window is 5 %, so the state is DEGRADED.
        assert_eq!(host.probe(OK), Degraded);
        // The window has 100 probes. After 95 more replies the 5 lost probes are out of it.
        let states = host.probes(&[OK; 95]);
        assert!(states[..94].iter().all(|s| *s == Degraded), "{states:?}");
        assert_eq!(states[94], Up);
    }

    #[test]
    fn two_lost_probes_between_replies_do_not_give_down() {
        let mut host = Host::new(settings());
        host.probes(&[OK; 100]);
        let states = host.probes(&[LOST, LOST, OK, LOST, LOST, OK]);
        assert!(!states.contains(&Down), "{states:?}");
    }

    #[test]
    fn degraded_at_the_loss_threshold() {
        let mut host = Host::new(settings());
        host.probes(&[OK; 100]);
        // 4 lost in the last 100 probes is 4 %: below the threshold of 5 %.
        // The lost probes are not consecutive, so the host does not go down.
        for _ in 0..4 {
            assert_eq!(host.probes(&[LOST, OK]), [Up, Up]);
        }
        // 5 lost in the last 100 probes is 5 %: at the threshold.
        assert_eq!(host.probe(LOST), Degraded);
    }

    #[test]
    fn degraded_at_the_rtt_threshold() {
        let mut limits = settings();
        limits.rtt_warn_ms = 50.0;
        let mut host = Host::new(limits);
        assert_eq!(host.probe(Some(49_999)), Up);
        host.stats.reset();
        assert_eq!(host.probe(Some(50_000)), Degraded);
        // The average 10 goes below the threshold again.
        let states = host.probes(&[Some(1000); 10]);
        assert_eq!(states[9], Up);
    }

    #[test]
    fn rtt_check_is_off_with_zero() {
        let mut host = Host::new(settings());
        assert_eq!(host.probe(Some(5_000_000)), Up);
    }

    #[test]
    fn loss_threshold_zero_does_not_degrade_a_host_without_loss() {
        let mut limits = settings();
        limits.loss_warn_pct = 0.0;
        let mut host = Host::new(limits);
        assert_eq!(host.probe(OK), Up);
        assert_eq!(host.probe(LOST), Degraded);
    }

    #[test]
    fn hysteresis_keeps_down_until_up_after_replies() {
        let mut limits = settings();
        limits.up_after = 3;
        let mut host = Host::new(limits);
        host.probes(&[LOST; 3]);
        assert_eq!(host.state(), Down);
        // Two replies are not sufficient. A lost probe starts the count again.
        assert_eq!(host.probes(&[OK, OK, LOST, OK, OK]), [Down; 5]);
        assert_ne!(host.probe(OK), Down);
    }

    #[test]
    fn down_after_one() {
        let mut limits = settings();
        limits.down_after = 1;
        let mut host = Host::new(limits);
        assert_eq!(host.probes(&[OK, LOST, OK]), [Up, Down, Degraded]);
    }

    #[test]
    fn is_down_accepts_zero_thresholds_as_one() {
        let zero = StateSettings {
            down_after: 0,
            up_after: 0,
            ..settings()
        };
        assert!(!is_down(false, 0, 0, &zero));
        assert!(is_down(false, 1, 0, &zero));
        assert!(!is_down(true, 0, 1, &zero));
    }

    fn down_inputs() -> Inputs {
        Inputs {
            completed: true,
            down: true,
            loss_pct: Some(100.0),
            ..Default::default()
        }
    }

    #[test]
    fn paused_has_priority_over_all_states() {
        let inputs = Inputs {
            paused: true,
            unresolved: true,
            stale: true,
            ..down_inputs()
        };
        assert_eq!(evaluate(&inputs, &settings()), Paused);
        let inputs = Inputs {
            paused: true,
            ..Default::default()
        };
        assert_eq!(evaluate(&inputs, &settings()), Paused);
    }

    #[test]
    fn unresolved_has_priority_over_stale_pending_and_down() {
        let inputs = Inputs {
            unresolved: true,
            stale: true,
            ..down_inputs()
        };
        assert_eq!(evaluate(&inputs, &settings()), Unresolved);
        let inputs = Inputs {
            unresolved: true,
            ..Default::default()
        };
        assert_eq!(evaluate(&inputs, &settings()), Unresolved);
    }

    #[test]
    fn stale_has_priority_over_pending_down_and_up() {
        let inputs = Inputs {
            stale: true,
            ..down_inputs()
        };
        assert_eq!(evaluate(&inputs, &settings()), Stale);
        let inputs = Inputs {
            stale: true,
            ..Default::default()
        };
        assert_eq!(evaluate(&inputs, &settings()), Stale);
        let inputs = Inputs {
            stale: true,
            completed: true,
            loss_pct: Some(0.0),
            ..Default::default()
        };
        assert_eq!(evaluate(&inputs, &settings()), Stale);
    }

    #[test]
    fn resume_returns_the_state_before_the_pause() {
        let paused = Inputs {
            paused: true,
            ..down_inputs()
        };
        assert_eq!(evaluate(&paused, &settings()), Paused);
        assert_eq!(evaluate(&down_inputs(), &settings()), Down);
    }
}
