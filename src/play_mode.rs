//! What makes Drumany play: Bitwig's transport, its own Run button, or a held MIDI note.
//!
//! In Free, [`crate::Drumany`] keeps a clock of its own in the host's tempo, which starts at the
//! first bar when Run goes on. The host's transport starting takes over, and its stop stops
//! everything.
//!
//! In Note, the same clock runs while a trigger note is held ([`Triggers`]), whatever the host's
//! transport does.

/// When Drumany plays.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PlayMode {
    /// While the host's transport runs.
    #[default]
    Transport,
    /// While the host's transport runs, or Run is on.
    Free,
    /// While a trigger note is held.
    Note,
}

impl PlayMode {
    pub const ALL: [PlayMode; 3] = [PlayMode::Transport, PlayMode::Free, PlayMode::Note];

    /// On its button, the same in both languages.
    pub fn label(self) -> &'static str {
        match self {
            PlayMode::Transport => "Transport",
            PlayMode::Free => "Free",
            PlayMode::Note => "Note",
        }
    }

    /// Name in the saved state.
    pub fn key(self) -> &'static str {
        match self {
            PlayMode::Transport => "transport",
            PlayMode::Free => "free",
            PlayMode::Note => "note",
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
            2 => PlayMode::Note,
            _ => PlayMode::Transport,
        }
    }
}

/// What the audio thread tells the window about running.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Running {
    #[default]
    Stopped,
    /// On Drumany's own clock (Free with Run on, or Note with a note held).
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

/// The trigger notes held in Note mode. The last one pressed counts; when it is let go, the one
/// pressed before it that is still held.
#[derive(Clone, Debug)]
pub struct Triggers {
    /// Per note: when it was pressed (a counter, so the latest wins), 0 = not held.
    held: [u64; 128],
    presses: u64,
    /// Hold: the note that counted when it was let go. It still does, until the next press.
    kept: Option<u8>,
}

impl Default for Triggers {
    fn default() -> Self {
        Self {
            held: [0; 128],
            presses: 0,
            kept: None,
        }
    }
}

impl Triggers {
    pub fn press(&mut self, note: u8) {
        self.kept = None;
        self.presses += 1;
        if let Some(held) = self.held.get_mut(note as usize) {
            *held = self.presses;
        }
    }

    /// Held too, but the one that counts still does.
    pub fn press_under(&mut self, note: u8) {
        let kept = self.kept;
        let current = self.current();
        self.press(note);
        if kept.is_some() {
            self.kept = kept;
        } else if let Some(current) = current {
            self.press(current);
        }
    }

    /// Let go with Hold on: the note that counts goes on counting.
    pub fn release_and_keep(&mut self, note: u8) {
        self.kept = self.current();
        self.release(note);
    }

    /// Hold off: only the notes really held count.
    pub fn drop_kept(&mut self) {
        self.kept = None;
    }

    pub fn any_held(&self) -> bool {
        self.held.iter().any(|&held| held != 0)
    }

    pub fn release(&mut self, note: u8) {
        if let Some(held) = self.held.get_mut(note as usize) {
            *held = 0;
        }
    }

    pub fn holds(&self, note: u8) -> bool {
        self.held.get(note as usize).is_some_and(|&held| held != 0)
    }

    /// The note that counts now.
    pub fn current(&self) -> Option<u8> {
        self.kept.or_else(|| {
            (0..128u8)
                .filter(|&note| self.holds(note))
                .max_by_key(|&note| self.held[note as usize])
        })
    }

    pub fn clear(&mut self) {
        self.held = [0; 128];
        self.kept = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_trigger_held_counts() {
        let mut triggers = Triggers::default();
        assert_eq!(triggers.current(), None);
        for note in [60, 50, 127] {
            triggers.press(note);
            assert_eq!(triggers.current(), Some(note));
        }
        triggers.release(50);
        assert_eq!(triggers.current(), Some(127));
        triggers.release(127);
        assert_eq!(triggers.current(), Some(60));
        triggers.press_under(70);
        triggers.press_under(72);
        assert_eq!(triggers.current(), Some(60));
        triggers.release(60);
        assert_eq!(triggers.current(), Some(72));
        triggers.release(72);
        triggers.release(70);
        assert_eq!(triggers.current(), None);
    }

    #[test]
    fn a_kept_trigger_counts_until_the_next_press() {
        let mut triggers = Triggers::default();
        triggers.press(60);
        triggers.press_under(64);
        triggers.release_and_keep(60);
        assert_eq!(triggers.current(), Some(60));
        // Not held any more, so nothing is left of it after.
        triggers.press_under(67);
        assert!(triggers.current() == Some(60) && !triggers.holds(60));
        triggers.release_and_keep(64);
        triggers.release_and_keep(67);
        assert!(triggers.current() == Some(60) && !triggers.any_held());
        triggers.press(62);
        assert_eq!(triggers.current(), Some(62));
        triggers.release_and_keep(62);
        triggers.drop_kept();
        assert_eq!(triggers.current(), None);
    }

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
