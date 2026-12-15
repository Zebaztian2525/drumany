//! What makes Drumany play: Bitwig's transport, or its own Run button.
//!
//! In Free, [`crate::Drumany`] keeps a clock of its own in the host's tempo, which starts at the
//! first bar when Run goes on. The host's transport starting takes over, and its stop stops
//! everything.

/// When Drumany plays.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PlayMode {
    /// While the host's transport runs.
    #[default]
    Transport,
    /// While the host's transport runs, or Run is on.
    Free,
}

impl PlayMode {
    pub const ALL: [PlayMode; 2] = [PlayMode::Transport, PlayMode::Free];

    /// On its button, the same in both languages.
    pub fn label(self) -> &'static str {
        match self {
            PlayMode::Transport => "Transport",
            PlayMode::Free => "Free",
        }
    }

    /// Name in the saved state.
    pub fn key(self) -> &'static str {
        match self {
            PlayMode::Transport => "transport",
            PlayMode::Free => "free",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|mode| mode.key() == key)
    }

    pub fn to_u8(self) -> u8 {
        self as u8
    }

    pub fn from_u8(value: u8) -> Self {
        match value {
            1 => PlayMode::Free,
            _ => PlayMode::Transport,
        }
    }
}

/// What the audio thread tells the window about running.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Running {
    #[default]
    Stopped,
    /// On Drumany's own clock (Free, Run on).
    Own,
    /// With the host's transport.
    Host,
}

impl Running {
    pub fn to_u8(self) -> u8 {
        self as u8
    }

    pub fn from_u8(value: u8) -> Self {
        match value {
            1 => Running::Own,
            2 => Running::Host,
            _ => Running::Stopped,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modes_round_trip() {
        for mode in PlayMode::ALL {
            assert_eq!(PlayMode::from_u8(mode.to_u8()), mode);
            assert_eq!(PlayMode::from_key(mode.key()), Some(mode));
        }
        for running in [Running::Stopped, Running::Own, Running::Host] {
            assert_eq!(Running::from_u8(running.to_u8()), running);
        }
    }
}
