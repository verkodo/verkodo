// SPDX-License-Identifier: AGPL-3.0-or-later
//! The command line of verkodo: checking knowledge, letting Lean check it and writing HTML;
//! the API with the web app, and the API's description.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use kernoid_runtime::error::{Error, Result};
use kernoid_runtime::{bail, commands, format_err};

use verkodo_service::knowledge::{self, Diagnostic, Report, Severity, Status};

commands! {
    /// Truth code – mathematics and law written formally, checked by machine.
    struct Cli {
        #[arg(command)]
        command: Command,
    }
}

commands! {
    enum Command {
        /// Parses, resolves and checks `.vk` files.
        Check {
            #[arg(flatten)]
            input: Input,
        },
        /// Prints every declaration and what it refers to.
        Graph {
            #[arg(flatten)]
            input: Input,
            /// The language of the labels.
            #[arg(long, default = "de")]
            lang: String,
        },
        /// Exports to Lean 4 and lets Lean check definitions, bridges and proofs.
        Prove {
            #[arg(flatten)]
            input: Input,
            #[arg(flatten)]
            lean: Lean,
        },
        /// Writes a site to read in – a home page, one article per module, one page per path, search and nested hover.
        Render {
            #[arg(flatten)]
            input: Input,
            /// Where the pages go.
            #[arg(long, short = 'o', default = "out")]
            out: PathBuf,
            /// The language of the pages.
            #[arg(long, default = "de")]
            lang: String,
            /// The name of the site, e.g. of the repository of the knowledge.
            #[arg(long, default = "verkodo")]
            title: String,
            /// Lets Lean check first and shows its verdict on the pages.
            #[arg(long)]
            prove: bool,
            #[arg(flatten)]
            lean: Lean,
        },
        /// Writes paths as PDF through Typst – every term a link to its step or to the appendix.
        Pdf {
            #[arg(flatten)]
            input: Input,
            /// Only this path (its id, or its name within the module); otherwise every path.
            #[arg(long)]
            path: Option<String>,
            /// Where the Typst documents and PDFs go.
            #[arg(long, short = 'o', default = "out")]
            out: PathBuf,
            /// The language of the documents.
            #[arg(long, default = "de")]
            lang: String,
            /// Lets Lean check first and shows its verdict, and what Lean says about Lean and Mathlib names.
            #[arg(long)]
            prove: bool,
            #[arg(flatten)]
            lean: Lean,
            /// The Typst command.
            #[arg(long, default = "typst")]
            typst: String,
            /// A directory with the IBM Plex fonts; without it the fonts Typst brings along.
            #[arg(long)]
            fonts: Option<PathBuf>,
        },
        /// Evaluates a norm for given inputs and prints every member with its value – exactly, as fractions.
        Eval {
            #[arg(flatten)]
            input: Input,
            /// The norm, by its id (`de.ustg.p19.small_business`).
            #[arg(long)]
            norm: String,
            /// An input as `name=value` (repeatable): `true`, `40000`, `2026-02-28`, a value of an enumeration by name,
            /// records and lists as JSON.
            #[arg(long = "set")]
            set: Vec<String>,
            /// Many cases at once: a file with one JSON object of inputs per line (values as strings or JSON); prints one
            /// JSON object of results per line.
            #[arg(long)]
            cases: Option<PathBuf>,
            /// Prints one JSON object (name → value) instead of lines.
            #[arg(long)]
            json: bool,
        },
        /// Writes norms as Rust, with tests that compare it with verkodo's own evaluation – for programs that need the rules.
        Rust {
            #[arg(flatten)]
            input: Input,
            /// The file to write; the tests go to `<name>_cases.rs` next to it.
            #[arg(long, short = 'o', required)]
            out: PathBuf,
            /// The type of whole numbers: `i64` or `i128`.
            #[arg(long, default = "i64")]
            int: String,
            /// A unit that only names things, as `<unit>=<type>`: `u64`, `u128` or `[u8; 32]`.
            #[arg(long)]
            key: Vec<String>,
            /// Writes no tests.
            #[arg(long)]
            no_cases: bool,
            /// Changes nothing; names the files that would change and fails if there are any.
            #[arg(long)]
            check: bool,
            /// Lets Lean check that the Rust of every rule computes what the norm says.
            #[arg(long)]
            prove: bool,
            #[arg(flatten)]
            lean: Lean,
        },
        /// How far each language of the translation files is: texts translated of those written, and which are missing.
        Translations {
            #[arg(flatten)]
            input: Input,
            /// Also lists every missing text.
            #[arg(long)]
            missing: bool,
        },
        /// Writes `.vk` files in one way of writing – with delimiters or by indentation – and tabs as spaces. Files with
        /// errors are left as they are.
        Fmt {
            #[arg(flatten)]
            input: Input,
            /// `delimiters` ({ … }, "…", ```) or `indentation`; without it, only tabs become spaces.
            #[arg(long)]
            style: Option<String>,
            /// The widest a line of text may be: longer labels, texts, criteria and sources are broken into lines (Lean
            /// code and expressions never). Needs `--style`.
            #[arg(long)]
            width: Option<usize>,
            /// Changes nothing; names the files that would change and fails if there are any.
            #[arg(long)]
            check: bool,
        },
        /// The language server (LSP over stdin and stdout) for editors: diagnostics, hover, go-to-definition, outline.
        Lsp,
        /// The API and the web app on this device.
        Serve {
            /// The port on 127.0.0.1.
            #[arg(long, default = "8080")]
            port: u16,
            /// Lets the web editor have its files checked by Lean in this Lean project. Lean runs the code it is given:
            /// switch it on only where whoever can reach the server may run code on this device.
            #[arg(long)]
            lean: Option<PathBuf>,
        },
        /// Prints the API's description in OpenAPI – what api/openapi.json holds.
        Openapi,
        /// Prints the licences of what others made and is in the program.
        Licenses,
    }
}

