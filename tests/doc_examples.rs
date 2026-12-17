//! Keeps the Rust blocks of the public guides compiling.
//!
//! Most of those blocks are fragments: they use `client`, `session`,
//! `media_url` and other names the surrounding prose introduces, or call
//! `.await` outside an `async fn`. rustdoc cannot compile them as written, and
//! its hidden `# ` lines would render on GitHub, so the guides stay as they are
//! and this file wraps each block instead. Every name in [`FREE_NAMES`] that a
//! block mentions becomes a parameter of an `async fn` around it, and the
//! wrapped blocks are written to `tests/doc_examples.md`, which `src/lib.rs`
//! compiles as doctests (`DocExampleDoctests`) under
//! `cargo test --all-features --doc`.
//!
//! `wrapped_doc_examples_are_current` fails when a guide's Rust blocks changed
//! and that file was not regenerated. Regenerate it with
//! `OXVIF_BLESS_DOC_EXAMPLES=1 cargo test --all-features --test doc_examples`.
//! A doctest that then fails with "cannot find value" names a free name that is
//! missing from [`FREE_NAMES`].

use std::fs;
use std::path::Path;

/// The guides whose Rust blocks are compiled. `docs/migration*.md` is not here:
/// `src/lib.rs` includes those directly, because their blocks are complete.
const GUIDES: &[&str] = &[
    "README.md",
    "README_zh.md",
    "LIBRARY_GUIDE.md",
    "LIBRARY_GUIDE_zh.md",
    "docs/media-synchronization.md",
    "docs/media-synchronization_zh.md",
    "docs/media2-frame-rate.md",
    "docs/media2-frame-rate_zh.md",
    "docs/mock-server.md",
    "docs/mock-server_zh.md",
    "tests/fixtures/README.md",
];

const WRAPPED: &str = "tests/doc_examples.md";
const BLESS: &str = "OXVIF_BLESS_DOC_EXAMPLES";

/// Names the guides use without declaring them, and the type each one has in
/// the prose around the block.
const FREE_NAMES: &[(&str, &str)] = &[
    ("client", "&OnvifClient"),
    ("session", "&OnvifSession"),
    ("server", "&MockServer"),
    ("url", "&str"),
    ("media_url", "&str"),
    ("ptz_url", "&str"),
    ("imaging_url", "&str"),
    ("events_url", "&str"),
    ("recording_url", "&str"),
    ("search_url", "&str"),
    ("replay_url", "&str"),
    ("profile", "String"),
    ("profile_token", "&str"),
    ("token", "String"),
    ("source_token", "String"),
    ("vsc_token", "String"),
    ("rec", "RecordingInformation"),
    ("json", "String"),
    ("saved", "String"),
    ("MY_FIXTURE_XML", "&str"),
];

/// A guide where a free name has another type than [`FREE_NAMES`] gives it:
/// the synchronization guide calls a selected profile `profile`, where the PTZ
/// examples use that name for a profile token.
const TYPE_OVERRIDES: &[(&str, &str, &str)] = &[
    ("docs/media-synchronization.md", "profile", "MediaProfile"),
    (
        "docs/media-synchronization_zh.md",
        "profile",
        "MediaProfile",
    ),
];

/// Every module a block may name a type from without importing it.
const PRELUDE: &str = "\
use std::sync::Arc;
use oxvif::*;
use oxvif::health::*;
use oxvif::metamorph::*;
use oxvif::mock::*;
use oxvif::soap::*;
use oxvif::transport::*;";

struct Block {
    /// 1-based line of the opening fence.
    line: usize,
    /// The fence's info string, such as `rust` or `rust,no_run`.
    info: String,
    code: String,
}

/// The ```` ```rust ```` blocks of `text`, with rustdoc's hidden-line markers
/// removed the way rustdoc removes them.
fn rust_blocks(text: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut lines = text.lines().enumerate();
    while let Some((index, line)) = lines.next() {
        let Some(info) = line.trim_start().strip_prefix("```") else {
            continue;
        };
        // `take_while` also consumes the closing fence.
        let body: Vec<&str> = lines
            .by_ref()
            .map(|(_, line)| line)
            .take_while(|line| !line.trim_start().starts_with("```"))
            .collect();
        let info = info.trim();
        if info == "rust" || info.starts_with("rust,") {
            let code = body.into_iter().map(unhide).collect::<Vec<_>>().join("\n");
            blocks.push(Block {
                line: index + 1,
                info: info.to_owned(),
                code,
            });
        }
    }
    blocks
}

