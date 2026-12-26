//! What this build calls itself. A local or patched build sets `PDFCRAFT_BUILD_LABEL` at compile
//! time (`PDFCRAFT_BUILD_LABEL=titlebar cargo build`, or through `packaging/linux/package.sh`), so
//! it can be told from the release of the same version. The version itself stays the release's:
//! the update check compares it with published releases.
//!
//! Every build also has an id ([`BUILD`], plan A9 E2): the short commit and the date, which the
//! release script sets through `PDFCRAFT_BUILD_ID` (the crate's `build.rs` keeps it plain), else
//! `dev`. The fork's user keeps builds side by side (`dist/app`, `dist/app/anterior-…`): the id is
//! what tells two builds of one release apart in About, `--version` and `chess_status`.
//!
//! The chess fork numbers its own releases ([`EDITION`], plan A9-V), and [`version`] shows that
//! number first: `1.0.0, build 1eda302 2026-11-19 (PdfCraft 0.9.0)`.

/// The release number of the chess edition, the fork: shown first in About, `--version`, the log
/// and `chess_status`, and the product version of the Windows executables (whose `build.rs` read it
/// from this line).
///
/// The coordinator raises it at each release that goes into `dist/app`: the minor for a release
/// with new features (`1.1.0`), the patch for fixes only (`1.0.1`). [`VERSION`] stays upstream's,
/// for the update check.
pub const EDITION: &str = "1.4.0";

/// The release version from the workspace `Cargo.toml`: upstream PdfCraft's, which the update check
/// compares with published releases.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The compile-time build label, if any.
pub const LABEL: Option<&str> = option_env!("PDFCRAFT_BUILD_LABEL");

/// The build's id: the short commit and the date the release script built, else `dev`.
pub const BUILD: &str = env!("PDFCRAFT_BUILD");

/// The version as shown to people: the edition, the build, then upstream's version and the label,
/// if any: `1.0.0, build dev (PdfCraft 0.9.0)`, or `1.0.0, build 5f757af 2026-11-11 (PdfCraft
/// 0.9.0, titlebar)` for a labelled build of the release script.
pub fn version() -> String {
    version_reported(None)
}

/// [`version`] for the version the running app gives for itself (a nightly's own version string); none,
/// or a blank one, reads as the release version.
pub fn version_reported(reported: Option<&str>) -> String {
    describe(EDITION, effective_version(reported), LABEL, BUILD)
}

/// The version the app reports when it gives one, else the release version.
fn effective_version(reported: Option<&str>) -> &str {
    reported.map(str::trim).filter(|v| !v.is_empty()).unwrap_or(VERSION)
}

/// What the renderer line says when the app was not told which one draws (a headless run, a test).
pub const RENDERER_UNKNOWN: &str = "unknown";

/// What the OS line says when neither an OS nor an architecture is known.
pub const OS_UNKNOWN: &str = "unknown";

/// The renderer line for a wgpu adapter: `GPU, AMD Radeon (TM) Graphics (Dx12, IntegratedGpu)`, or `Software, ...`
/// when the adapter is a CPU rasteriser.
pub fn renderer_wgpu(name: &str, backend: &str, device_type: &str, software: bool) -> String {
    format!("{}, {name} ({backend}, {device_type})", if software { "Software" } else { "GPU" })
}

/// The text the About window's Copy button puts on the clipboard, for a bug report:
///
/// ```text
/// PdfCraft 0.7.1 (titlebar, c8cf30aa, built 2026-12-02)
/// OS: windows x86_64
/// Renderer: GPU, AMD Radeon (TM) Graphics (Dx12, IntegratedGpu)
/// ```
///
/// The label, the commit (8 characters) and the build date share one group after the version; a group with
/// none of them is left out. A missing renderer reads `unknown`, and a blank OS leaves the architecture alone
/// (both blank reads `unknown`). The commit and date come from the host app (not this crate, whose rebuild
/// they would force on every commit).
pub fn about_text(
    version: &str,
    label: Option<&str>,
    commit: Option<&str>,
    date: Option<&str>,
    os: &str,
    arch: &str,
    renderer: Option<&str>,
) -> String {
    fn clean(v: Option<&str>) -> Option<&str> {
        v.map(str::trim).filter(|v| !v.is_empty())
    }
    let commit = clean(commit).map(|c| c.chars().take(8).collect::<String>());
    let date = clean(date).map(|d| format!("built {d}"));
    let label = clean(label).map(str::to_owned);
    let details = [label, commit, date].into_iter().flatten().collect::<Vec<_>>().join(", ");
    let version = if details.is_empty() { version.to_owned() } else { format!("{version} ({details})") };
    let renderer = clean(renderer).unwrap_or(RENDERER_UNKNOWN);
    let machine = [clean(Some(os)), clean(Some(arch))].into_iter().flatten().collect::<Vec<_>>().join(" ");
    let machine = if machine.is_empty() { OS_UNKNOWN } else { &machine };
    format!("PdfCraft {version}\nOS: {machine}\nRenderer: {renderer}")
}