commands! {
    struct Input {
        /// `.vk` files, or directories to search for them.
        #[arg(required)]
        paths: Vec<PathBuf>,
    }
}

commands! {
    struct Lean {
        /// The Lean project (lakefile with Mathlib); the generated files go to its `generated/`.
        #[arg(long = "lean", default = "lean")]
        dir: PathBuf,
    }
}

fn main() -> Result<ExitCode> {
    match kernoid_runtime::cli::parse::<Cli>("verkodo", env!("CARGO_PKG_VERSION")).command {
        Command::Check { input } => knowledge_command(&input.paths, None, |_, _, _| Ok(())),
        Command::Graph { input, lang } => knowledge_command(&input.paths, None, |sources, analysis, _| {
            print!("{}", analysis.graph(sources, &lang));
            Ok(())
        }),
        Command::Prove { input, lean } => knowledge_command(&input.paths, Some(&lean.dir), |_, _, _| Ok(())),
        Command::Render { input, out, lang, title, prove, lean } => {
            let lean_dir = prove.then_some(lean.dir.as_path());
            knowledge_command(&input.paths, lean_dir, |sources, analysis, report| {
                let wasm = verkodo_web::wasm();
                for page in knowledge::render(sources, analysis, report, &out, &lang, &title, wasm)? {
                    eprintln!("wrote {}", page.display());
                }
                // verkodo's WebAssembly in the site brings the licences of what is in it.
                if let (Some(_), Some(licenses)) = (wasm, verkodo_web::licenses()) {
                    let file = out.join("assets").join("licenses.txt");
                    std::fs::write(&file, licenses)?;
                    eprintln!("wrote {}", file.display());
                }
                Ok(())
            })
        }
        Command::Pdf { input, path, out, lang, prove, lean, typst, fonts } => {
            let lean_dir = prove.then_some(lean.dir.as_path());
            let typst = knowledge::TypstOptions { command: typst, fonts };
            knowledge_command(&input.paths, lean_dir, |sources, analysis, report| {
                let paths = knowledge::select_paths(analysis, path.as_deref());
                if paths.is_empty() {
                    bail!("no path {}", path.as_deref().map(|p| format!("`{p}`")).unwrap_or_default());
                }
                for file in knowledge::pdf(sources, analysis, report, &paths, &out, &lang, &typst)? {
                    eprintln!("wrote {}", file.display());
                }
                Ok(())
            })
        }
        Command::Rust { input, out, int, key, no_cases, check, prove, lean } => {
            let Some(width) = knowledge::Width::parse(&int) else {
                bail!("no type `{int}` for whole numbers – `i64` or `i128`")
            };
            let mut keys = Vec::new();
            for k in &key {
                match k.split_once('=').map(|(unit, t)| (unit, knowledge::Key::parse(t))) {
                    Some((unit, Some(t))) => keys.push((unit.trim().to_string(), t)),
                    _ => bail!("`{k}` is no key – `<unit>=u64`, `<unit>=u128` or `<unit>=[u8; 32]`"),
                }
            }
            let options = knowledge::RustOptions { width, keys, cases: !no_cases, check };
            rust(&input.paths, &out, &options, prove.then_some(lean.dir.as_path()))
        }
        Command::Translations { input, missing } => knowledge_command(&input.paths, None, |sources, analysis, _| {
            let coverage = analysis.coverage(sources);
            if coverage.is_empty() {
                println!("no translations");
            }
            for ((module, lang), c) in coverage {
                let percent = (c.translated * 100).checked_div(c.total).unwrap_or(100);
                println!("{module} {lang}: {} of {} texts ({percent} %)", c.translated, c.total);
                if missing {
                    for (id, field) in c.missing {
                        println!("  {id} {}", field.keyword());
                    }
                }
            }
            Ok(())
        }),
        Command::Fmt { input, style, width, check } => fmt(&input.paths, style.as_deref(), width, check),
        Command::Eval { input, norm, set, cases, json } => {
            knowledge_command(&input.paths, None, |sources, analysis, _| {
                let run = |inputs: &std::collections::HashMap<String, String>| {
                    knowledge::evaluate(sources, analysis, &norm, inputs).ok_or_else(|| format_err!("no norm `{norm}`"))
                };
                let as_json = |values: &[(String, String, bool)]| {
                    serde_json::Value::Object(
                        values.iter().map(|(k, v, _)| (k.clone(), serde_json::Value::String(v.clone()))).collect(),
                    )
                };
                if let Some(file) = &cases {
                    for line in std::fs::read_to_string(file)?.lines().filter(|l| !l.trim().is_empty()) {
                        let obj: serde_json::Map<String, serde_json::Value> = serde_json::from_str(line)?;
                        let inputs = obj
                            .into_iter()
                            .map(|(k, v)| (k, if let serde_json::Value::String(s) = v { s } else { v.to_string() }))
                            .collect();
                        println!("{}", as_json(&run(&inputs)?));
                    }
                    return Ok(());
                }
                let mut inputs = std::collections::HashMap::new();
                for kv in &set {
                    let (k, v) = kv.split_once('=').ok_or_else(|| format_err!("`{kv}`: write name=value"))?;
                    inputs.insert(k.trim().to_string(), v.trim().to_string());
                }
                let values = run(&inputs)?;
                if json {
                    println!("{}", as_json(&values));
                } else {
                    for (name, value, known) in &values {
                        println!("{name} = {value}{}", if *known { "" } else { "  (not known)" });
                    }
                }
                Ok(())
            })
        }
        Command::Lsp => {
            verkodo_lsp::stdio().map_err(Error::msg)?;
            Ok(ExitCode::SUCCESS)
        }
        Command::Serve { port, lean } => {
            let ready = |address: std::net::SocketAddr| println!("verkodo at http://{address} – Ctrl-C ends");
            tokio::runtime::Runtime::new()?.block_on(verkodo_api::serve(
                verkodo_web::around(verkodo_api::router(lean)),
                port,
                ready,
            ))?;
            Ok(ExitCode::SUCCESS)
        }
        Command::Openapi => {
            println!("{}", verkodo_api::openapi());
            Ok(ExitCode::SUCCESS)
        }
        Command::Licenses => {
            kernoid_runtime::cli::print_text(&licenses());
            Ok(ExitCode::SUCCESS)
        }
    }
}

