//! Chess ▸ PGN toolbar (T5a): the vertical tool rail beside the chess board, and the keys the
//! chess panel takes for itself while its scope is on.
//!
//! **The rail** is drawn from [`RAIL`], a static list of sections with a separator between them.
//! A section holds [`Entry`]s: a [`Tool`] or a [`Group`] of tools. A tool is either a mode
//! ([`Kind::Mode`]: armed until Esc or another mode, see [`PgnTool`]) or an action
//! ([`Kind::Action`]: it acts once on the board), or a switch ([`Kind::Switch`]: Follow, on until
//! pressed again, `chess_source`). A group shows one of its members, the last
//! used, with a small triangle in its corner; a long press (at least [`LONG_PRESS`]), a right
//! click, or Enter or Down arrow while it has the keyboard focus opens the others, and Shift with
//! the group's letter switches the member shown. The rail is measured before it is drawn: the
//! entries a short window has no room for go, in order, under a ⋯ at its foot (More board tools),
//! a group's tools under its name; their keys work as before. Later steps add tools by adding
//! entries: the rail, the keys the scope takes, the key hints in the names and the move list's
//! context menu all follow from the list. The annotation tools (T6) are there too: the three glyph groups,
//! whose buttons show their glyph as text and are named for it (while a text field the palette
//! types into had the keyboard, a glyph with a sign goes there instead, as from the palette), the
//! comment editor and the glyph palette (`chess_annotate`). T15 adds the glyph brush (a mode: a click on a move in the
//! notation puts the brush's glyph on that move or takes it off, instead of going to it), moving a
//! variation up or down among the others at its fork (Alt+↑, Alt+↓) and the threat (a null move)
//! to the Structure group.
//!
//! **The key scope** (`chess_scope`, spec §4.2). While Undo goes to the game
//! ([`ChessState::in_scope`]: the keyboard focus in the chess panels, or the last click there with
//! the focus not gone elsewhere; plan A9-I18) and a rail was on screen in the last frame, the
//! chess keys of the key map (`chess_keymap`: Esc, the arrows, Home, End and every key a rail tool
//! or group has) are taken out of the frame's raw input in `raw_input_hook`, before egui (which
//! moves the focus on the arrows) and before every shortcut of the app (Delete on the page grid's
//! pages and on the selected annotation, the arrows on the page) can see them, and handed to the
//! panel through [`ToolState`]. They are left alone while a text field has the keyboard, so a
//! letter or Delete typed in a comment is the comment's; the hook runs before the frame, so that is
//! the focus as the last frame left it. They are also left alone while a popup or menu is open
//! (Esc and the arrows are its own) and under a modal dialog. Enter is taken only while nothing
//! has the keyboard focus (a focused button is pressed with it). Text made only of the characters
//! of typed glyphs (`!?=+-/~0`) is taken too, for `chess_annotate::Typed`. With the one-key
//! shortcuts off (Preferences), letters, Shift with a group's letter and the typed glyphs are left
//! alone. F6 ends the scope.

use std::time::Duration;

use egui::{Align, Event, Key, Layout, Modifiers, Rect, Sense, Stroke, UiBuilder, pos2, vec2};
use pdfcraft_engine::chess::capture::CaptureMode;
use pdfcraft_engine::chess::pdfcraft_chess::game::{Game, NodeId, NodePath, Shift, StructureError};
use pdfcraft_engine::commands::Shortcut;

use crate::chess_annotate::{self, Typed};
use crate::chess_board_ui::BoardState;
use crate::chess_history::ChessEdit;
use crate::chess_ui::ChessState;
use crate::icons;
use crate::theme::Tokens;

/// The rail's width, in points.
pub(crate) const RAIL_WIDTH: f32 = 32.0;

/// A rail button's side, in points (WCAG 2.5.8 asks for at least 24).
const BUTTON: f32 = 28.0;

/// How long a group's button is held before its other tools show, in seconds.
pub(crate) const LONG_PRESS: f64 = 0.4;

/// Most keys kept for the panel from one frame's input (a held key repeats).
const MAX_KEYS: usize = 64;

/// Most app commands queued between two frames.
const MAX_COMMANDS: usize = 8;

/// The mode the rail has armed. Navigate is the default; the capture modes are `chess_capture`'s
/// (T7a); the OCR area (T9) is a switch on their source, `chess_ocr_area`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PgnTool {
    /// A click on a move goes to it; nothing is armed.
    #[default]
    Navigate,
    /// Text selected on the page goes into the game, as the mode says.
    Capture(CaptureMode),
    /// Text selected on the page becomes the move's comment: `before` it (else after), and in
    /// place of what it says (`replace`, else added to it).
    Comment { before: bool, replace: bool },
    /// The set-up view in the board's place (T5c, `chess_study_ui::setup_in_place`).
    Setup,
    /// The glyph brush (T15): a click on a move in the notation puts glyph `code` (White's code;
    /// the side's is used) on that move, or takes it off, as one undo step, instead of going to
    /// it. A glyph chosen in a glyph group while it is armed becomes the brush's.
    GlyphBrush(u16),
}

impl PgnTool {
    /// Whether `self` and `other` are the same tool of the rail: Comment is one tool whatever its
    /// switches.
    pub fn same(self, other: PgnTool) -> bool {
        match (self, other) {
            (PgnTool::Comment { .. }, PgnTool::Comment { .. }) | (PgnTool::GlyphBrush(_), PgnTool::GlyphBrush(_)) => true,
            (a, b) => a == b,
        }
    }
}

/// The rail's state, kept in [`ChessState`].
#[derive(Default)]
pub struct ToolState {
    /// The mode armed.
    pub tool: PgnTool,
    /// The keys taken from this frame's input for the panel, in order.
    keys: Vec<(Key, Modifiers)>,
    /// A key pressed with Alt held was taken for the panel, and Alt may still be down: letting it
    /// go must not open the menu bar ([`keep_alt_from_the_menus`]).
    pub(crate) alt_taken: bool,
    /// A rail was drawn since the last frame's input was read: only then are keys taken.
    rail_shown: bool,
    /// Whether it was at this pass's raw input, for the keys an agent injected in it
    /// ([`take_injected_keys`]).
    rail_before: bool,
    /// The member each group shows (the last used), by group id.
    shown: Vec<(&'static str, usize)>,
    /// The group button held long enough to open its tools: its click when let go is not an action.
    long_press: Option<egui::Id>,
    /// The popup was opened from the keyboard: its first tool takes the focus.
    focus_popup: bool,
    /// The app commands rail tools asked for ([`Kind::Command`]), in order, until the app runs them.
    commands: Vec<&'static str>,
    /// Glyph signs typed (T6).
    typed: Typed,
    /// The glyph last chosen in a glyph group (White's code; 0: none yet), which the glyph brush
    /// takes when it is armed (T15).
    last_glyph: u16,
    /// The glyph palette's window is open (U1): for the session, whatever game is shown.
    pub(crate) palette_open: bool,
    /// The window and pass the palette was last drawn in: once a pass.
    pub(crate) palette_drawn: Option<(egui::ViewportId, u64)>,
    /// Where the palette first opens: beside the rail's button, as last drawn.
    palette_anchor: Option<egui::Pos2>,
    /// Moves that left the game, told with Undo (plan A8 §7, V2a).
    pub deleted: crate::chess_deleted::DeleteWatch,
}

impl ToolState {
    /// The app commands the rail asked for since the last call, in order.
    pub(crate) fn take_commands(&mut self) -> Vec<&'static str> {
        std::mem::take(&mut self.commands)
    }

    /// The member group `id` shows.
    fn shown(&self, id: &str) -> usize {
        self.shown.iter().find(|(g, _)| *g == id).map_or(0, |(_, i)| *i)
    }

    /// The glyph the brush takes when it is armed: the one last chosen in a glyph group, `!` until
    /// one is.
    fn brush_glyph(&self) -> u16 {
        if self.last_glyph == 0 { 1 } else { self.last_glyph }
    }

    /// The brush's glyph while the glyph brush is armed (White's code).
    pub(crate) fn brush(&self) -> Option<u16> {
        match self.tool {
            PgnTool::GlyphBrush(code) => Some(code),
            _ => None,
        }
    }

    fn show(&mut self, id: &'static str, member: usize) {
        match self.shown.iter_mut().find(|(g, _)| *g == id) {
            Some(slot) => slot.1 = member,
            None => self.shown.push((id, member)),
        }
    }
}

/// A key of the chess keymap: the key and the modifiers it is pressed with. `command` is Ctrl on
/// Windows and Linux and ⌘ on macOS (where Ctrl with the arrows belongs to the system).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ChessKey {
    key: Key,
    command: bool,
    shift: bool,
    /// Alt (⌥ on macOS), alone (T15: Alt+↑ and Alt+↓ move a variation).
    alt: bool,
}

impl ChessKey {
    pub(crate) const fn plain(key: Key) -> ChessKey {
        ChessKey { key, command: false, shift: false, alt: false }
    }

    pub(crate) const fn shift(key: Key) -> ChessKey {
        ChessKey { key, command: false, shift: true, alt: false }
    }

    pub(crate) const fn command(key: Key) -> ChessKey {
        ChessKey { key, command: true, shift: false, alt: false }
    }

    pub(crate) const fn command_shift(key: Key) -> ChessKey {
        ChessKey { key, command: true, shift: true, alt: false }
    }

    pub(crate) const fn alt(key: Key) -> ChessKey {
        ChessKey { key, command: false, shift: false, alt: true }
    }

    /// Alt and Shift with `key` (plan A9-N7b: the analysis board's questions).
    pub(crate) const fn alt_shift(key: Key) -> ChessKey {
        ChessKey { key, command: false, shift: true, alt: true }
    }

    /// Whether `key` pressed with `m` is this key: the same modifiers.
    pub(crate) fn matches(self, key: Key, m: Modifiers) -> bool {
        key == self.key && m.command == self.command && m.shift == self.shift && m.alt == self.alt && (self.command || !(m.ctrl || m.mac_cmd))
    }

    /// Whether this is a one-key shortcut (WCAG 2.1.4): a letter or a digit, alone or with Shift,
    /// that is, one character typed.
    pub(crate) fn is_character(self) -> bool {
        !self.command && !self.alt && character_key(self.key)
    }

    /// How the key is written on this platform ("Ctrl+Shift+↑", "⇧⌘↑").
    pub(crate) fn label(self, ctx: &egui::Context) -> String {
        let key = match self.key {
            Key::Escape => "Esc",
            Key::Delete => "Delete",
            Key::Backspace => "Backspace",
            Key::ArrowUp => "↑",
            Key::ArrowDown => "↓",
            Key::ArrowLeft => "←",
            Key::ArrowRight => "→",
            other => other.name(),
        };
        let label = crate::commands::shortcut_label(ctx, Shortcut { command: self.command, shift: self.shift, mac_ctrl: false, alt: false, key });
        match (self.alt, crate::commands::mac_shortcuts(ctx)) {
            (false, _) => label,
            (true, true) => format!("⌥{label}"),
            (true, false) => format!("{}+{label}", crate::i18n::key_name("Alt")),
        }
    }
}

/// What a tool acts on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Target {
    /// The move shown: a tool that acts on a variation picks the nearest it can act on.
    Current,
    /// The move a context menu was opened on.
    Move(NodeId),
    /// This variation's first move (its head), chosen in a group's list.
    Head(NodeId),
}

/// An action: what it does to the board.
pub(crate) type Run = fn(&mut BoardState, Target);

/// What a tool would act on for a move of a game (a context menu), or why it can't.
pub(crate) type OnMove = fn(&Game, NodeId) -> Result<Target, String>;