/// [`about_text`] for this build's label and this machine, over the version, commit, date and renderer the
/// app reports. The version is the one the running app gives for itself (a nightly's own version string);
/// a host that gives none, or a blank one, reads as the release version.
pub fn about_text_here(version: Option<&str>, commit: Option<&str>, date: Option<&str>, renderer: Option<&str>) -> String {
    // The chess edition first, as everywhere the version shows: `PdfCraft Xadrez 1.2.0, 0.23.1 (…)`.
    about_text(
        &format!("Xadrez {EDITION}, {}", effective_version(version)),
        LABEL,
        commit,
        date,
        os_name(std::env::consts::OS),
        std::env::consts::ARCH,
        renderer,
    )
}

/// The OS name to show for `std::env::consts::OS`: WebAssembly has no operating system of its own, so its
/// empty name reads `web`.
fn os_name(os: &str) -> &str {
    if os.is_empty() { "web" } else { os }
}

fn describe(edition: &str, version: &str, label: Option<&str>, build: &str) -> String {
    match label.map(str::trim).filter(|l| !l.is_empty()) {
        Some(label) => format!("{edition}, build {build} (PdfCraft {version}, {label})"),
        None => format!("{edition}, build {build} (PdfCraft {version})"),
    }
}

#[cfg(test)]
mod tests {
    use super::{BUILD, EDITION, VERSION, about_text, about_text_here, describe, os_name, renderer_wgpu};

    /// Plan A9-V: a build of the release script says the edition, then the build, then upstream's
    /// version.
    #[test]
    fn a_release_build_shows_the_edition_then_the_build_then_upstreams_version() {
        assert_eq!(describe("1.0.0", "0.9.0", None, "1eda302 2026-11-19"), "1.0.0, build 1eda302 2026-11-19 (PdfCraft 0.9.0)");
        assert_eq!(describe("1.2.3", "0.9.0", None, "5f757af 2026-11-11"), "1.2.3, build 5f757af 2026-11-11 (PdfCraft 0.9.0)");
    }

    #[test]
    fn a_label_follows_upstreams_version_and_a_blank_one_is_ignored() {
        assert_eq!(describe("1.0.0", "0.9.0", Some("titlebar"), "1eda302 2026-11-19"), "1.0.0, build 1eda302 2026-11-19 (PdfCraft 0.9.0, titlebar)");
        assert_eq!(describe("1.0.0", "0.9.0", Some(" titlebar "), "dev"), "1.0.0, build dev (PdfCraft 0.9.0, titlebar)");
        for blank in ["", "  "] {
            assert_eq!(describe("1.0.0", "0.9.0", Some(blank), "dev"), "1.0.0, build dev (PdfCraft 0.9.0)", "{blank:?}");
        }
    }

    /// Without the release script's variable the build is `dev`, still after the edition.
    #[test]
    fn a_build_without_the_release_variable_is_dev() {
        assert_eq!(describe("1.0.0", "0.9.0", None, "dev"), "1.0.0, build dev (PdfCraft 0.9.0)");
    }

