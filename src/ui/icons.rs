//! The line icons (24-unit grid, drawn for this app). GPUI paints them as masks in the text colour.

use std::borrow::Cow;

use gpui::{prelude::*, px, svg, AssetSource, Rgba, SharedString, Svg};

macro_rules! icons {
    ($($name:ident = $body:literal;)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Icon { $($name),* }

        impl Icon {
            #[cfg(test)]
            const ALL: &'static [Icon] = &[$(Icon::$name),*];

            fn path(self) -> &'static str {
                match self { $(Icon::$name => concat!("icons/", stringify!($name))),* }
            }
        }

        fn source(path: &str) -> Option<&'static [u8]> {
            $(if path == concat!("icons/", stringify!($name)) {
                return Some(concat!(
                    r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">"##,
                    $body,
                    "</svg>"
                ).as_bytes());
            })*
            None
        }
    };
}

icons! {
    Overview = r#"<rect x="4" y="4" width="6.5" height="6.5" rx="1.5"/><rect x="13.5" y="4" width="6.5" height="6.5" rx="1.5"/><rect x="4" y="13.5" width="6.5" height="6.5" rx="1.5"/><rect x="13.5" y="13.5" width="6.5" height="6.5" rx="1.5"/>"#;
    Repo = r#"<path d="M5 18V6a2 2 0 0 1 2-2h12v16H7a2 2 0 0 1 0-4h12"/>"#;
    Pulse = r#"<path d="M3 12h4l3-8 4 16 3-8h4"/>"#;
    Settings = r#"<path d="M4 7h9M19 7h1M4 17h1M11 17h9"/><circle cx="16" cy="7" r="2.6"/><circle cx="8" cy="17" r="2.6"/>"#;
    Search = r#"<circle cx="11" cy="11" r="6.5"/><path d="M20 20l-4.2-4.2"/>"#;
    Sync = r#"<path d="M20 10.5A8 8 0 0 0 5.6 7.200L4 9"/><path d="M4 4.500V9h4.500"/><path d="M4 13.500A8 8 0 0 0 18.400 16.800L20 15"/><path d="M20 19.500V15h-4.500"/>"#;
    External = r#"<path d="M7 17L17 7M9 7h8v8"/>"#;
    Check = r#"<path d="M5 12.500l4.500 4.500L19 7.500"/>"#;
    Cross = r#"<path d="M6.500 6.500l11 11M17.500 6.500l-11 11"/>"#;
    Clock = r#"<circle cx="12" cy="12" r="8"/><path d="M12 7.500V12l3 2"/>"#;
    Lock = r#"<rect x="5" y="11" width="14" height="9" rx="2"/><path d="M8 11V8a4 4 0 0 1 8 0v3"/>"#;
    Fork = r#"<circle cx="6.500" cy="5.500" r="2"/><circle cx="17.500" cy="5.500" r="2"/><circle cx="12" cy="18.500" r="2"/><path d="M6.500 7.500V9a3 3 0 0 0 3 3h5a3 3 0 0 0 3-3V7.500M12 12v4.500"/>"#;
    Archive = r#"<rect x="3.500" y="4.500" width="17" height="4.500" rx="1"/><path d="M5 9v10.500h14V9M10 13h4"/>"#;
    Back = r#"<path d="M19 12H5M11 6l-6 6 6 6"/>"#;
    Copy = r#"<rect x="9" y="9" width="11" height="11" rx="2"/><path d="M5.500 15H4V5a1 1 0 0 1 1-1h10v1.500"/>"#;
    Issue = r##"<circle cx="12" cy="12" r="8"/><circle cx="12" cy="12" r="1.200" fill="#000"/>"##;
    Play = r#"<path d="M8 5.500l10.500 6.500L8 18.500z"/>"#;
    Download = r#"<path d="M12 4v11M7 11l5 5 5-5M5 20h14"/>"#;
    User = r#"<circle cx="12" cy="8.500" r="3.800"/><path d="M4.500 20a7.500 7.500 0 0 1 15 0"/>"#;
    Warning = r#"<path d="M12 4.500l8.500 15h-17zM12 10v4M12 16.700v.100"/>"#;
    Info = r#"<circle cx="12" cy="12" r="8"/><path d="M12 11.500v4.500M12 8.200v.100"/>"#;
    SignOut = r#"<path d="M10 4.500H5v15h5M15 8l4 4-4 4M19 12H10"/>"#;
    Up = r#"<path d="M7 14.500l5-5 5 5"/>"#;
    Down = r#"<path d="M7 9.500l5 5 5-5"/>"#;
}

/// Hands the icons to GPUI (`Application::with_assets`).
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        Ok(source(path).map(Cow::Borrowed))
    }
    fn list(&self, _path: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

pub fn icon(i: Icon, size: f32, color: Rgba) -> Svg {
    svg().path(i.path()).size(px(size)).flex_none().text_color(color)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_has_a_drawing() {
        for i in Icon::ALL {
            let s = std::str::from_utf8(source(i.path()).unwrap()).unwrap();
            assert!(s.starts_with("<svg") && s.ends_with("</svg>"), "{i:?}");
        }
        assert!(source("icons/Nope").is_none());
    }
}
