//! `cargo xtask chess-gate`: the chess fork's one local gate (plan A9-Q1a; the fork has no CI).
//!
//! It looks at what changed since the merge base with `--base` (default `origin/main`: committed,
//! staged, unstaged and new files) and runs, stopping at the first stage that fails:
//!
//! 0. **Text**: no CRLF in a changed text file; `cargo fmt --check` of the changed crates.
//! 1. **Scans**, in seconds: the tools' file access (`automation/src/file_access_scan.rs`), the
//!    chess texts in every catalogue (`ui-egui/src/i18n/chess_scan.rs`; both files are
//!    included here as they are, so the crate's own tests run the same code), the parity
//!    manifest (no TOML 1.1 escape, so TOML 1.0 tools read it, then `xtask parity`'s
//!    validation), no crate below L7 asking where the executable is (plan A9-T3), `xtask layers`,
//!    `xtask assets`, and `cargo test -p xtask` when xtask changed.
//! 2. **Lower crates**: clippy `-D warnings` and the tests of each changed crate below L6, and
//!    the wasm32 check of `pdfcraft-chess` and `pdfcraft-chessvision` when they changed.
//! 3. **Engine and up** (when L6+, an app or the CLI changed): `cargo check` of the CLI and the
//!    app, wasm32 of the engine and automation, clippy of the changed crates, and the tests:
//!    the engine's `chess` ones, automation's all, ui-egui's `chess*` integration tests, targets
//!    of their own or modules of `tests/it` (among them the golden journey, `chess_golden.rs`).
//! 4. **Benches by the truth** (when the walker or the vision changed: `crates/chess`,
//!    `crates/chessvision`; plan A9-Q2): `walk_bench` on the gate's documents and
//!    `reference_bench` on those with a book PGN, against the baselines `--baseline` made from
//!    `main`, losing no move (`--allow-lost 0`), and `ocr_bench --gate` on the OCR ground truth.
//!
//!    Then **4b, performance** (when the walker, the vision, the stores, the games' autosave or
//!    the Word export changed): the `perf_` tests in release (`--ignored`), each of which asserts
//!    a count first (the Word export's, its file's size) and prints `PERF <name> <ms>`; a time
//!    above twice the baseline's fails.
//! 5. **Full** (`--full` only): the engine's ignored scan-cache test on a book of 703 pages
//!    (plan A9-Q4b), `cargo xtask chess-bench` on the 38 books against the baseline's run
//!    (`--allow-lost 0`), and `cargo xtask fuzz` (with the models given, also the hostile ones it
//!    builds; plan A9-Q3a).
//!
//! **The gate's folder** (`--gate-dir`, `PDFCRAFT_CHESS_GATE_DIR`, else `gate` beside the target
//! folder, `C:/Python-Chess2/cargo-targets/gate`): `bench/*.json`, the chess documents walked
//! (`bench/<stem>.pgn` beside one: its book's PGN); `paths.toml` (`ocr_gt`, `bench38`); and the
//! baselines. `--baseline` makes them: it checks out `--baseline-ref` (default `origin/main`) in
//! a worktree of its own (`<gate>/main`), builds it with a target folder of its own
//! (`<gate>/target`: the benches in release, 0.66 GB, and with `--full` the CLI), and
//! writes `walk-baseline.json`, `reference-<stem>.json` and `perf-baseline.json` (and, with
//! `--full`, the 38 books' run `gate-base`); `--ocr-gt DIR` and `--bench38 DIR` are kept in
//! `paths.toml`.
//!
//! Tests run with the user's real models and engine passed **only** through the test variables
//! (`PDFCRAFT_CHESS_TEST_MODELS`, `PDFCRAFT_CHESS_TEST_ENGINE`, from `--models` / `--engine` or
//! those variables), with `PDFCRAFT_MODELS` and `PDFCRAFT_CHESS_ENGINE` taken out of their
//! environment, and with `PDFCRAFT_REQUIRE_MODELS=1`, so a test that needs them fails instead of
//! skipping. `--no-models` runs without them, and the summary says so. The tests of what an
//! earlier build does with the files written now (plan A9 §2.10) get its command line as
//! `PDFCRAFT_OLD_CLI`: `--old-cli EXE`, that variable, or else the installed build beside the
//! main checkout (`dist/app/pdfcraft-cli.exe`) when there is one.
//!
//! A failing test passes the gate only when `xtask/known-failures.toml` lists it; a listed test
//! that passes again fails the gate (unless its kind is `flaky`), so the list never hides a fix
//! or rots. Every run writes a summary to `<target>/chess-gate.json` for the PR to cite.
//!
//! `--all` treats every chess crate as changed (a full run); `--from N` starts at stage N;
//! `--no-bench` leaves out stages 4 and 5 (the summary says so).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use anyhow::{Context, bail};
use serde::Deserialize;
use serde_json::json;

#[path = "../../crates/automation/src/file_access_scan.rs"]
mod file_access_scan;

#[path = "../../crates/ui-egui/src/i18n/chess_scan.rs"]
mod chess_i18n_scan;

mod bench;

use crate::gates::root;

/// The crates `--all` treats as changed.
const CHESS_CRATES: &[&str] = &["chess", "chessvision", "engine", "automation", "ui-egui"];

/// What a changed file belongs to.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Owner {
    /// `crates/<dir>`: the dir and the package name.
    Crate {
        dir: String,
        package: String,
    },
    /// `apps/<dir>`.
    App {
        package: String,
    },
    Xtask,
    Other,
}