    /// The edition is three dot-separated numbers, each one a Windows version resource can hold
    /// (16 bits; the apps' `build.rs` make it the executables' product version).
    #[test]
    fn the_edition_is_three_numbers() {
        let parts: Vec<&str> = EDITION.split('.').collect();
        assert_eq!(parts.len(), 3, "{EDITION}");
        for part in parts {
            assert!(!part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()), "{EDITION}");
            assert!(part.parse::<u16>().is_ok(), "{EDITION}");
            assert!(part == "0" || !part.starts_with('0'), "no leading zero: {EDITION}");
        }
    }

    /// Plan A9, E2: every build says which it is; without the release script's variable, `dev`.
    #[test]
    fn every_build_has_an_id() {
        assert!(!BUILD.is_empty() && BUILD.len() <= 48, "{BUILD}");
        assert!(BUILD.chars().all(|c| c.is_ascii_alphanumeric() || " .-_:+".contains(c)), "{BUILD}");
        if option_env!("PDFCRAFT_BUILD_ID").is_none_or(|v| v.trim().is_empty()) {
            assert_eq!(BUILD, "dev");
        }
        let shown = super::version();
        assert!(shown.starts_with(&format!("{EDITION}, build {BUILD} (PdfCraft {VERSION}")), "{shown}");
        assert!(shown.ends_with(')'), "{shown}");
    }

    /// The positions of `parts` in `text`, which must all be there, in this order.
    fn in_order(text: &str, parts: &[&str]) -> bool {
        let mut from = 0;
        parts.iter().all(|part| match text[from..].find(part) {
            Some(at) => {
                from += at + part.len();
                true
            }
            None => false,
        })
    }

    #[test]
    fn about_text_lists_version_build_machine_and_renderer() {
        let sha = "c8cf30aa1b2c3d4e5f60718293a4b5c6d7e8f901";
        let renderer = renderer_wgpu("AMD Radeon", "Dx12", "IntegratedGpu", false);
        let text = about_text("0.7.1", None, Some(sha), Some("2026-12-02"), "windows", "x86_64", Some(&renderer));
        assert!(in_order(&text, &["PdfCraft 0.7.1", "c8cf30aa", "2026-12-02", "OS: windows x86_64", "Renderer: ", &renderer]), "{text}");
        assert!(!text.contains("c8cf30aa1"), "only 8 characters of the commit: {text}");
    }

    #[test]
    fn a_labelled_build_has_one_group_after_the_version() {
        let text = about_text("0.7.1", Some("titlebar"), Some("c8cf30aa1b2c"), Some("2026-12-02"), "linux", "x86_64", None);
        let first_line = text.lines().next().unwrap_or_default();
        assert_eq!(first_line.matches('(').count(), 1, "one parenthesised group: {text}");
        assert_eq!(first_line.matches(')').count(), 1, "one parenthesised group: {text}");
        let open = first_line.find('(').unwrap_or(0);
        let close = first_line.find(')').unwrap_or(0);
        assert!(first_line.starts_with("PdfCraft 0.7.1") && open > "PdfCraft 0.7.1".len() - 1 && close > open, "{text}");
        assert!(in_order(&first_line[open..=close], &["titlebar", "c8cf30aa", "2026-12-02"]), "{text}");
        assert!(in_order(&text, &["(", ")", "\nOS: linux x86_64"]), "{text}");
        assert!(!first_line.contains("c8cf30aa1"), "8-character commit: {text}");
        let label_only = about_text("0.7.1", Some("titlebar"), None, None, "linux", "x86_64", None);
        let line = label_only.lines().next().unwrap_or_default();
        assert!(line.starts_with("PdfCraft 0.7.1"), "{label_only}");
        let group = line.strip_prefix("PdfCraft 0.7.1").unwrap_or_default().trim();
        assert!(group.starts_with('(') && group.ends_with(')') && group.matches('(').count() == 1, "{label_only}");
        assert_eq!(group.trim_matches(|c| c == '(' || c == ')'), "titlebar", "the group holds only the label: {label_only}");
    }

    #[test]
    fn a_blank_os_keeps_the_architecture_without_a_double_space() {
        let text = about_text("0.7.1", None, None, None, "", "wasm32", None);
        assert!(!text.contains("OS:  "), "{text}");
        assert!(in_order(&text, &["OS: wasm32\n", "Renderer: unknown"]), "{text}");
        let both = about_text("0.7.1", None, None, None, " ", " ", None);
        let line = both.lines().nth(1).unwrap_or_default();
        assert!(line.starts_with("OS: ") && line.len() > 4, "{both}");
        assert!(!line.contains("  ") && !line.ends_with(' '), "{both}");
    }

    #[test]
    fn about_text_falls_back_when_the_build_or_renderer_is_unknown() {
        let bare = about_text("0.7.1", None, None, None, "linux", "aarch64", None);
        assert!(in_order(&bare, &["PdfCraft 0.7.1\n", "OS: linux aarch64", "Renderer: unknown"]), "{bare}");
        assert!(!bare.contains('('), "{bare}");
        assert!(about_text("1", None, Some(" "), Some("2026-12-02"), "linux", "x", Some(" ")).starts_with("PdfCraft 1 (built 2026-12-02)\n"));
        assert!(about_text("1", None, Some("abc"), None, "linux", "x", None).starts_with("PdfCraft 1 (abc)\n"));
        assert!(renderer_wgpu("llvmpipe", "Vulkan", "Cpu", true).starts_with("Software, llvmpipe"));
    }

    #[test]
    fn an_empty_os_name_reads_as_the_web_and_others_pass_through() {
        assert_eq!(os_name(""), "web");
        for os in ["linux", "macos", "windows"] {
            assert_eq!(os_name(os), os);
        }
    }

    #[test]
    fn the_copied_text_carries_the_version_the_app_reports() {
        let nightly = "0.22.0-nightly.20261129.17.1.gabcdef012345";
        let text = about_text_here(Some(nightly), None, None, None);
        assert!(text.lines().next().is_some_and(|l| l.contains(nightly)), "{text}");
        for missing in [None, Some(" ")] {
            let text = about_text_here(missing, None, None, None);
            assert!(text.lines().next().is_some_and(|l| l.contains(super::VERSION)), "{text}");
            assert!(text.starts_with(&format!("PdfCraft Xadrez {EDITION}, ")), "{text}");
        }
    }
}
