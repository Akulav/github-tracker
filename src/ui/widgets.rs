//! Building blocks shared by the pages: a one-line text field, buttons, panels, tags, figures, tooltips.

use gpui::{div, prelude::*, px, rgb, AnyView, App, Context, Div, FocusHandle, FontWeight, Keystroke, SharedString, Stateful, Window};

use super::icons::{icon, Icon};
use super::theme::{Theme, MONO};

/// The app's icon (assets/icon.png), decoded once.
pub fn app_icon() -> std::sync::Arc<gpui::Image> {
    static ICON: std::sync::OnceLock<std::sync::Arc<gpui::Image>> = std::sync::OnceLock::new();
    ICON.get_or_init(|| std::sync::Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Png, include_bytes!("../../assets/icon.png").to_vec())))
        .clone()
}

/// Open a web page (only https:// GitHub pages are ever opened).
pub fn open_url(url: &str) {
    if url.starts_with("https://") {
        let _ = open::that_detached(url);
    }
}

// ---------------------------------------------------------------------------------------------
// Text field
// ---------------------------------------------------------------------------------------------

/// Longest text a field takes (tokens and paths are far shorter).
const MAX_LEN: usize = 512;

/// What a key did to a [`Line`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edit {
    /// Not an editing key: the window may use it.
    Ignored,
    /// The caret or the selection moved.
    Moved,
    Changed,
}

/// One line of text with a caret and a selection (byte offsets, always between characters).
#[derive(Default)]
pub struct Line {
    text: String,
    caret: usize,
    /// The selection's other end.
    anchor: Option<usize>,
}

impl Line {
    fn selection(&self) -> std::ops::Range<usize> {
        let a = self.anchor.unwrap_or(self.caret);
        a.min(self.caret)..a.max(self.caret)
    }

    fn insert(&mut self, s: &str) {
        let sel = self.selection();
        let mut room = MAX_LEN.saturating_sub(self.text.len() - sel.len());
        let fits: String = s
            .chars()
            .take_while(|c| {
                let ok = c.len_utf8() <= room;
                room = room.saturating_sub(c.len_utf8());
                ok
            })
            .collect();
        self.text.replace_range(sel.clone(), &fits);
        self.caret = sel.start + fits.len();
        self.anchor = None;
    }

    fn left(&self, word: bool) -> usize {
        let before = &self.text[..self.caret];
        if word {
            let end = before.trim_end_matches(is_break).len();
            before[..end].rfind(is_break).map(|i| i + 1).unwrap_or(0)
        } else {
            before.char_indices().next_back().map(|(i, _)| i).unwrap_or(0)
        }
    }

    fn right(&self, word: bool) -> usize {
        let after = &self.text[self.caret..];
        let step = if word {
            let start = after.len() - after.trim_start_matches(is_break).len();
            after[start..].find(is_break).map(|i| start + i).unwrap_or(after.len())
        } else {
            after.chars().next().map_or(0, char::len_utf8)
        };
        self.caret + step
    }

    fn move_to(&mut self, to: usize, select: bool) -> Edit {
        self.anchor = if select { self.anchor.or(Some(self.caret)) } else { None };
        self.caret = to;
        Edit::Moved
    }

    fn key(&mut self, k: &Keystroke, paste: Option<String>) -> Edit {
        let cmd = k.modifiers.control || k.modifiers.platform;
        let shift = k.modifiers.shift;
        if let Some(p) = paste {
            let clean: String = p.chars().filter(|c| !c.is_control()).collect();
            self.insert(clean.trim());
            return Edit::Changed;
        }
        if k.modifiers.alt {
            return Edit::Ignored;
        }
        let sel = self.selection();
        match k.key.as_str() {
            "backspace" | "delete" => {
                if sel.is_empty() {
                    let to = if k.key == "delete" { self.right(cmd) } else { self.left(cmd) };
                    if to == self.caret {
                        return Edit::Moved;
                    }
                    self.anchor = Some(to);
                }
                self.insert("");
                Edit::Changed
            }
            "left" if !shift && !sel.is_empty() && !cmd => self.move_to(sel.start, false),
            "right" if !shift && !sel.is_empty() && !cmd => self.move_to(sel.end, false),
            "left" => self.move_to(self.left(cmd), shift),
            "right" => self.move_to(self.right(cmd), shift),
            "home" => self.move_to(0, shift),
            "end" => self.move_to(self.text.len(), shift),
            "a" if cmd => {
                self.anchor = Some(0);
                self.caret = self.text.len();
                Edit::Moved
            }
            _ => match k.key_char.as_ref().filter(|_| !cmd) {
                Some(ch) if !ch.chars().any(char::is_control) => {
                    self.insert(ch);
                    Edit::Changed
                }
                _ => Edit::Ignored,
            },
        }
    }
}