/// One entry of `xtask/known-failures.toml`.
#[derive(Debug, Deserialize)]
struct Known {
    /// `<package> <test name as cargo prints it>`, or `<package> <target> (crashed)`.
    test: String,
    reason: String,
    #[allow(dead_code)]
    since: String,
    /// `upstream`, `machine` or `flaky` (a flaky test may also pass).
    kind: String,
}

#[derive(Debug, Default, Deserialize)]
struct KnownFile {
    #[serde(default)]
    failure: Vec<Known>,
}

/// The outcome of one check, for the summary.
struct Check {
    stage: u8,
    name: String,
    ok: bool,
    seconds: f64,
    detail: String,
}

/// A stage: its number, its name and what runs it (`false`: it failed).
type Stage = (u8, &'static str, fn(&mut Gate) -> bool);

struct Gate {
    root: PathBuf,
    target: PathBuf,
    owners: BTreeSet<Owner>,
    changed: Vec<String>,
    base: String,
    merge_base: String,
    models: Option<PathBuf>,
    engine: Option<PathBuf>,
    /// An earlier build's command line, for the format compatibility tests.
    old_cli: Option<PathBuf>,
    no_models: bool,
    /// The gate's folder: bench documents, paths and baselines.
    gate_dir: PathBuf,
    /// Stage 5 too.
    full: bool,
    /// Stages 4 and 5 left out.
    no_bench: bool,
    known: Vec<Known>,
    checks: Vec<Check>,
}

pub fn run(args: &[String]) -> anyhow::Result<()> {
    let opt = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
    let root = root();
    let base = opt("--base").unwrap_or_else(|| "origin/main".into());
    let from: u8 = opt("--from").map_or(Ok(0), |s| s.parse()).context("--from N")?;
    let all = args.iter().any(|a| a == "--all");
    let no_models = args.iter().any(|a| a == "--no-models");
    let models = opt("--models").map(PathBuf::from).or_else(|| std::env::var_os("PDFCRAFT_CHESS_TEST_MODELS").map(PathBuf::from));
    let engine = opt("--engine").map(PathBuf::from).or_else(|| std::env::var_os("PDFCRAFT_CHESS_TEST_ENGINE").map(PathBuf::from));
    let old_cli =
        opt("--old-cli").map(PathBuf::from).or_else(|| std::env::var_os("PDFCRAFT_OLD_CLI").map(PathBuf::from)).or_else(|| installed_cli(&root));
    let target = crate::gates::target_dir();
    let gate_dir = opt("--gate-dir")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("PDFCRAFT_CHESS_GATE_DIR").map(PathBuf::from))
        .unwrap_or_else(|| target.parent().map_or_else(|| target.join("gate"), |p| p.join("gate")));
    let full = args.iter().any(|a| a == "--full");
    let no_bench = args.iter().any(|a| a == "--no-bench");
    if args.iter().any(|a| a == "--baseline") {
        let paths = bench::Paths { ocr_gt: opt("--ocr-gt").map(PathBuf::from), bench38: opt("--bench38").map(PathBuf::from) };
        let reference = opt("--baseline-ref").unwrap_or_else(|| "origin/main".into());
        return bench::baseline(&root, &gate_dir, &reference, paths, models.as_deref(), full);
    }

    let merge_base = git(&root, &["merge-base", "HEAD", &base]).with_context(|| format!("no merge base with {base} (git fetch?)"))?;
    let merge_base = merge_base.trim().to_owned();
    let mut changed: BTreeSet<String> = git(&root, &["diff", "--name-only", &merge_base])?.lines().map(str::to_owned).collect();
    changed.extend(git(&root, &["ls-files", "--others", "--exclude-standard"])?.lines().map(str::to_owned));
    let changed: Vec<String> = changed.into_iter().filter(|f| !f.is_empty()).collect();
    let mut owners: BTreeSet<Owner> = changed.iter().map(|f| owner(&root, f)).collect();
    if all {
        for dir in CHESS_CRATES {
            owners.insert(Owner::Crate { dir: (*dir).to_owned(), package: package_name(&root.join("crates").join(dir))? });
        }
    }
    let known_text = std::fs::read_to_string(root.join("xtask/known-failures.toml")).unwrap_or_default();
    let known: KnownFile = toml::from_str(&known_text).context("xtask/known-failures.toml")?;

    let mut gate = Gate {
        target,
        root,
        owners,
        changed,
        base,
        merge_base,
        models,
        engine,
        old_cli,
        no_models,
        gate_dir,
        full,
        no_bench,
        known: known.failure,
        checks: Vec::new(),
    };
    eprintln!("chess-gate: {} changed file(s) since {} ({})", gate.changed.len(), gate.base, short(&gate.merge_base));
    let stages: [Stage; 7] = [
        (0, "text", Gate::stage0),
        (1, "scans", Gate::stage1),
        (2, "lower crates", Gate::stage2),
        (3, "engine and up", Gate::stage3),
        (4, "benches by the truth", Gate::stage4),
        (4, "performance", Gate::stage4b),
        (5, "full", Gate::stage5),
    ];
    let mut failed = None;
    for (n, name, stage) in stages {
        if n < from {
            continue;
        }
        eprintln!("\n=== chess-gate stage {n}: {name} ===");
        if !stage(&mut gate) {
            failed = Some((n, name));
            break;
        }
    }
    let summary = gate.summary(failed);
    let path = gate.target.join("chess-gate.json");
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).ok();
    }
    std::fs::write(&path, serde_json::to_string_pretty(&summary)?).with_context(|| format!("writing {}", path.display()))?;
    println!();
    for c in &gate.checks {
        println!("  [{}] stage {} {:<34} {:>7.1} s  {}", if c.ok { "ok" } else { "FAIL" }, c.stage, c.name, c.seconds, first_line(&c.detail));
    }
    match failed {
        None => {
            println!("\nchess-gate: passed ({})", path.display());
            Ok(())
        }
        Some((n, name)) => bail!("stage {n} ({name}) failed; summary in {}", path.display()),
    }
}

