//! Every normal and visual mode key with its name. The key help, the keymap search and the parser all read this table.

use std::sync::LazyLock;

use crate::key::{Code, Key, parse_keys};
use crate::object::{Object, Where};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Move {
    Left,
    Right,
    /// Backspace and Space cross line ends.
    LeftWrap,
    RightWrap,
    Up,
    Down,
    ScreenUp,
    ScreenDown,
    Start,
    FirstChar,
    End,
    LastChar,
    Word(bool),
    WordBack(bool),
    WordEnd(bool),
    WordEndBack(bool),
    GotoLine,
    Top,
    LineDown,
    LineUp,
    LineHere,
    Column,
    /// Of the screen, or of the text.
    Middle(bool),
    Find {
        c: char,
        fwd: bool,
        till: bool,
    },
    FindAgain {
        same: bool,
    },
    Match,
    Paragraph(bool),
    Sentence(bool),
    Unmatched(char),
    ViewTop,
    ViewMiddle,
    ViewBottom,
    SearchNext(bool),
    /// The word under the cursor: forward, whole word.
    Star(bool, bool),
    /// A typed search: the pattern is the current one.
    Typed(bool),
    Mark(char, bool),
    Hunk(bool),
    Diag(bool),
    Conflict(bool),
    Changed(bool),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Op {
    Delete,
    Change,
    Yank,
    Indent,
    Dedent,
    Reindent,
    Lower,
    Upper,
    ToggleCase,
    Format,
    FormatStay,
    Filter,
    Comment,
    Surround,
    Replace,
}

/// Actions that need no text range.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Act {
    Insert,
    InsertLineStart,
    Append,
    AppendLineEnd,
    OpenBelow,
    OpenAbove,
    InsertLast,
    ReplaceMode,
    DeleteChar,
    DeleteCharBack,
    DeleteToEnd,
    ChangeToEnd,
    YankLine,
    SubstituteLine,
    ReplaceChar(char),
    ToggleChar,
    Join,
    JoinRaw,
    Put {
        before: bool,
        end: bool,
        indent: bool,
    },
    Undo,
    Redo,
    Repeat,
    Visual(char),
    Reselect,
    Command,
    Search(bool),
    Record(char),
    Play(char),
    SetMark(char),
    Add(i64),
    Escape,
    ClearSearch,
    HalfPage(bool),
    Page(bool),
    Scroll(bool),
    /// Puts the cursor line at the top, the middle or the bottom.
    View(char),
    SideScroll(i32),
    JumpBack,
    JumpForward,
    OlderChange(bool),
    AltFile,
    FileUnderCursor,
    OpenLink,
    FileInfo,
    Quit {
        save: bool,
    },
    Window(char),
    WindowEqual,
    WindowSize(i32, bool),
    NextTab(bool),
    Pick(&'static str),
    Tree,
    SurroundDelete(char),
    SurroundReplace(char, char),
    RepeatSubstitute,
    AddLine(bool),
    LineDiagnostics,
    DiagnosticList,
    Hover,
    Definition,
    Declaration,
    Implementation,
    TypeDefinition,
    References,
    Rename,
    CodeAction,
    Symbols,
    WorkspaceSymbols,
    InlayHints,
    FormatBuffer,
    Blame,
    BlameFile,
    InlineDiff,
    StageHunk,
    ResetHunk,
    /// Ends a merge conflict: `o` ours, `t` theirs, `b` the base, `a` ours and theirs, `n` nothing.
    Take(char),
    DiffOpen,
    DiffFiles,
    History,
    FileHistory,
    LineHistory,
    Graph,
    Why,
    WhyList,
    WhyPage,
    WhyToggle,
    Database,
    Terminal,
    Projects,
    /// Review of changes: the file is done, a comment on lines, all comments.
    Reviewed,
    Remark,
    CopyRemarks,
    Fold(char),
    /// Visual mode.
    SwapEnds,
    BlockInsert(bool),
    VisualPut,
    Ex(&'static str),
}

#[derive(Clone, Copy)]
pub enum Bind {
    Move(Move),
    /// The next key is part of the motion.
    MoveChar(fn(char) -> Move),
    Op(Op),
    Do(Act),
    DoChar(fn(char) -> Act),
    DoTwo(fn(char, char) -> Act),
    /// `i` or `a` before a text object.
    Object(bool),
}

pub struct Entry {
    /// `n` normal, `v` visual, `o` after an operator.
    pub modes: &'static str,
    pub keys: Vec<Key>,
    pub text: &'static str,
    pub desc: &'static str,
    pub bind: Bind,
}

use Act as A;
use Bind::{Do, DoChar, DoTwo, MoveChar, Object as Obj};
use Move as M;

#[rustfmt::skip]
const TABLE: &[(&str, &str, &str, Bind)] = &[
    ("nvo", "h", "Left", Bind::Move(M::Left)),
    ("nvo", "<Left>", "Left", Bind::Move(M::Left)),
    ("nvo", "<BS>", "Left", Bind::Move(M::LeftWrap)),
    ("nvo", "l", "Right", Bind::Move(M::Right)),
    ("nvo", "<Right>", "Right", Bind::Move(M::Right)),
    ("o", "<Space>", "Right", Bind::Move(M::RightWrap)),
    ("nvo", "j", "Down", Bind::Move(M::Down)),
    ("nvo", "<Down>", "Down", Bind::Move(M::Down)),
    ("nvo", "k", "Up", Bind::Move(M::Up)),
    ("nvo", "<Up>", "Up", Bind::Move(M::Up)),
    ("nvo", "gj", "Down a screen line", Bind::Move(M::ScreenDown)),
    ("nvo", "gk", "Up a screen line", Bind::Move(M::ScreenUp)),
    ("nvo", "0", "Start of the line", Bind::Move(M::Start)),
    ("nvo", "<Home>", "Start of the line", Bind::Move(M::Start)),
    ("nvo", "^", "First character", Bind::Move(M::FirstChar)),
    ("nvo", "$", "End of the line", Bind::Move(M::End)),
    ("nvo", "<End>", "End of the line", Bind::Move(M::End)),
    ("nvo", "g_", "Last character", Bind::Move(M::LastChar)),
    ("nvo", "w", "Next word", Bind::Move(M::Word(false))),
    ("nvo", "W", "Next WORD", Bind::Move(M::Word(true))),
    ("nvo", "b", "Word back", Bind::Move(M::WordBack(false))),
    ("nvo", "B", "WORD back", Bind::Move(M::WordBack(true))),
    ("nvo", "e", "End of the word", Bind::Move(M::WordEnd(false))),
    ("nvo", "E", "End of the WORD", Bind::Move(M::WordEnd(true))),
    ("nvo", "ge", "End of the word before", Bind::Move(M::WordEndBack(false))),
    ("nvo", "gE", "End of the WORD before", Bind::Move(M::WordEndBack(true))),
    ("nvo", "G", "Last line", Bind::Move(M::GotoLine)),
    ("nvo", "gg", "First line", Bind::Move(M::Top)),
    ("nvo", "+", "Next line", Bind::Move(M::LineDown)),
    ("nvo", "<CR>", "Next line", Bind::Move(M::LineDown)),
    ("nvo", "-", "Line before", Bind::Move(M::LineUp)),
    ("nvo", "_", "This line", Bind::Move(M::LineHere)),
    ("nvo", "|", "Column", Bind::Move(M::Column)),
    ("nvo", "gm", "Middle of the screen", Bind::Move(M::Middle(false))),
    ("nvo", "gM", "Middle of the line", Bind::Move(M::Middle(true))),
    ("nvo", "f", "Find a character", MoveChar(|c| M::Find { c, fwd: true, till: false })),
    ("nvo", "F", "Find a character back", MoveChar(|c| M::Find { c, fwd: false, till: false })),
    ("nvo", "t", "Till a character", MoveChar(|c| M::Find { c, fwd: true, till: true })),
    ("nvo", "T", "Till a character back", MoveChar(|c| M::Find { c, fwd: false, till: true })),
    ("nvo", ";", "Find again", Bind::Move(M::FindAgain { same: true })),
    ("nvo", ",", "Find again the other way", Bind::Move(M::FindAgain { same: false })),
    ("nvo", "%", "Matching bracket", Bind::Move(M::Match)),
    ("nvo", "}", "Next blank line", Bind::Move(M::Paragraph(true))),
    ("nvo", "{", "Blank line before", Bind::Move(M::Paragraph(false))),
    ("nvo", ")", "Next sentence", Bind::Move(M::Sentence(true))),
    ("nvo", "(", "Sentence before", Bind::Move(M::Sentence(false))),
    ("nvo", "[(", "The ( around", Bind::Move(M::Unmatched('('))),
    ("nvo", "[{", "The { around", Bind::Move(M::Unmatched('{'))),
    ("nvo", "])", "The ) around", Bind::Move(M::Unmatched(')'))),
    ("nvo", "]}", "The } around", Bind::Move(M::Unmatched('}'))),
    ("nvo", "H", "Top of the window", Bind::Move(M::ViewTop)),
    ("nvo", "M", "Middle of the window", Bind::Move(M::ViewMiddle)),
    ("nvo", "L", "Bottom of the window", Bind::Move(M::ViewBottom)),
    ("nvo", "n", "Next match", Bind::Move(M::SearchNext(true))),
    ("nvo", "N", "Match before", Bind::Move(M::SearchNext(false))),
    ("nvo", "*", "Next use of the word", Bind::Move(M::Star(true, true))),
    ("nvo", "#", "Use of the word before", Bind::Move(M::Star(false, true))),
    ("nvo", "g*", "Next match of the word's text", Bind::Move(M::Star(true, false))),
    ("nvo", "g#", "Match of the word's text before", Bind::Move(M::Star(false, false))),
    ("nvo", "`", "Go to a mark", MoveChar(|c| M::Mark(c, false))),
    ("nvo", "'", "Go to a mark's line", MoveChar(|c| M::Mark(c, true))),
    ("nvo", "]c", "Next git change", Bind::Move(M::Hunk(true))),
    ("nvo", "[c", "Git change before", Bind::Move(M::Hunk(false))),
    ("nvo", "]d", "Next diagnostic", Bind::Move(M::Diag(true))),
    ("nvo", "[d", "Diagnostic before", Bind::Move(M::Diag(false))),
    ("nvo", "]x", "Next merge conflict", Bind::Move(M::Conflict(true))),
    ("nvo", "[x", "Merge conflict before", Bind::Move(M::Conflict(false))),
    ("nvo", "]]", "Next section", Bind::Move(M::Changed(true))),
    ("nvo", "[[", "Section before", Bind::Move(M::Changed(false))),

    ("nv", "d", "Delete", Bind::Op(Op::Delete)),
    ("nv", "c", "Change", Bind::Op(Op::Change)),
    ("nv", "y", "Yank", Bind::Op(Op::Yank)),
    ("nv", ">", "Indent", Bind::Op(Op::Indent)),
    ("nv", "<lt>", "Remove indent", Bind::Op(Op::Dedent)),
    ("nv", "=", "Indent by the code", Bind::Op(Op::Reindent)),
    ("nv", "gu", "Lower case", Bind::Op(Op::Lower)),
    ("nv", "gU", "Upper case", Bind::Op(Op::Upper)),
    ("nv", "g~", "Swap case", Bind::Op(Op::ToggleCase)),
    ("nv", "gq", "Wrap long lines", Bind::Op(Op::Format)),
    ("nv", "gw", "Wrap long lines, cursor stays", Bind::Op(Op::FormatStay)),
    ("nv", "!", "Filter through a command", Bind::Op(Op::Filter)),
    ("nv", "gc", "Comment", Bind::Op(Op::Comment)),
    ("nv", "sa", "Surround: add", Bind::Op(Op::Surround)),
    ("vo", "i", "Inside", Obj(false)),
    ("vo", "a", "Around", Obj(true)),

    ("n", "i", "Insert", Do(A::Insert)),
    ("n", "<Insert>", "Insert", Do(A::Insert)),
    ("n", "I", "Insert at the first character", Do(A::InsertLineStart)),
    ("n", "a", "Append", Do(A::Append)),
    ("n", "A", "Append at the end of the line", Do(A::AppendLineEnd)),
    ("n", "o", "New line below", Do(A::OpenBelow)),
    ("n", "O", "New line above", Do(A::OpenAbove)),
    ("n", "gi", "Insert where you last did", Do(A::InsertLast)),
    ("n", "R", "Replace mode", Do(A::ReplaceMode)),
    ("n", "x", "Delete the character", Do(A::DeleteChar)),
    ("n", "<Del>", "Delete the character", Do(A::DeleteChar)),
    ("n", "X", "Delete the character before", Do(A::DeleteCharBack)),
    ("n", "D", "Delete to the end of the line", Do(A::DeleteToEnd)),
    ("n", "C", "Change to the end of the line", Do(A::ChangeToEnd)),
    ("n", "Y", "Yank to the end of the line", Do(A::YankLine)),
    ("n", "S", "Change the line", Do(A::SubstituteLine)),
    ("nv", "r", "Replace the character", DoChar(A::ReplaceChar)),
    ("n", "~", "Swap the case", Do(A::ToggleChar)),
    ("nv", "J", "Join lines", Do(A::Join)),
    ("nv", "gJ", "Join lines without a space", Do(A::JoinRaw)),
    ("n", "p", "Put after", Do(A::Put { before: false, end: false, indent: false })),
    ("n", "P", "Put before", Do(A::Put { before: true, end: false, indent: false })),
    ("n", "gp", "Put after and go past it", Do(A::Put { before: false, end: true, indent: false })),
    ("n", "gP", "Put before and go past it", Do(A::Put { before: true, end: true, indent: false })),
    ("n", "]p", "Put after with this indent", Do(A::Put { before: false, end: false, indent: true })),
    ("n", "[p", "Put before with this indent", Do(A::Put { before: true, end: false, indent: true })),
    ("n", "u", "Undo", Do(A::Undo)),
    ("n", "<C-r>", "Redo", Do(A::Redo)),
    ("n", ".", "Repeat the last change", Do(A::Repeat)),
    ("n", "&", "Repeat the last :s", Do(A::RepeatSubstitute)),
    ("nv", "v", "Select characters", Do(A::Visual('v'))),
    ("nv", "V", "Select lines", Do(A::Visual('V'))),
    ("nv", "<C-v>", "Select a block", Do(A::Visual('b'))),
    ("n", "gv", "Select the last selection", Do(A::Reselect)),
    ("nv", ":", "Command", Do(A::Command)),
    ("nvo", "/", "Search", Do(A::Search(true))),
    ("nvo", "?", "Search back", Do(A::Search(false))),
    ("n", "q", "Record a macro", DoChar(A::Record)),
    ("n", "@", "Play a macro", DoChar(A::Play)),
    ("nv", "m", "Set a mark", DoChar(A::SetMark)),
    ("nv", "<C-a>", "Add to the number", Do(A::Add(1))),
    ("nv", "<C-x>", "Subtract from the number", Do(A::Add(-1))),
    ("n", "<Esc>", "Clear search highlights", Do(A::ClearSearch)),
    ("v", "<Esc>", "Leave the selection", Do(A::Escape)),
    ("v", "<C-c>", "Leave the selection", Do(A::Escape)),
    ("nv", "<C-d>", "Half a page down", Do(A::HalfPage(true))),
    ("nv", "<C-u>", "Half a page up", Do(A::HalfPage(false))),
    ("nv", "<C-f>", "Page down", Do(A::Page(true))),
    ("nv", "<PageDown>", "Page down", Do(A::Page(true))),
    ("nv", "<C-b>", "Page up", Do(A::Page(false))),
    ("nv", "<PageUp>", "Page up", Do(A::Page(false))),
    ("nv", "<C-e>", "Scroll down", Do(A::Scroll(true))),
    ("nv", "<C-y>", "Scroll up", Do(A::Scroll(false))),
    ("nv", "zz", "This line in the middle", Do(A::View('z'))),
    ("nv", "z.", "This line in the middle", Do(A::View('z'))),
    ("nv", "zt", "This line at the top", Do(A::View('t'))),
    ("nv", "z<CR>", "This line at the top", Do(A::View('t'))),
    ("nv", "zb", "This line at the bottom", Do(A::View('b'))),
    ("nv", "z-", "This line at the bottom", Do(A::View('b'))),
    ("nv", "zl", "Scroll right", Do(A::SideScroll(1))),
    ("nv", "zh", "Scroll left", Do(A::SideScroll(-1))),
    ("nv", "zL", "Scroll right half a window", Do(A::SideScroll(2))),
    ("nv", "zH", "Scroll left half a window", Do(A::SideScroll(-2))),
    ("n", "zo", "Open the fold", Do(A::Fold('o'))),
    ("n", "zc", "Close the fold", Do(A::Fold('c'))),
    ("n", "za", "Open or close the fold", Do(A::Fold('a'))),
    ("n", "zR", "Open all folds", Do(A::Fold('R'))),
    ("n", "zM", "Close all folds", Do(A::Fold('M'))),
    ("n", "<C-o>", "Jump back", Do(A::JumpBack)),
    ("n", "<Tab>", "Jump forward", Do(A::JumpForward)),
    ("n", "<C-i>", "Jump forward", Do(A::JumpForward)),
    ("n", "<C-z>", "Undo", Do(A::Undo)),
    ("n", "g;", "Older change", Do(A::OlderChange(true))),
    ("n", "g,", "Newer change", Do(A::OlderChange(false))),
    ("n", "<C-^>", "The file before", Do(A::AltFile)),
    ("n", "<C-6>", "The file before", Do(A::AltFile)),
    ("n", "gf", "Open the file under the cursor", Do(A::FileUnderCursor)),
    ("nv", "gx", "Open the link under the cursor", Do(A::OpenLink)),
    ("n", "<C-g>", "File name and place", Do(A::FileInfo)),
    ("n", "ZZ", "Save and close", Do(A::Quit { save: true })),
    ("n", "ZQ", "Close without saving", Do(A::Quit { save: false })),
    ("n", "gt", "Next tab", Do(A::NextTab(true))),
    ("n", "gT", "Tab before", Do(A::NextTab(false))),
    ("n", "]<Space>", "Empty line below", Do(A::AddLine(true))),
    ("n", "[<Space>", "Empty line above", Do(A::AddLine(false))),
    ("n", "]b", "Next file", Do(A::Ex("bnext"))),
    ("n", "[b", "File before", Do(A::Ex("bprevious"))),
    ("n", "]q", "Next in the list", Do(A::Ex("cnext"))),
    ("n", "[q", "In the list before", Do(A::Ex("cprevious"))),

    ("n", "<C-h>", "Window to the left", Do(A::Window('h'))),
    ("n", "<C-j>", "Window below", Do(A::Window('j'))),
    ("n", "<C-k>", "Window above", Do(A::Window('k'))),
    ("n", "<C-l>", "Window to the right", Do(A::Window('l'))),
    ("n", "<C-w>h", "Window to the left", Do(A::Window('h'))),
    ("n", "<C-w>j", "Window below", Do(A::Window('j'))),
    ("n", "<C-w>k", "Window above", Do(A::Window('k'))),
    ("n", "<C-w>l", "Window to the right", Do(A::Window('l'))),
    ("n", "<C-w><C-h>", "Window to the left", Do(A::Window('h'))),
    ("n", "<C-w><C-j>", "Window below", Do(A::Window('j'))),
    ("n", "<C-w><C-k>", "Window above", Do(A::Window('k'))),
    ("n", "<C-w><C-l>", "Window to the right", Do(A::Window('l'))),
    ("n", "<C-w>w", "Next window", Do(A::Window('w'))),
    ("n", "<C-w><C-w>", "Next window", Do(A::Window('w'))),
    ("n", "<C-w>p", "The window before", Do(A::Window('p'))),
    ("n", "<C-w>s", "Split below", Do(A::Window('s'))),
    ("n", "<C-w>v", "Split right", Do(A::Window('v'))),
    ("n", "<C-w>c", "Close the window", Do(A::Window('c'))),
    ("n", "<C-w>q", "Close the window", Do(A::Window('q'))),
    ("n", "<C-w>o", "Close the other windows", Do(A::Window('o'))),
    ("n", "<C-w>x", "Swap with the next window", Do(A::Window('x'))),
    ("n", "<C-w>T", "Move the window to a tab", Do(A::Window('T'))),
    ("n", "<C-w>=", "Same size for all", Do(A::WindowEqual)),
    ("n", "<C-w>+", "Taller", Do(A::WindowSize(1, false))),
    ("n", "<C-w>-", "Lower", Do(A::WindowSize(-1, false))),
    ("n", "<C-w><gt>", "Wider", Do(A::WindowSize(1, true))),
    ("n", "<C-w><lt>", "Narrower", Do(A::WindowSize(-1, true))),

    ("n", "sd", "Surround: delete", DoChar(A::SurroundDelete)),
    ("n", "sr", "Surround: replace", DoTwo(A::SurroundReplace)),

    ("v", "o", "Other end of the selection", Do(A::SwapEnds)),
    ("v", "O", "Other end of the selection", Do(A::SwapEnds)),
    ("v", "x", "Delete", Bind::Op(Op::Delete)),
    ("v", "<Del>", "Delete", Bind::Op(Op::Delete)),
    ("v", "X", "Delete the lines", Do(A::DeleteToEnd)),
    ("v", "D", "Delete to the end", Do(A::DeleteToEnd)),
    ("v", "C", "Change to the end", Do(A::ChangeToEnd)),
    ("v", "S", "Change the lines", Do(A::SubstituteLine)),
    ("v", "Y", "Yank the lines", Do(A::YankLine)),
    ("v", "R", "Change the lines", Do(A::SubstituteLine)),
    ("v", "u", "Lower case", Bind::Op(Op::Lower)),
    ("v", "U", "Upper case", Bind::Op(Op::Upper)),
    ("v", "~", "Swap case", Bind::Op(Op::ToggleCase)),
    ("v", "p", "Replace with the yanked text", Do(A::VisualPut)),
    ("v", "P", "Replace with the yanked text", Do(A::VisualPut)),
    ("v", "I", "Insert before the block", Do(A::BlockInsert(false))),
    ("v", "A", "Append after the block", Do(A::BlockInsert(true))),

    ("n", "\\", "File tree", Do(A::Tree)),
    ("n", "<leader><leader>", "Open files", Do(A::Pick("buffers"))),
    ("n", "<leader>/", "Search in this file", Do(A::Pick("lines"))),
    ("n", "<leader>sf", "Search files", Do(A::Pick("files"))),
    ("n", "<leader>sF", "Search all files, also ignored ones", Do(A::Pick("all files"))),
    ("n", "<leader>sg", "Search text", Do(A::Pick("grep"))),
    ("n", "<leader>sG", "Search text in all files", Do(A::Pick("grep all"))),
    ("n", "<leader>s/", "Search text in open files", Do(A::Pick("grep open"))),
    ("n", "<leader>sw", "Search the word under the cursor", Do(A::Pick("word"))),
    ("n", "<leader>se", "Search diagnostics", Do(A::Pick("diagnostics"))),
    ("n", "<leader>sp", "Search projects", Do(A::Projects)),
    ("n", "<leader>r", "Reviewed: mark the file, go to the next", Do(A::Reviewed)),
    ("nv", "<leader>a", "Comment for the agent", Do(A::Remark)),
    ("n", "<leader>y", "Copy the comments for the agent", Do(A::CopyRemarks)),
    ("n", "<leader>sr", "The last search again", Do(A::Pick("resume"))),
    ("n", "<leader>s.", "Search recent files", Do(A::Pick("recent"))),
    ("n", "<leader>sk", "Search keymaps", Do(A::Pick("keymaps"))),
    ("n", "<leader>sh", "Search commands", Do(A::Pick("commands"))),
    ("n", "<leader>ss", "Search the searches", Do(A::Pick("pickers"))),
    ("n", "<leader>sn", "Search Nib's config files", Do(A::Pick("config"))),
    ("n", "<leader>sd", "Search dotfiles", Do(A::Pick("dotfiles"))),
    ("nv", "<leader>f", "Format the file", Do(A::FormatBuffer)),
    ("n", "<leader>e", "Errors on this line", Do(A::LineDiagnostics)),
    ("n", "<leader>b", "Files of the diff on or off", Do(A::DiffFiles)),
    ("n", "<leader>q", "Diagnostics in a list", Do(A::DiagnosticList)),
    ("n", "<leader>D", "Type definition", Do(A::TypeDefinition)),
    ("n", "<leader>ds", "Symbols in this file", Do(A::Symbols)),
    ("n", "<leader>ws", "Symbols in the project", Do(A::WorkspaceSymbols)),
    ("n", "<leader>th", "Inlay hints on or off", Do(A::InlayHints)),
    ("n", "<leader>tt", "Terminal", Do(A::Terminal)),
    ("n", "<leader>tm", "Markdown preview", Do(A::Ex("MarkdownPreviewToggle"))),
    ("n", "<leader>S", "Database (sqlit)", Do(A::Database)),
    ("n", "gd", "Definition", Do(A::Definition)),
    ("n", "gD", "Declaration", Do(A::Declaration)),
    ("n", "gI", "Implementation", Do(A::Implementation)),
    ("n", "gri", "Implementation", Do(A::Implementation)),
    ("n", "grr", "References", Do(A::References)),
    ("n", "grn", "Rename", Do(A::Rename)),
    ("nv", "gra", "Code action", Do(A::CodeAction)),
    ("n", "grt", "Type definition", Do(A::TypeDefinition)),
    ("n", "gO", "Symbols in this file", Do(A::Symbols)),
    ("n", "K", "Documentation", Do(A::Hover)),

    ("n", "<leader>gv", "View the diff", Do(A::DiffOpen)),
    ("n", "<leader>gc", "Commit history", Do(A::History)),
    ("n", "<leader>gf", "History of this file", Do(A::FileHistory)),
    ("v", "<leader>gh", "History of these lines", Do(A::LineHistory)),
    ("n", "<leader>gl", "Git graph", Do(A::Graph)),
    ("n", "<leader>gb", "Blame this line", Do(A::Blame)),
    ("n", "<leader>gB", "Blame the file", Do(A::BlameFile)),
    ("n", "<leader>gi", "Diff in the text", Do(A::InlineDiff)),
    ("nv", "<leader>gs", "Stage the hunk", Do(A::StageHunk)),
    ("nv", "<leader>gr", "Reset the hunk", Do(A::ResetHunk)),
    ("n", "<leader>co", "Take ours", Do(A::Take('o'))),
    ("n", "<leader>ct", "Take theirs", Do(A::Take('t'))),
    ("n", "<leader>cb", "Take the base", Do(A::Take('b'))),
    ("n", "<leader>ca", "Take both sides", Do(A::Take('a'))),
    ("n", "<leader>cn", "Take nothing", Do(A::Take('n'))),
    ("n", "<leader>gw", "Why this hunk", Do(A::Why)),
    ("n", "<leader>go", "All notes of the diff", Do(A::WhyList)),
    ("n", "<leader>ga", "Before and after page", Do(A::WhyPage)),
    ("n", "<leader>gn", "Diff notes on or off", Do(A::WhyToggle)),
];

/// Names of key groups for the key help.
pub const GROUPS: &[(&str, &str)] = &[
    ("<leader>s", "Search"),
    ("<leader>g", "Git"),
    ("<leader>c", "Merge conflict"),
    ("<leader>d", "Document"),
    ("<leader>w", "Workspace"),
    ("<leader>t", "Toggle"),
    ("gr", "Language server"),
];

pub static KEYS: LazyLock<Vec<Entry>> = LazyLock::new(|| {
    TABLE
        .iter()
        .map(|(modes, text, desc, bind)| Entry {
            modes,
            keys: parse_keys(&text.replace("<gt>", ">")),
            text,
            desc,
            bind: *bind,
        })
        .collect()
});

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Target {
    Move(Move),
    Object(Object),
    /// `dd`: whole lines from the cursor.
    Lines,
    /// `d/word<CR>`: waits for the search.
    Search(bool),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum What {
    Move(Move),
    /// In visual mode the target is the selection.
    Op(Op, Option<Target>, Option<char>),
    /// `v` or `V` between an operator and its motion.
    Do(Act),
    /// Grows the selection to a text object.
    Select(Object),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Cmd {
    pub reg: Option<char>,
    pub count: Option<usize>,
    pub what: What,
    /// The character for `sa`.
    pub extra: Option<char>,
}

pub enum Parsed {
    /// More keys are needed. Holds how many keys come before the unfinished part, for the key help.
    More(usize),
    Bad,
    Cmd(Cmd),
}

enum Hit {
    Bind(Bind, usize),
    More,
    None,
}

fn lookup(keys: &[Key], mode: char) -> Hit {
    let mut more = false;
    for e in KEYS.iter().filter(|e| e.modes.contains(mode)) {
        if keys.starts_with(&e.keys) {
            return Hit::Bind(e.bind, e.keys.len());
        }
        more |= e.keys.starts_with(keys);
    }
    if more { Hit::More } else { Hit::None }
}

fn number(keys: &[Key], i: &mut usize) -> Option<usize> {
    let mut n: Option<usize> = None;
    while let Some(d) = keys.get(*i).and_then(|k| k.char()).and_then(|c| c.to_digit(10)) {
        if d == 0 && n.is_none() {
            break;
        }
        n = Some(n.unwrap_or(0).saturating_mul(10).saturating_add(d as usize).min(99_999_999));
        *i += 1;
    }
    n
}

/// The character a key stands for as an argument, like the `x` of `fx`.
fn arg(k: Key) -> Option<char> {
    match k.code {
        Code::Enter => Some('\n'),
        Code::Tab => Some('\t'),
        _ => k.char(),
    }
}

/// Reads the keys typed so far. `mode` is `n` or `v`.
pub fn parse(keys: &[Key], mode: char) -> Parsed {
    let mut i = 0;
    let mut reg = None;
    let mut count = number(keys, &mut i);
    if keys.get(i) == Some(&Key::ch('"')) {
        let Some(k) = keys.get(i + 1) else { return Parsed::More(i) };
        let Some(c) = k.char() else { return Parsed::Bad };
        reg = Some(c);
        i += 2;
        count = match (count, number(keys, &mut i)) {
            (Some(a), Some(b)) => Some(a * b),
            (a, b) => b.or(a),
        };
    }
    if i >= keys.len() {
        return Parsed::More(i);
    }
    let rest = &keys[i..];
    let cmd = |what, extra| Parsed::Cmd(Cmd { reg, count, what, extra });
    let (bind, used) = match lookup(rest, mode) {
        Hit::Bind(b, n) => (b, n),
        Hit::More => return Parsed::More(i),
        Hit::None => return Parsed::Bad,
    };
    let next = keys.get(i + used).copied();
    let op = match bind {
        Bind::Move(m) => return cmd(What::Move(m), None),
        Bind::Do(a) => return cmd(What::Do(a), None),
        Bind::MoveChar(f) => {
            return match next.map(arg) {
                None => Parsed::More(i),
                Some(Some(c)) => cmd(What::Move(f(c)), None),
                Some(None) => Parsed::Bad,
            };
        }
        Bind::DoChar(f) => {
            return match next.map(arg) {
                None => Parsed::More(i),
                Some(Some(c)) => cmd(What::Do(f(c)), None),
                Some(None) => Parsed::Bad,
            };
        }
        Bind::DoTwo(f) => {
            return match (next.map(arg), keys.get(i + used + 1).copied().map(arg)) {
                (None, _) | (Some(Some(_)), None) => Parsed::More(i),
                (Some(Some(a)), Some(Some(b))) => cmd(What::Do(f(a, b)), None),
                _ => Parsed::Bad,
            };
        }
        Bind::Object(around) => {
            return match object(keys, i + used, around) {
                Ok((o, _)) => cmd(What::Select(o), None),
                Err(true) => Parsed::More(i + used),
                Err(false) => Parsed::Bad,
            };
        }
        Bind::Op(op) => op,
    };
    // After the target, `sa` wants the character to put around it.
    let finish = |target: Option<Target>, force: Option<char>, count: Option<usize>, at: usize| {
        if op != Op::Surround {
            return Parsed::Cmd(Cmd { reg, count, what: What::Op(op, target, force), extra: None });
        }
        match keys.get(at).copied().map(arg) {
            None => Parsed::More(at),
            Some(None) => Parsed::Bad,
            c => Parsed::Cmd(Cmd { reg, count, what: What::Op(op, target, force), extra: c.flatten() }),
        }
    };
    if mode == 'v' {
        return finish(None, None, count, i + used);
    }
    let mut j = i + used;
    let mut force = None;
    if let Some(k) = keys.get(j)
        && (matches!(k.char(), Some('v' | 'V')) || k.is_ctrl('v'))
    {
        force = Some(k.char().unwrap_or('b'));
        j += 1;
    }
    let inner = number(keys, &mut j);
    let count = match (count, inner) {
        (Some(a), Some(b)) => Some(a * b),
        (a, b) => a.or(b),
    };
    if j >= keys.len() {
        return Parsed::More(j);
    }
    // `dd`, `gcc`, `guu`, `gUgU`: the operator again means whole lines.
    let own = &keys[i..i + used];
    let tail = &keys[j..];
    if tail == own || (own.len() == 2 && own[0] == Key::ch('g') && tail == &own[1..]) {
        return finish(Some(Target::Lines), force, count, j + tail.len());
    }
    if own.len() == 2 && tail.len() == 1 && own.starts_with(tail) {
        // Can still become `gUgU` or a motion that starts with `g`.
        return Parsed::More(j);
    }
    match lookup(tail, 'o') {
        Hit::More => Parsed::More(j),
        Hit::None => Parsed::Bad,
        Hit::Bind(Bind::Move(m), n) => finish(Some(Target::Move(m)), force, count, j + n),
        Hit::Bind(Bind::MoveChar(f), n) => match keys.get(j + n).copied().map(arg) {
            None => Parsed::More(j),
            Some(None) => Parsed::Bad,
            Some(Some(c)) => finish(Some(Target::Move(f(c))), force, count, j + n + 1),
        },
        Hit::Bind(Bind::Do(A::Search(fwd)), _) => finish(Some(Target::Search(fwd)), force, count, j + 1),
        Hit::Bind(Bind::Object(around), n) => match object(keys, j + n, around) {
            Ok((o, at)) => finish(Some(Target::Object(o)), force, count, at),
            Err(true) => Parsed::More(j + n),
            Err(false) => Parsed::Bad,
        },
        Hit::Bind(..) => Parsed::Bad,
    }
}

/// Reads the keys after `i` or `a`. The error is true when more keys are needed.
fn object(keys: &[Key], mut at: usize, around: bool) -> Result<(Object, usize), bool> {
    let mut place = Where::Here;
    let c = keys.get(at).ok_or(true)?.char().ok_or(false)?;
    if c == 'n' || c == 'l' {
        place = if c == 'n' { Where::Next } else { Where::Last };
        at += 1;
    }
    let kind = keys.get(at).ok_or(true)?.char().ok_or(false)?;
    if !crate::object::KINDS.iter().any(|k| k.0 == kind) {
        return Err(false);
    }
    Ok((Object { around, at: place, kind }, at + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> Option<Cmd> {
        match parse(&parse_keys(s), 'n') {
            Parsed::Cmd(c) => Some(c),
            _ => None,
        }
    }

    #[test]
    fn reads_counts_registers_and_targets() {
        let c = p("2\"a3dw").unwrap();
        assert_eq!((c.reg, c.count), (Some('a'), Some(6)));
        assert_eq!(c.what, What::Op(Op::Delete, Some(Target::Move(Move::Word(false))), None));
        assert_eq!(p("gcc").unwrap().what, What::Op(Op::Comment, Some(Target::Lines), None));
        assert_eq!(p("gUU").unwrap().what, What::Op(Op::Upper, Some(Target::Lines), None));
        assert_eq!(p("saiw)").unwrap().extra, Some(')'));
        assert!(matches!(parse(&parse_keys("<leader>s"), 'n'), Parsed::More(0)));
        assert!(matches!(parse(&parse_keys("dgg"), 'n'), Parsed::Cmd(_)));
        assert!(matches!(parse(&parse_keys("saiw"), 'n'), Parsed::More(_)));
    }

    #[test]
    fn no_key_hides_another() {
        for a in KEYS.iter() {
            for b in KEYS.iter() {
                let same = a.modes.chars().any(|m| b.modes.contains(m));
                if same && a.keys.len() < b.keys.len() {
                    assert!(!b.keys.starts_with(&a.keys), "{} hides {}", a.text, b.text);
                }
            }
        }
    }
}