fn is_break(c: char) -> bool {
    c.is_whitespace() || matches!(c, '/' | '\\' | '-' | '_' | '.')
}

/// A one-line text field.
pub struct Field {
    line: Line,
    pub focus: FocusHandle,
    pub hint: &'static str,
    pub secret: bool,
}

impl Field {
    pub fn new<T: 'static>(cx: &mut Context<T>, hint: &'static str, secret: bool) -> Self {
        Self { line: Line::default(), focus: cx.focus_handle(), hint, secret }
    }

    pub fn with_text<T: 'static>(cx: &mut Context<T>, text: String, hint: &'static str) -> Self {
        let caret = text.len();
        Self { line: Line { text, caret, anchor: None }, focus: cx.focus_handle(), hint, secret: false }
    }

    pub fn text(&self) -> &str {
        &self.line.text
    }

    pub fn clear(&mut self) {
        self.line = Line::default();
    }

    pub fn select_all(&mut self) {
        self.line.anchor = Some(0);
        self.line.caret = self.line.text.len();
    }

    /// Apply a key. Ctrl+V (and Ctrl+C / Ctrl+X, except in a secret field) go through the clipboard.
    pub fn key(&mut self, k: &Keystroke, cx: &mut App) -> Edit {
        let cmd = k.modifiers.control || k.modifiers.platform;
        match k.key.as_str() {
            "v" if cmd => match cx.read_from_clipboard().and_then(|c| c.text()) {
                Some(p) => self.line.key(k, Some(p)),
                None => Edit::Moved,
            },
            "c" | "x" if cmd => {
                let sel = self.line.selection();
                if self.secret || sel.is_empty() {
                    return Edit::Moved;
                }
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(self.line.text[sel].to_string()));
                if k.key == "x" {
                    self.line.insert("");
                    return Edit::Changed;
                }
                Edit::Moved
            }
            _ => self.line.key(k, None),
        }
    }

    /// The text with its caret and selection, without a frame around it.
    pub fn render_text(&self, t: Theme, window: &Window) -> Div {
        let focused = self.focus.is_focused(window);
        let caret = || div().w(px(1.5)).h(px(16.)).mx(px(-0.75)).flex_none().bg(t.accent);
        let row = div().flex().flex_1().min_w(px(0.)).items_center().whitespace_nowrap().overflow_hidden().pl(px(1.));
        if self.line.text.is_empty() {
            return row.text_color(t.text3).when(focused, |d| d.child(caret())).child(self.hint);
        }
        let shown = |s: &str| if self.secret { "•".repeat(s.chars().count()) } else { s.to_string() };
        let sel = if focused { self.line.selection() } else { 0..0 };
        let text = &self.line.text;
        let row = row.text_color(t.text).when(self.secret, |d| d.font_family(MONO));
        if !sel.is_empty() {
            return row.child(shown(&text[..sel.start])).child(div().bg(t.accent_soft).child(shown(&text[sel.clone()]))).child(shown(&text[sel.end..]));
        }
        let (before, after) = text.split_at(self.line.caret);
        // (at the end of a long text its end is what matters: keep the caret in view)
        let long = after.is_empty() && before.chars().count() > 44;
        row.when(long, |d| d.justify_end()).child(shown(before)).when(focused, |d| d.child(caret())).child(shown(after))
    }

    pub fn render(&self, id: &'static str, lead: Option<Icon>, t: Theme, window: &Window) -> Stateful<Div> {
        let focused = self.focus.is_focused(window);
        let focus = self.focus.clone();
        div()
            .id(id)
            .track_focus(&self.focus)
            .on_mouse_down(gpui::MouseButton::Left, move |_, window, _| window.focus(&focus))
            .h(px(28.))
            .px(px(8.))
            .flex()
            .items_center()
            .gap(px(6.))
            .rounded(px(6.))
            .bg(t.surface)
            .border_1()
            .border_color(if focused { t.accent } else { t.line2 })
            .cursor_text()
            .text_size(px(12.5))
            .children(lead.map(|i| icon(i, 14., t.text3)))
            .child(self.render_text(t, window))
    }
}

