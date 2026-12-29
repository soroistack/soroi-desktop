//! Runs keys on a text and compares the result with what Neovim gives.

use std::path::PathBuf;

use crate::editor::{Editor, Mode, Tx};
use crate::key::parse_keys;
use crate::settings::Settings;

fn editor() -> Editor {
    let (to, _rx) = std::sync::mpsc::channel();
    let tx = Tx { to, window: Default::default() };
    let settings = Settings { autosave: false, blame: false, ..Settings::default() };
    Editor::new((100, 40), settings, PathBuf::from("/"), tx)
}

/// The text after the keys, with `|` at the cursor.
fn run(text: &str, keys: &str) -> String {
    let mut ed = editor();
    let id = ed.buf_id();
    let at = text.find('|').expect("the text has a cursor");
    let plain = text.replacen('|', "", 1);
    let lines: Vec<String> = plain.split('\n').map(String::from).collect();
    ed.set_text(id, &lines);
    ed.buf_mut().undo = Default::default();
    let line = plain[..at].matches('\n').count();
    let col = at - plain[..at].rfind('\n').map_or(0, |i| i + 1);
    ed.set_cur(crate::text::pos(line, col));
    ed.fix_cursors();
    let c = ed.cur();
    ed.set_cur(c);
    for k in parse_keys(keys) {
        ed.key(k);
    }
    if ed.mode != Mode::Normal {
        ed.key(crate::key::Key::ESC);
    }
    let c = ed.cur();
    let mut lines = ed.buf().text.lines.clone();
    lines[c.line].insert(c.col, '|');
    lines.join("\n")
}

const CODE: &str = "one |two(a, b) three\n  if x { y(1); }\n\nlast";
const TEXT: &str = "|a = [1, 22, -3]\n\nb \"c d\" e.\n  \tf";

