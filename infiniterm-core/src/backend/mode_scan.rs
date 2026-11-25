//! Which terminal modes a program has switched on, read off its output bytes:
//! the alternate screen, mouse reporting, focus events, bracketed paste.
//!
//! Why: a card's ring (`session_protocol::Ring`) holds only the last few MiB of
//! output plus the session's first 8 KiB. A program that starts later and runs
//! for hours (Claude Code, started from the shell) declared its modes in bytes
//! the ring has dropped, and the 8 KiB opening can hold a mode switched on
//! whose switching off was dropped too. After an app restart the replay then
//! left the card on the alternate screen with no mouse reporting: no
//! scrollback, the wheel sent as arrow keys, and the program's own "scroll
//! wheel is sending arrow keys" notice (card #25, 2026-11-25).
//!
//! `ModeScan` follows the stream as it is pushed, so the ring can say which
//! modes were on at a point it still holds and `Ring::replay` can set exactly
//! those before the bytes it keeps. Pure, no terminal emulator: it reads only
//! `CSI ? Pm h` and `CSI ? Pm l`, across read boundaries.
//!
//! Used by session_protocol.rs (`Ring`). Related: mirror.rs writes a host's
//! modes out for a joining viewer the same way, from a full emulator.

/// The modes a replay restores. The three alternate-screen modes count as one
/// (`ALT`, below): a program uses one of them, and leaving by another would
/// leave it on.
pub const TRACKED: [u16; 11] = [
    1, 1000, 1002, 1003, 1004, 1005, 1006, 1007, 1015, 1016, 2004,
];

/// What `ModeScan` reports for 47, 1047 and 1049.
pub const ALT: u16 = 1049;

/// One mode's change in the stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Change {
    pub mode: u16,
    pub on: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Ground,
    Esc,
    Csi,
    Private,
}

/// A streaming reader of mode switches.
pub struct ModeScan {
    state: State,
    param: u32,
    has_param: bool,
    params: Vec<u16>,
    /// The last value seen for each mode: absent until the program says.
    current: std::collections::HashMap<u16, bool>,
}

impl Default for ModeScan {
    fn default() -> Self {
        ModeScan::new()
    }
}

impl ModeScan {
    pub fn new() -> ModeScan {
        ModeScan {
            state: State::Ground,
            param: 0,
            has_param: false,
            params: Vec::new(),
            current: std::collections::HashMap::new(),
        }
    }

    /// Read `bytes`, calling `seen` for every tracked mode switch in them, and
    /// remember the result.
    pub fn feed(&mut self, bytes: &[u8], mut seen: impl FnMut(Change)) {
        for &b in bytes {
            self.state = match (self.state, b) {
                (_, 0x1b) => State::Esc,
                (State::Esc, b'[') => State::Csi,
                (State::Csi, b'?') => {
                    self.param = 0;
                    self.has_param = false;
                    self.params.clear();
                    State::Private
                }
                (State::Private, b'0'..=b'9') => {
                    self.param = (self.param * 10 + u32::from(b - b'0')).min(u32::from(u16::MAX));
                    self.has_param = true;
                    State::Private
                }
                (State::Private, b';') => {
                    self.take_param();
                    State::Private
                }
                (State::Private, b'h' | b'l') => {
                    self.take_param();
                    let on = b == b'h';
                    for i in 0..self.params.len() {
                        if let Some(mode) = canonical(self.params[i]) {
                            self.current.insert(mode, on);
                            seen(Change { mode, on });
                        }
                    }
                    State::Ground
                }
                // Anything else ends the sequence: not one this reads.
                _ => State::Ground,
            };
        }
    }

    fn take_param(&mut self) {
        if self.has_param {
            self.params.push(self.param as u16);
        }
        self.param = 0;
        self.has_param = false;
    }

    /// Whether the program has switched `mode` on (false when it never said).
    pub fn is_on(&self, mode: u16) -> bool {
        self.current.get(&mode).copied().unwrap_or(false)
    }
}

/// The tracked mode a number stands for, if any.
fn canonical(n: u16) -> Option<u16> {
    match n {
        47 | 1047 | 1049 => Some(ALT),
        n if TRACKED.contains(&n) => Some(n),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn changes(bytes: &[u8]) -> (ModeScan, Vec<Change>) {
        let mut s = ModeScan::new();
        let mut out = vec![];
        s.feed(bytes, |c| out.push(c));
        (s, out)
    }

    #[test]
    fn a_single_switch_on_and_off() {
        let (s, c) = changes(b"\x1b[?1049h\x1b[?1000h\x1b[?1000l");
        assert_eq!(
            c,
            vec![
                Change {
                    mode: ALT,
                    on: true
                },
                Change {
                    mode: 1000,
                    on: true
                },
                Change {
                    mode: 1000,
                    on: false
                },
            ]
        );
        assert!(s.is_on(ALT));
        assert!(!s.is_on(1000));
    }

    #[test]
    fn several_modes_in_one_sequence() {
        let (s, _) = changes(b"\x1b[?1000;1002;1006h");
        assert!(s.is_on(1000) && s.is_on(1002) && s.is_on(1006));
        assert!(!s.is_on(1003));
    }

    #[test]
    fn the_three_alternate_screen_modes_are_one() {
        for n in ["47", "1047", "1049"] {
            let (s, _) = changes(format!("\x1b[?{n}h").as_bytes());
            assert!(s.is_on(ALT), "{n}");
        }
        let (s, _) = changes(b"\x1b[?47h\x1b[?1049l");
        assert!(!s.is_on(ALT));
    }

    #[test]
    fn a_sequence_split_across_reads_is_read() {
        let mut s = ModeScan::new();
        let mut n = 0;
        for chunk in b"text\x1b[?10"
            .chunks(3)
            .chain(std::iter::once(&b"06h more"[..]))
        {
            s.feed(chunk, |_| n += 1);
        }
        assert_eq!(n, 1);
        assert!(s.is_on(1006));
    }

    #[test]
    fn other_sequences_and_modes_are_ignored() {
        let (s, c) = changes(b"\x1b[31m\x1b[?25l\x1b[?9999h\x1b[2004h\x1b[1;5H");
        assert!(c.is_empty());
        assert!(
            !s.is_on(2004),
            "2004 without the question mark is not a private mode"
        );
    }
}