// ---------------------------------------------------------------------------------------------
// Buttons
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Primary,
    Secondary,
    Ghost,
    Danger,
}

pub fn button(id: impl Into<gpui::ElementId>, label: impl Into<SharedString>, kind: Kind, enabled: bool, t: Theme) -> Stateful<Div> {
    button_with(id, None, label, kind, enabled, t)
}

pub fn button_with(id: impl Into<gpui::ElementId>, lead: Option<Icon>, label: impl Into<SharedString>, kind: Kind, enabled: bool, t: Theme) -> Stateful<Div> {
    let color = match kind {
        Kind::Primary => t.on_accent,
        Kind::Secondary => t.text,
        Kind::Ghost => t.text2,
        Kind::Danger => t.bad,
    };
    let b = div()
        .id(id.into())
        .h(px(26.))
        .px(px(10.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .rounded(px(6.))
        .border_1()
        .border_color(if kind == Kind::Secondary || kind == Kind::Danger { t.line2 } else { gpui::rgba(0) })
        .text_size(px(12.5))
        .font_weight(FontWeight::MEDIUM)
        .text_color(color)
        .whitespace_nowrap()
        .when(kind == Kind::Primary, |b| b.bg(t.accent))
        .children(lead.map(|i| icon(i, 14., color)))
        .child(label.into());
    if !enabled {
        return b.opacity(0.45);
    }
    let hover = t.surface2;
    b.cursor_pointer()
        .when(kind == Kind::Primary, |b| b.hover(|s| s.opacity(0.9)))
        .when(kind != Kind::Primary, move |b| b.hover(move |s| s.bg(hover)))
        .active(|s| s.opacity(0.75))
}

/// A square button with only an icon; it needs a tooltip.
pub fn icon_button(id: impl Into<gpui::ElementId>, i: Icon, enabled: bool, t: Theme) -> Stateful<Div> {
    let hover = t.surface3;
    div()
        .id(id.into())
        .size(px(24.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(5.))
        .child(icon(i, 15., t.text2))
        .when(enabled, move |d| d.cursor_pointer().hover(move |s| s.bg(hover)))
        .when(!enabled, |d| d.opacity(0.45))
}

pub fn checkbox(t: Theme, on: bool) -> Div {
    div()
        .size(px(14.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(3.))
        .border_1()
        .border_color(if on { t.accent } else { t.line2 })
        .when(on, |d| d.bg(t.accent).child(icon(Icon::Check, 11., t.on_accent)))
}

/// A key, as printed on it.
pub fn kbd(t: Theme, key: impl Into<SharedString>) -> Div {
    div().flex_none().px(px(4.)).rounded(px(4.)).border_1().border_color(t.line2).text_size(px(10.5)).text_color(t.text3).whitespace_nowrap().child(key.into())
}

/// Text cut with an ellipsis. (GPUI's own `truncate()` keeps the size it measured before the width was
/// known, so in a flex row it cuts without the ellipsis; a one-line clamp is measured again.)
pub trait OneLine: Styled + Sized {
    fn one_line(self) -> Self {
        self.whitespace_normal().text_ellipsis().line_clamp(1)
    }
}
impl<E: Styled> OneLine for E {}

// ---------------------------------------------------------------------------------------------
// Surfaces and labels
// ---------------------------------------------------------------------------------------------

/// A floating surface: dialogs, the sign-in and install boxes.
pub fn card(t: Theme) -> Div {
    div().flex().flex_col().gap(px(12.)).p(px(18.)).rounded(px(10.)).bg(t.surface).border_1().border_color(t.line2)
}

/// A page's top bar: its title and a note; add `spacer()` and actions after it.
pub fn page_bar(t: Theme, title: impl Into<SharedString>, note: impl Into<SharedString>) -> Div {
    bar(t)
        .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).child(title.into()))
        .child(div().min_w(px(0.)).one_line().text_size(px(12.)).text_color(t.text3).child(note.into()))
}

pub fn bar(t: Theme) -> Div {
    div().h(px(44.)).flex_none().w_full().px(px(16.)).flex().items_center().gap(px(8.)).border_b_1().border_color(t.line)
}

pub fn spacer() -> Div {
    div().flex_1()
}

/// A bordered block of a page: a one-line head (title, note on the right) and what `body` holds.
pub fn panel(t: Theme, title: impl Into<SharedString>, note: impl Into<SharedString>, body: Div) -> Div {
    panel_frame(t).child(panel_head(t, title, note)).child(body.flex_1().p(px(12.)))
}

/// A panel whose rows run edge to edge.
pub fn list_panel(t: Theme, title: impl Into<SharedString>, note: impl Into<SharedString>, rows: Div) -> Div {
    panel_frame(t).child(panel_head(t, title, note)).child(rows.p(px(4.)))
}

pub fn panel_frame(t: Theme) -> Div {
    div().flex().flex_col().flex_1().rounded(px(8.)).bg(t.surface).border_1().border_color(t.line).overflow_hidden()
}

pub fn panel_head(t: Theme, title: impl Into<SharedString>, note: impl Into<SharedString>) -> Div {
    div()
        .h(px(32.))
        .flex_none()
        .px(px(12.))
        .flex()
        .items_center()
        .gap(px(12.))
        .border_b_1()
        .border_color(t.line)
        .child(div().flex_none().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).child(title.into()))
        .child(div().flex_1().min_w(px(0.)).one_line().text_right().text_size(px(11.5)).text_color(t.text3).child(note.into()))
}

pub fn muted(t: Theme, text: impl Into<SharedString>) -> Div {
    div().text_size(px(12.)).text_color(t.text3).child(text.into())
}

/// A small label in its colour.
pub fn tag(t: Theme, text: impl Into<SharedString>, color: gpui::Rgba) -> Div {
    tag_with(t, None, text, color)
}

pub fn tag_with(t: Theme, lead: Option<Icon>, text: impl Into<SharedString>, color: gpui::Rgba) -> Div {
    let mut soft = color;
    soft.a = if t.dark { 0.15 } else { 0.10 };
    div().flex().flex_none().items_center().h(px(18.)).px(px(6.)).rounded(px(4.)).bg(soft).text_color(color).text_size(px(11.)).whitespace_nowrap().gap(px(4.)).children(lead.map(|i| icon(i, 12., color))).child(text.into())
}

pub fn dot(color: impl Into<gpui::Hsla>, size: f32) -> Div {
    div().size(px(size)).flex_none().rounded(px(size / 2.)).bg(color.into())
}

/// Key figures side by side in one strip: (label, value, note, the value's colour).
pub fn stat_strip(t: Theme, stats: Vec<(&'static str, String, String, gpui::Rgba)>) -> Div {
    div().flex().rounded(px(8.)).bg(t.surface).border_1().border_color(t.line).children(stats.into_iter().enumerate().map(|(i, (label, value, note, color))| {
        div()
            .flex_1()
            .min_w(px(0.))
            .px(px(14.))
            .py(px(10.))
            .when(i > 0, |d| d.border_l_1().border_color(t.line))
            .child(div().text_size(px(11.5)).text_color(t.text3).one_line().child(label))
            .child(div().text_size(px(20.)).font_weight(FontWeight::SEMIBOLD).text_color(color).one_line().child(value))
            .child(div().text_size(px(11.5)).text_color(t.text3).one_line().child(note))
    }))
}

/// A number with what it counts and a note, for the figures beside a chart.
pub fn figure(t: Theme, value: String, unit: &str, note: String) -> Div {
    div()
        .flex()
        .flex_col()
        .min_w(px(0.))
        .pl(px(10.))
        .border_l_1()
        .border_color(t.line2)
        .child(
            div()
                .flex()
                .items_baseline()
                .gap(px(5.))
                .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(value))
                .child(div().text_size(px(11.5)).text_color(t.text2).whitespace_nowrap().child(unit.to_string())),
        )
        .child(div().text_size(px(11.)).text_color(t.text3).one_line().child(note))
}

pub fn empty_state(t: Theme, title: &str, body: &str) -> Div {
    div()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(4.))
        .py(px(64.))
        .child(div().font_weight(FontWeight::SEMIBOLD).child(title.to_string()))
        .child(div().text_size(px(12.5)).text_color(t.text3).max_w(px(420.)).text_center().child(body.to_string()))
}