/// What a tool is.
#[derive(Clone, Copy)]
pub(crate) enum Kind {
    /// Armed until Esc or another mode.
    Mode(PgnTool),
    /// Acts once.
    Action(Run),
    /// Runs a registered command of the app (it acts beyond the board): queued for the app,
    /// which runs it at the start of the next frame (`chess_window::frame`).
    Command(&'static str),
    /// Puts glyph `code` (White's code) on the move shown, or takes it off.
    Glyph(u16),
    /// Switches something of the chess panels on or off (Follow, `chess_source`).
    Switch(fn(&mut ChessState)),
    /// Undo (`true`) or Redo in the chess scope: the game shown's last change or the list of
    /// games' last delete or move, whichever is the newer (`ChessState::history_step`).
    History(bool),
}

/// A tool of the rail.
pub(crate) struct Tool {
    /// Stable id (groups remember their member by index; this names the tool in tests and logs).
    pub id: &'static str,
    /// Its Lucide icon (`icon_data.rs`).
    pub icon: &'static str,
    /// Its name in the current language (Undo's names the step it would undo).
    pub label: fn(&BoardState) -> String,
    /// The keys the scope takes for it; the first is shown in its name.
    pub keys: &'static [ChessKey],
    /// The registered command that runs it (Ctrl+K, automation): a `chess.*` command runs the
    /// tool through [`run_command`], and the palette shows the tool's key for it. A tool without
    /// keys of its own is run by the app's own key for its command (Undo and Redo follow the scope
    /// themselves, D12), and its name shows that command's shortcut.
    pub command: Option<&'static str>,
    pub kind: Kind,
    /// Whether it can act now.
    pub enabled: fn(&BoardState) -> bool,
    /// Whether it is on the rail at all here (its own window: not where windows are drawn
    /// inside the main one).
    pub visible: fn(&egui::Context) -> bool,
    /// The variations it can act on from a move (the move shown, or a context menu's), nearest
    /// first: a group and a move's menu list them when there are several to choose from.
    pub heads: Option<fn(&Game, NodeId) -> Vec<NodeId>>,
    /// In a move's context menu: what it would act on for that move, or why it can't.
    pub on_move: Option<OnMove>,
    /// Whether it shows as on: a panel it opened is open, a switch is on (modes are on while
    /// armed, glyphs while the move shown has them).
    pub on: Option<fn(&ChessState) -> bool>,
}

/// Tools that share one place on the rail.
pub(crate) struct Group {
    pub id: &'static str,
    pub label: fn() -> &'static str,
    /// Shift with this letter switches the member shown.
    pub letter: Option<Key>,
    pub members: &'static [Tool],
}

pub(crate) enum Entry {
    Tool(Tool),
    Group(Group),
}

/// The rail, top to bottom: sections, with a separator between them.
pub(crate) static RAIL: &[&[Entry]] = &[
    &[Entry::Tool(NAVIGATE), Entry::Tool(SETUP)],
    &[Entry::Group(STRUCTURE)],
    &[Entry::Group(crate::chess_capture::CAPTURE), Entry::Tool(crate::chess_capture::COMMENT), Entry::Tool(crate::chess_ocr_area::OCR_AREA)],
    &[
        Entry::Group(MOVE_GLYPHS),
        Entry::Group(EVALUATION_GLYPHS),
        Entry::Group(OTHER_GLYPHS),
        Entry::Tool(BRUSH),
        Entry::Tool(COMMENT),
        Entry::Tool(PALETTE),
    ],
    &[Entry::Tool(crate::chess_source::FOLLOW), Entry::Tool(crate::chess_source::SHOW)],
    &[Entry::Tool(UNDO), Entry::Tool(REDO)],
    &[Entry::Tool(WINDOW)],
];

const ESC: ChessKey = ChessKey::plain(Key::Escape);

fn has_moves(board: &BoardState) -> bool {
    !board.is_illegal() && !board.game().is_empty()
}

const NAVIGATE: Tool = Tool {
    id: "navigate",
    icon: "mouse-pointer-2",
    label: |_| tl!("Navigate").to_owned(),
    keys: &[ESC],
    command: Some("chess.tool.navigate"),
    kind: Kind::Mode(PgnTool::Navigate),
    enabled: |_| true,
    heads: None,
    visible: |_| true,
    on_move: None,
    on: None,
};

/// Set up a position (T5c): a mode, so Esc or another mode leaves it, as Done and Cancel do.
const SETUP: Tool = Tool {
    id: "setup",
    icon: "layout-grid",
    label: |_| tl!("Set up a position").to_owned(),
    keys: &[],
    command: Some("chess.tool.setup"),
    kind: Kind::Mode(PgnTool::Setup),
    enabled: |_| true,
    heads: None,
    visible: |_| true,
    on_move: None,
    on: None,
};

const STRUCTURE: Group = Group {
    id: "structure",
    label: || tl!("Structure"),
    letter: Some(Key::S),
    members: &[
        Tool {
            id: "promote-one",
            icon: "chevron-up",
            label: |_| tl!("Promote one level").to_owned(),
            keys: &[ChessKey::command(Key::ArrowUp)],
            command: Some("chess.variation.promote_one"),
            kind: Kind::Action(|b, t| structure(b, Op::PromoteOne, t)),
            enabled: has_moves,
            heads: Some(|g, from| Op::PromoteOne.heads(g, from)),
            visible: |_| true,
            on_move: Some(|g, n| Op::PromoteOne.check(g, n)),
            on: None,
        },
        Tool {
            id: "make-main",
            icon: "badge-check",
            label: |_| tl!("Make this the main line").to_owned(),
            keys: &[ChessKey::command_shift(Key::ArrowUp)],
            command: Some("chess.variation.make_main"),
            kind: Kind::Action(|b, t| structure(b, Op::MakeMain, t)),
            enabled: has_moves,
            heads: None,
            visible: |_| true,
            on_move: Some(|g, n| Op::MakeMain.check(g, n)),
            on: None,
        },
        Tool {
            id: "demote",
            icon: "chevron-down",
            label: |_| tl!("Demote").to_owned(),
            keys: &[ChessKey::command(Key::ArrowDown)],
            command: Some("chess.variation.demote"),
            kind: Kind::Action(|b, t| structure(b, Op::Demote, t)),
            enabled: has_moves,
            heads: Some(|g, from| Op::Demote.heads(g, from)),
            visible: |_| true,
            on_move: Some(|g, n| Op::Demote.check(g, n)),
            on: None,
        },
        Tool {
            id: "delete-variation",
            icon: "trash-2",
            label: |_| tl!("Delete variation").to_owned(),
            // Not Backspace, which steps back (A8-W2: pressed to go back, it deleted the line).
            keys: &[ChessKey::plain(Key::Delete)],
            command: Some("chess.variation.delete"),
            kind: Kind::Action(|b, t| structure(b, Op::DeleteVariation, t)),
            enabled: has_moves,
            heads: Some(|g, from| Op::DeleteVariation.heads(g, from)),
            visible: |_| true,
            on_move: Some(|g, n| Op::DeleteVariation.check(g, n)),
            on: None,
        },
        Tool {
            id: "variation-up",
            icon: "arrow-up-down",
            label: |_| tl!("Move variation up").to_owned(),
            keys: &[ChessKey::alt(Key::ArrowUp)],
            command: Some("chess.variation.up"),
            kind: Kind::Action(|b, t| structure(b, Op::MoveUp, t)),
            enabled: has_moves,
            heads: Some(|g, from| Op::MoveUp.heads(g, from)),
            visible: |_| true,
            on_move: Some(|g, n| Op::MoveUp.check(g, n)),
            on: None,
        },
        Tool {
            id: "variation-down",
            icon: "arrow-up-down",
            label: |_| tl!("Move variation down").to_owned(),
            keys: &[ChessKey::alt(Key::ArrowDown)],
            command: Some("chess.variation.down"),
            kind: Kind::Action(|b, t| structure(b, Op::MoveDown, t)),
            enabled: has_moves,
            heads: Some(|g, from| Op::MoveDown.heads(g, from)),
            visible: |_| true,
            on_move: Some(|g, n| Op::MoveDown.check(g, n)),
            on: None,
        },
        Tool {
            id: "cut-after",
            icon: "scissors",
            label: |_| tl!("Cut after this move").to_owned(),
            keys: &[ChessKey::shift(Key::Delete)],
            command: Some("chess.moves.cut"),
            kind: Kind::Action(|b, t| structure(b, Op::CutAfter, t)),
            enabled: has_moves,
            heads: None,
            visible: |_| true,
            on_move: Some(|g, n| Op::CutAfter.check(g, n)),
            on: None,
        },
        // A threat (T15): the side to move passes, and what the other side would play is shown
        // after the null move, as books do (`12... --`).
        Tool {
            id: "threat",
            icon: "triangle-alert",
            label: |_| tl!("Threat (null move)").to_owned(),
            keys: &[],
            command: Some("chess.moves.null"),
            kind: Kind::Action(|b, t| structure(b, Op::Threat, t)),
            enabled: |b| !b.is_illegal(),
            heads: None,
            visible: |_| true,
            on_move: Some(|g, n| Op::Threat.check(g, n)),
            on: None,
        },
    ],
};

/// A glyph's tool: named and shown by its glyph (`chess_annotate`), off without a move shown.
const fn glyph(id: &'static str, code: u16, command: Option<&'static str>) -> Tool {
    Tool {
        id,
        icon: "",
        label: |_| String::new(),
        keys: &[],
        command,
        kind: Kind::Glyph(code),
        enabled: chess_annotate::has_move,
        visible: |_| true,
        heads: None,
        on_move: None,
        on: None,
    }
}

/// The glyph groups (spec §4.2, §4.4), in `chess_annotate`'s order. The six move-quality glyphs
/// are registered commands too.
const MOVE_GLYPHS: Group = Group {
    id: "glyphs-move",
    label: || tl!("Move glyphs"),
    letter: None,
    members: &[
        glyph("nag-1", 1, Some("chess.nag.1")),
        glyph("nag-2", 2, Some("chess.nag.2")),
        glyph("nag-3", 3, Some("chess.nag.3")),
        glyph("nag-4", 4, Some("chess.nag.4")),
        glyph("nag-5", 5, Some("chess.nag.5")),
        glyph("nag-6", 6, Some("chess.nag.6")),
        glyph("nag-7", 7, None),
        glyph("nag-146", 146, None),
    ],
};

const EVALUATION_GLYPHS: Group = Group {
    id: "glyphs-evaluation",
    label: || tl!("Evaluation glyphs"),
    letter: None,
    members: &[
        glyph("nag-10", 10, None),
        glyph("nag-13", 13, None),
        glyph("nag-14", 14, None),
        glyph("nag-15", 15, None),
        glyph("nag-16", 16, None),
        glyph("nag-17", 17, None),
        glyph("nag-18", 18, None),
        glyph("nag-19", 19, None),
        glyph("nag-44", 44, None),
    ],
};

const OTHER_GLYPHS: Group = Group {
    id: "glyphs-other",
    label: || tl!("Other glyphs"),
    letter: None,
    members: &[
        glyph("nag-32", 32, None),
        glyph("nag-36", 36, None),
        glyph("nag-40", 40, None),
        glyph("nag-132", 132, None),
        glyph("nag-140", 140, None),
        glyph("nag-141", 141, None),
        glyph("nag-22", 22, None),
        glyph("nag-138", 138, None),
        glyph("nag-142", 142, None),
        glyph("nag-143", 143, None),
        glyph("nag-145", 145, None),
    ],
};

/// The glyph brush (T15): a mode, armed with the glyph last chosen in a glyph group (`!` until
/// one is); while it is armed, a glyph chosen in a group becomes the brush's.
const BRUSH: Tool = Tool {
    id: "glyph-brush",
    icon: "brush",
    label: |_| tl!("Glyph brush").to_owned(),
    keys: &[ChessKey::plain(Key::B)],
    command: Some("chess.tool.glyph_brush"),
    kind: Kind::Mode(PgnTool::GlyphBrush(0)),
    enabled: has_moves,
    visible: |_| true,
    heads: None,
    on_move: None,
    on: None,
};

const COMMENT: Tool = Tool {
    id: "comment",
    icon: "message-square-quote",
    label: |_| tl_ctx!("the move's comment", "Move comment").to_owned(),
    keys: &[ChessKey::plain(Key::Enter)],
    command: Some("chess.comment.edit"),
    kind: Kind::Action(|b, _| b.toggle_comment_editor()),
    enabled: |b| !b.is_illegal(),
    visible: |_| true,
    heads: None,
    on_move: None,
    on: Some(|c| c.board().comment_open),
};

const PALETTE: Tool = Tool {
    id: "palette",
    icon: "type",
    label: |_| tl!("Glyph palette").to_owned(),
    keys: &[ChessKey::plain(Key::G)],
    command: Some("chess.palette.toggle"),
    kind: Kind::Switch(|c| c.tools.palette_open = !c.tools.palette_open),
    enabled: |_| true,
    visible: |_| true,
    heads: None,
    on_move: None,
    on: Some(|c| c.tools.palette_open),
};

const UNDO: Tool = Tool {
    id: "undo",
    icon: "undo-2",
    label: |b| b.command_text(true).unwrap_or_else(|| tl!("Undo").to_owned()),
    keys: &[],
    command: Some("edit.undo"),
    kind: Kind::History(true),
    enabled: |b| b.history.undo_edit().is_some(),
    heads: None,
    visible: |_| true,
    on_move: None,
    on: None,
};

const REDO: Tool = Tool {
    id: "redo",
    icon: "redo-2",
    label: |b| b.command_text(false).unwrap_or_else(|| tl!("Redo").to_owned()),
    keys: &[],
    command: Some("edit.redo"),
    kind: Kind::History(false),
    enabled: |b| b.history.redo_edit().is_some(),
    heads: None,
    visible: |_| true,
    on_move: None,
    on: None,
};

/// The board and the chess panel's Diagrams and Text tabs in their own window, or back (T13a,
/// T13b): only where separate windows can be opened (not on the web, nor in tests, where windows
/// are drawn inside the main one).
const WINDOW: Tool = Tool {
    id: "window",
    icon: "app-window",
    label: |_| tl!("Chess in its own window").to_owned(),
    keys: &[],
    command: Some("chess.window.detach"),
    kind: Kind::Command("chess.window.detach"),
    enabled: |_| true,
    visible: |ctx| !ctx.embed_viewports(),
    heads: None,
    on_move: None,
    on: None,
};

/// Moving about the game, and Esc: the keys the panel takes besides the tools'.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Nav {
    Escape,
    Back,
    Forward,
    /// The variation before the move shown, at its fork.
    Up,
    /// The variation after it.
    Down,
    Start,
    End,
    /// The end of the main line, from anywhere (plan A8 V3).
    MainEnd,
    /// The first move of the previous or the next variation in reading order (plan HC11).
    PreviousVariation,
    NextVariation,
}

