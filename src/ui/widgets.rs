//! Building blocks shared by the pages: a one-line text field, buttons, cards, chips, tiles, tooltips.

use gpui::{
    div, linear_color_stop, linear_gradient, prelude::*, px, rgb, AnyView, App, Context, Div, FocusHandle, FontWeight, Keystroke,
    SharedString, Stateful, Window,
};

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

/// One line of text: typing, Backspace, Ctrl+Backspace (a word), Ctrl+V, Ctrl+A clears.
pub struct Field {
    pub text: String,
    pub focus: FocusHandle,
    pub hint: &'static str,
    pub secret: bool,
}

impl Field {
    pub fn new<T: 'static>(cx: &mut Context<T>, hint: &'static str, secret: bool) -> Self {
        Self { text: String::new(), focus: cx.focus_handle(), hint, secret }
    }

    pub fn with_text<T: 'static>(cx: &mut Context<T>, text: String, hint: &'static str) -> Self {
        Self { text, focus: cx.focus_handle(), hint, secret: false }
    }

    /// Apply a key; true when it changed the text (or was a typing key the field owns).
    pub fn key(&mut self, k: &Keystroke, paste: Option<String>) -> bool {
        edit(&mut self.text, k, paste)
    }

    pub fn render(&self, id: &'static str, t: Theme, window: &Window) -> Stateful<Div> {
        let focused = self.focus.is_focused(window);
        let shown = if self.text.is_empty() {
            self.hint.to_string()
        } else if self.secret {
            "•".repeat(self.text.chars().count().min(48))
        } else {
            self.text.clone()
        };
        let focus = self.focus.clone();
        div()
            .id(id)
            .track_focus(&self.focus)
            .on_mouse_down(gpui::MouseButton::Left, move |_, window, _| window.focus(&focus))
            .h(px(36.))
            .px(px(12.))
            .flex()
            .items_center()
            .overflow_hidden()
            .rounded(px(10.))
            .bg(t.surface)
            .border_1()
            .border_color(if focused { t.brand_a } else { t.line2 })
            .cursor_text()
            .text_size(px(13.5))
            .text_color(if self.text.is_empty() { t.text3 } else { t.text })
            .when(self.secret && !self.text.is_empty(), |d| d.font_family(MONO))
            .child(div().whitespace_nowrap().child(shown))
            .when(focused, |d| d.child(div().w(px(1.5)).h(px(18.)).ml(px(1.)).bg(t.brand_a)))
    }
}

fn edit(text: &mut String, k: &Keystroke, paste: Option<String>) -> bool {
    let cmd = k.modifiers.control || k.modifiers.platform;
    if let Some(p) = paste {
        let clean: String = p.chars().filter(|c| !c.is_control()).collect();
        text.push_str(clean.trim());
        return true;
    }
    match k.key.as_str() {
        "backspace" if cmd => {
            let cut = text.trim_end().rfind(|c: char| c.is_whitespace() || c == '/').map(|i| i + 1).unwrap_or(0);
            text.truncate(cut);
            true
        }
        "backspace" => text.pop().is_some(),
        "a" if cmd => {
            text.clear();
            true
        }
        _ => match k.key_char.as_ref().filter(|_| !cmd) {
            Some(ch) if !ch.chars().any(char::is_control) && text.len() < 512 => {
                text.push_str(ch);
                true
            }
            _ => false,
        },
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
    let b = div()
        .id(id.into())
        .h(px(34.))
        .px(px(14.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .rounded(px(10.))
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .whitespace_nowrap()
        .child(label.into());
    let b = match kind {
        Kind::Primary => b
            .bg(linear_gradient(135., linear_color_stop(t.brand_a, 0.), linear_color_stop(t.brand_b, 1.)))
            .text_color(rgb(0xffffff)),
        Kind::Secondary => b.bg(t.surface2).border_1().border_color(t.line2).text_color(t.text),
        Kind::Ghost => b.text_color(t.text2),
        Kind::Danger => b.bg(t.surface2).border_1().border_color(t.line2).text_color(t.bad),
    };
    if enabled {
        let hover = t.surface3;
        b.cursor_pointer()
            .when(kind == Kind::Primary, |b| b.hover(|s| s.opacity(0.9)))
            .when(kind != Kind::Primary, move |b| b.hover(move |s| s.bg(hover)))
            .active(|s| s.opacity(0.8))
    } else {
        b.opacity(0.45)
    }
}

// ---------------------------------------------------------------------------------------------
// Surfaces and labels
// ---------------------------------------------------------------------------------------------

pub fn card(t: Theme) -> Div {
    div().flex().flex_col().gap(px(12.)).p(px(18.)).rounded(px(16.)).bg(t.surface).border_1().border_color(t.line)
}

/// A card's title line: an icon glyph, a title, a note under it, and something on the right.
pub fn card_head(t: Theme, icon: &str, title: impl Into<SharedString>, sub: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(10.))
        .child(
            div()
                .size(px(30.))
                .flex_none()
                .rounded(px(9.))
                .bg(t.accent_soft)
                .text_color(t.accent)
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(14.))
                .child(icon.to_string()),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(0.))
                .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(title.into()))
                .child(div().text_size(px(12.)).text_color(t.text3).child(sub.into())),
        )
}