impl Gate {
    fn record(&mut self, stage: u8, name: &str, started: Instant, result: Result<String, String>) -> bool {
        let ok = result.is_ok();
        let detail = result.unwrap_or_else(|e| e);
        if !ok {
            eprintln!("chess-gate: {name} FAILED:\n{detail}");
        }
        self.checks.push(Check { stage, name: name.to_owned(), ok, seconds: started.elapsed().as_secs_f64(), detail });
        ok
    }

    fn crates(&self) -> Vec<(String, String)> {
        self.owners
            .iter()
            .filter_map(|o| match o {
                Owner::Crate { dir, package } => Some((dir.clone(), package.clone())),
                _ => None,
            })
            .collect()
    }

    fn layer(dir: &str) -> u8 {
        crate::layers::classify(dir).and_then(|c| c.layer()).unwrap_or(9)
    }

    /// Stage 0: CRLF and formatting.
    fn stage0(&mut self) -> bool {
        let t = Instant::now();
        let crlf = crlf_files(&self.root, &self.changed);
        let ok = self.record(0, "no CRLF in changed text files", t, if crlf.is_empty() { Ok(String::new()) } else { Err(crlf.join("\n")) });
        if !ok {
            return false;
        }
        let mut packages: Vec<String> = self
            .owners
            .iter()
            .filter_map(|o| match o {
                Owner::Crate { package, .. } | Owner::App { package } => Some(package.clone()),
                Owner::Xtask => Some("xtask".into()),
                Owner::Other => None,
            })
            .collect();
        packages.dedup();
        if packages.is_empty() {
            return true;
        }
        let t = Instant::now();
        let mut args = vec!["fmt".to_owned(), "--check".into()];
        for p in &packages {
            args.extend(["-p".into(), p.clone()]);
        }
        let result = cargo(&self.root, &args, &[]);
        self.record(0, "cargo fmt --check", t, result)
    }

    /// Stage 1: the scans, in seconds.
    fn stage1(&mut self) -> bool {
        let t = Instant::now();
        let result = file_access(&self.root);
        if !self.record(1, "tools resolve their paths", t, result) {
            return false;
        }
        let t = Instant::now();
        let result = chess_catalogues(&self.root);
        if !self.record(1, "chess texts in every catalogue", t, result) {
            return false;
        }
        let t = Instant::now();
        let result = toml10(&self.root.join("parity/acrobat-features.toml"));
        if !self.record(1, "parity manifest is TOML 1.0", t, result) {
            return false;
        }
        let t = Instant::now();
        let result = executable_below_l7(&self.root);
        if !self.record(1, "nothing below L7 asks where the executable is", t, result) {
            return false;
        }
        for (name, f) in [
            ("xtask parity", crate::parity::run as fn(&[String]) -> anyhow::Result<()>),
            ("xtask layers", crate::gates::layers),
            ("xtask assets", crate::assets::run),
        ] {
            let t = Instant::now();
            let result = f(&[]).map_err(|e| format!("{e:#}"));
            if !self.record(1, name, t, result.map(|()| String::new())) {
                return false;
            }
        }
        if self.owners.contains(&Owner::Xtask) {
            let t = Instant::now();
            let result = self.tests("xtask", &[], &[]);
            if !self.record(1, "cargo test -p xtask", t, result) {
                return false;
            }
        }
        true
    }

    /// Stage 2: the changed crates below L6.
    fn stage2(&mut self) -> bool {
        let lower: Vec<(String, String)> = self.crates().into_iter().filter(|(dir, _)| Self::layer(dir) < 6).collect();
        if lower.is_empty() {
            eprintln!("chess-gate: no crate below L6 changed");
            return true;
        }
        if !self.models_ready(2) {
            return false;
        }
        for (dir, package) in &lower {
            let t = Instant::now();
            let result = cargo(&self.root, &strings(&["clippy", "-j", "2", "-p", package, "--all-targets", "--", "-D", "warnings"]), &[]);
            if !self.record(2, &format!("clippy {package}"), t, result) {
                return false;
            }
            let t = Instant::now();
            let result = self.tests(package, &[], &[]);
            if !self.record(2, &format!("tests {package}"), t, result) {
                return false;
            }
            if dir == "chess" || dir == "chessvision" {
                let t = Instant::now();
                let result = cargo(&self.root, &strings(&["check", "-j", "2", "--target", "wasm32-unknown-unknown", "-p", package]), &[]);
                if !self.record(2, &format!("wasm32 {package}"), t, result) {
                    return false;
                }
            }
        }
        true
    }