impl Nav {
    /// What the key does, in the current language (the sheet of the chess keys, plan A9-I16).
    fn name(self) -> String {
        match self {
            Nav::Escape => (NAVIGATE.label)(&BoardState::default()),
            Nav::Back => tl!("Move back").to_owned(),
            Nav::Forward => tl!("Move forward").to_owned(),
            Nav::Up => tl!("The variation above").to_owned(),
            Nav::Down => tl!("The variation below").to_owned(),
            Nav::Start => tl!("Start of the game").to_owned(),
            Nav::End => tl!("End of the line").to_owned(),
            Nav::MainEnd => tl!("End of the main line").to_owned(),
            Nav::PreviousVariation => tl!("Previous variation").to_owned(),
            Nav::NextVariation => tl!("Next variation").to_owned(),
        }
    }

    /// What the key does, as the key map names it (`chess_keymap`): Esc is the Navigate tool's.
    pub(crate) fn action(self) -> &'static str {
        match self {
            Nav::Escape => NAVIGATE.id,
            Nav::Back => "back",
            Nav::Forward => "forward",
            Nav::Up => "variation-up",
            Nav::Down => "variation-down",
            Nav::Start => "start",
            Nav::End => "end",
            Nav::MainEnd => "main-line-end",
            Nav::PreviousVariation => "previous",
            Nav::NextVariation => "next",
        }
    }
}

pub(crate) const NAV_KEYS: [(ChessKey, Nav); 11] = [
    (ESC, Nav::Escape),
    (ChessKey::plain(Key::ArrowLeft), Nav::Back),
    // Backspace goes back a move, as it goes back in a browser; it deletes nothing.
    (ChessKey::plain(Key::Backspace), Nav::Back),
    (ChessKey::plain(Key::ArrowRight), Nav::Forward),
    (ChessKey::plain(Key::ArrowUp), Nav::Up),
    (ChessKey::plain(Key::ArrowDown), Nav::Down),
    (ChessKey::plain(Key::Home), Nav::Start),
    (ChessKey::plain(Key::End), Nav::End),
    (ChessKey::shift(Key::End), Nav::MainEnd),
    (ChessKey::plain(Key::PageUp), Nav::PreviousVariation),
    (ChessKey::plain(Key::PageDown), Nav::NextVariation),
];

/// Every tool of the rail, groups' members included.
pub(crate) fn tools() -> impl Iterator<Item = &'static Tool> {
    RAIL.iter().flat_map(|section| section.iter()).flat_map(|entry| match entry {
        Entry::Tool(tool) => std::slice::from_ref(tool).iter(),
        Entry::Group(group) => group.members.iter(),
    })
}

pub(crate) fn groups() -> impl Iterator<Item = &'static Group> {
    RAIL.iter().flat_map(|section| section.iter()).filter_map(|entry| match entry {
        Entry::Group(group) => Some(group),
        Entry::Tool(_) => None,
    })
}

/// Whether `key` types one character (a letter or a digit), as a one-key shortcut is.
pub(crate) fn character_key(key: Key) -> bool {
    let mut chars = key.name().chars();
    chars.next().is_some_and(|c| c.is_ascii_alphanumeric()) && chars.next().is_none()
}

/// Whether the scope takes `key` pressed with `m`: a key of the scope in the chess key map
/// (`chess_keymap`), the one-key shortcuts only while they are on (`one_key`).
pub(crate) fn scope_key(key: Key, m: Modifiers, one_key: bool) -> bool {
    crate::chess_keymap::scope_keys().any(|k| k.matches(key, m) && (one_key || !k.is_character()))
}

/// The key scope (§4.2), called from `raw_input_hook` before egui reads the frame's input: take
/// the chess keys out of `raw` for the panel when the scope is on ([`ChessState::in_scope`]: the
/// keyboard focus on a chess board's surface, or the last click there and the focus not gone
/// elsewhere since; plan A9-I18). Nothing is taken when `blocked` (a modal dialog or the command
/// palette is open), while a text field has the keyboard (as the last frame left it), while a
/// popup or menu is open, or when no rail was drawn since the last call. Only presses are taken:
/// a release that egui sees without its press is harmless, while a press seen without its release
/// would leave the key held down. A `Paste` is taken for a capture (`chess_capture`) whenever the
/// scope is on, rail or not. F6 leaves the chess surface the keyboard is in ([`take_f6`]).
pub(crate) fn take_scope_keys(chess: &mut ChessState, ctx: &egui::Context, raw: &mut egui::RawInput, blocked: bool) {
    chess.tools.keys.clear();
    chess.games.drop_list_keys();
    let shown = std::mem::take(&mut chess.tools.rail_shown);
    chess.tools.rail_before = shown;
    chess.diagram_keys.tab_before = chess.diagram_keys.tab.take();
    // No panel since the last frame: nothing will take a request for the Move field (plan A9-N7a2).
    if !shown {
        chess.move_field.focus = false;
    }
    take_shown_keys(chess, ctx, raw, blocked, shown);
}

/// The chess keys among the input the control channel injected for this pass, which joins it after
/// [`take_scope_keys`] ran: an injected key reaches the chess keyboard as a pressed one does (plan
/// A9-Q5, finding A6-19).
pub(crate) fn take_injected_keys(chess: &mut ChessState, ctx: &egui::Context, blocked: bool) {
    let mut events = ctx.input_mut(|i| std::mem::take(&mut i.events));
    // The runtime has taken the arrows, Home, End, Page Up and Page Down off the pass for whoever has
    // the keyboard: they are offered first here, and it keeps those the chess does not take.
    let arrow = |e: &Event| matches!(e, Event::Key { key, pressed: true, .. } if window_move(*key).is_some());
    let routed: Vec<Event> =
        craft::ui::runtime::keys::pass_events(ctx).into_iter().map(|(_, e)| e).filter(|e| arrow(e) && !events.contains(e)).collect();
    events.extend(routed.iter().cloned());
    let mut raw = egui::RawInput { events, ..Default::default() };
    let shown = chess.tools.rail_before;
    take_shown_keys(chess, ctx, &mut raw, blocked, shown);
    for event in routed {
        if let Some(at) = raw.events.iter().position(|e| *e == event) {
            raw.events.remove(at);
        } else if let Event::Key { key, .. } = event
            && let Some(step) = window_move(key)
        {
            // Taken: the page must not move too.
            craft::ui::runtime::keys::with_window_intents(ctx, false, |window| window.take_move_where(|m, _| m == step).is_some());
        }
    }
    ctx.input_mut(|i| i.events = raw.events);
}

/// How many of `events` are keys pressed with Alt held.
pub(crate) fn alt_presses(events: &[Event]) -> usize {
    events.iter().filter(|e| matches!(e, Event::Key { pressed: true, modifiers, .. } if modifiers.alt)).count()
}

/// The runtime never saw the key the chess took with Alt held (Alt+↑ moves a variation), so it
/// would read the Alt let go afterwards as Alt on its own, which puts the keyboard on the menu
/// bar: that Alt is claimed here, while it is down.
pub(crate) fn keep_alt_from_the_menus(chess: &mut ChessState, ctx: &egui::Context) {
    if !chess.tools.alt_taken {
        return;
    }
    craft::ui::runtime::keys::claim_alt_tap(ctx, egui::Id::unique("pdfcraft-chess-alt"));
    chess.tools.alt_taken = ctx.input(|i| i.modifiers.alt);
}

/// The move the framework's runtime makes of `key`, if it takes it off the pass.
fn window_move(key: Key) -> Option<craft::behavior::NavMove> {
    use craft::behavior::NavMove;
    Some(match key {
        Key::ArrowUp => NavMove::Up,
        Key::ArrowDown => NavMove::Down,
        Key::ArrowLeft => NavMove::Back,
        Key::ArrowRight => NavMove::Forward,
        Key::Home => NavMove::Start,
        Key::End => NavMove::End,
        Key::PageUp => NavMove::PageUp,
        Key::PageDown => NavMove::PageDown,
        _ => return None,
    })
}

/// [`take_scope_keys`]'s keys, with the rail on screen in the last frame or not (`shown`).
fn take_shown_keys(chess: &mut ChessState, ctx: &egui::Context, raw: &mut egui::RawInput, blocked: bool, shown: bool) {
    // Enter applies a capture waiting for the user, before anything else can use it (T7b).
    crate::chess_capture::take_enter(chess, &mut raw.events, blocked || ctx.text_edit_focused());
    let free = !blocked && !ctx.text_edit_focused() && !egui::Popup::is_any_open(ctx);
    crate::chess_capture::take_escape(chess, &mut raw.events, !free || ctx.input(|i| i.pointer.any_down()));
    // The position a move with the keyboard shows closes before the rail's own Esc (WCAG 1.4.13).
    if free {
        crate::chess_board_ui::take_preview_escape(ctx, &mut raw.events);
        take_f6(chess, ctx, &mut raw.events);
    }
    // The diagram editor's board and the Diagram tab, while they have the keyboard (plan A8, P3c).
    crate::chess_diagram_keys::take_keys(chess, ctx, &mut raw.events, free);
    // A focused row of the Diagrams list: ↑ ↓ Home End go to another diagram (plan A8, P2a1).
    if let Some(id) = chess.shown {
        crate::chess_list::take_keys(&mut chess.doc_mut(id).list, ctx, &mut raw.events, free);
    }
    // A focused row of the Board tab's In the book list: ↑ ↓ Home End go to another row, not
    // through the game (plan A9-N3b).
    crate::chess_in_book::take_keys(&mut chess.in_book, ctx, &mut raw.events, free);
    // A focused row of the Library's results (plan A9-N15c), in its dialog: the same keys.
    #[cfg(not(target_arch = "wasm32"))]
    crate::chess_library::take_keys(&mut chess.library, ctx, &mut raw.events);
    // The analysis board with the keyboard: the arrows walk its squares, Enter and Space play
    // (plan A9-N7b).
    crate::chess_board_ui::take_grid_keys(chess.games.board_mut(), ctx, &mut raw.events, free);
    // A focused row of the games list (T14) has its own keys, scope or not: its Delete deletes
    // no variation (nor a page or an annotation).
    if free && chess.games.list_has_focus(ctx) {
        chess.games.take_list_keys(&mut raw.events);
        if chess.in_scope() {
            crate::chess_capture::take_paste(chess, &mut raw.events);
        }
        return;
    }
    if !free || !chess.in_scope() {
        return;
    }
    // A paste goes to the game whether or not the rail is on screen (T7a).
    crate::chess_capture::take_paste(chess, &mut raw.events);
    if !shown {
        return;
    }
    // A focused button is pressed with Enter: Enter is the panel's only while nothing has focus.
    let focused = ctx.memory(|m| m.focused().is_some());
    let one_key = !chess.one_key_off;
    take_rail_keys(&mut chess.tools, &mut raw.events, focused, one_key);
}

/// F6 leaves the chess surface the keyboard is in (plan A9-I18; WCAG 2.1.2): with the chess
/// scope on, or the keyboard in the Diagram tab, the widget with the focus lets it go and the
/// scope ends, so the arrows are the page's again. Taken only then; otherwise F6 is left alone.
fn take_f6(chess: &mut ChessState, ctx: &egui::Context, events: &mut Vec<Event>) {
    let f6 = |event: &Event| matches!(event, Event::Key { key: Key::F6, pressed: true, modifiers, .. } if modifiers.is_none());
    if !events.iter().any(f6) {
        return;
    }
    // Under 1,000 pt (plan A9-I0a): F6 switches the page and the Chess column in its place, and
    // takes the keyboard there.
    if chess.budget.alternating {
        events.retain(|event| !f6(event));
        let page = !chess.budget.show_page;
        chess.budget.show_page = page;
        chess.budget.focus_to = (!page).then_some(crate::chess_budget::FocusTo::Column);
        ctx.memory_mut(|m| {
            if let Some(id) = m.focused() {
                m.surrender_focus(id);
            }
        });
        chess.diagram_keys.focus_in_tab = false;
        if page {
            chess.leave_for_document();
        }
        return;
    }
    if !(chess.in_scope() || chess.diagram_keys.focus_in_tab) {
        return;
    }
    events.retain(|event| !f6(event));
    ctx.memory_mut(|m| {
        if let Some(id) = m.focused() {
            m.surrender_focus(id);
        }
    });
    chess.diagram_keys.focus_in_tab = false;
    chess.leave_for_document();
}