pub fn page_header(t: Theme, kicker: &str, title: impl Into<SharedString>, sub: Option<String>) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(div().text_size(px(11.5)).font_weight(FontWeight::SEMIBOLD).text_color(t.accent).child(kicker.to_uppercase()))
        .child(div().text_size(px(26.)).font_weight(FontWeight::BOLD).child(title.into()))
        .when_some(sub, |d, s| d.child(div().text_size(px(13.)).text_color(t.text3).child(s)))
}

pub fn chip(t: Theme, text: impl Into<SharedString>, color: gpui::Rgba) -> Div {
    let mut soft = color;
    soft.a = if t.dark { 0.16 } else { 0.12 };
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(5.))
        .px(px(8.))
        .py(px(2.))
        .rounded(px(99.))
        .bg(soft)
        .text_color(color)
        .text_size(px(11.5))
        .font_weight(FontWeight::MEDIUM)
        .whitespace_nowrap()
        .child(text.into())
}

pub fn dot(color: impl Into<gpui::Hsla>, size: f32) -> Div {
    div().size(px(size)).flex_none().rounded(px(size / 2.)).bg(color.into())
}

/// A number with its label: the overview's and a repository's key figures.
pub fn stat_tile(t: Theme, icon: &str, color: gpui::Rgba, value: impl Into<SharedString>, label: &str, note: impl Into<SharedString>) -> Div {
    let mut soft = color;
    soft.a = 0.14;
    card(t)
        .gap(px(6.))
        .p(px(16.))
        .flex_1()
        .min_w(px(150.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(div().size(px(26.)).rounded(px(8.)).bg(soft).text_color(color).flex().items_center().justify_center().child(icon.to_string()))
                .child(div().text_size(px(12.5)).text_color(t.text2).child(label.to_string())),
        )
        .child(div().text_size(px(24.)).font_weight(FontWeight::BOLD).child(value.into()))
        .child(div().text_size(px(12.)).text_color(t.text3).child(note.into()))
}

/// A number with what it counts and a note, for the figure panels.
pub fn figure(t: Theme, value: String, unit: &str, note: String) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .px(px(12.))
        .py(px(9.))
        .rounded(px(10.))
        .bg(t.surface2)
        .child(
            div()
                .flex()
                .items_baseline()
                .gap(px(6.))
                .child(div().text_size(px(18.)).font_weight(FontWeight::BOLD).child(value))
                .child(div().text_size(px(12.)).text_color(t.text2).whitespace_nowrap().child(unit.to_string())),
        )
        .child(div().text_size(px(11.5)).text_color(t.text3).whitespace_nowrap().overflow_hidden().text_ellipsis().child(note))
}

pub fn empty_state(t: Theme, title: &str, body: &str) -> Div {
    card(t)
        .items_center()
        .justify_center()
        .py(px(40.))
        .child(div().text_size(px(28.)).text_color(t.text3).child("◌"))
        .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(title.to_string()))
        .child(div().text_size(px(13.)).text_color(t.text3).max_w(px(420.)).text_center().child(body.to_string()))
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
        let (bg, fg, border) = if self.dark { (rgb(0x262b36), rgb(0xf2f4f8), gpui::rgba(0xffffff26)) } else { (rgb(0xffffff), rgb(0x141821), gpui::rgba(0x141e3c26)) };
        div()
            .flex()
            .flex_col()
            .px(px(10.))
            .py(px(6.))
            .rounded(px(8.))
            .bg(bg)
            .border_1()
            .border_color(border)
            .text_color(fg)
            .text_size(px(12.))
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

    fn key(k: &str, ch: Option<&str>, ctrl: bool) -> Keystroke {
        Keystroke {
            modifiers: gpui::Modifiers { control: ctrl, ..Default::default() },
            key: k.into(),
            key_char: ch.map(str::to_string),
        }
    }

    #[test]
    fn field_editing() {
        let mut f = String::new();
        assert!(edit(&mut f, &key("a", Some("a"), false), None));
        assert!(edit(&mut f, &key("b", Some("b"), false), None));
        assert_eq!(f, "ab");
        assert!(edit(&mut f, &key("backspace", None, false), None));
        assert_eq!(f, "a");
        assert!(edit(&mut f, &key("v", None, true), Some("  ghp_x
".into())));
        assert_eq!(f, "aghp_x");
        assert!(!edit(&mut f, &key("r", None, true), None), "Ctrl+R isn't typing");
        f = "foo bar/baz".into();
        assert!(edit(&mut f, &key("backspace", None, true), None));
        assert_eq!(f, "foo bar/");
        assert!(edit(&mut f, &key("a", None, true), None));
        assert!(f.is_empty());
    }
}