    /// Stage 3: the engine, automation, the UI and the apps.
    fn stage3(&mut self) -> bool {
        let upper: Vec<(String, String)> = self.crates().into_iter().filter(|(dir, _)| Self::layer(dir) >= 6).collect();
        let apps = self.owners.iter().any(|o| matches!(o, Owner::App { .. }));
        if upper.is_empty() && !apps {
            eprintln!("chess-gate: nothing at L6 or above changed");
            return true;
        }
        if !self.models_ready(3) {
            return false;
        }
        let t = Instant::now();
        let result = cargo(&self.root, &strings(&["check", "-j", "2", "-p", "pdfcraft-cli", "-p", "pdfcraft"]), &[]);
        if !self.record(3, "check the CLI and the app", t, result) {
            return false;
        }
        // The UI too when it changed: the web build is the same crate (CLAUDE.md, the wasm check).
        let ui = upper.iter().any(|(dir, _)| dir == "ui-egui");
        let mut wasm = strings(&["check", "-j", "2", "--target", "wasm32-unknown-unknown", "-p", "pdfcraft-engine", "-p", "pdfcraft-automation"]);
        if ui {
            wasm.extend(strings(&["-p", "pdfcraft-ui-egui"]));
        }
        let t = Instant::now();
        let result = cargo(&self.root, &wasm, &[]);
        let name = if ui { "wasm32 engine, automation and the UI" } else { "wasm32 engine and automation" };
        if !self.record(3, name, t, result) {
            return false;
        }
        for (dir, package) in &upper {
            let t = Instant::now();
            let result = cargo(&self.root, &strings(&["clippy", "-j", "2", "-p", package, "--all-targets", "--", "-D", "warnings"]), &[]);
            if !self.record(3, &format!("clippy {package}"), t, result) {
                return false;
            }
            let runs: Vec<TestArgs> = match dir.as_str() {
                "engine" => vec![(vec!["--lib".into()], vec!["chess".into()])],
                "ui-egui" => chess_test_runs(&self.root),
                _ => vec![(Vec::new(), Vec::new())],
            };
            for (targets, filter) in &runs {
                let t = Instant::now();
                let result = self.tests(package, targets, filter);
                let which = if runs.len() > 1 && !filter.is_empty() { " (it)" } else { "" };
                if !self.record(3, &format!("tests {package}{which}"), t, result) {
                    return false;
                }
            }
        }
        true
    }

    /// Whether the models and the engine are given, or `--no-models` says to run without them.
    fn models_ready(&mut self, stage: u8) -> bool {
        if self.no_models {
            return true;
        }
        let missing: Vec<&str> =
            [("--models DIR (or PDFCRAFT_CHESS_TEST_MODELS)", &self.models), ("--engine EXE (or PDFCRAFT_CHESS_TEST_ENGINE)", &self.engine)]
                .into_iter()
                .filter(|(_, p)| !p.as_ref().is_some_and(|p| p.is_absolute() && p.exists()))
                .map(|(what, _)| what)
                .collect();
        let t = Instant::now();
        let result = if missing.is_empty() {
            Ok(String::new())
        } else {
            Err(format!(
                "the tests run with the user's models and engine: pass {} as absolute paths (a worktree has no dist/app), or --no-models",
                missing.join(" and ")
            ))
        };
        self.record(stage, "models and engine given", t, result)
    }

    /// The test run's environment: the user's models and engine only through the test variables.
    fn test_env(&self) -> Vec<(String, Option<String>)> {
        let mut env: Vec<(String, Option<String>)> = vec![("PDFCRAFT_MODELS".into(), None), ("PDFCRAFT_CHESS_ENGINE".into(), None)];
        if self.no_models {
            env.push(("PDFCRAFT_REQUIRE_MODELS".into(), None));
            env.push(("PDFCRAFT_CHESS_TEST_MODELS".into(), None));
            env.push(("PDFCRAFT_CHESS_TEST_ENGINE".into(), None));
        } else {
            env.push(("PDFCRAFT_REQUIRE_MODELS".into(), Some("1".into())));
            env.push(("PDFCRAFT_CHESS_TEST_MODELS".into(), self.models.as_ref().map(|p| p.display().to_string())));
            env.push(("PDFCRAFT_CHESS_TEST_ENGINE".into(), self.engine.as_ref().map(|p| p.display().to_string())));
        }
        if let Some(cli) = &self.old_cli {
            env.push(("PDFCRAFT_OLD_CLI".into(), Some(cli.display().to_string())));
        }
        env
    }

    /// `cargo test -p package [targets] -- [filter]` with `--no-fail-fast`, judged against the
    /// known failures.
    fn tests(&self, package: &str, targets: &[String], filter: &[String]) -> Result<String, String> {
        let mut args = strings(&["test", "-j", "2", "--no-fail-fast", "-p", package]);
        args.extend(targets.iter().cloned());
        if !filter.is_empty() {
            args.push("--".into());
            args.extend(filter.iter().cloned());
        }
        let out = cargo_output(&self.root, &args, &self.test_env())?;
        let run = parse_test_run(package, &out);
        judge(&run, &self.known, package)
    }

    fn summary(&self, failed: Option<(u8, &str)>) -> serde_json::Value {
        json!({
            "base": self.base,
            "merge_base": self.merge_base,
            "changed": self.changed,
            "models": if self.no_models { json!("skipped (--no-models)") } else { json!({ "models": self.models, "engine": self.engine }) },
            "old_cli": self.old_cli,
            "gate_dir": self.gate_dir,
            "benches": if self.no_bench { json!("skipped (--no-bench)") } else { json!(true) },
            "full": self.full,
            "machine": bench::machine(),
            "passed": failed.is_none(),
            "failed_stage": failed.map(|(n, name)| json!({ "stage": n, "name": name })),
            "checks": self.checks.iter().map(|c| json!({
                "stage": c.stage, "name": c.name, "ok": c.ok, "seconds": (c.seconds * 10.0).round() / 10.0,
                "detail": c.detail.chars().take(4000).collect::<String>(),
            })).collect::<Vec<_>>(),
        })
    }
}

fn strings(args: &[&str]) -> Vec<String> {
    args.iter().map(|s| (*s).to_owned()).collect()
}