/// Take the rail's keys (the scope's keys of the key map, Enter only while nothing has the focus,
/// the one-key shortcuts only while they are on) and the typed signs out of `events`, for the
/// rail drawn this frame.
fn take_rail_keys(tools: &mut ToolState, events: &mut Vec<Event>, focused: bool, one_key: bool) {
    // A rank's digit asked with Alt+Shift is taken by where it is (plan A9-N7b).
    let key_of = |key: &Key, physical: &Option<Key>, m: &Modifiers| crate::chess_keymap::question_key(*key, *physical, *m);
    events.retain(|event| match event {
        Event::Key { key, physical_key, pressed: true, modifiers, .. }
            if scope_key(key_of(key, physical_key, modifiers), *modifiers, one_key) && !(*key == Key::Enter && focused) =>
        {
            if tools.keys.len() < MAX_KEYS {
                tools.keys.push((key_of(key, physical_key, modifiers), *modifiers));
            }
            false
        }
        Event::Text(text) if one_key && chess_annotate::is_glyph_text(text) => {
            text.chars().for_each(|c| tools.typed.take(c));
            false
        }
        _ => true,
    });
}

/// The main window's key scope, set aside while the chess board's own window draws its rail.
pub(crate) struct MainScope {
    rail_shown: bool,
    keys: Vec<(Key, Modifiers)>,
}

/// The chess board's own window (T13a), at the start of its pass: its keys are its own (its
/// input never reaches `raw_input_hook`, which is the main window's), so the chess keys are
/// taken from it for its rail, unless a text field has the keyboard or a popup is open. The main
/// window's scope is set aside, and put back by [`end_window_keys`]: a rail drawn in the window
/// takes no keys from the main one.
pub(crate) fn take_window_keys(chess: &mut ChessState, ctx: &egui::Context) -> MainScope {
    let main = MainScope { rail_shown: chess.tools.rail_shown, keys: std::mem::take(&mut chess.tools.keys) };
    if !ctx.text_edit_focused() && !egui::Popup::is_any_open(ctx) {
        // A focused row of the window's games list has its own keys (T14), as in the main window.
        let listed = chess.games.list_has_focus(ctx);
        // A paste in the chess window goes to the game (T7a), and Enter applies a capture
        // waiting for the user before the window's rail can use it (T7b).
        ctx.input_mut(|i| {
            crate::chess_capture::take_enter(chess, &mut i.events, false);
            crate::chess_capture::take_paste(chess, &mut i.events);
            if listed {
                chess.games.take_list_keys(&mut i.events);
            }
        });
        if listed {
            return main;
        }
        // As in the main window's scope: Enter only while nothing has focus, typed glyphs, and
        // the one-key shortcuts only while they are on.
        let focused = ctx.memory(|m| m.focused().is_some());
        let one_key = !chess.one_key_off;
        ctx.input_mut(|i| take_rail_keys(&mut chess.tools, &mut i.events, focused, one_key));
    }
    main
}

/// The end of the chess window's pass: the main window's key scope as it was.
pub(crate) fn end_window_keys(chess: &mut ChessState, main: MainScope) {
    chess.tools.rail_shown = main.rail_shown;
    chess.tools.keys = main.keys;
}

/// A tool's label in the current language: a glyph's is the glyph's name.
fn label(tool: &Tool, board: &BoardState) -> String {
    match tool.kind {
        Kind::Glyph(code) => chess_annotate::nag_name(code).unwrap_or_default().to_owned(),
        _ => (tool.label)(board),
    }
}

/// A tool's label where the whole chess state is known: Undo's and Redo's name the step they
/// would take, of the game or of its list.
fn tool_label(tool: &Tool, chess: &ChessState) -> String {
    match tool.kind {
        Kind::History(undo) => chess.games.step_text(undo).unwrap_or_else(|| if undo { tl!("Undo") } else { tl!("Redo") }.to_owned()),
        _ => label(tool, chess.board()),
    }
}

/// What the chess scope's key named `action` in the key map does, in the current language (the
/// sheet of the chess keys, plan A9-I16): a rail tool's name, a group's "next of", a move about
/// the game, F6 and F1; `None` for an action the map does not have.
pub(crate) fn action_name(action: &str, chess: &ChessState) -> Option<String> {
    if let Some(tool) = tools().find(|t| t.id == action) {
        return Some(tool_label(tool, chess));
    }
    if let Some(group) = groups().find(|g| g.id == action) {
        return Some(crate::i18n::fmt(tl!("Next tool of {group}"), &[("group", (group.label)())]));
    }
    if let Some((_, nav)) = NAV_KEYS.iter().find(|(_, nav)| nav.action() == action) {
        return Some(nav.name());
    }
    match action {
        "leave" => Some(tl!("Leave the chess panel").to_owned()),
        "shortcuts" => Some(tl!("Chess shortcuts").to_owned()),
        "move-field" => Some(tl!("Type a move").to_owned()),
        "say-pieces" => Some(tl!("Say the pieces").to_owned()),
        "say-rank" => Some(tl!("Say a rank's pieces").to_owned()),
        "say-file" => Some(tl!("Say a file's pieces").to_owned()),
        _ => None,
    }
}

/// Whether a tool can act now: Undo and Redo when the game or its list has a step to take.
fn can_act(tool: &Tool, chess: &ChessState) -> bool {
    match tool.kind {
        Kind::History(undo) => chess.games.can_step(undo),
        // While a text field had the keyboard, a glyph with a sign types it there, move or not.
        Kind::Glyph(code) => (tool.enabled)(chess.board()) || chess_annotate::glyph_typed(chess.board(), code).is_some(),
        _ => (tool.enabled)(chess.board()),
    }
}

/// Whether a tool shows as on: the mode armed, a glyph the move shown has, a panel it opened, a
/// switch on.
fn is_on(tool: &Tool, chess: &ChessState) -> bool {
    match tool.kind {
        Kind::Mode(m) => m.same(chess.tools.tool),
        // With the brush armed, its glyph shows as on; else the glyphs of the move shown.
        Kind::Glyph(code) => match chess.tools.brush() {
            Some(brush) => brush == code,
            None => chess_annotate::has_glyph(chess.board(), code),
        },
        Kind::Action(_) | Kind::Command(_) | Kind::Switch(_) | Kind::History(_) => tool.on.is_some_and(|on| on(chess)),
    }
}

/// A tool's button on the rail: its icon, or for a glyph its sign as the fonts can show it (or
/// painted, where none can: `⌓`).
fn tool_button(ui: &mut egui::Ui, tool: &Tool, on: bool, name: &str) -> egui::Response {
    match tool.kind {
        Kind::Glyph(code) => {
            let ctx = ui.ctx().clone();
            match chess_annotate::seen(code, |s| chess_annotate::drawable(&ctx, s)) {
                chess_annotate::Seen::Icon(icon) => {
                    icons::painted_button(ui, BUTTON, on, name, |painter, rect, tint| chess_annotate::paint_icon(painter, rect, tint, icon))
                }
                chess_annotate::Seen::Text(face) => icons::text_button(ui, &face, BUTTON, on, name),
                chess_annotate::Seen::Name(_) => icons::text_button(ui, &chess_annotate::face(code, |_| true), BUTTON, on, name),
            }
        }
        _ => icons::button(ui, tool.icon, BUTTON, on, name),
    }
}

/// The name a tool is known by: its label and its key ("Demote (Ctrl+↓)").
fn name(ctx: &egui::Context, tool: &Tool, chess: &ChessState) -> String {
    let label = tool_label(tool, chess);
    let key = match (tool.keys.first(), tool.command) {
        // With the one-key shortcuts off, the name offers no letter that does nothing (A9-I18).
        (Some(k), _) if chess.one_key_off && k.is_character() => String::new(),
        (Some(k), _) => k.label(ctx),
        (None, Some(id)) => crate::commands::command_shortcut_label(ctx, id),
        (None, None) => String::new(),
    };
    if key.is_empty() { label } else { format!("{label} ({key})") }
}

/// The rail tool registered command `id` runs (only `chess.*` commands are the rail's), and the
/// group it belongs to with its place there. A tool that asks the app for a command of its own
/// ([`Kind::Command`], the chess window) is not one: the app runs and enables that command.
fn command_tool(id: &str) -> Option<(&'static Tool, Option<(&'static str, usize)>)> {
    if !id.starts_with("chess.") {
        return None;
    }
    let runs = |tool: &Tool| tool.command == Some(id) && !matches!(tool.kind, Kind::Command(_));
    RAIL.iter().flat_map(|section| section.iter()).find_map(|entry| match entry {
        Entry::Tool(tool) => runs(tool).then_some((tool, None)),
        Entry::Group(group) => group.members.iter().enumerate().find(|(_, t)| runs(t)).map(|(i, t)| (t, Some((group.id, i)))),
    })
}

/// Whether registered command `id` is a rail tool's.
pub(crate) fn is_tool_command(id: &str) -> bool {
    command_tool(id).is_some()
}

/// Whether the rail tool of command `id` can act now (`None`: not a rail tool's command).
pub(crate) fn command_enabled(chess: &ChessState, id: &str) -> Option<bool> {
    command_tool(id).map(|(tool, _)| can_act(tool, chess))
}

/// The chess panel's key for the rail tool of command `id`, as written on this platform: the
/// palette shows it, since the registry has no shortcut for these commands. A one-key shortcut
/// only while they are on (`one_key`; plan A9-I18).
pub(crate) fn command_key(ctx: &egui::Context, id: &str, one_key: bool) -> Option<String> {
    command_tool(id).and_then(|(tool, _)| tool.keys.first()).filter(|k| one_key || !k.is_character()).map(|k| k.label(ctx))
}

/// Run the rail tool of command `id` as its button would, on the move shown: the same action, so
/// the rail, its keys, its menu and the command never differ. A group shows the tool after.
/// Returns whether `id` is a rail tool's command and it could act.
pub(crate) fn run_command(chess: &mut ChessState, id: &str) -> bool {
    let Some((tool, place)) = command_tool(id) else { return false };
    if !can_act(tool, chess) {
        return false;
    }
    if let Some((group, i)) = place {
        chess.tools.show(group, i);
    }
    activate(chess, tool, Target::Current);
    true
}

/// Use `tool` on `target`: arm a mode, or act.
fn activate(chess: &mut ChessState, tool: &Tool, target: Target) {
    match tool.kind {
        // The brush takes the glyph last chosen; arming it turns the chess scope on (its keys, and
        // Undo on the game).
        Kind::Mode(PgnTool::GlyphBrush(_)) => {
            chess.tools.tool = PgnTool::GlyphBrush(chess.tools.brush_glyph());
            chess.enter_scope();
        }
        Kind::Mode(mode) => crate::chess_capture::arm(chess, mode),
        Kind::Action(run) => run(chess.board_mut(), target),
        Kind::Command(id) => {
            if chess.tools.commands.len() < MAX_COMMANDS && !chess.tools.commands.contains(&id) {
                chess.tools.commands.push(id);
            }
        }
        Kind::Glyph(code) => {
            chess.tools.last_glyph = code;
            // With the brush armed, a glyph chosen is the brush's glyph, not a change to the move.
            // Else, as in the palette, it goes into the text field that had the keyboard (the
            // correction field of a capture, a comment, FEN or PGN) when it has a sign, or on the
            // move shown.
            if chess.tools.brush().is_some() {
                chess.tools.tool = PgnTool::GlyphBrush(code);
            } else {
                chess_annotate::pick_glyph(chess.board_mut(), code);
            }
        }
        Kind::Switch(flip) => flip(chess),
        Kind::History(undo) => {
            chess.history_step(undo);
        }
    }
}

