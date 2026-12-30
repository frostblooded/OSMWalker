//! Rules about the repo's own text and source that the compiler and clippy can't check: the docs
//! name only things that exist, and the chrome draws only what the design system has.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use osm_walker::style;

const DOCS: [&str; 4] = ["CLAUDE.md", "docs", ".claude", "assets"];
/// The files that draw chrome.
const CHROME: [&str; 20] = [
    "area_map",
    "art",
    "debug_ui",
    "editor",
    "editor_panel",
    "face",
    "game_panel",
    "graph_overlay",
    "hover",
    "loading",
    "locked",
    "main",
    "menu",
    "order_card",
    "shop_card",
    "side_panel",
    "sign",
    "sign/mark",
    "tile_overlay",
    "ui",
];

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// Every file under `path` (or `path` itself) with this extension.
fn files(path: &Path, extension: &str) -> Vec<PathBuf> {
    if path.is_dir() {
        let entries = std::fs::read_dir(path).expect("a readable folder");
        return entries
            .flat_map(|entry| files(&entry.expect("an entry").path(), extension))
            .collect();
    }
    let matches = path.extension().is_some_and(|e| e == extension);
    matches.then(|| path.to_path_buf()).into_iter().collect()
}

fn docs() -> Vec<(PathBuf, String)> {
    let found = DOCS.iter().flat_map(|doc| files(&root().join(doc), "md"));
    // Other projects' files, copied unchanged.
    let found = found.filter(|path| !path.starts_with(root().join(".claude/vendor")));
    found.map(|path| (path.clone(), read(&path))).collect()
}

/// All Rust and script source, where the names in the docs have to come from.
fn code() -> String {
    let rust = ["src", "tests", "benches"].map(|dir| files(&root().join(dir), "rs"));
    let scripts = files(&root().join(".claude"), "ps1");
    let all = rust.into_iter().flatten().chain(scripts);
    all.filter(|path| !path.ends_with("repo_rules.rs"))
        .map(|path| read(&path))
        .collect()
}