fn short(rev: &str) -> &str {
    rev.get(..10).unwrap_or(rev)
}

fn first_line(s: &str) -> &str {
    s.lines().next().unwrap_or("")
}

/// The installed build's command line beside the main checkout (`dist/app/pdfcraft-cli.exe`, or
/// without `.exe` elsewhere), when there is one: worktrees have no `dist/`, so it is looked for
/// beside the repository's common git folder.
fn installed_cli(root: &Path) -> Option<PathBuf> {
    let common = git(root, &["rev-parse", "--path-format=absolute", "--git-common-dir"]).ok()?;
    let main = PathBuf::from(common.trim()).parent()?.to_path_buf();
    ["pdfcraft-cli.exe", "pdfcraft-cli"].iter().map(|name| main.join("dist").join("app").join(name)).find(|p| p.is_file())
}

fn git(root: &Path, args: &[&str]) -> anyhow::Result<String> {
    let out = Command::new("git").args(args).current_dir(root).output().context("git")?;
    if !out.status.success() {
        bail!("git {}: {}", args.join(" "), String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn cargo_command(root: &Path, args: &[String], env: &[(String, Option<String>)]) -> Command {
    let mut c = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()));
    c.args(args).current_dir(root);
    for (k, v) in env {
        match v {
            Some(v) => c.env(k, v),
            None => c.env_remove(k),
        };
    }
    c
}

/// Run cargo with its output shown; Err with the command when it fails.
fn cargo(root: &Path, args: &[String], env: &[(String, Option<String>)]) -> Result<String, String> {
    eprintln!("$ cargo {}", args.join(" "));
    match cargo_command(root, args, env).status() {
        Ok(s) if s.success() => Ok(String::new()),
        Ok(s) => Err(format!("cargo {} exited with {s}", args.join(" "))),
        Err(e) => Err(format!("cargo {}: {e}", args.join(" "))),
    }
}

/// Run cargo and return its stdout and stderr together (tests print to stdout, cargo to stderr),
/// echoing nothing but the command. A run that fails is still returned: its tests are judged.
fn cargo_output(root: &Path, args: &[String], env: &[(String, Option<String>)]) -> Result<String, String> {
    eprintln!("$ cargo {}", args.join(" "));
    let out = cargo_command(root, args, env).output().map_err(|e| format!("cargo {}: {e}", args.join(" ")))?;
    let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
    text.push('\n');
    text.push_str(&String::from_utf8_lossy(&out.stderr));
    if !out.status.success() && !text.contains("test result:") && !text.contains("Running ") {
        return Err(format!("cargo {} failed before running tests:\n{}", args.join(" "), tail(&text, 40)));
    }
    Ok(text)
}

fn tail(text: &str, lines: usize) -> String {
    let all: Vec<&str> = text.lines().collect();
    all.get(all.len().saturating_sub(lines)..).unwrap_or(&[]).join("\n")
}

fn owner(root: &Path, file: &str) -> Owner {
    let parts: Vec<&str> = file.split('/').collect();
    match parts.as_slice() {
        ["crates", dir, _, ..] => match package_name(&root.join("crates").join(dir)) {
            Ok(package) => Owner::Crate { dir: (*dir).to_owned(), package },
            Err(_) => Owner::Other,
        },
        ["apps", dir, _, ..] => match package_name(&root.join("apps").join(dir)) {
            Ok(package) => Owner::App { package },
            Err(_) => Owner::Other,
        },
        ["xtask", _, ..] => Owner::Xtask,
        _ => Owner::Other,
    }
}

/// The `name` of the package whose `Cargo.toml` is in `dir`.
fn package_name(dir: &Path) -> anyhow::Result<String> {
    let text = std::fs::read_to_string(dir.join("Cargo.toml")).with_context(|| format!("{}/Cargo.toml", dir.display()))?;
    #[derive(Deserialize)]
    struct Manifest {
        package: Package,
    }
    #[derive(Deserialize)]
    struct Package {
        name: String,
    }
    let m: Manifest = toml::from_str(&text).with_context(|| format!("{}/Cargo.toml", dir.display()))?;
    Ok(m.package.name)
}

/// Changed files that exist, are text (no NUL byte, not marked binary by extension) and hold a
/// CRLF line ending. `.gitattributes` sets `* -text`, so what is written is what is committed.
fn crlf_files(root: &Path, changed: &[String]) -> Vec<String> {
    const BINARY: &[&str] = &["pdf", "p12", "pfb", "ttf", "otf", "icc", "icns", "ico", "png", "jpg", "jpeg", "brotli", "woff", "woff2", "onnx"];
    changed
        .iter()
        .filter(|f| !Path::new(f).extension().and_then(|e| e.to_str()).is_some_and(|e| BINARY.contains(&e.to_ascii_lowercase().as_str())))
        .filter_map(|f| {
            let bytes = std::fs::read(root.join(f)).ok()?;
            (!bytes.contains(&0) && bytes.windows(2).any(|w| w == b"\r\n")).then(|| format!("{f}: CRLF line endings (the repository keeps LF)"))
        })
        .collect()
}

/// Every file of `dir` and its folders whose name `wanted` accepts, sorted. A folder whose name
/// starts with `tests` is left out: it holds a module's tests.
fn source_files(dir: &Path, wanted: fn(&str) -> bool) -> Result<Vec<PathBuf>, String> {
    let mut found = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(folder) = stack.pop() {
        let entries = std::fs::read_dir(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if path.is_dir() {
                if !name.starts_with("tests") {
                    stack.push(path);
                }
            } else if wanted(&name) {
                found.push(path);
            }
        }
    }
    found.sort();
    Ok(found)
}

/// `path` as the messages name it: relative to `root`, with `/`.
fn shown_path(root: &Path, path: &Path) -> String {
    path.strip_prefix(root).unwrap_or(path).to_string_lossy().replace('\\', "/")
}

/// The file-access scan over `crates/automation/src/` and its folders.
fn file_access(root: &Path) -> Result<String, String> {
    let mut offenders = Vec::new();
    for path in source_files(&root.join("crates/automation/src"), file_access_scan::scanned)? {
        let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        offenders.extend(file_access_scan::offenders(&shown_path(root, &path), &text));
    }
    if offenders.is_empty() { Ok(String::new()) } else { Err(format!("resolve the path with `self.resolve` first:\n{}", offenders.join("\n"))) }
}

/// Crates below L7 that may still ask the system where the executable is, and why.
const EXECUTABLE_BELOW_L7: &[(&str, &str)] =
    &[("ocr", "upstream PdfCraft's OCR model search (`Models::search_dirs`), which plan A9 leaves to the upstream crate")];

/// Plan A9-T3 (R3-07): where the app is gets decided once, in `platform::app_dirs` (L7), and is
/// passed down as a parameter; no crate below L7 calls `current_exe` (bar
/// [`EXECUTABLE_BELOW_L7`]). Test code is left out: files named `tests*.rs`, folders named
/// `tests*`, and a file's test module (from its first `#[cfg(test)]` on).
fn executable_below_l7(root: &Path) -> Result<String, String> {
    let crates = root.join("crates");
    let entries = std::fs::read_dir(&crates).map_err(|e| format!("{}: {e}", crates.display()))?;
    let mut offenders = Vec::new();
    let mut dirs: Vec<String> = entries.flatten().filter(|e| e.path().is_dir()).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    dirs.sort();
    for dir in dirs {
        let below =
            crate::layers::classify(&dir).is_some_and(|c| matches!(c, crate::layers::Class::Layer(l) | crate::layers::Class::Standalone(l) if l < 7));
        if !below || EXECUTABLE_BELOW_L7.iter().any(|(d, _)| *d == dir) {
            continue;
        }
        for path in source_files(&crates.join(&dir).join("src"), |name| name.ends_with(".rs") && !name.starts_with("tests"))? {
            let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            offenders.extend(asks_for_executable(&shown_path(root, &path), &text));
        }
    }
    offenders.sort();
    if offenders.is_empty() {
        Ok(String::new())
    } else {
        Err(format!("pass the install folder down from `platform::app_dirs::AppDirs` instead (plan A9-T3):\n{}", offenders.join("\n")))
    }
}

/// The lines of `text` (the file `name`) before its test module whose code calls `current_exe`,
/// as `name:line: text`. A `//` comment is not code.
fn asks_for_executable(name: &str, text: &str) -> Vec<String> {
    let code = text.split("\n#[cfg(test)]").next().unwrap_or("");
    code.lines()
        .enumerate()
        .filter(|(_, line)| line.split("//").next().unwrap_or("").contains("current_exe"))
        .map(|(n, line)| format!("{name}:{}: {}", n + 1, line.trim()))
        .collect()
}

/// The chess texts of `crates/ui-egui/src/chess*.rs` in every catalogue (all 22, plan A9-I14b),
/// a `tl_ctx!` text under its own context (plan A9-I14c).
fn chess_catalogues(root: &Path) -> Result<String, String> {
    let src = root.join("crates/ui-egui/src");
    let mut texts = BTreeSet::new();
    let entries = std::fs::read_dir(&src).map_err(|e| format!("{}: {e}", src.display()))?;
    for entry in entries.flatten() {
        let path = entry.path();
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if chess_i18n_scan::is_chess_source(&name) {
            let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            texts.extend(chess_i18n_scan::tl_texts(&text.replace("\r\n", "\n")));
        }
    }
    let i18n = src.join("i18n");
    let mut catalogues = Vec::new();
    let entries = std::fs::read_dir(&i18n).map_err(|e| format!("{}: {e}", i18n.display()))?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|e| e == "tsv") {
            let code = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            catalogues.push((code, std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?));
        }
    }
    if catalogues.is_empty() {
        // Nothing to compare with is not a pass: the scan would say nothing for ever.
        return Err(format!("{}: no catalogue (*.tsv) to look the {} chess texts up in", i18n.display(), texts.len()));
    }
    let missing = chess_i18n_scan::missing(&texts, &catalogues);
    if missing.is_empty() {
        Ok(format!("{} chess texts", texts.len()))
    } else {
        let lines: Vec<String> = missing
            .iter()
            .map(|(code, lacks)| {
                let first: Vec<String> = lacks.iter().take(5).map(chess_i18n_scan::shown).collect();
                format!("{code}.tsv lacks {}: {}", lacks.len(), first.join(", "))
            })
            .collect();
        Err(format!("add each new chess text to every catalogue (a contextual one under its context):\n{}", lines.join("\n")))
    }
}