// ---------------------------------------------------------------------------------------------
// Tooltip
// ---------------------------------------------------------------------------------------------

pub struct Tip {
    lines: Vec<String>,
    dark: bool,
}

impl Render for Tip {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let (bg, fg, border) = if self.dark { (rgb(0x27292e), rgb(0xeceded), gpui::rgba(0xffffff24)) } else { (rgb(0xffffff), rgb(0x16181c), gpui::rgba(0x1418202b)) };
        div()
            .flex()
            .flex_col()
            .max_w(px(420.))
            .px(px(8.))
            .py(px(5.))
            .rounded(px(6.))
            .bg(bg)
            .border_1()
            .border_color(border)
            .text_color(fg)
            .text_size(px(11.5))
            .font_family(super::theme::FONT)
            .children(self.lines.iter().enumerate().map(|(i, l)| div().when(i == 0, |d| d.font_weight(FontWeight::SEMIBOLD)).child(l.clone())))
    }
}

/// A tooltip builder for `.tooltip(...)`: its first line bold.
pub fn tip(lines: Vec<String>, dark: bool) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    move |_, cx| cx.new(|_| Tip { lines: lines.clone(), dark }).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(l: &mut Line, k: &str, ch: Option<&str>, ctrl: bool, shift: bool) -> Edit {
        l.key(&Keystroke { modifiers: gpui::Modifiers { control: ctrl, shift, ..Default::default() }, key: k.into(), key_char: ch.map(str::to_string) }, None)
    }

    fn line(s: &str) -> Line {
        Line { text: s.into(), caret: s.len(), anchor: None }
    }

    #[test]
    fn typing_and_pasting() {
        let mut l = Line::default();
        assert_eq!(press(&mut l, "a", Some("a"), false, false), Edit::Changed);
        assert_eq!(press(&mut l, "é", Some("é"), false, false), Edit::Changed);
        assert_eq!(l.text, "aé");
        press(&mut l, "backspace", None, false, false);
        assert_eq!(l.text, "a");
        let v = Keystroke { modifiers: gpui::Modifiers { control: true, ..Default::default() }, key: "v".into(), key_char: None };
        l.key(&v, Some("  ghp_x\n".into()));
        assert_eq!(l.text, "aghp_x");
        assert_eq!(press(&mut l, "r", None, true, false), Edit::Ignored, "Ctrl+R isn't typing");
        assert_eq!(press(&mut l, "down", None, false, false), Edit::Ignored);
        l.key(&v, Some("é".repeat(MAX_LEN)));
        assert!(l.text.len() <= MAX_LEN && l.text.len() > MAX_LEN - 2, "a huge paste is cut between characters");
    }

    #[test]
    fn caret_and_words() {
        let mut l = line("foo bar/baz");
        press(&mut l, "backspace", None, true, false);
        assert_eq!(l.text, "foo bar/");
        press(&mut l, "left", None, true, false);
        assert_eq!(l.caret, 4);
        press(&mut l, "x", Some("x"), false, false);
        assert_eq!(l.text, "foo xbar/");
        press(&mut l, "home", None, false, false);
        press(&mut l, "delete", None, false, false);
        assert_eq!((l.text.as_str(), l.caret), ("oo xbar/", 0));
        assert_eq!(press(&mut l, "backspace", None, false, false), Edit::Moved, "nothing before the caret");
        press(&mut l, "right", None, true, false);
        assert_eq!(l.caret, 2);
    }

    #[test]
    fn selecting_replaces() {
        let mut l = line("héllo");
        press(&mut l, "a", None, true, false);
        assert_eq!((l.selection(), l.text.as_str()), (0..6, "héllo"), "Ctrl+A selects, it doesn't clear");
        press(&mut l, "x", Some("x"), false, false);
        assert_eq!(l.text, "x");
        let mut l = line("héllo");
        for _ in 0..4 {
            press(&mut l, "left", None, false, true);
        }
        assert_eq!(l.selection(), 1..6);
        press(&mut l, "backspace", None, false, false);
        assert_eq!((l.text.as_str(), l.caret), ("h", 1));
    }
}