/// What Neovim 0.12 gives for the same keys.
#[rustfmt::skip]
const CASES: &[(&str, &str, &str)] = &[
    (CODE, "d3w", "one |, b) three\n  if x { y(1); }\n\nlast"),
    (CODE, "dw", "one |(a, b) three\n  if x { y(1); }\n\nlast"),
    (TEXT, "dw", "|= [1, 22, -3]\n\nb \"c d\" e.\n  \tf"),
    (CODE, "cwX<Esc>w.", "one X|Xa, b) three\n  if x { y(1); }\n\nlast"),
    (CODE, "ciwfoo<Esc>w.", "one foofo|oa, b) three\n  if x { y(1); }\n\nlast"),
    (CODE, "di(", "one two(|) three\n  if x { y(1); }\n\nlast"),
    (CODE, "ca(X<Esc>", "one two|X three\n  if x { y(1); }\n\nlast"),
    (CODE, "daa", "one two(| b) three\n  if x { y(1); }\n\nlast"),
    (CODE, "cia1<Esc>", "one two(|1, b) three\n  if x { y(1); }\n\nlast"),
    (TEXT, "cia1<Esc>", "a = [|1, 22, -3]\n\nb \"c d\" e.\n  \tf"),
    (CODE, "dap", "las|t"),
    (TEXT, "dap", "|b \"c d\" e.\n  \tf"),
    (CODE, "yyjp", "one two(a, b) three\n  if x { y(1); }\n|one two(a, b) three\n\nlast"),
    (CODE, "ddkP", "|one two(a, b) three\n  if x { y(1); }\n\nlast"),
    (CODE, "yiwjviwp", "one two(a, b) three\n  iftw|ox { y(1); }\n\nlast"),
    (CODE, "xp", "one w|to(a, b) three\n  if x { y(1); }\n\nlast"),
    (CODE, "2J", "one two(a, b) three| if x { y(1); }\n\nlast"),
    (CODE, "gJ", "one two(a, b) three|  if x { y(1); }\n\nlast"),
    (CODE, "vjd", "one |x { y(1); }\n\nlast"),
    (CODE, "Vj>.", "    |one two(a, b) three\n      if x { y(1); }\n\nlast"),
    (CODE, "<C-v>jIab<Esc>", "one |abtwo(a, b) three\n  ifab x { y(1); }\n\nlast"),
    (CODE, "<C-v>j$Ax<Esc>", "one |two(a, b) threex\n  if x { y(1); }x\n\nlast"),
    (TEXT, "<C-v>j$Ax<Esc>", "|a = [1, 22, -3]x\nx\nb \"c d\" e.\n  \tf"),
    (CODE, "<C-v>jcab<Esc>", "one a|bwo(a, b) three\n  ifabx { y(1); }\n\nlast"),
    (CODE, "A!<Esc>u", "one two(a, b) thre|e\n  if x { y(1); }\n\nlast"),
    (CODE, "3xu.", "one |(a, b) three\n  if x { y(1); }\n\nlast"),
    (CODE, "qaA!<Esc>jq2@au", "one two(a, b) three!\n  if x { y(1); |}\n\nlast"),
    (CODE, "A(1<Esc>", "one two(a, b) three(|1)\n  if x { y(1); }\n\nlast"),
    (TEXT, "A(1<Esc>", "a = [1, 22, -3](|1)\n\nb \"c d\" e.\n  \tf"),
    (CODE, "i12<Left>3<Esc>.", "one 1|332two(a, b) three\n  if x { y(1); }\n\nlast"),
    (CODE, "A1<C-o>02<Esc>", "|2one two(a, b) three1\n  if x { y(1); }\n\nlast"),
    (CODE, "i<C-v>65<Esc>", "one |Atwo(a, b) three\n  if x { y(1); }\n\nlast"),
    (CODE, "gUiw", "one |TWO(a, b) three\n  if x { y(1); }\n\nlast"),
    (TEXT, "gUiw", "|A = [1, 22, -3]\n\nb \"c d\" e.\n  \tf"),
    (CODE, "g~~", "|ONE TWO(A, B) THREE\n  if x { y(1); }\n\nlast"),
    (CODE, "gqip", "|one two(a, b) three if x { y(1); }\n\nlast"),
    (CODE, "saiw)", "one (|two)(a, b) three\n  if x { y(1); }\n\nlast"),
    (CODE, "dfe;", "one |e\n  if x { y(1); }\n\nlast"),
    (CODE, "dt(", "one |(a, b) three\n  if x { y(1); }\n\nlast"),
    (CODE, "d)", "one| \n\nlast"),
    (CODE, "d}", "one| \n\nlast"),
    (CODE, "d%", "one | three\n  if x { y(1); }\n\nlast"),
    (CODE, "5G$x", "one two(a, b) three\n  if x { y(1); }\n\nla|s"),
    (CODE, "ma2jd`a", "one| \n\nlast"),
    (CODE, ":%s/\\(\\w\\)(/\\1 (/<CR>", "one two (a, b) three\n  |if x { y (1); }\n\nlast"),
    (CODE, ":g/x/s/y/z/<CR>u", "one two(a, b) three\n|  if x { y(1); }\n\nlast"),
    (CODE, ":2m0<CR>", "  if| x { y(1); }\none two(a, b) three\n\nlast"),
    (CODE, ":1,2norm Az<CR>u", "one two(a, b) thre|e\n  if x { y(1); }\n\nlast"),
    (CODE, ":v/e/d<CR>", "|one two(a, b) three"),
    (CODE, "\"ayw\"Ayw\"ap", "one ttwotw|owo(a, b) three\n  if x { y(1); }\n\nlast"),
    (CODE, "dd\"ap", "  if| x { y(1); }\n\nlast"),
    (CODE, "xxg;x", "one |(a, b) three\n  if x { y(1); }\n\nlast"),
    (CODE, "/x/e<CR>x", "one two(a, b) three\n  if | { y(1); }\n\nlast"),
    (CODE, "d/ee/e<CR>", "one| \n  if x { y(1); }\n\nlast"),
    (CODE, "/last/-1<CR>dd", "one two(a, b) three\n  if x { y(1); }\n|last"),
    ("|ab ab ab", "/ab/e<CR>nx", "ab a| ab"),
    ("|ab ab ab", "/ab/e<CR>nNx", "a| ab ab"),
    ("|ab ab ab", "/ab/s+1<CR>nx", "ab a| ab"),
    ("ab|c(", "vafd", "ab|("),
    ("ab|ë", "i<C-t>x<C-w>y<Esc>", "  ab|yë"),
];