/// A TOML 1.1 escape (`\xHH`, `\e`) in a basic string: TOML 1.0 tools (Python's tomllib, many
/// editors) refuse the whole file. Each backslash escape is read in order, so `\\x` is not one.
fn toml10(path: &Path) -> Result<String, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut bad = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let mut chars = line.chars();
        while let Some(c) = chars.next() {
            if c == '\\' {
                match chars.next() {
                    Some('x') | Some('e') => bad.push(format!("{}:{}: a TOML 1.1 escape (write the character itself)", path.display(), n + 1)),
                    _ => {}
                }
            }
        }
    }
    if bad.is_empty() { Ok(String::new()) } else { Err(bad.join("\n")) }
}

/// One `cargo test` run: its target arguments and its test name filter.
type TestArgs = (Vec<String>, Vec<String>);

/// ui-egui's chess integration tests: the targets whose file name starts with `chess`, and the
/// chess modules of the crate's one shared target (`tests/it/chess*`), which are named by a
/// filter; a filter would drop tests of the first kind, so the two run apart. A crate with
/// neither runs all its tests.
fn chess_test_runs(root: &Path) -> Vec<TestArgs> {
    let chess_modules = |dir: PathBuf| -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.starts_with("chess")).collect())
            .unwrap_or_default();
        names.sort();
        names
    };
    let tests = root.join("crates/ui-egui/tests");
    let targets: Vec<String> =
        chess_modules(tests.clone()).iter().filter_map(|n| n.strip_suffix(".rs")).flat_map(|n| ["--test".to_owned(), n.to_owned()]).collect();
    let mut runs = Vec::new();
    if !targets.is_empty() {
        runs.push((targets, Vec::new()));
    }
    if !chess_modules(tests.join("it")).is_empty() {
        runs.push((strings(&["--test", "it"]), strings(&["chess"])));
    }
    if runs.is_empty() {
        runs.push((Vec::new(), Vec::new()));
    }
    runs
}