fn is_name(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// The words of `text` that follow `prefix`, up to the first character that is not in a name.
fn after<'a>(text: &'a str, prefix: &'a str) -> impl Iterator<Item = &'a str> {
    let rest = text
        .match_indices(prefix)
        .map(|(at, _)| &text[at + prefix.len()..]);
    rest.map(|rest| &rest[..rest.find(|c| !is_name(c)).unwrap_or(rest.len())])
}

/// What a doc points at in backticks or as a link target.
fn paths(text: &str) -> Vec<&str> {
    let quoted = text.split('`').skip(1).step_by(2);
    let linked = text.split("](").skip(1).filter_map(|s| s.split(')').next());
    quoted.chain(linked).collect()
}

/// A repo path, which has to exist. Generated folders, commands and patterns are not.
fn is_repo_path(path: &str) -> bool {
    let starts = [
        "src/", "docs/", "tests/", "benches/", "assets/", "scripts/", ".claude/", "./", "../",
        "kani/",
    ];
    starts.iter().any(|start| path.starts_with(start))
        && !path.contains([' ', '*', '<', '{', '|', '(', ','])
}

#[test]
fn docs_name_only_what_exists() {
    let code = code();
    let mut wrong = BTreeSet::new();
    for (doc, text) in docs() {
        let at = doc.strip_prefix(root()).unwrap().display();
        for path in paths(&text) {
            let path = path.replace('\\', "/");
            let path = path.split(['#', ':']).next().unwrap();
            let near = doc.parent().unwrap();
            if is_repo_path(path) && !root().join(path).exists() && !near.join(path).exists() {
                wrong.insert(format!("{at}: no file {path}"));
            }
        }
        for name in after(&text, "OSM_WALKER_") {
            if !code.contains(&format!("\"OSM_WALKER_{name}\"")) {
                wrong.insert(format!("{at}: no variable OSM_WALKER_{name}"));
            }
        }
        for name in after(&text, "style::").filter(|name| !name.is_empty()) {
            if !code.contains(&format!("pub const {name}")) {
                wrong.insert(format!("{at}: no style::{name}"));
            }
        }
        for name in after(&text, "cargo test --test ") {
            if !root().join(format!("tests/{name}.rs")).exists() {
                wrong.insert(format!("{at}: no test file {name}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// `CLAUDE.md` is in every session's context: it holds what the code can't say, not what it does.
#[test]
fn claude_md_stays_small() {
    let bytes = read(&root().join("CLAUDE.md")).len();
    assert!(
        bytes <= 16_000,
        "CLAUDE.md has {bytes} bytes: move what the code can say into the code"
    );
}

/// A chrome file without its tests.
fn chrome_source(name: &str) -> String {
    let source = read(&root().join(format!("src/{name}.rs"))).replace("\r\n", "\n");
    let source = source.split("#[cfg(test)]\nmod ").next().unwrap();
    source.to_string()
}

/// macroquad drops text whose glyphs are first cached in the middle of a frame, so chrome uses
/// only characters that `LabelFont` loads before the first one.
#[test]
fn chrome_text_uses_only_preloaded_characters() {
    let font = read(&root().join("src/label_draw.rs"));
    let extra = font.split("COMMON_EXTRA: &str = \"").nth(1).unwrap();
    let extra = extra.split('"').next().unwrap();
    for name in CHROME {
        let source = chrome_source(name);
        let code = source.lines().filter(|l| !l.trim_start().starts_with("//"));
        for line in code {
            let missing = |&c: &char| {
                !c.is_ascii() && !('\u{400}'..='\u{45f}').contains(&c) && !extra.contains(c)
            };
            let missing: String = line.chars().filter(missing).collect();
            assert!(
                missing.is_empty(),
                "src/{name}.rs: add {missing} to COMMON_EXTRA in label_draw.rs: {line}"
            );
        }
    }
}

#[test]
fn chrome_draws_only_design_system_colours_and_sizes() {
    // Each raw value these would let in belongs in `style.rs` or `ui.rs`.
    let raw = [
        "hex(0x",
        "rgba(0x",
        "Color::new",
        "Color::from_rgba",
        "Color::from_hex",
        "Look(1",
        "Look(2",
    ];
    for name in CHROME {
        let source = chrome_source(name);
        for raw in raw {
            assert!(!source.contains(raw), "src/{name}.rs has a raw `{raw}`");
        }
    }
}

#[test]
fn design_system_colours_are_the_ones_in_the_code() {
    let doc = read(&root().join("docs/design-system.md"));
    let source = read(&root().join("src/style.rs"));
    let rows = doc.lines().filter(|line| line.contains("` | `#"));
    let mut count = 0;
    for row in rows {
        let cells: Vec<_> = row.split('`').collect();
        let (name, value) = (cells[1], cells[3].trim_start_matches('#'));
        let line = format!("pub const {name}: u32 = 0x{value};");
        assert!(source.contains(&line), "design-system.md: {name} {value}");
        count += 1;
    }
    assert!(count >= 17, "found only {count} rows in the colour table");
}

/// WCAG contrast of two colours.
fn contrast(a: u32, b: u32) -> f64 {
    let light = |rgb: u32| {
        let channel = |shift: u32| {
            let c = f64::from((rgb >> shift) & 0xff) / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
    };
    let (a, b) = (light(a) + 0.05, light(b) + 0.05);
    a.max(b) / a.min(b)
}

#[test]
fn chrome_text_and_controls_have_contrast() {
    use style::*;
    let text = [
        (TEXT, SURFACE),
        (TEXT_MUTED, SURFACE),
        (TEXT_SUBTLE, SURFACE),
        (TEXT_MUTED, TRACK),
        (ACCENT_STRONG, ACCENT_TINT),
        (TEXT, ACCENT_TINT),
        (SURFACE, ACCENT),
        (SURFACE, TEXT),
        (TEXT_SUBTLE, DISABLED),
    ];
    for (text, on) in text {
        assert!(contrast(text, on) >= 4.5, "{text:06x} on {on:06x}");
    }
    for mark in [SWITCH_OFF, ACCENT, CONTROL_EDGE] {
        assert!(contrast(mark, SURFACE) >= 3.0, "{mark:06x}");
    }
}