/// rustdoc's rule: `# x` and a lone `#` are hidden code, `##` escapes a `#`.
fn unhide(line: &str) -> &str {
    let trimmed = line.trim();
    if trimmed.starts_with("##") {
        &line[line.find('#').map_or(0, |at| at + 1)..]
    } else if let Some(hidden) = trimmed.strip_prefix("# ") {
        hidden
    } else if trimmed == "#" {
        ""
    } else {
        line
    }
}

/// Whether `code` has `name` as a whole identifier.
fn mentions(code: &str, name: &str) -> bool {
    let is_ident = |c: char| c.is_alphanumeric() || c == '_';
    code.match_indices(name).any(|(at, _)| {
        !code[..at].ends_with(is_ident) && !code[at + name.len()..].starts_with(is_ident)
    })
}

fn wrap(guide: &str, block: &Block) -> String {
    let function: String = format!("{guide}_l{}", block.line)
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    let parameters = FREE_NAMES
        .iter()
        .filter(|(name, _)| mentions(&block.code, name))
        .map(|&(name, default)| {
            let ty = TYPE_OVERRIDES
                .iter()
                .find(|(file, overridden, _)| *file == guide && *overridden == name)
                .map_or(default, |&(_, _, ty)| ty);
            format!("{name}: {ty}")
        })
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "```{info}\n\
         // {guide}:{line}\n\
         {PRELUDE}\n\
         #[allow(non_snake_case, unnameable_test_items)]\n\
         async fn {function}({parameters}) -> Result<(), Box<dyn std::error::Error>> {{\n\
         let _ = {{\n\
         {code}\n\
         }};\n\
         Ok(())\n\
         }}\n\
         fn main() {{}}\n\
         ```\n",
        info = block.info,
        line = block.line,
        code = block.code,
    )
}

/// The full contents `tests/doc_examples.md` should have.
fn render(root: &Path) -> String {
    let mut out = format!(
        "<!-- Generated by tests/doc_examples.rs from the Rust blocks of the public\n\
         guides. Do not edit: regenerate with\n\
         {BLESS}=1 cargo test --all-features --test doc_examples -->\n"
    );
    for guide in GUIDES {
        let text =
            fs::read_to_string(root.join(guide)).unwrap_or_else(|error| panic!("{guide}: {error}"));
        let blocks = rust_blocks(&text);
        assert!(!blocks.is_empty(), "{guide}: no Rust blocks found");
        for block in &blocks {
            out.push('\n');
            out.push_str(&wrap(guide, block));
        }
    }
    out
}

#[test]
fn wrapped_doc_examples_are_current() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let expected = render(root);
    let path = root.join(WRAPPED);
    if std::env::var_os(BLESS).is_some() {
        fs::write(&path, &expected).unwrap_or_else(|error| panic!("{WRAPPED}: {error}"));
        return;
    }
    let actual = fs::read_to_string(&path)
        .unwrap_or_default()
        .replace("\r\n", "\n");
    if actual != expected {
        // Name the block around the first differing line, so the message
        // points at a guide.
        let differs_at = expected
            .lines()
            .zip(actual.lines().chain(std::iter::repeat("")))
            .position(|(want, have)| want != have)
            .unwrap_or(usize::MAX);
        let first = expected
            .lines()
            .take(differs_at.saturating_add(1))
            .filter(|line| line.starts_with("// ") && line.contains(".md:"))
            .last()
            .unwrap_or("the header");
        panic!(
            "{WRAPPED} does not match the guides' Rust blocks (first difference: {first}).\n\
             Regenerate it with `{BLESS}=1 cargo test --all-features --test doc_examples`, \
             then run `cargo test --all-features --doc` to compile the blocks."
        );
    }
}

#[test]
fn hidden_lines_are_unhidden_like_rustdoc() {
    assert_eq!(
        unhide("# use oxvif::OnvifSession;"),
        "use oxvif::OnvifSession;"
    );
    assert_eq!(unhide("#"), "");
    assert_eq!(unhide("##[derive(Debug)]"), "#[derive(Debug)]");
    assert_eq!(unhide("#[tokio::test]"), "#[tokio::test]");
}

#[test]
fn only_whole_identifiers_become_parameters() {
    assert!(mentions("client.get_profiles(&media_url)", "media_url"));
    assert!(mentions("caps.media.url", "url"));
    assert!(!mentions("serde_json::to_string(&x)", "json"));
    assert!(!mentions("MockServer::start()", "server"));
    assert!(!mentions("profile_token", "profile"));
}