/// What one `cargo test` printed: each test's name and whether it passed, and the targets whose
/// process died.
#[derive(Debug, Default, PartialEq)]
struct TestRun {
    /// `<package> <name>` → passed.
    tests: BTreeMap<String, bool>,
    /// `<package> <target> (crashed)`, the target as cargo's rerun hint names it (`--test content`).
    crashed: Vec<String>,
}

/// Read a `cargo test` run. Tests print `test <name> ... ok|FAILED` (stdout). A target that fails
/// makes cargo print ``error: test failed, to rerun pass `<target>` `` and then why (stderr,
/// within a few lines): exit code 101 is failed tests, already counted; any other (an access
/// violation, a stack overflow) is a process that died, which prints no `FAILED` line for the
/// test that killed it. stdout and stderr arrive apart, so nothing here depends on their order.
fn parse_test_run(package: &str, out: &str) -> TestRun {
    let mut run = TestRun::default();
    let lines: Vec<&str> = out.lines().collect();
    for (i, line) in lines.iter().enumerate() {
        let l = line.trim();
        if let Some(rest) = l.strip_prefix("test ") {
            if let Some(name) = rest.strip_suffix(" ... ok") {
                run.tests.insert(format!("{package} {name}"), true);
            } else if let Some(name) = rest.strip_suffix(" ... FAILED") {
                run.tests.insert(format!("{package} {name}"), false);
            }
        } else if let Some(rest) = l.strip_prefix("error: test failed, to rerun pass `") {
            let target = rest.split('`').next().unwrap_or(rest);
            let why = lines.get(i + 1..(i + 5).min(lines.len())).unwrap_or(&[]).join(" ");
            let died = why.contains("exit code") && !why.contains("exit code: 101");
            let crashed = format!("{package} {target} (crashed)");
            if died && !run.crashed.contains(&crashed) {
                run.crashed.push(crashed);
            }
        }
    }
    run
}

