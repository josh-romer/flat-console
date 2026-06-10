//! Platform-neutral key representation and the user-facing keymap tables.
//!
//! Each frontend converts its native key events (crossterm / ratzilla) into
//! [`Key`]. Dispatch lives in `app.rs`; the tables here are the single source
//! the which-key popup and the help overlay render from, so documentation can
//! never drift from behavior without being visible.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Key {
    Char(char),
    Ctrl(char),
    Enter,
    Esc,
    Tab,
    BackTab,
    Backspace,
    Up,
    Down,
    Left,
    Right,
    PageUp,
    PageDown,
    Home,
    End,
}

/// Leader (`space`) bindings: key, label shown in the which-key popup.
pub const LEADER_BINDINGS: &[(char, &str)] = &[
    ('f', "fuzzy find"),
    ('i', "items view"),
    ('n', "monsters view"),
    ('m', "market view"),
    ('r', "refresh all data"),
    ('?', "help"),
    ('q', "quit"),
];

pub struct HelpSection {
    pub title: &'static str,
    pub entries: &'static [(&'static str, &'static str)],
}

pub const HELP_SECTIONS: &[HelpSection] = &[
    HelpSection {
        title: "Global",
        entries: &[
            ("1 / 2 / 3", "items / monsters / market view"),
            ("Tab / S-Tab", "next / previous view"),
            ("space", "leader key (shows hints)"),
            ("r", "refresh data for the current view"),
            ("?", "this help"),
            ("Esc", "dismiss / clear filter / go back"),
            ("q, ctrl-c", "quit"),
        ],
    },
    HelpSection {
        title: "Leader  (space + key)",
        entries: &[
            ("space f", "fuzzy find items & monsters"),
            ("space i", "items view"),
            ("space n", "monsters view"),
            ("space m", "market view"),
            ("space r", "refresh everything"),
        ],
    },
    HelpSection {
        title: "Browsers  (items / monsters)",
        entries: &[
            ("j / k", "move down / up"),
            ("h / l", "focus column left / right"),
            ("Enter, l", "open detail"),
            ("g g / G", "jump to top / bottom"),
            ("ctrl-d / ctrl-u", "half page down / up"),
            ("/", "filter the focused list"),
            ("m", "items: cycle market filter (bid / ask / either)"),
        ],
    },
    HelpSection {
        title: "Item detail",
        entries: &[
            ("[ / ]", "shorter / longer chart range"),
            ("j / k", "scroll panels"),
            ("r", "refresh this item"),
            ("Esc, h", "back"),
        ],
    },
    HelpSection {
        title: "Market dashboard",
        entries: &[
            ("j / k", "scroll the feed (G re-follows)"),
            ("p", "pause / resume polling"),
            ("+ / -", "poll faster / slower"),
            ("Enter", "open item under cursor"),
        ],
    },
    HelpSection {
        title: "Fuzzy finder",
        entries: &[
            ("type", "refine query"),
            ("ctrl-n / ctrl-p", "next / previous match"),
            ("Enter", "open selection"),
            ("ctrl-u", "clear query"),
            ("Esc", "cancel"),
        ],
    },
];