/// The chess board panel with the rail glued to its left edge: the rail takes the full height
/// (outside `body`, so it does not scroll with it where the space is bounded), then `body` draws
/// the panel in the rest. The keys the scope took this frame are handled between the two.
pub(crate) fn with_rail<R>(ui: &mut egui::Ui, chess: &mut ChessState, body: impl FnOnce(&mut egui::Ui, &mut ChessState) -> R) -> R {
    let t = Tokens::get(ui.ctx());
    chess.tools.rail_shown = true;
    let area = ui.available_rect_before_wrap();
    // In a scroll area the height is not bounded: the rail is as tall as it needs.
    let bounded = area.height().is_finite();
    let rail_rect = Rect::from_min_size(area.min, vec2(RAIL_WIDTH, if bounded { area.height() } else { 4096.0 }));
    let mut rail_ui = ui.new_child(UiBuilder::new().id_salt("chess-rail").max_rect(rail_rect).layout(Layout::top_down(Align::Center)));
    let focused_group = rail(&mut rail_ui, &t, chess);
    // The signs typed first, so that a key after them finds the one still waiting.
    let now = ui.input(|i| i.time);
    typed_glyphs(chess, now);
    for (key, m) in std::mem::take(&mut chess.tools.keys) {
        // A sign waiting for its next character goes on before a key acts, Enter only puts it
        // on, and Esc only drops it (plan A9-I18, finding R5-11).
        if chess.tools.typed.waiting() {
            if key == Key::Escape && m.is_none() {
                chess.tools.typed.discard();
                continue;
            }
            let codes = chess.tools.typed.confirm();
            put_glyphs(chess, codes);
            if key == Key::Enter && m.is_none() {
                continue;
            }
        }
        handle_key(ui.ctx(), chess, key, m, focused_group);
    }
    wait_for_signs(ui, chess, now);
    // Moves that left the game (the keys just handled, or the panel last frame): how many, and
    // Undo, in a strip at the top of the panel that pushes it down rather than cover it.
    // The game as it was went into the document's trash with the step itself (plan A9-G8): this
    // is only the notice.
    let game = chess.games.scope_stamp().0;
    let _ = chess.tools.deleted.see(game, chess.games.board());
    let mut top = area.min.y;
    if chess.tools.deleted.text().is_some() {
        let strip = Rect::from_min_max(pos2(area.min.x + RAIL_WIDTH + 5.0, area.min.y + 4.0), pos2(area.max.x - 4.0, area.max.y));
        let mut notice_ui = ui.new_child(UiBuilder::new().id_salt("chess-deleted").max_rect(strip).layout(Layout::top_down(Align::Min)));
        if chess.tools.deleted.show(&mut notice_ui, &t) {
            chess.board_mut().undo();
        }
        top = notice_ui.min_rect().bottom() + 4.0;
    }
    let body_rect = Rect::from_min_max(pos2(area.min.x + RAIL_WIDTH + 1.0, top), area.max);
    let mut body_ui = ui.new_child(UiBuilder::new().id_salt("chess-rail-body").max_rect(body_rect).layout(*ui.layout()));
    // M asked for the Move field before the panel was drawn: a request the panel did not take (the
    // field was not shown: another tab, a pawn waiting for its piece) is dropped, so it never takes
    // the keyboard on a later frame or another tab (plan A9-N7a2). One the panel makes (its
    // button) is taken on the next frame.
    let asked_field = chess.move_field.focus;
    let out = body(&mut body_ui, chess);
    if asked_field {
        chess.move_field.focus = false;
    }
    // The glyph palette floats over the window the rail is in (U1).
    let anchor = chess.tools.palette_anchor;
    chess_annotate::palette_window(ui.ctx(), chess, anchor);
    let bottom = if bounded { area.bottom() } else { rail_ui.min_rect().bottom().max(body_ui.min_rect().bottom()) };
    ui.painter().vline(area.min.x + RAIL_WIDTH + 0.5, area.min.y..=bottom, Stroke::new(1.0, t.divider));
    ui.advance_cursor_after_rect(Rect::from_min_max(area.min, pos2(area.max.x, bottom)));
    out
}

/// The glyph signs typed since the last frame, typed at `now`: those they complete go on the move
/// shown.
fn typed_glyphs(chess: &mut ChessState, now: f64) {
    let mut codes = Vec::new();
    for c in std::mem::take(&mut chess.tools.typed.incoming) {
        codes.extend(chess.tools.typed.push(c, now));
    }
    put_glyphs(chess, codes);
}

/// Put the glyphs of typed signs (codes, or `CLEAR`) on the move shown, in order.
fn put_glyphs(chess: &mut ChessState, codes: Vec<u16>) {
    for code in codes {
        chess_annotate::typed_glyph(chess.board_mut(), code);
    }
}

/// The sign waiting goes on once the preference's wait is over (never, until Enter); until then
/// a frame is asked for when it is.
fn wait_for_signs(ui: &egui::Ui, chess: &mut ChessState, now: f64) {
    let wait = chess.typed_wait.seconds();
    let codes = chess.tools.typed.tick(now, wait);
    put_glyphs(chess, codes);
    if chess.tools.typed.waiting()
        && let Some(wait) = wait
    {
        ui.ctx().request_repaint_after(Duration::from_secs_f64(wait));
    }
}

/// The gap under each of the rail's entries, and a separator's height, in points.
const GAP: f32 = 2.0;
const SEPARATOR: f32 = 9.0;

/// How many of the rail's entries (`sections`: how many each section has, in order) show in
/// `height` points: all of them when they fit, else as many as fit, in order, with a separator and
/// the ⋯ that holds the others under them (plan A9 §2.8.1, measured before drawn, as the window's
/// rail does). Never more than there are; with no room, none.
fn rail_fit(height: f32, sections: &[usize]) -> usize {
    let total = sections.iter().fold(0usize, |n, s| n.saturating_add(*s));
    if !height.is_finite() {
        return total;
    }
    // The height the first `n` entries take: each its button and the gap under it, a separator
    // before each section after the first.
    let taken = |n: usize| {
        let mut left = n;
        let mut h = 0.0f32;
        for (i, count) in sections.iter().enumerate() {
            if left == 0 {
                break;
            }
            if i > 0 {
                h += SEPARATOR + GAP;
            }
            let k = (*count).min(left);
            h += k as f32 * (BUTTON + GAP);
            left -= k;
        }
        h
    };
    if taken(total) - GAP <= height {
        return total;
    }
    let more = SEPARATOR + GAP + BUTTON;
    (0..total).take_while(|n| taken(n.saturating_add(1)) + more <= height).count()
}

/// Draw the rail. Returns the popup id of the group whose button has the keyboard focus, if any.
/// The entries it has no room for are under its ⋯ (lane B, A9-E1: at 1366 × 768 its last button,
/// the chess window's, was drawn under the window's bottom edge).
fn rail(ui: &mut egui::Ui, t: &Tokens, chess: &mut ChessState) -> Option<egui::Id> {
    ui.spacing_mut().item_spacing.y = GAP;
    ui.add_space(6.0);
    let mut focused = None;
    let mut any_focus = false;
    let ctx = ui.ctx().clone();
    let visible = |entry: &Entry| match entry {
        Entry::Tool(tool) => (tool.visible)(&ctx),
        Entry::Group(_) => true,
    };
    let sections: Vec<Vec<&'static Entry>> =
        RAIL.iter().map(|section| section.iter().filter(|entry| visible(entry)).collect::<Vec<_>>()).filter(|s| !s.is_empty()).collect();
    let fit = rail_fit(ui.available_height(), &sections.iter().map(Vec::len).collect::<Vec<_>>());
    let separator = |ui: &mut egui::Ui| {
        let (r, _) = ui.allocate_exact_size(vec2(20.0, SEPARATOR), Sense::hover());
        ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0, t.divider));
    };
    let mut drawn = 0usize;
    let mut hidden: Vec<&'static Entry> = Vec::new();
    for (i, section) in sections.iter().enumerate() {
        for (k, entry) in section.iter().copied().enumerate() {
            if drawn >= fit {
                hidden.push(entry);
                continue;
            }
            drawn += 1;
            if i > 0 && k == 0 {
                separator(ui);
            }
            match entry {
                Entry::Tool(tool) => {
                    let name = name(ui.ctx(), tool, chess);
                    let on = is_on(tool, chess);
                    let enabled = can_act(tool, chess);
                    let r = ui.push_id(tool.id, |ui| ui.add_enabled_ui(enabled, |ui| tool_button(ui, tool, on, &name)).inner).inner;
                    // Off: why, as a move's menu says it (Show in PDF: no place on the page).
                    let game = chess.board().game();
                    let r = match tool.on_move.map(|on_move| on_move(game, game.current())) {
                        Some(Err(why)) if !enabled => r.on_disabled_hover_text(why),
                        _ => r,
                    };
                    any_focus |= r.has_focus();
                    if tool.id == PALETTE.id {
                        chess.tools.palette_anchor = Some(r.rect.right_top() + vec2(8.0, 0.0));
                    }
                    if r.clicked() {
                        activate(chess, tool, Target::Current);
                    }
                }
                Entry::Group(group) => {
                    let (r, popup) = ui.push_id(group.id, |ui| group_button(ui, t, chess, group)).inner;
                    if r.has_focus() {
                        any_focus = true;
                        focused = Some(popup);
                    }
                }
            }
        }
    }
    if !hidden.is_empty() {
        separator(ui);
        any_focus |= more_tools(ui, t, chess, &hidden).has_focus();
    }
    // The keyboard in the rail puts Undo on the game, as a click in the panel does (D12).
    if any_focus {
        chess.enter_scope();
    }
    focused
}

/// A group's button, showing its last used member, and its popup with all of them. Returns the
/// button's response and the popup's id.
fn group_button(ui: &mut egui::Ui, t: &Tokens, chess: &mut ChessState, group: &'static Group) -> (egui::Response, egui::Id) {
    let ctx = ui.ctx().clone();
    let shown = chess.tools.shown(group.id).min(group.members.len().saturating_sub(1));
    let tool = group.members.get(shown);
    let name = tool.map(|tool| name(&ctx, tool, chess)).unwrap_or_default();
    let on = tool.is_some_and(|tool| is_on(tool, chess));
    let enabled = group.members.iter().any(|m| can_act(m, chess));
    let r = ui
        .add_enabled_ui(enabled, |ui| match tool {
            Some(tool) => tool_button(ui, tool, on, &name),
            None => icons::button(ui, "square", BUTTON, false, &name),
        })
        .inner;
    let popup = r.id.with("tools");
    // With the one-key shortcuts off, Shift with the group's letter does nothing (plan A9-I18).
    let key = group.letter.filter(|_| !chess.one_key_off).map(|l| ChessKey::shift(l).label(&ctx));
    let r = r.on_hover_text(match key {
        Some(key) => crate::i18n::fmt(
            tl!("More {group} tools: right-click, hold, or press Enter. {key} switches between them."),
            &[("group", (group.label)()), ("key", &key)],
        ),
        None => crate::i18n::fmt(tl!("More {group} tools: right-click, hold, or press Enter."), &[("group", (group.label)())]),
    });
    // The triangle that says there is more.
    let corner = r.rect.right_bottom() + vec2(-3.0, -3.0);
    let ink = if enabled { t.text_muted } else { t.text_faint };
    ui.painter().add(egui::Shape::convex_polygon(vec![corner, corner + vec2(-5.0, 0.0), corner + vec2(0.0, -5.0)], ink, Stroke::NONE));

    let down = r.is_pointer_button_down_on();
    if down {
        ctx.request_repaint_after(Duration::from_secs_f64(LONG_PRESS));
    }
    let held = down && ui.input(|i| i.pointer.press_start_time().is_some_and(|start| i.time - start >= LONG_PRESS));
    let mut open = false;
    if held && chess.tools.long_press != Some(r.id) {
        chess.tools.long_press = Some(r.id);
        open = true;
    }
    let after_long_press = chess.tools.long_press == Some(r.id);
    // Let go after a long press: that click (elsewhere, for the popup) must not close it.
    let letting_go = after_long_press && !down;
    if letting_go {
        chess.tools.long_press = None;
    }
    let enter = r.has_focus() && ui.input(|i| i.key_pressed(Key::Enter));
    if r.secondary_clicked() || enter {
        open = true;
        chess.tools.focus_popup = enter;
    }
    if r.clicked()
        && !after_long_press
        && !enter
        && let Some(tool) = tool
        && can_act(tool, chess)
    {
        activate(chess, tool, Target::Current);
    }
    let behavior = if letting_go { egui::PopupCloseBehavior::IgnoreClicks } else { egui::PopupCloseBehavior::CloseOnClickOutside };
    let mut chosen = None;
    egui::Popup::from_response(&r)
        .id(popup)
        .open_memory(open.then_some(egui::SetOpenCommand::Bool(true)))
        .close_behavior(behavior)
        .align(egui::RectAlign::RIGHT_START)
        .gap(4.0)
        .show(|ui| {
            ui.set_min_width(200.0);
            chosen = group_entries(ui, t, chess, group, shown);
        });
    if let Some((i, target)) = chosen
        && let Some(tool) = group.members.get(i)
    {
        chess.tools.show(group.id, i);
        activate(chess, tool, target);
    }
    (r, popup)
}

/// A group's tools in a menu (its own popup, or the rail's ⋯): the group's name, each member
/// ([`menu_tool`], the one the group shows marked; the first takes the keyboard when Enter or ↓
/// opened the popup), and the Capture tool's settings under its tools (plan A9-I0b). The member
/// chosen, and what it acts on.
fn group_entries(ui: &mut egui::Ui, t: &Tokens, chess: &mut ChessState, group: &Group, shown: usize) -> Option<(usize, Target)> {
    ui.label(egui::RichText::new((group.label)()).small().color(t.text_muted));
    let mut chosen = None;
    for (i, tool) in group.members.iter().enumerate() {
        let (b, target) = menu_tool(ui, t, chess, tool, i == shown);
        if i == 0 && std::mem::take(&mut chess.tools.focus_popup) {
            b.request_focus();
        }
        if let Some(target) = target {
            chosen = Some((i, target));
        }
    }
    if group.id == crate::chess_capture::CAPTURE.id {
        crate::chess_capture::popup_settings(ui, chess);
    }
    chosen
}