/// Fail on a failure the list does not hold and on a listed (non-flaky) test that passed.
fn judge(run: &TestRun, known: &[Known], package: &str) -> Result<String, String> {
    let listed = |name: &str| known.iter().find(|k| k.test == name);
    let mut problems = Vec::new();
    let mut tolerated = Vec::new();
    for (name, passed) in &run.tests {
        match (passed, listed(name)) {
            (false, None) => problems.push(format!("FAILED: {name}")),
            (false, Some(k)) => tolerated.push(format!("{name} ({})", k.reason)),
            (true, Some(k)) if k.kind != "flaky" => {
                problems.push(format!("passes again, take it out of xtask/known-failures.toml: {name}"));
            }
            _ => {}
        }
    }
    for name in &run.crashed {
        match listed(name) {
            None => problems.push(format!("CRASHED: {name}")),
            Some(k) => tolerated.push(format!("{name} ({})", k.reason)),
        }
    }
    let passed = run.tests.values().filter(|p| **p).count();
    if run.tests.is_empty() && run.crashed.is_empty() {
        return Err(format!("{package}: no test ran"));
    }
    if problems.is_empty() {
        Ok(format!("{passed} passed, {} known failure(s) tolerated: {}", tolerated.len(), tolerated.join("; ")))
    } else {
        Err(problems.join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(test: &str, kind: &str) -> Known {
        Known { test: test.into(), reason: "why".into(), since: "2026-11-11".into(), kind: kind.into() }
    }

    #[test]
    fn a_test_run_is_read_test_by_test() {
        let out = "     Running unittests src/lib.rs (target/debug/deps/x.exe)\n\
                   test a::ok_one ... ok\n\
                   test a::bad_one ... FAILED\n\
                   test result: FAILED. 1 passed; 1 failed\n";
        let run = parse_test_run("pdfcraft-x", out);
        assert_eq!(run.tests.get("pdfcraft-x a::ok_one"), Some(&true));
        assert_eq!(run.tests.get("pdfcraft-x a::bad_one"), Some(&false));
        assert!(run.crashed.is_empty());
    }

    #[test]
    fn a_crashed_target_is_named() {
        let out = "test a ... ok\n\
                   error: test failed, to rerun pass `--test content`\n\
                   \n\
                   Caused by:\n\
                   process didn't exit successfully: `content.exe` (exit code: 0xc0000005, STATUS_ACCESS_VIOLATION)\n\
                   error: test failed, to rerun pass `--lib`\n\
                   \n\
                   Caused by:\n\
                   process didn't exit successfully: `lib.exe` (exit code: 101)\n";
        let run = parse_test_run("pdfcraft-ui-egui", out);
        assert_eq!(run.crashed, ["pdfcraft-ui-egui --test content (crashed)"], "exit code 101 is failed tests, not a crash");
    }

    #[test]
    fn the_known_failures_decide_and_never_hide_a_fix() {
        let mut run = TestRun::default();
        run.tests.insert("p a".into(), false);
        run.tests.insert("p b".into(), true);
        assert!(judge(&run, &[], "p").unwrap_err().contains("FAILED: p a"));
        assert!(judge(&run, &[known("p a", "upstream")], "p").is_ok());
        let fixed = judge(&run, &[known("p a", "upstream"), known("p b", "upstream")], "p").unwrap_err();
        assert!(fixed.contains("passes again") && fixed.contains("p b"), "{fixed}");
        assert!(judge(&run, &[known("p a", "upstream"), known("p b", "flaky")], "p").is_ok(), "a flaky test may pass");
        assert!(judge(&TestRun::default(), &[], "p").unwrap_err().contains("no test ran"));
    }

    #[test]
    fn toml_1_1_escapes_are_found_and_doubled_backslashes_are_not() {
        let dir = std::env::temp_dir().join(format!("chess-gate-toml-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("p.toml");
        std::fs::write(&f, "a = \"it\\x27s\"\nb = \"C:\\\\x\"\nc = \"tab\\t\"\n").unwrap();
        let err = toml10(&f).unwrap_err();
        assert!(err.contains(":1:") && !err.contains(":2:") && !err.contains(":3:"), "{err}");
        std::fs::write(&f, "a = \"it's\"\n").unwrap();
        assert!(toml10(&f).is_ok());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn crlf_is_found_in_text_and_ignored_in_binaries() {
        let dir = std::env::temp_dir().join(format!("chess-gate-crlf-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.rs"), "fn a() {}\r\n").unwrap();
        std::fs::write(dir.join("b.rs"), "fn b() {}\n").unwrap();
        std::fs::write(dir.join("c.png"), b"\r\n\0").unwrap();
        let found = crlf_files(&dir, &["a.rs".into(), "b.rs".into(), "c.png".into(), "gone.rs".into()]);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].starts_with("a.rs"));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A9-T3: a call in code is found, one in a comment or in the test module is not.
    #[test]
    fn a_call_for_the_executable_is_found_in_code_only() {
        let text = "fn a() {}\n// std::env::current_exe() in a comment\nfn b() { let e = std::env::current_exe(); }\n#[cfg(test)]\nmod tests { fn c() { std::env::current_exe(); } }\n";
        assert_eq!(asks_for_executable("x.rs", text), vec!["x.rs:3: fn b() { let e = std::env::current_exe(); }".to_owned()]);
    }

    /// The tools' source sits in folders too, and a module's tests in `tests/` or `tests_x/`.
    #[test]
    fn the_source_walk_reads_folders_and_leaves_tests_out() {
        let dir = std::env::temp_dir().join(format!("chess-gate-walk-{}", std::process::id()));
        for (file, text) in [
            ("crates/automation/src/a.rs", "fn ok() {}\n"),
            ("crates/automation/src/deep/er/b.rs", "fn tool() {\n    std::fs::read(\"x\");\n}\n"),
            ("crates/automation/src/deep/tests/c.rs", "fn t() {\n    std::fs::read(\"x\");\n}\n"),
            ("crates/automation/src/tests_deep/d.rs", "fn t() {\n    std::fs::read(\"x\");\n}\n"),
        ] {
            let path = dir.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        let err = file_access(&dir).unwrap_err();
        assert!(err.contains("crates/automation/src/deep/er/b.rs:2"), "{err}");
        assert_eq!(err.lines().count(), 2, "only the tool's own line: {err}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn chess_ui_tests_are_found_as_targets_and_as_modules_of_the_shared_one() {
        let dir = std::env::temp_dir().join(format!("chess-gate-targets-{}", std::process::id()));
        let tests = dir.join("crates/ui-egui/tests");
        std::fs::create_dir_all(tests.join("it")).unwrap();
        assert_eq!(chess_test_runs(&dir), [(Vec::new(), Vec::new())], "no chess test: the whole crate");
        std::fs::write(tests.join("it/main.rs"), "").unwrap();
        std::fs::write(tests.join("it/chess_golden.rs"), "").unwrap();
        let shared = (strings(&["--test", "it"]), strings(&["chess"]));
        assert_eq!(chess_test_runs(&dir), std::slice::from_ref(&shared));
        std::fs::write(tests.join("chess.rs"), "").unwrap();
        std::fs::write(tests.join("other.rs"), "").unwrap();
        assert_eq!(chess_test_runs(&dir), [(strings(&["--test", "chess"]), Vec::new()), shared]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_committed_tree_passes_the_scans() {
        let root = root();
        executable_below_l7(&root).unwrap();
        file_access(&root).unwrap();
        chess_catalogues(&root).unwrap();
        toml10(&root.join("parity/acrobat-features.toml")).unwrap();
        let known: KnownFile = toml::from_str(&std::fs::read_to_string(root.join("xtask/known-failures.toml")).unwrap()).unwrap();
        assert!(known.failure.iter().all(|k| matches!(k.kind.as_str(), "upstream" | "machine" | "flaky") && !k.reason.is_empty()));
    }
}