#[test]
fn the_cursor_changes_only_when_an_operator_waits_for_a_while() {
    use crate::grid::Shape;
    let later = |keys: &str| {
        let mut ed = editor();
        parse_keys(keys).into_iter().for_each(|k| ed.key(k));
        assert_eq!(ed.cursor_shape(), Shape::Block, "{keys}");
        ed.pending_since -= std::time::Duration::from_secs(1);
        ed.cursor_shape()
    };
    assert_eq!((later("g"), later("2"), later("d")), (Shape::Block, Shape::Block, Shape::Underline));
}

#[test]
fn a_new_tag_name_goes_to_the_other_tag_too() {
    let run = |keys: &str| {
        let mut ed = editor();
        ed.command("setf html");
        let id = ed.buf_id();
        ed.set_text(id, &["<div a><div>x</div>".into(), "</div>".into()]);
        ed.buf_mut().commit();
        ed.set_cur(crate::text::pos(0, 1));
        parse_keys(keys).into_iter().for_each(|k| ed.key(k));
        ed.buf().text.lines.join("\n")
    };
    assert_eq!(run("cwmain<Esc>"), "<main a><div>x</div>\n</main>");
    assert_eq!(run("cwmain<Esc>u"), "<div a><div>x</div>\n</div>");
    assert_eq!(run("7lcwb<Esc>"), "<div a><b>x</b>\n</div>");
    assert_eq!(run("jlcwb<Esc>"), "<b a><div>x</div>\n</b>");
    assert_eq!(run("6li<lt>b<Esc>"), "<div a><b<div>x</div>\n</div>");
}

#[test]
fn text_that_is_still_typed_is_saved_when_the_window_goes() {
    let f = std::env::temp_dir().join(format!("nib-typed-{}.txt", std::process::id()));
    std::fs::write(&f, "one\n").unwrap();
    let mut ed = editor();
    ed.settings.autosave = true;
    ed.open(&f);
    parse_keys("onew").into_iter().for_each(|k| ed.key(k));
    ed.autosave(ed.buf_id());
    let got = std::fs::read_to_string(&f).unwrap();
    std::fs::remove_file(&f).unwrap();
    assert_eq!(got, "one\nnew\n");
}

#[test]
fn a_merge_conflict_ends_with_the_chosen_side() {
    let run = |keys: &str| {
        let mut ed = editor();
        let id = ed.buf_id();
        let text = "a\n<<<<<<< HEAD\nours\n||||||| 1\nbase\n=======\ntheirs\n>>>>>>> b\nz";
        ed.set_text(id, &text.split('\n').map(String::from).collect::<Vec<_>>());
        ed.buf_mut().unmerged = true;
        parse_keys(keys).into_iter().for_each(|k| ed.key(k));
        ed.buf().text.lines.join(" ")
    };
    assert_eq!(run("]x<leader>co"), "a ours z");
    assert_eq!(run("]x<leader>ct"), "a theirs z");
    assert_eq!(run("]x<leader>cb"), "a base z");
    assert_eq!(run("]x<leader>ca"), "a ours theirs z");
    assert_eq!(run("]x<leader>cn"), "a z");
}

#[test]
fn keys_do_what_they_do_in_neovim() {
    for (text, keys, want) in CASES {
        assert_eq!(run(text, keys), *want, "{keys} on {text:?}");
    }
}

#[test]
fn draws_in_a_window_of_any_size() {
    for keys in ["", "<Space>sk", "<Space>ss", "<Space>", ":help<CR>", ":vs<CR>:sp<CR>\\", ":tabnew<CR>", ":s", "/wo"] {
        let mut ed = editor();
        let id = ed.buf_id();
        ed.set_text(id, &["a long line with words ".repeat(9), "\tb".into()]);
        for k in parse_keys(keys) {
            ed.key(k);
        }
        for w in 1..70 {
            for h in 1..16 {
                ed.size = (w, h);
                ed.layout();
                ed.scroll_to_cursor();
                for w in ed.tabs[ed.tab].windows() {
                    ed.pane(w, 2, 2);
                }
            }
        }
    }
}