/// A tool's entry in a menu: its icon and name with its key, or for a glyph its sign and name,
/// ticked while the move shown has it; `marked` for assistive technology; on when it can act.
/// Under it, the variations it could act on when there are several. What was chosen (the tool,
/// or one of those variations), which closes the menu.
fn menu_tool(ui: &mut egui::Ui, t: &Tokens, chess: &ChessState, tool: &Tool, marked: bool) -> (egui::Response, Option<Target>) {
    let ctx = ui.ctx().clone();
    let mut glyph_icon = None;
    let label = tool_label(tool, chess);
    let key = tool.keys.first().map(|k| k.label(&ctx)).unwrap_or_default();
    let button = match tool.kind {
        Kind::Glyph(code) => {
            // A painted sign is drawn over the room its text would take.
            let face = match chess_annotate::seen(code, |s| chess_annotate::drawable(&ctx, s)) {
                chess_annotate::Seen::Text(face) => face,
                chess_annotate::Seen::Icon(icon) => {
                    glyph_icon = Some(icon);
                    String::new()
                }
                chess_annotate::Seen::Name(_) => chess_annotate::face(code, |_| true),
            };
            let mark = if is_on(tool, chess) { "✓" } else { "" };
            egui::Button::new(egui::RichText::new(format!("{face:<4} {label}"))).shortcut_text(mark)
        }
        _ => egui::Button::image_and_text(icons::image(tool.icon, 16.0, t.icon), label.as_str()).shortcut_text(key),
    };
    let b = ui.add_enabled(can_act(tool, chess), button);
    if let Some(icon) = glyph_icon.take() {
        let at = b.rect.left_center() + egui::vec2(ui.spacing().button_padding.x + 7.0, 0.0);
        let color = ui.style().interact(&b).fg_stroke.color;
        chess_annotate::paint_icon(ui.painter(), egui::Rect::from_center_size(at, egui::vec2(13.0, 13.0)), color, icon);
    }
    b.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, b.enabled(), marked, &label));
    let mut chosen = None;
    if b.clicked() {
        chosen = Some(Target::Current);
        ui.close();
    }
    // Several variations it could act on: each is a choice ("Demote: 20.fxg6 · 18…Qd8").
    let game = chess.board().game();
    if can_act(tool, chess)
        && let Some(head) = head_choices(ui, t, game, tool, &label, game.current())
    {
        chosen = Some(Target::Head(head));
        ui.close();
    }
    (b, chosen)
}

/// The rail's ⋯, under its last entry: the entries it has no room for (`hidden`, in the rail's
/// order) in a menu, a group's tools under the group's name as its own popup has them; shown on
/// while one of them is. Named More board tools.
fn more_tools(ui: &mut egui::Ui, t: &Tokens, chess: &mut ChessState, hidden: &[&'static Entry]) -> egui::Response {
    let shown_of = |chess: &ChessState, group: &Group| chess.tools.shown(group.id).min(group.members.len().saturating_sub(1));
    let on = hidden.iter().copied().any(|entry| match entry {
        Entry::Tool(tool) => is_on(tool, chess),
        Entry::Group(group) => group.members.get(shown_of(chess, group)).is_some_and(|tool| is_on(tool, chess)),
    });
    let more = icons::button(ui, "ellipsis", BUTTON, on, tl!("More board tools"));
    // The glyph palette opens beside the ⋯ that holds its button.
    if hidden.iter().copied().any(|entry| matches!(entry, Entry::Tool(tool) if tool.id == PALETTE.id)) {
        chess.tools.palette_anchor = Some(more.rect.right_top() + vec2(8.0, 0.0));
    }
    let mut chosen: Option<(&'static Tool, Target)> = None;
    egui::Popup::menu(&more).align(egui::RectAlign::RIGHT_END).gap(4.0).show(|ui| {
        ui.set_min_width(200.0);
        for (k, entry) in hidden.iter().copied().enumerate() {
            match entry {
                Entry::Tool(tool) => {
                    if let (_, Some(target)) = menu_tool(ui, t, chess, tool, is_on(tool, chess)) {
                        chosen = Some((tool, target));
                    }
                }
                Entry::Group(group) => {
                    if k > 0 {
                        ui.separator();
                    }
                    let shown = shown_of(chess, group);
                    if let Some((i, target)) = group_entries(ui, t, chess, group, shown)
                        && let Some(tool) = group.members.get(i)
                    {
                        chess.tools.show(group.id, i);
                        chosen = Some((tool, target));
                    }
                }
            }
        }
    });
    if let Some((tool, target)) = chosen {
        activate(chess, tool, target);
    }
    more
}

/// Under a tool's entry in a group's popup or a move's menu: when the tool could act on several
/// variations on the way to move `from` (§4.5), a row naming them nearest first, each a button
/// ("Demote: 20.fxg6 · 18…Qd8"). Returns the head chosen.
fn head_choices(ui: &mut egui::Ui, t: &Tokens, game: &Game, tool: &Tool, label: &str, from: NodeId) -> Option<NodeId> {
    let heads = tool.heads.map(|heads| heads(game, from)).unwrap_or_default();
    if heads.len() < 2 {
        return None;
    }
    let mut chosen = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.add_space(22.0);
        ui.label(egui::RichText::new(format!("{label}:")).small().color(t.text_muted));
        for (k, head) in heads.iter().enumerate() {
            if k > 0 {
                ui.label(egui::RichText::new("·").small().color(t.text_faint));
            }
            let mv = move_name(game, *head);
            let h = ui.small_button(&mv);
            let full = format!("{label}: {mv}");
            h.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &full));
            if h.clicked() {
                chosen = Some(*head);
            }
        }
    });
    chosen
}

/// A key the scope took: Esc and moving about first, then a group's letter, then a tool's key.
/// `focused_group` is the popup of the group whose button has the keyboard focus (Down opens it).
fn handle_key(ctx: &egui::Context, chess: &mut ChessState, key: Key, m: Modifiers, focused_group: Option<egui::Id>) {
    // The board's questions (plan A9-N7b): the pieces, a rank's, a file's, said as a status.
    if let Some(asked) = crate::chess_keymap::question(key, m) {
        match crate::chess_move_field::run(chess.board_mut(), asked) {
            Ok(said) => crate::notice::announce(ctx, crate::notice::Level::Info, said),
            Err(why) => crate::notice::announce(ctx, crate::notice::Level::Error, why),
        }
        return;
    }
    // F1: the sheet of the chess keys (plan A9-I16).
    if let crate::chess_keymap::Trigger::Key(sheet) = crate::chess_keymap::SHORTCUT_SHEET.trigger
        && sheet.matches(key, m)
    {
        chess.shortcuts_open = true;
        return;
    }
    // M: the Move field (plan A9-N7a), shown with the Board tab.
    if let crate::chess_keymap::Trigger::Key(field) = crate::chess_keymap::MOVE_FIELD.trigger
        && field.matches(key, m)
    {
        chess.move_field.focus = true;
        return;
    }
    if let Some(nav) = NAV_KEYS.iter().find(|(k, _)| k.matches(key, m)).map(|(_, nav)| *nav) {
        match (nav, focused_group) {
            (Nav::Down, Some(popup)) => {
                chess.tools.focus_popup = true;
                egui::Popup::open_id(ctx, popup);
            }
            _ => navigate(chess, nav),
        }
        return;
    }
    if let Some(group) = groups().find(|g| g.letter.is_some_and(|letter| ChessKey::shift(letter).matches(key, m))) {
        let next = chess.tools.shown(group.id).saturating_add(1) % group.members.len().max(1);
        chess.tools.show(group.id, next);
        // A group of modes (Capture) arms the tool it switched to.
        if let Some(tool) = group.members.get(next).filter(|tool| matches!(tool.kind, Kind::Mode(_)) && can_act(tool, chess)) {
            activate(chess, tool, Target::Current);
        }
        return;
    }
    for entry in RAIL.iter().flat_map(|section| section.iter()) {
        let (group, members) = match entry {
            Entry::Tool(tool) => (None, std::slice::from_ref(tool)),
            Entry::Group(group) => (Some(group.id), group.members),
        };
        if let Some((i, tool)) = members.iter().enumerate().find(|(_, tool)| tool.keys.iter().any(|k| k.matches(key, m))) {
            if can_act(tool, chess) {
                if let Some(id) = group {
                    chess.tools.show(id, i);
                }
                activate(chess, tool, Target::Current);
            }
            return;
        }
    }
}

/// Esc, the arrows, Home and End.
fn navigate(chess: &mut ChessState, nav: Nav) {
    // A step forward that asked which reply takes the keys first (plan A8 V3).
    {
        use crate::chess_moves_tree::{ChooseKey, choose_key};
        let key = match nav {
            Nav::Up => Some(ChooseKey::Up),
            Nav::Down => Some(ChooseKey::Down),
            Nav::Forward => Some(ChooseKey::Enter),
            Nav::Escape => Some(ChooseKey::Main),
            Nav::Back => Some(ChooseKey::Leave),
            _ => None,
        };
        if let Some(key) = key
            && choose_key(chess.board_mut(), key)
        {
            return;
        }
    }
    if nav == Nav::Escape {
        // In order: the capture preview closes, then a view in the moves' place, the comment
        // editor and the glyph palette, then an armed tool goes back to Navigate, then the piece
        // picked up (or the pawn waiting for its piece) is put down.
        if crate::chess_capture::escape_preview(chess) {
            return;
        }
        // The game's details, its games or the FEN and PGN fields in the moves' place go back to
        // the moves (plan A9-I0b).
        if chess.board_view != crate::chess_board_tab::MovesView::Moves {
            chess.board_view = crate::chess_board_tab::MovesView::Moves;
            return;
        }
        let palette = std::mem::take(&mut chess.tools.palette_open);
        let board = chess.board_mut();
        if board.comment_open || palette {
            board.comment_open = false;
        } else if chess.tools.tool != PgnTool::Navigate {
            chess.tools.tool = PgnTool::Navigate;
        } else {
            let board = chess.board_mut();
            board.selected = None;
            board.promotion = None;
            // And an Alt+click arrow's start (plan A9-N7a2).
            board.forget_arrow();
        }
        return;
    }
    let board = chess.board_mut();
    if board.is_illegal() {
        return;
    }
    board.selected = None;
    board.promotion = None;
    match nav {
        Nav::Back => board.step(false),
        Nav::Forward => board.step(true),
        Nav::Start => board.walk(|game| game.go_to(0)),
        Nav::End => board.walk(|game| game.go_to(usize::MAX)),
        Nav::MainEnd => board.walk(Game::go_to_main_end),
        Nav::Up | Nav::Down => {
            if let Some(node) = sibling(board.game(), board.game().current(), nav == Nav::Down) {
                board.walk(|game| game.go_to_node(node));
            }
        }
        Nav::PreviousVariation | Nav::NextVariation => {
            let current = board.game().current();
            let to = if nav == Nav::NextVariation { board.game().next_variation(current) } else { board.game().previous_variation(current) };
            if let Some(node) = to {
                board.walk(|game| game.go_to_node(node));
            }
        }
        Nav::Escape => {}
    }
}

/// The reply after (`next`) or before move `node` among its parent's replies: the next or the
/// previous variation at its fork. `None` at either end and for the start.
fn sibling(game: &Game, node: NodeId, next: bool) -> Option<NodeId> {
    let mut path = game.path_of(node)?.indices().to_vec();
    let last = path.last_mut()?;
    *last = if next { last.checked_add(1)? } else { last.checked_sub(1)? };
    game.node_at(&NodePath::new(path))
}

/// Move `node`'s index among its parent's replies (0: it continues its parent's line).
fn reply_index(game: &Game, node: NodeId) -> Option<u16> {
    game.path_of(node)?.indices().last().copied()
}

/// Whether `node` is on the game's main line (the start is).
fn on_main_line(game: &Game, node: NodeId) -> bool {
    game.path_of(node).is_some_and(|p| p.indices().iter().all(|&i| i == 0))
}

/// Whether a move follows `node`.
fn has_reply(game: &Game, node: NodeId) -> bool {
    game.line_of(node).last().is_some_and(|&last| last != node)
}

/// A move as books write it in running text: "20.fxg6", "18…Qd8", its piece in the list's
/// notation (plan A9-I10: "18…Dd8" with the letters in Portuguese), so that the trail, the
/// comments' fields, the capture's headline, the board's header and every name made of a move
/// write it as the list does.
pub(crate) fn move_name(game: &Game, node: NodeId) -> String {
    let san = crate::chess_figurines::Notation::current().san(game.san(node));
    let half = game.path_of(node).and_then(|p| {
        let mut up = p.indices().to_vec();
        up.pop()?;
        game.abs_ply(game.node_at(&NodePath::new(up))?)
    });
    match half {
        Some(half) if half % 2 == 1 => format!("{}…{san}", half / 2 + 1),
        Some(half) => format!("{}.{san}", half / 2 + 1),
        None => san,
    }
}