/// The licences of what others made and is in the program (`scripts/licenses.py`); the web editor brings its own.
const LICENSES: &str = include_str!("../licenses.txt");

fn licenses() -> String {
    // Without a build of web/ there is nothing of it in the program either.
    verkodo_web::licenses().map_or(LICENSES.to_owned(), |web| format!("{LICENSES}{}\n{web}", "-".repeat(80)))
}

/// `verkodo rust`: the norms of the paths as Rust, and on request the proof that it computes what they say.
fn rust(paths: &[PathBuf], out: &Path, options: &knowledge::RustOptions, lean: Option<&Path>) -> Result<ExitCode> {
    let mut failed = false;
    let done = knowledge_command(paths, None, |sources, analysis, _| {
        if sources.diags.iter().chain(&analysis.diags).any(|d| d.severity == Severity::Error) {
            eprintln!("no Rust written: fix the errors first");
            return Ok(());
        }
        let (written, changed) = knowledge::rust(sources, analysis, out, options)?;
        for d in &written.diags {
            eprintln!("{}", sources.format(d));
        }
        for file in &changed {
            eprintln!("{} {}", if options.check { "would change" } else { "wrote" }, file.display());
        }
        failed |= options.check && !changed.is_empty();
        eprintln!("Rust: {} rules", written.rules);
        if let Some(c) = &written.cases {
            eprintln!("tests: {} cases, {} of {} small changes to the rules noticed", c.count, c.noticed, c.changes);
            for change in &c.unnoticed {
                eprintln!("  not noticed: {change}");
            }
        }
        if let Some(dir) = lean {
            eprintln!("checking with Lean in {} …", dir.display());
            let proved = knowledge::prove_rust(sources, analysis, options.width, dir)?;
            for (rule, why) in &proved.failed {
                eprintln!("no proof for `{}`: {}", analysis.symbols[*rule].id, why.lines().next().unwrap_or_default());
            }
            eprintln!("Lean: {} rules proved to be the norm's, {} not", proved.proved.len(), proved.failed.len());
            failed |= !proved.failed.is_empty();
        }
        Ok(())
    })?;
    Ok(if failed { ExitCode::FAILURE } else { done })
}

