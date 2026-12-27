//! Colours and type. Near-neutral greys with hairline borders so the data carries the colour, light and
//! dark following the system, and one accent: commit green.

use gpui::{hsla, rgb, rgba, Hsla, Rgba, WindowAppearance};

use crate::backend::github::CiState;
use crate::backend::stats::Freshness;

#[derive(Clone, Copy)]
pub struct Theme {
    pub dark: bool,
    /// The page.
    pub bg: Rgba,
    /// Sidebar and status bar.
    pub chrome: Rgba,
    /// Panels, dialogs, the palette.
    pub surface: Rgba,
    /// Hovered and selected rows.
    pub surface2: Rgba,
    pub surface3: Rgba,
    pub line: Rgba,
    pub line2: Rgba,
    pub text: Rgba,
    pub text2: Rgba,
    pub text3: Rgba,
    pub accent: Rgba,
    pub accent_soft: Rgba,
    /// Text on `accent`.
    pub on_accent: Rgba,
    pub good: Rgba,
    pub warn: Rgba,
    pub bad: Rgba,
    pub info: Rgba,
}

impl Theme {
    pub fn for_appearance(a: WindowAppearance) -> Theme {
        // (development aid for screenshots: AKULAV_THEME=light|dark)
        static FORCED: std::sync::OnceLock<Option<bool>> = std::sync::OnceLock::new();
        let forced = *FORCED.get_or_init(|| match std::env::var("AKULAV_THEME").as_deref() {
            Ok("dark") => Some(true),
            Ok("light") => Some(false),
            _ => None,
        });
        if forced.unwrap_or(matches!(a, WindowAppearance::Dark | WindowAppearance::VibrantDark)) {
            Theme {
                dark: true,
                bg: rgb(0x0f1012),
                chrome: rgb(0x0a0b0c),
                surface: rgb(0x141517),
                surface2: rgb(0x1c1d21),
                surface3: rgb(0x27292e),
                line: rgba(0xffffff12),
                line2: rgba(0xffffff24),
                text: rgb(0xeceded),
                text2: rgb(0xb0b3ba),
                text3: rgb(0x82868f),
                accent: rgb(0x34d399),
                accent_soft: rgba(0x34d39924),
                on_accent: rgb(0x06231a),
                good: rgb(0x3fcf6e),
                warn: rgb(0xf2b04a),
                bad: rgb(0xff6b63),
                info: rgb(0x6ea8ff),
            }
        } else {
            Theme {
                dark: false,
                bg: rgb(0xffffff),
                chrome: rgb(0xf6f6f7),
                surface: rgb(0xffffff),
                surface2: rgb(0xf1f1f3),
                surface3: rgb(0xe4e4e8),
                line: rgba(0x14182014),
                line2: rgba(0x1418202b),
                text: rgb(0x16181c),
                text2: rgb(0x4d515a),
                text3: rgb(0x6f737d),
                accent: rgb(0x0b8a5f),
                accent_soft: rgba(0x0b8a5f1c),
                on_accent: rgb(0xffffff),
                good: rgb(0x1a8a37),
                warn: rgb(0xa85a00),
                bad: rgb(0xcf1322),
                info: rgb(0x2467dc),
            }
        }
    }

    pub fn freshness(&self, f: Freshness) -> Rgba {
        match f {
            Freshness::Active => self.good,
            Freshness::Recent => rgb(0x2dbed2),
            Freshness::Cooling => rgb(0xe0b400),
            Freshness::Stale => rgb(0xf38a3c),
            Freshness::Dormant => self.bad,
            Freshness::Unknown => self.text3,
        }
    }

    pub fn ci(&self, s: CiState) -> Rgba {
        match s {
            CiState::Passing => self.good,
            CiState::Failing => self.bad,
            CiState::Running => self.warn,
        }
    }

    /// GitHub-style contribution levels 0-4.
    pub fn heat(&self, level: u8) -> Rgba {
        let (r, g, b) = (0x34, 0xd3, 0x99);
        let a = [0.0, 0.28, 0.5, 0.75, 1.0][level.min(4) as usize];
        if level == 0 {
            return self.surface3;
        }
        Rgba { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a }
    }
}

/// Bundled (Inter) on every system; on Windows the system's Segoe UI Variable first.
pub const FONT: &str = if cfg!(windows) { "Segoe UI Variable Text" } else { "Inter" };
pub const MONO: &str = if cfg!(windows) { "Cascadia Mono" } else { "DejaVu Sans Mono" };

/// Colours GitHub uses for common languages; others get a stable hue from their name.
pub fn language_color(name: &str) -> Hsla {
    let hex = match name {
        "Rust" => 0xdea584,
        "TypeScript" => 0x3178c6,
        "JavaScript" => 0xf1e05a,
        "Python" => 0x3572a5,
        "C#" => 0x178600,
        "C++" => 0xf34b7d,
        "C" => 0x8a8f99,
        "Go" => 0x00add8,
        "Java" => 0xb07219,
        "Kotlin" => 0xa97bff,
        "Swift" => 0xf05138,
        "HTML" => 0xe34c26,
        "CSS" => 0x663399,
        "SCSS" => 0xc6538c,
        "Shell" => 0x89e051,
        "PowerShell" => 0x3a7bd5,
        "Batchfile" => 0xc1f12e,
        "Lua" => 0x6a6af0,
        "Ruby" => 0xcc342d,
        "PHP" => 0x4f5d95,
        "Dart" => 0x00b4ab,
        "Vue" => 0x41b883,
        "Svelte" => 0xff3e00,
        "Jupyter Notebook" => 0xda5b0b,
        "Dockerfile" => 0x5b8fa8,
        "Makefile" => 0x427819,
        "CMake" => 0xda3434,
        "Inno Setup" => 0x4a7bd0,
        "GLSL" => 0x5686a5,
        "HLSL" => 0xaace60,
        "Objective-C" => 0x438eff,
        "Zig" => 0xec915c,
        "Haskell" => 0x7e6bc0,
        "Elixir" => 0x9b6fc7,
        "Scala" => 0xc22d40,
        "Nix" => 0x7e7eff,
        "TeX" => 0x5c9e2e,
        "Assembly" => 0xa8763e,
        "Astro" => 0xff5a03,
        "MDX" => 0xfcb32c,
        "Markdown" => 0x6b8bd6,
        "Visual Basic .NET" => 0x945db7,
        "F#" => 0xb845fc,
        "R" => 0x198ce7,
        "Perl" => 0x0298c3,
        "Clojure" => 0xdb5855,
        "Erlang" => 0xb83998,
        "OCaml" => 0xef7a08,
        "Groovy" => 0x4298b8,
        "Solidity" => 0xaa6746,
        "WGSL" => 0x1a5e9a,
        "QML" => 0x44a51c,
        "Meson" => 0x007800,
        _ => {
            let h = name.bytes().fold(2166136261u32, |h, b| (h ^ b as u32).wrapping_mul(16777619));
            return hsla((h % 360) as f32 / 360.0, 0.55, 0.6, 1.0);
        }
    };
    rgb(hex).into()
}