/// The move `node` in words, as a screen reader says the move shown (plan A9 §2.8.1, step I17,
/// finding R5-02): its number and the move in the words of the interface (I10), and after them
/// the variation it is in, whether it has a comment and its signs: "6. bishop b5, check ·
/// variation 1 · with comment · Good move". The start of the game is "Start of the game".
pub(crate) fn move_spoken(game: &Game, node: NodeId) -> String {
    let path = game.path_of(node);
    let half = path.as_ref().and_then(|p| {
        let mut up = p.indices().to_vec();
        up.pop()?;
        game.abs_ply(game.node_at(&NodePath::new(up))?)
    });
    let Some(half) = half else { return tl!("Start of the game").to_owned() };
    let words = crate::chess_figurines::spoken(game.san(node), "");
    let number = half / 2 + 1;
    let mut parts = vec![if half % 2 == 1 { format!("{number}… {words}") } else { format!("{number}. {words}") }];
    // The variation: the reply the move's line took at its last fork off the main line.
    if let Some(k) = path.as_ref().and_then(|p| p.indices().iter().rev().find(|&&i| i != 0).copied()) {
        parts.push(crate::i18n::fmt(tl!("variation {n}"), &[("n", &k.to_string())]));
    }
    // A comment of commands only (`[%clk]`, plan A9-F7) is not one a reader would be told of.
    if pdfcraft_engine::chess::pdfcraft_chess::pgn::has_prose(game.comment(node)) {
        parts.push(tl!("with comment").to_owned());
    }
    parts.extend(game.nags(node).iter().filter_map(|&c| crate::chess_annotate::nag_name(c)).map(str::to_owned));
    parts.join(" · ")
}

/// The structure tools (§4.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    PromoteOne,
    MakeMain,
    Demote,
    DeleteVariation,
    CutAfter,
    /// A variation one place up or down among the others at its fork (T15).
    MoveUp,
    MoveDown,
    /// A null move after the move (T15).
    Threat,
}

impl Op {
    /// Whether variation head `head` is one this tool acts on: its reply index, and for moving a
    /// variation down, whether a variation comes after it.
    fn takes(self, game: &Game, head: NodeId) -> bool {
        let Some(index) = reply_index(game, head) else { return false };
        match self {
            Op::PromoteOne | Op::DeleteVariation => index != 0,
            Op::Demote => index == 0,
            Op::MoveUp => index >= 2,
            Op::MoveDown => index != 0 && sibling(game, head, true).is_some(),
            Op::MakeMain | Op::CutAfter | Op::Threat => false,
        }
    }

    /// The heads on the way to `from` this tool can act on, nearest first.
    fn heads(self, game: &Game, from: NodeId) -> Vec<NodeId> {
        game.heads_on_path(from).into_iter().filter(|&h| self.takes(game, h)).collect()
    }

    /// The move this tool acts on for `target`. For a variation tool, from a move: the nearest
    /// head it can act on, else the nearest head (to say why not).
    fn resolve(self, game: &Game, target: Target) -> Result<NodeId, String> {
        match self {
            Op::PromoteOne | Op::Demote | Op::DeleteVariation | Op::MoveUp | Op::MoveDown => {
                let from = match target {
                    Target::Head(head) => return Ok(head),
                    Target::Current => game.current(),
                    Target::Move(node) => node,
                };
                let nearest = game.heads_on_path(from).first().copied();
                self.heads(game, from).first().copied().or(nearest).ok_or_else(|| self.refusal(StructureError::NoSuchMove))
            }
            Op::MakeMain | Op::CutAfter | Op::Threat => Ok(match target {
                Target::Current => game.current(),
                Target::Move(node) | Target::Head(node) => node,
            }),
        }
    }

    /// What the tool would act on for move `node` (a context menu), or why it can't, without
    /// changing anything. Variations nesting too deep are only found when it acts.
    fn check(self, game: &Game, node: NodeId) -> Result<Target, String> {
        let at = self.resolve(game, Target::Move(node))?;
        match self {
            Op::PromoteOne | Op::DeleteVariation | Op::Demote | Op::MoveUp | Op::MoveDown => match reply_index(game, at) {
                Some(_) if self.takes(game, at) => Ok(Target::Head(at)),
                Some(i) if i != 0 && matches!(self, Op::MoveUp | Op::MoveDown) => Err(self.refusal(StructureError::NoSibling)),
                Some(0) => Err(self.refusal(if self == Op::Demote { StructureError::NoAlternative } else { StructureError::AlreadyFirst })),
                _ => Err(self.refusal(StructureError::NotFirst)),
            },
            Op::Threat if game.in_check_at(at) => Err(threat_refusal()),
            Op::Threat => Ok(Target::Move(at)),
            Op::MakeMain if on_main_line(game, at) => Err(tl!("This move is on the main line already.").to_owned()),
            Op::CutAfter if !has_reply(game, at) => Err(tl!("There are no moves after this one.").to_owned()),
            Op::MakeMain | Op::CutAfter => Ok(Target::Move(at)),
        }
    }

    /// Change `game`; the undo step's name, or why it was not done (the game is then unchanged).
    fn apply(self, game: &mut Game, target: Target) -> Result<ChessEdit, String> {
        let at = self.resolve(game, target)?;
        let refused = |e| self.refusal(e);
        match self {
            Op::PromoteOne => game.promote_one(at).map(|()| ChessEdit::PromoteOne).map_err(refused),
            Op::Demote => game.demote(at).map(|()| ChessEdit::Demote).map_err(refused),
            Op::DeleteVariation => game.delete_variation(at).map(|()| ChessEdit::DeleteVariation).map_err(refused),
            Op::MoveUp => game.move_variation(at, Shift::Up).map(|()| ChessEdit::MoveVariation).map_err(refused),
            Op::MoveDown => game.move_variation(at, Shift::Down).map(|()| ChessEdit::MoveVariation).map_err(refused),
            Op::Threat => {
                let shown = game.current();
                game.go_to_node(at);
                match game.play_null() {
                    Ok(()) => Ok(ChessEdit::NullMove),
                    Err(_) => {
                        game.go_to_node(shown);
                        Err(threat_refusal())
                    }
                }
            }
            Op::MakeMain => {
                if on_main_line(game, at) {
                    return Err(tl!("This move is on the main line already.").to_owned());
                }
                game.promote(at).map(|()| ChessEdit::MakeMainLine).map_err(refused)
            }
            Op::CutAfter => {
                if !has_reply(game, at) {
                    return Err(tl!("There are no moves after this one.").to_owned());
                }
                game.go_to_node(at);
                game.truncate();
                Ok(ChessEdit::DeleteMoves)
            }
        }
    }

    /// Why the tool was refused, in the current language.
    fn refusal(self, e: StructureError) -> String {
        let text = match (self, e) {
            (_, StructureError::TooDeep) => tl!("Not done: variations would nest too deep."),
            (Op::Demote, StructureError::NotFirst) => tl!("Not demoted: this move is a variation; only the line that continues a move is demoted."),
            (Op::Demote, _) => tl!("Not demoted: there is no variation to take its place."),
            (Op::PromoteOne, StructureError::NoSuchMove) => tl!("Not promoted: there is no variation on the way to this move."),
            (Op::PromoteOne, _) => tl!("Not promoted: this line already continues its move."),
            (Op::DeleteVariation, StructureError::NoSuchMove) => tl!("Not deleted: there is no variation on the way to this move."),
            (Op::DeleteVariation, _) => tl!("Not deleted: this is the main line here, not a variation."),
            (Op::MoveUp | Op::MoveDown, StructureError::NoSuchMove) => tl!("Not moved: there is no variation on the way to this move."),
            (Op::MoveUp | Op::MoveDown, StructureError::AlreadyFirst) => tl!("Not moved: this is the line itself, not a variation."),
            (Op::MoveUp, _) => tl!("Not moved: it is the first variation here already."),
            (Op::MoveDown, _) => tl!("Not moved: it is the last variation here already."),
            (Op::MakeMain | Op::CutAfter | Op::Threat, _) => tl!("Not done: there is no such move."),
        };
        text.to_owned()
    }
}

fn threat_refusal() -> String {
    tl!("No threat here: the side to move is in check and cannot pass.").to_owned()
}

/// Use structure tool `op` on `target` as one undo step; a refusal is said in the panel, never
/// silently nothing.
fn structure(board: &mut BoardState, op: Op, target: Target) {
    if board.is_illegal() {
        return;
    }
    board.selected = None;
    board.promotion = None;
    let mut refused = None;
    board.edit(|s| match op.apply(s.game_mut()?, target) {
        Ok(edit) => Some(edit),
        Err(why) => {
            refused = Some(why);
            None
        }
    });
    board.message = refused;
}