/// `verkodo fmt`: every `.vk` file of the paths in the way of writing asked for.
fn fmt(paths: &[PathBuf], style: Option<&str>, width: Option<usize>, check: bool) -> Result<ExitCode> {
    let style = match style {
        None => None,
        Some("delimiters") => Some(knowledge::Style::Delimiters),
        Some("indentation") => Some(knowledge::Style::Indentation),
        Some(other) => bail!("no way of writing `{other}` – `delimiters` or `indentation`"),
    };
    let sources = knowledge::load(paths)?;
    let mut changed = 0;
    let mut failed = 0;
    for file in &sources.files {
        let result = match style {
            Some(style) => knowledge::format_with(&file.text, knowledge::FormatOptions { style, width }),
            None => Ok(knowledge::spaces_for_tabs(&file.text)),
        };
        match result {
            Ok(text) if text != file.text => {
                changed += 1;
                if check {
                    eprintln!("would change {}", file.path);
                } else {
                    std::fs::write(&file.path, text)?;
                    eprintln!("wrote {}", file.path);
                }
            }
            Ok(_) => {}
            Err(why) => {
                failed += 1;
                eprintln!("{}: {why}", file.path);
            }
        }
    }
    Ok(if failed > 0 || (check && changed > 0) { ExitCode::FAILURE } else { ExitCode::SUCCESS })
}

/// Loads and checks the sources, lets Lean check them if `lean_dir` is given, prints the diagnostics, runs `then` and
/// fails if there are errors.
fn knowledge_command(
    paths: &[PathBuf],
    lean_dir: Option<&Path>,
    then: impl FnOnce(&knowledge::Sources, &knowledge::Analysis, Option<&Report>) -> Result<()>,
) -> Result<ExitCode> {
    let sources = knowledge::load(paths)?;
    let analysis = knowledge::analyze(&sources);
    let mut diags: Vec<Diagnostic> = sources.diags.iter().chain(&analysis.diags).cloned().collect();
    let has_errors = |d: &[Diagnostic]| d.iter().any(|x| x.severity == Severity::Error);

    let mut report = None;
    if let Some(lean_dir) = lean_dir {
        if has_errors(&diags) {
            eprintln!("not exporting to Lean: fix the errors first");
        } else {
            eprintln!("checking with Lean in {} …", lean_dir.display());
            let outcome = knowledge::prove(&sources, &analysis, lean_dir)?;
            diags.extend(outcome.diags);
            summary(&outcome.report);
            report = Some(outcome.report);
        }
    }

    diags.sort_by_key(|d| (d.file, d.span.start, d.severity));
    for d in &diags {
        eprintln!("{}", sources.format(d));
    }
    let errors = diags.iter().filter(|d| d.severity == Severity::Error).count();
    let warnings = diags.len() - errors;
    then(&sources, &analysis, report.as_ref())?;
    eprintln!(
        "{} files, {} declarations, {errors} errors, {warnings} warnings",
        sources.files.len(),
        analysis.symbols.len()
    );
    Ok(if errors > 0 { ExitCode::FAILURE } else { ExitCode::SUCCESS })
}

fn summary(r: &Report) {
    let count = |f: fn(&Status) -> bool| r.status.values().filter(|s| f(s)).count();
    eprintln!(
        "Lean: {} checked, {} open (sorry), {} rejected",
        count(|s| *s == Status::Checked),
        count(|s| *s == Status::Open),
        count(|s| matches!(s, Status::Failed(_)))
    );
}

#[cfg(test)]
mod tests {
    use super::{Cli, licenses};

    #[test]
    fn it_brings_the_licences_of_what_is_in_it() {
        let all = licenses();
        let has = |name: &str| all.lines().any(|line| line == name);
        assert!(has("Rust's standard library") && has("tokio") && has("Crimson Pro"));
        assert_eq!(has("svelte"), verkodo_web::wasm().is_some());
    }

    /// Every command, option and default is there and read as it was written down; the cases are what verkodo 0.6.1,
    /// built with clap, read, and those of the commands that came later.
    #[test]
    fn reads_its_arguments() {
        let differences = kernoid_runtime::cli::differences::<Cli>(
            "verkodo",
            include_str!("testdata/outline.txt"),
            include_str!("testdata/cases.txt"),
        );
        assert!(differences.is_empty(), "{}", differences.join("\n"));
    }
}
