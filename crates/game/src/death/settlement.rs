/// What storage answered about the command in flight.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PenaltyReply {
    /// The balances were written.
    Committed,
    /// A balance changed before the commit, so nothing was written.
    Stale,
    /// Storage rejected the command for good.
    Refused,
    /// The outcome is not known, or recovery found no receipt yet.
    Unknown,
}

#[derive(Clone, Debug)]
enum State<C> {
    Waiting,
    InFlight(C),
    Uncertain(C),
    Settled,
}

/// Charges one death at most once, whatever happens between sending and hearing back.
#[derive(Clone, Debug)]
pub struct PenaltySettlement<C>(State<C>);

impl<C> Default for PenaltySettlement<C> {
    fn default() -> Self {
        Self(State::Waiting)
    }
}

impl<C: Clone + PartialEq> PenaltySettlement<C> {
    /// The command to send now. `reserved` means another operation still holds the character's balances.
    pub fn next_command(&mut self, reserved: bool, plan: impl FnOnce() -> C) -> Option<C> {
        let command = match &self.0 {
            State::Waiting if !reserved => plan(),
            State::Uncertain(command) if !reserved => command.clone(),
            State::Waiting | State::Uncertain(_) | State::InFlight(_) | State::Settled => return None,
        };
        self.0 = State::InFlight(command.clone());
        Some(command)
    }

    /// Records an answer about `command`; answers about a replaced command are ignored.
    pub fn resolve(&mut self, command: &C, reply: PenaltyReply) {
        let (State::InFlight(current) | State::Uncertain(current)) = &self.0 else {
            return;
        };
        if current != command {
            return;
        }
        self.0 = match reply {
            PenaltyReply::Committed | PenaltyReply::Refused => State::Settled,
            PenaltyReply::Stale => State::Waiting,
            PenaltyReply::Unknown => State::Uncertain(current.clone()),
        };
    }

    /// Whether nothing else will be sent for this death.
    pub fn is_settled(&self) -> bool {
        matches!(self.0, State::Settled)
    }
}