/// The rail's tools a move's context menu offers, for move `node`: each acts on what it would
/// for that move (the nearest variation it can act on, for the variation tools), or is off with
/// the reason; where a variation tool could act on several variations on the way to the move,
/// they are listed under it to choose from (§4.5, U1). Returns the one chosen, with its target.
pub(crate) fn move_menu(ui: &mut egui::Ui, board: &BoardState, node: NodeId) -> Option<(Run, Target)> {
    let t = Tokens::get(ui.ctx());
    let mut chosen = None;
    for tool in tools() {
        let (Kind::Action(run), Some(on_move)) = (tool.kind, tool.on_move) else { continue };
        let target = on_move(board.game(), node);
        let label = label(tool, board);
        let r = ui.add_enabled(target.is_ok(), egui::Button::new(label.as_str()));
        let r = match &target {
            Ok(Target::Head(head)) if *head != node => {
                r.on_hover_text(crate::i18n::fmt(tl!("Acts on {move}"), &[("move", &move_name(board.game(), *head))]))
            }
            Err(why) => r.on_disabled_hover_text(why.as_str()),
            Ok(_) => r,
        };
        if r.clicked()
            && let Ok(target) = target
        {
            chosen = Some((run, target));
        }
        if target.is_ok()
            && let Some(head) = head_choices(ui, &t, board.game(), tool, &label, node)
        {
            chosen = Some((run, Target::Head(head)));
        }
    }
    chosen
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The game of `pgn`, at the move reached by `path` (reply indices from the start).
    fn game(pgn: &str, path: &[u16]) -> Game {
        let (mut game, stopped) = Game::from_pgn(pgn).unwrap();
        assert_eq!(stopped, None);
        let node = game.node_at(&NodePath::new(path.to_vec())).unwrap();
        game.go_to_node(node);
        game
    }

    const FORKS: &str = "1. e4 e5 (1... c5 2. Nf3 (2. c3) d6) 2. Nf3 *";

    /// Lane B (A9-E1): the rail shows every entry where they fit, else the most that fit with the
    /// ⋯ under them, never more than there are, in any height (none in none; a NaN or an infinite
    /// height is a scroll area's, where the rail is as tall as it needs).
    #[test]
    fn the_rail_shows_what_fits_and_keeps_room_for_its_more_button() {
        let sections = [2, 1, 3];
        // 6 buttons, 2 separators: 6 × 30 + 2 × 11 − 2.
        let all = 6.0 * (BUTTON + GAP) + 2.0 * (SEPARATOR + GAP) - GAP;
        assert_eq!(rail_fit(all, &sections), 6);
        assert_eq!(rail_fit(all + 100.0, &sections), 6);
        assert_eq!(rail_fit(f32::INFINITY, &sections), 6);
        assert_eq!(rail_fit(f32::NAN, &sections), 6);
        // A point short: the ⋯ takes a separator and a button under the last entry shown.
        let fit = rail_fit(all - 1.0, &sections);
        assert!(fit < 6, "{fit}");
        let used = |n: usize| {
            let mut left = n;
            let mut h = 0.0;
            for (i, c) in sections.iter().enumerate() {
                if left == 0 {
                    break;
                }
                if i > 0 {
                    h += SEPARATOR + GAP;
                }
                let k = (*c).min(left);
                h += k as f32 * (BUTTON + GAP);
                left -= k;
            }
            h + SEPARATOR + GAP + BUTTON
        };
        for height in [0.0, 10.0, 39.0, 41.0, 80.0, 120.0, all - 1.0, -5.0] {
            let fit = rail_fit(height, &sections);
            assert!(fit < 6, "{height}: {fit}");
            assert!(fit == 0 || used(fit) <= height, "{height}: {fit} take {}", used(fit));
            assert!(used(fit + 1) > height, "{height}: one more would fit");
        }
        assert_eq!(rail_fit(100.0, &[]), 0);
        assert_eq!(rail_fit(0.0, &[usize::MAX, 1]), 0, "no overflow in the count");
    }

    /// The rail's Move comment opens the move's comment: a noun ("Comentário do lance"), never
    /// the undo step of moving a PDF comment, which keeps the verb ("Mover comentário").
    #[test]
    fn move_comment_names_the_moves_comment_in_every_language() {
        use crate::i18n::{self, Lang};
        let board = BoardState::default();
        for lang in i18n::chess_tests::fork_languages() {
            i18n::set_current(lang);
            assert_ne!((COMMENT.label)(&board), i18n::tr(lang, "Move comment"), "{}", lang.code());
        }
        let pt = Lang::from_code("pt-br").expect("pt-BR registered");
        i18n::set_current(pt);
        assert_eq!(((COMMENT.label)(&board), i18n::tr(pt, "Move comment")), ("Comentário do lance".to_string(), "Mover comentário"));
        i18n::set_current(Lang::EN);
    }

    #[test]
    fn variation_tools_act_on_the_nearest_variation_they_can() {
        // At 2...d6 in the 1...c5 variation, the heads are 2.Nf3 (continuing c5's line) and
        // 1...c5 (a variation).
        let mut g = game(FORKS, &[0, 1, 0, 0]);
        assert_eq!(g.san(g.current()), "d6");
        let names: Vec<String> = g.heads_on_path(g.current()).into_iter().map(|h| move_name(&g, h)).collect();
        assert_eq!(names, ["2.Nf3", "1…c5"]);
        assert_eq!(Op::PromoteOne.heads(&g, g.current()).iter().map(|&h| move_name(&g, h)).collect::<Vec<_>>(), ["1…c5"]);
        assert_eq!(Op::Demote.heads(&g, g.current()).iter().map(|&h| move_name(&g, h)).collect::<Vec<_>>(), ["2.Nf3"]);
        assert_eq!(Op::PromoteOne.apply(&mut g, Target::Current), Ok(ChessEdit::PromoteOne));
        assert_eq!(g.movetext(), "1. e4 c5 (1... e5 2. Nf3) 2. Nf3 (2. c3) 2... d6");
        let mut g = game(FORKS, &[0, 1, 0, 0]);
        assert_eq!(Op::Demote.apply(&mut g, Target::Current), Ok(ChessEdit::Demote));
        assert_eq!(g.movetext(), "1. e4 e5 (1... c5 2. c3 (2. Nf3 d6)) 2. Nf3");
        let mut g = game(FORKS, &[0, 1, 0, 0]);
        assert_eq!(Op::DeleteVariation.apply(&mut g, Target::Current), Ok(ChessEdit::DeleteVariation));
        assert_eq!(g.movetext(), "1. e4 e5 2. Nf3");
        assert_eq!(g.san(g.current()), "e4", "the move shown went with the variation: its fork's move is shown");
    }

    #[test]
    fn refusals_say_why_and_change_nothing() {
        // On the main line before any fork: nothing to promote, demote or delete.
        let mut g = game(FORKS, &[0]);
        let before = g.movetext();
        for op in [Op::PromoteOne, Op::Demote, Op::DeleteVariation, Op::MakeMain] {
            let why = op.apply(&mut g, Target::Current).unwrap_err();
            assert!(!why.is_empty());
            assert_eq!(g.movetext(), before, "{op:?}");
        }
        assert_eq!(Op::Demote.apply(&mut g, Target::Current), Err("Not demoted: there is no variation to take its place.".to_owned()));
        // On 1...c5 itself: a variation is not demoted.
        let mut g = game(FORKS, &[0, 1]);
        assert!(Op::Demote.apply(&mut g, Target::Current).unwrap_err().contains("is a variation"));
        // At the end of a line: nothing to cut.
        let mut g = game(FORKS, &[0, 0, 0]);
        assert_eq!(Op::CutAfter.apply(&mut g, Target::Current), Err("There are no moves after this one.".to_owned()));
        assert_eq!(g.movetext(), before);
    }

    #[test]
    fn a_move_menu_names_what_each_tool_acts_on() {
        let g = game(FORKS, &[0]);
        let d6 = g.node_at(&NodePath::new(vec![0, 1, 0, 0])).unwrap();
        let c5 = g.node_at(&NodePath::new(vec![0, 1])).unwrap();
        let e4 = g.node_at(&NodePath::new(vec![0])).unwrap();
        assert_eq!(Op::DeleteVariation.check(&g, d6), Ok(Target::Head(c5)));
        assert_eq!(Op::MakeMain.check(&g, d6), Ok(Target::Move(d6)));
        assert!(Op::MakeMain.check(&g, e4).is_err());
        assert_eq!(Op::CutAfter.check(&g, e4), Ok(Target::Move(e4)));
        assert!(Op::CutAfter.check(&g, d6).is_err());
        assert!(Op::DeleteVariation.check(&g, e4).is_err());
    }

    const THREE: &str = "1. e4 e5 (1... c5) (1... e6 2. d4) (1... d5) *";

    #[test]
    fn variations_move_up_and_down_among_their_siblings_and_never_past_the_line() {
        // At 2.d4 in the 1...e6 variation: up puts it before 1...c5, down after 1...d5.
        let mut g = game(THREE, &[0, 2, 0]);
        assert_eq!(Op::MoveUp.apply(&mut g, Target::Current), Ok(ChessEdit::MoveVariation));
        assert_eq!(g.movetext(), "1. e4 e5 (1... e6 2. d4) (1... c5) (1... d5)");
        assert_eq!(g.san(g.current()), "d4", "the move shown stays");
        assert!(Op::MoveUp.apply(&mut g, Target::Current).unwrap_err().contains("first variation"));
        assert_eq!(Op::MoveDown.apply(&mut g, Target::Current), Ok(ChessEdit::MoveVariation));
        assert_eq!(g.movetext(), "1. e4 e5 (1... c5) (1... e6 2. d4) (1... d5)");
        let mut g = game(THREE, &[0, 3]);
        assert!(Op::MoveDown.apply(&mut g, Target::Current).unwrap_err().contains("last variation"));
        // On the main line there is no variation to move; a menu says so for the move.
        let g = game(THREE, &[0, 0]);
        assert!(Op::MoveUp.check(&g, g.current()).unwrap_err().contains("the line itself"));
        let e6 = g.node_at(&NodePath::new(vec![0, 2])).unwrap();
        assert_eq!(Op::MoveDown.check(&g, e6), Ok(Target::Head(e6)));
        assert_eq!(Op::MoveUp.heads(&g, e6), [e6]);
    }

    #[test]
    fn a_threat_is_a_null_move_after_the_move_and_never_in_check() {
        let mut g = game("1. e4 e5 2. Nf3 *", &[0, 0]);
        assert_eq!(Op::Threat.apply(&mut g, Target::Current), Ok(ChessEdit::NullMove));
        assert_eq!(g.movetext(), "1. e4 e5 2. Nf3 (2. --)");
        assert!(g.is_null(g.current()));
        let mut g = game("1. e4 f5 2. Qh5+ *", &[0, 0, 0]);
        let before = g.movetext();
        assert!(Op::Threat.check(&g, g.current()).is_err());
        assert!(Op::Threat.apply(&mut g, Target::Current).unwrap_err().contains("in check"));
        assert_eq!((g.movetext(), g.san(g.current())), (before, "Qh5+"));
    }

    #[test]
    fn up_and_down_choose_among_the_replies_at_a_fork() {
        let g = game(FORKS, &[0, 0]);
        let c5 = sibling(&g, g.current(), true).unwrap();
        assert_eq!(g.san(c5), "c5");
        assert_eq!(sibling(&g, c5, true), None);
        assert_eq!(sibling(&g, c5, false), Some(g.current()));
        assert_eq!(sibling(&g, g.current(), false), None);
        assert_eq!(sibling(&g, 0, true), None, "the start has no fork");
    }

    #[test]
    fn the_keymap_takes_its_keys_and_no_others() {
        let cmd = Modifiers::COMMAND;
        assert!(scope_key(Key::Delete, Modifiers::NONE, true));
        assert!(scope_key(Key::Backspace, Modifiers::NONE, true));
        assert!(scope_key(Key::Delete, Modifiers::SHIFT, true));
        assert!(scope_key(Key::ArrowUp, cmd, true));
        assert!(scope_key(Key::ArrowUp, cmd | Modifiers::SHIFT, true));
        assert!(scope_key(Key::ArrowDown, cmd, true));
        assert!(scope_key(Key::Escape, Modifiers::NONE, true));
        assert!(scope_key(Key::S, Modifiers::SHIFT, true), "the Structure group's letter");
        assert!(scope_key(Key::Enter, Modifiers::NONE, true), "the comment editor");
        assert!(scope_key(Key::G, Modifiers::NONE, true), "the glyph palette");
        assert!(!scope_key(Key::G, cmd, true), "Ctrl+G is the app's (find next)");
        // Alt with ↑ and ↓ moves a variation (T15); B arms the glyph brush.
        assert!(scope_key(Key::ArrowUp, Modifiers::ALT, true));
        assert!(scope_key(Key::ArrowDown, Modifiers::ALT, true));
        assert!(scope_key(Key::B, Modifiers::NONE, true));
        // Not ours: the app's Undo, Select all, plain letters, Alt with the other arrows or with
        // more modifiers.
        assert!(!scope_key(Key::Z, cmd, true));
        assert!(!scope_key(Key::A, cmd, true));
        assert!(!scope_key(Key::S, Modifiers::NONE, true));
        assert!(!scope_key(Key::ArrowLeft, Modifiers::ALT, true));
        assert!(!scope_key(Key::ArrowUp, Modifiers::ALT | Modifiers::SHIFT, true));
        assert!(!scope_key(Key::ArrowUp, Modifiers::ALT | cmd, true));
        assert!(!scope_key(Key::Delete, cmd, true));
        // macOS: Ctrl with the arrows is the system's, not the command key's.
        assert!(!scope_key(Key::ArrowUp, Modifiers { ctrl: true, ..Modifiers::NONE }, true));
        // With the one-key shortcuts off (plan A9-I18): no letter, alone or with Shift; the rest.
        assert!(!scope_key(Key::B, Modifiers::NONE, false) && !scope_key(Key::S, Modifiers::SHIFT, false));
        assert!(scope_key(Key::Delete, Modifiers::NONE, false) && scope_key(Key::ArrowUp, Modifiers::ALT, false));
        assert!(scope_key(Key::Escape, Modifiers::NONE, false) && scope_key(Key::Enter, Modifiers::NONE, false));
        // F6 is not a rail key: `take_f6` takes it.
        assert!(!scope_key(Key::F6, Modifiers::NONE, true));
    }

    /// Each rail tool with a command is registered, without a shortcut of the registry's own (the
    /// key is the panel's), and every `chess.*` command of the rail's kinds is a rail tool's; the
    /// palette shows the panel's key for it.
    #[test]
    fn the_rails_tools_and_their_commands_match() {
        use pdfcraft_engine::commands::{COMMANDS, command};
        for tool in tools() {
            if let Some(id) = tool.command {
                assert!(command(id).is_some(), "{}: {id} is not registered", tool.id);
            }
        }
        let rail = |id: &str| {
            ["chess.tool.", "chess.variation.", "chess.moves.", "chess.nag.", "chess.comment.", "chess.palette.", "chess.source."]
                .iter()
                .any(|p| id.starts_with(p))
        };
        // Copying a line goes to the clipboard, which only the app reaches: its commands are the app's.
        for spec in COMMANDS.iter().filter(|c| rail(c.id) && !c.id.starts_with("chess.moves.copy_")) {
            assert!(is_tool_command(spec.id), "{} runs no rail tool", spec.id);
            assert!(
                spec.shortcut_for(false).is_none() && spec.shortcut_for(true).is_none(),
                "{}: the chess keys are the panel's, not the registry's",
                spec.id
            );
        }
        assert!(!is_tool_command("edit.undo"), "the app's Undo is not the rail's to run");
        assert!(!is_tool_command("chess.window.detach"), "the app runs the chess window's command");
        let ctx = egui::Context::default();
        ctx.set_os(egui::os::OperatingSystem::Nix);
        assert_eq!(command_key(&ctx, "chess.variation.promote_one", true).as_deref(), Some("Ctrl+↑"));
        assert_eq!(command_key(&ctx, "chess.variation.delete", true).as_deref(), Some("Delete"));
        assert_eq!(command_key(&ctx, "chess.variation.up", true).as_deref(), Some("Alt+↑"));
        ctx.set_os(egui::os::OperatingSystem::Mac);
        assert_eq!(command_key(&ctx, "chess.variation.down", true).as_deref(), Some("⌥↓"));
        assert_eq!(command_key(&ctx, "chess.scan", true), None);
        // With the one-key shortcuts off the palette offers no letter that does nothing (A9-I18).
        assert_eq!(command_key(&ctx, "chess.tool.glyph_brush", true).as_deref(), Some("B"));
        assert_eq!(command_key(&ctx, "chess.tool.glyph_brush", false), None);
        assert_eq!(command_key(&ctx, "chess.variation.delete", false).as_deref(), Some("Delete"));
    }

    #[test]
    fn every_rail_tool_has_an_icon_and_its_own_keys() {
        let mut keys = Vec::new();
        for tool in tools() {
            assert!(matches!(tool.kind, Kind::Glyph(_)) || icons::exists(tool.icon), "{}: no icon {}", tool.id, tool.icon);
            for k in tool.keys {
                assert!(!keys.contains(k), "{}: {k:?} is another tool's", tool.id);
                assert!(!NAV_KEYS.iter().any(|(n, _)| n == k) || tool.id == "navigate", "{}: {k:?} moves about", tool.id);
                keys.push(*k);
            }
        }
        for group in groups() {
            assert!(!group.members.is_empty());
            assert!(group.letter.is_none_or(|l| l.name().len() == 1), "a group's key is a letter");
        }
    }
}
