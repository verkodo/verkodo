// SPDX-License-Identifier: AGPL-3.0-or-later
//! Pages of verkodo knowledge, one content in several formats – each a feature: `html` (a site to read in: a home
//! page, one article per module, one page per path to work through, a tree, a search, links both ways; every resolved
//! name is a link with a hover card whose links lead deeper, nothing loaded from elsewhere), `typst` (a path as a
//! document for PDF: links and an appendix instead of hover), `markdown` (hover in editors).

#![cfg_attr(not(any(feature = "html", feature = "typst", feature = "markdown")), allow(dead_code))]

use std::fmt::Write as _;
#[cfg(feature = "html")]
use std::io;
#[cfg(feature = "html")]
use std::path::{Path, PathBuf};

use verkodo_core::analysis::is_web_address;
use verkodo_core::proof::{Key, LeanName, Report, Status};
use verkodo_core::{Analysis, Loc, Sources, SymKind, Target};
use verkodo_syntax::ast::*;

#[cfg(feature = "html")]
mod assets;
mod format;
#[cfg(feature = "markdown")]
mod markdown;
#[cfg(feature = "html")]
mod site;
#[cfg(feature = "typst")]
mod typst;

use format::Format;
#[cfg(feature = "html")]
use format::{Html, esc};
#[cfg(feature = "markdown")]
pub use markdown::{goals_hover, lean_hover, symbol_hover};
#[cfg(feature = "typst")]
pub use typst::path_document;

#[cfg(feature = "html")]
/// Writes the site into `out`: `index.html` (the home page), one article per module (`<module>.html`), one page per
/// path (`<path>.html`) and under `assets/` the style, the script, the data of cards and search, the mark and the font.
/// `title` names the site, e.g. the repository of the knowledge. With `wasm` – verkodo as WebAssembly, the web
/// editor's build – the norms can be tried on their pages: the module and the sources go to `assets/` as well.
pub fn write_site(
    ws: &Sources,
    a: &Analysis,
    report: Option<&Report>,
    out: &Path,
    lang: &str,
    title: &str,
    wasm: Option<&[u8]>,
) -> io::Result<Vec<PathBuf>> {
    let layout = site::Layout::new(ws, a, lang, false);
    let html = Html { hrefs: layout.hrefs.clone(), card: false };
    let r = R { ws, a, report, lang, f: &html };
    let assets_dir = out.join("assets");
    std::fs::create_dir_all(assets_dir.join("fonts"))?;
    let mut written = Vec::new();
    let mut put = |p: PathBuf, bytes: &[u8]| -> io::Result<()> {
        std::fs::write(&p, bytes)?;
        written.push(p);
        Ok(())
    };
    put(out.join("index.html"), r.home(&layout, false, title).as_bytes())?;
    put(out.join("how-to-read.html"), r.how_to_read(&layout, title).as_bytes())?;
    for n in layout.nodes.values().filter(|n| n.module.is_none()) {
        put(out.join(format!("{}.html", n.id)), r.overview(&layout, n, title).as_bytes())?;
    }
    for m in &layout.modules {
        put(out.join(format!("{}.html", m.id)), r.article(&layout, m, title).as_bytes())?;
        for &p in &m.paths {
            put(out.join(format!("{}.html", a.symbols[p].id)), r.reading(&layout, p, false, title).as_bytes())?;
        }
    }
    put(assets_dir.join("site.css"), format!("{}{}", assets::font_faces("fonts/"), assets::CSS).as_bytes())?;
    put(assets_dir.join("site.js"), assets::JS.as_bytes())?;
    put(assets_dir.join("data.js"), format!("window.VK={};", r.data_json(&layout, wasm.is_some(), false)).as_bytes())?;
    put(assets_dir.join("cards.js"), format!("window.VK_CARDS={};", r.cards_json()).as_bytes())?;
    if let Some(wasm) = wasm {
        put(assets_dir.join("verkodo.wasm"), wasm)?;
        put(assets_dir.join("sources.js"), r.sources_js().as_bytes())?;
    }
    for (name, svg) in assets::MARKS {
        put(assets_dir.join(name), svg.as_bytes())?;
    }
    for (name, bytes) in assets::FONTS {
        put(assets_dir.join("fonts").join(name), bytes)?;
    }
    Ok(written)
}

#[cfg(feature = "html")]
/// The home page as one HTML document with every article on it, for a preview that writes no files: style, data and
/// script inline, in one `<style>` and one `<script>`.
pub fn index_html(ws: &Sources, a: &Analysis, report: Option<&Report>, lang: &str) -> String {
    let layout = site::Layout::new(ws, a, lang, true);
    let html = Html { hrefs: layout.hrefs.clone(), card: false };
    R { ws, a, report, lang, f: &html }.home(&layout, true, "verkodo")
}

#[cfg(feature = "html")]
/// The page of a path as one HTML document (`path` is its symbol), like [`index_html`].
pub fn path_html(ws: &Sources, a: &Analysis, report: Option<&Report>, path: usize, lang: &str) -> String {
    let layout = site::Layout::new(ws, a, lang, true);
    let html = Html { hrefs: layout.hrefs.clone(), card: false };
    R { ws, a, report, lang, f: &html }.reading(&layout, path, true, "verkodo")
}

#[cfg(feature = "html")]
/// The hover card of a declaration as HTML – what a page shows on hover. Its classes are styled by [`CSS`]; its links
/// carry `data-ref` (the id) and lead nowhere by themselves.
pub fn card_html(ws: &Sources, a: &Analysis, report: Option<&Report>, sym: usize, lang: &str) -> String {
    R { ws, a, report, lang, f: &Html::default() }.card(sym)
}

#[cfg(feature = "html")]
/// The style of the generated pages and cards.
pub const CSS: &str = assets::CSS;

struct R<'a> {
    ws: &'a Sources,
    a: &'a Analysis,
    report: Option<&'a Report>,
    lang: &'a str,
    f: &'a dyn Format,
}

impl R<'_> {
    fn w(&self, key: &str) -> &'static str {
        let (de, en) = match key {
            "concept" => ("Begriff", "Concept"),
            "variant" => ("Definition", "Definition"),
            "theorem" => ("Satz", "Theorem"),
            "example" => ("Beispiel", "Example"),
            "remark" => ("Bemerkung", "Remark"),
            "norm" => ("Norm", "Provision"),
            "input" => ("Eingabe", "Input"),
            "judgement" => ("Wertung", "Judgement"),
            "obligation" => ("Pflicht", "Obligation"),
            "permission" => ("Erlaubnis", "Permission"),
            "prohibition" => ("Verbot", "Prohibition"),
            "when" => ("gilt, wenn", "applies when"),
            "criteria" => ("Maßstab", "Criteria"),
            "judgement_note" => (
                "unbestimmter Rechtsbegriff – keine Tatsache, sondern eine Wertung, die jemand begründen muss",
                "undetermined legal term – not a fact but a judgement someone has to justify",
            ),
            "depends_on_judgement" => ("hängt ab von der Wertung", "depends on the judgement"),
            "constant" => ("Wert", "Value"),
            "rule" => ("Regel", "Rule"),
            "path" => ("Weg", "Path"),
            "params" => ("Parameter", "Parameters"),
            "param" => ("Parameter", "parameter"),
            "statement" => ("Aussage", "Statement"),
            "proof" => ("Beweis", "Proof"),
            "proof_given" => ("in Lean angegeben, nicht geprüft (--prove)", "given in Lean, not checked (--prove)"),
            "proof_open" => ("OFFEN", "OPEN"),
            "checked" => ("✓ von Lean geprüft", "✓ checked by Lean"),
            "rejected" => ("von Lean abgelehnt", "rejected by Lean"),
            "unchecked" => ("nicht an Lean übergeben", "not passed to Lean"),
            "lean" => ("Lean", "Lean"),
            "in_path" => ("In diesem Weg", "In this path"),
            "carried" => ("übertragen über", "carried over via"),
            "as_written" => ("wie geschrieben", "as written"),
            "source" => ("Quelle", "Source"),
            "valid_from" => ("gilt ab", "valid from"),
            "valid_to" => ("bis", "until"),
            "replaces" => ("ersetzt die Fassung", "replaces the version"),
            "replaced_by" => ("ersetzt durch", "replaced by"),
            "type" => ("Typ", "Type"),
            "default" => ("Grundsatz", "As a rule"),
            "unless" => ("außer wenn", "unless"),
            "then" => ("dann", "then"),
            "and" => ("und", "and"),
            "or" => ("oder", "or"),
            "not" => ("nicht", "not"),
            "if" => ("wenn", "if"),
            "else" => ("sonst", "otherwise"),
            "true" => ("wahr", "true"),
            "false" => ("falsch", "false"),
            "bridge" => ("Äquivalenz", "Equivalence"),
            "bridge_eq" => ("Gleichheit", "Equality"),
            "variants" => ("Varianten", "Variants"),
            "other_variants" => ("Andere Definitionen", "Other definitions"),
            "bridged" => ("äquivalent (Brücke)", "equivalent (bridge)"),
            "bridged_eq" => ("gleich (Brücke)", "equal (bridge)"),
            "unbridged" => ("ohne Brücke", "no bridge"),
            "about" => ("zu", "about"),
            "members" => ("Bestandteile", "Parts"),
            "steps" => ("Schritte", "Steps"),
            "external" => (
                "Lean/Mathlib-Name – Typ und Erklärung von Lean mit --prove",
                "Lean/Mathlib name – type and explanation from Lean with --prove",
            ),
            "declared_in" => ("deklariert in", "declared in"),
            "all" => ("Alle Deklarationen", "All declarations"),
            "paths" => ("Wege", "Paths"),
            "back" => ("Übersicht", "Overview"),
            "hint" => (
                "Über jeden unterstrichenen Begriff fahren – die Erklärung enthält wieder Begriffe, beliebig tief.",
                "Hover over any underlined term – its explanation contains terms again, as deep as you like.",
            ),
            "hint_pdf" => (
                "Farbige Begriffe führen zu ihrer Erklärung – in diesem Weg oder im Anhang.",
                "Coloured terms lead to their explanation – in this path or in the appendix.",
            ),
            "appendix" => ("Anhang: weitere Begriffe", "Appendix: further terms"),
            "lean_names" => ("Namen aus Lean und Mathlib", "Names from Lean and Mathlib"),
            "generated" => ("Erzeugt von verkodo aus", "Generated by verkodo from"),
            "enum" => ("Aufzählung", "Enumeration"),
            "value" => ("Ausprägung", "Value"),
            "values" => ("Ausprägungen", "Values"),
            "unit" => ("Einheit", "Unit"),
            "record" => ("Datensatz", "Record"),
            "document" => ("Dokument", "Document"),
            "cite" => ("zitiert als", "cited as"),
            "url" => ("Adresse", "Address"),
            "retrieved" => ("abgerufen", "retrieved"),
            // what each kind is – the hover over a kind and the page on how to read
            "help_concept" => (
                "Ein Begriff: ein Wort mit einer festen Bedeutung, gegeben durch eine oder mehrere Definitionen.",
                "A concept: a word with a fixed meaning, given by one or more definitions.",
            ),
            "help_variant" => (
                "Eine Definition eines Begriffs. Hat ein Begriff mehrere, zeigt eine Brücke, dass sie dasselbe meinen.",
                "One definition of a concept. Where a concept has several, a bridge shows they mean the same.",
            ),
            "help_theorem" => (
                "Ein Satz: eine Aussage mit Beweis. Lean prüft den Beweis Schritt für Schritt.",
                "A theorem: a statement with a proof. Lean checks the proof step by step.",
            ),
            "help_example" => (
                "Ein Beispiel: ein konkreter Fall mit Ergebnis, von Lean nachgerechnet.",
                "An example: a concrete case with its result, recomputed by Lean.",
            ),
            "help_remark" => (
                "Eine Bemerkung: Erläuterung in Worten, ohne eigene Aussage.",
                "A remark: an explanation in words, without a claim of its own.",
            ),
            "help_norm" => (
                "Eine Norm: eine Vorschrift als Rechnung – aus Eingaben folgen über Regeln die Ergebnisse.",
                "A provision: a rule of law as a computation – inputs lead through rules to results.",
            ),
            "help_input" => (
                "Eine Eingabe: ein Umstand des Falls, den man angibt – etwa der Arbeitslohn.",
                "An input: a fact of the case that you give – the wage, say.",
            ),
            "help_judgement" => (
                "Eine Wertung: ein unbestimmter Rechtsbegriff. Kein Fakt, sondern eine Entscheidung, die jemand \
                 begründen muss.",
                "A judgement: an undetermined legal term. Not a fact but a decision someone has to justify.",
            ),
            "help_constant" => (
                "Ein fester Wert der Norm – etwa ein Grenzbetrag.",
                "A fixed value of the provision – a threshold, say.",
            ),
            "help_rule" => (
                "Eine Regel: wie ein Ergebnis aus Eingaben und anderen Regeln folgt, mit ihren Ausnahmen.",
                "A rule: how a result follows from inputs and other rules, with its exceptions.",
            ),
            "help_obligation" => ("Eine Pflicht: was jemand tun muss.", "An obligation: what someone must do."),
            "help_permission" => ("Eine Erlaubnis: was jemand tun darf.", "A permission: what someone may do."),
            "help_prohibition" => {
                ("Ein Verbot: was jemand nicht tun darf.", "A prohibition: what someone must not do.")
            }
            "help_path" => (
                "Ein Weg: eine Vorlesung oder ein Leitfaden – Schritt für Schritt durch das Wissen, mit Fortschritt.",
                "A path: a lecture or a guide – step by step through the knowledge, with your progress.",
            ),
            "help_enum" => (
                "Eine Aufzählung: ein Datentyp mit festen Ausprägungen – etwa die Steuerklassen I bis VI.",
                "An enumeration: a data type with fixed values – the tax classes I to VI, say.",
            ),
            "help_value" => ("Eine Ausprägung einer Aufzählung.", "A value of an enumeration."),
            "help_unit" => ("Eine Einheit für Mengen – etwa km.", "A unit for amounts – km, say."),
            "help_record" => (
                "Ein Datensatz: mehrere Felder, die zusammengehören – etwa die Angaben zur Versicherung.",
                "A record: several fields that belong together – the details of an insurance, say.",
            ),
            "help_field" => ("Ein Feld eines Datensatzes.", "A field of a record."),
            "help_document" => (
                "Ein Dokument, auf das sich Quellen beziehen – ein Gesetz, ein Schreiben, ein Buch –, mit Adresse.",
                "A document sources refer to – an act, a circular, a book –, with its address.",
            ),
            "more" => ("Mehr", "More"),
            "all_kinds" => ("Alle", "All"),
            "group" => ("Übersicht", "Overview"),
            "all_items" => ("– alle in der Übersicht", "– all in the overview"),
            "more_items" => ("weitere", "more"),
            "contents" => ("Inhalt", "Contents"),
            "how_to_read" => ("So liest du diese Seiten", "How to read these pages"),
            "how_intro" => (
                "Alles hier ist formal aufgeschrieben: jede Deklaration hat eine Art, und die Art sagt, was sie ist und \
                 wie man sie liest. Ein Symbol und ein Rahmen zeigen die Art; über dem Namen der Art steht ihre \
                 Erklärung.",
                "Everything here is written formally: each declaration has a kind, and the kind says what it is and how \
                 to read it. A symbol and a frame show the kind; hovering over the kind's name explains it.",
            ),
            "how_frames" => (
                "Rahmen: durchgezogen für das, was festlegt (Begriff, Definition, Norm); ein Strich links für \
                 Aussagen (Satz, Pflicht, Erlaubnis, Verbot); gestrichelt für Beispiele; gepunktet für Datentypen; \
                 ohne Rahmen für Bemerkungen.",
                "Frames: solid for what defines (concept, definition, provision); a line on the left for claims \
                 (theorem, obligation, permission, prohibition); dashed for examples; dotted for data types; none \
                 for remarks.",
            ),
            "how_lean" => (
                "✓ von Lean geprüft heißt: der Beweisassistent Lean hat Beweis oder Rechnung nachvollzogen. OFFEN \
                 heißt: es fehlt noch – das ist sichtbar, nie versteckt.",
                "✓ checked by Lean means: the proof assistant Lean has followed the proof or computation. OPEN means: \
                 it is still missing – visible, never hidden.",
            ),
            "example_of_kind" => ("Beispiel hier", "Example here"),
            "field" => ("Feld", "Field"),
            "fields" => ("Felder", "Fields"),
            "by" => ("nach", "by"),
            "up_to" => ("bis", "up to"),
            "for_each" => ("für jedes", "for each"),
            "in" => ("in", "in"),
            "where" => ("mit", "where"),
            "sum" => ("Summe", "sum"),
            "count" => ("Anzahl", "count"),
            "agg_all" => ("alle", "all"),
            "agg_any" => ("mindestens eines", "any"),
            "n_checked" => ("von Lean geprüft", "checked by Lean"),
            "n_open" => ("offen", "open"),
            "n_rejected" => ("abgelehnt", "rejected"),
            "area_math" => ("Mathematik", "Mathematics"),
            "area_de" => ("Recht – Deutschland", "Law – Germany"),
            "area_eu" => ("Recht – Europäische Union", "Law – European Union"),
            "area_calendar" => ("Kalender", "Calendar"),
            "search" => ("Suchen … ( / oder ⌘K )", "Search … ( / or ⌘K )"),
            "theme" => ("Hell oder dunkel", "Light or dark"),
            "tagline" => (
                "Mathematik und Recht, formal aufgeschrieben und von der Maschine geprüft. Jeder Begriff erklärt sich \
                 selbst – fahre über ihn oder tippe ihn an.",
                "Mathematics and law, written formally and checked by machine. Every term explains itself – hover over \
                 it or tap it.",
            ),
            "areas" => ("Gebiete", "Areas"),
            "articles" => ("Artikel", "articles"),
            "entries" => ("Einträge", "entries"),
            "home" => ("Start", "Home"),
            "builds_on" => ("Baut auf", "Builds on"),
            "used_by" => ("Verwendet in", "Used in"),
            "on_page" => ("Auf dieser Seite", "On this page"),
            "next" => ("Weiter", "Next"),
            "understood_btn" => ("Verstanden", "Understood"),
            "understood" => ("verstanden", "understood"),
            "in_context" => ("Im Zusammenhang", "In context"),
            "finished" => (
                "Geschafft – jeder Schritt dieses Wegs ist verstanden.",
                "Done – every step of this path is understood.",
            ),
            "go" => ("Zum Eintrag", "Go to the entry"),
            "nothing" => ("Nichts gefunden.", "Nothing found."),
            "resume" => ("Weiterlesen", "Continue"),
            "try" => ("Ausprobieren", "Try it"),
            "compute" => ("Berechnen", "Compute"),
            "results" => ("Ergebnis", "Result"),
            "trace" => ("Rechenweg", "How it was computed"),
            "inputs_word" => ("Eingaben", "Inputs"),
            "loading" => ("Lädt …", "Loading …"),
            "calc_failed" => ("Der Rechner ließ sich nicht laden.", "The calculator could not be loaded."),
            "calc_file" => (
                "Der Rechner läuft, wenn die Seite von einem Webserver kommt – nicht als Datei geöffnet (z. B. python3 -m http.server im Ordner der Seite).",
                "The calculator runs when the page comes from a web server, not opened as a file (e.g. python3 -m http.server in the site's folder).",
            ),
            "yes" => ("ja", "yes"),
            "no" => ("nein", "no"),
            "not_given" => ("nicht angegeben", "not given"),
            "applied" => ("greift", "applies"),
            "rule_default" => ("Grundsatz", "as a rule"),
            "close" => ("Schließen", "Close"),
            "versions" => ("Fassungen", "Versions"),
            "in_force" => ("gilt heute", "in force today"),
            "changed_against" => ("Geändert gegenüber", "Changed against"),
            "context" => ("Zusammenhang", "Context"),
            "map" => ("Wissenslandkarte", "Map of the knowledge"),
            _ => ("?", "?"),
        };
        if self.lang == "de" { de } else { en }
    }

    fn label(&self, sym: usize) -> String {
        self.a
            .label(self.ws, sym, self.lang)
            .unwrap_or_else(|| self.a.symbols[sym].id.rsplit('.').next().unwrap_or_default().to_string())
    }

    /// A word of the page as markup.
    fn t(&self, key: &str) -> String {
        self.f.text(self.w(key))
    }

    fn sym_ref(&self, sym: usize, text: &str) -> String {
        self.f.sym(sym, &self.a.symbols[sym].id, text)
    }

    fn sym_ref_at(&self, file: usize, span: verkodo_syntax::Span, fallback: &str, use_label: bool) -> String {
        match self.a.refs.get(&(file, span)) {
            Some(Target::Symbol(s)) => {
                let text = if use_label { self.label(*s) } else { fallback.to_string() };
                self.sym_ref(*s, &text)
            }
            _ => self.f.text(fallback),
        }
    }

    // ---- Lean and expressions ----

    /// A Lean snippet with every name linked: declarations of verkodo and parameters from the analysis, every other
    /// name with what Lean said about it (with a report), else with a note.
    fn lean(&self, file: usize, l: &Lean) -> String {
        let names: &[LeanName] =
            self.report.and_then(|r| r.names.get(&(file, l.span))).map(Vec::as_slice).unwrap_or_default();
        let from_lean = |range: &std::ops::Range<usize>| names.iter().find(|n| n.range == *range);
        let mut marks: Vec<(std::ops::Range<usize>, String)> = Vec::new();
        for r in self.a.lean_refs.get(&(file, l.span)).into_iter().flatten() {
            let word = &l.code[r.range.clone()];
            let html = match &r.target {
                Target::Symbol(s) => self.sym_ref(*s, word),
                Target::Local { name, ty } => self.f.local(word, name, ty, self.w("param")),
                Target::External(n) => match from_lean(&r.range) {
                    Some(x) => self.f.lean_name(word, x, self.w("declared_in")),
                    None => self.f.external(word, n, self.w("external")),
                },
                Target::Builtin(_) => self.f.text(word),
            };
            marks.push((r.range.clone(), html));
        }
        for n in names {
            if !marks.iter().any(|(r, _)| r.start < n.range.end && n.range.start < r.end) {
                marks.push((n.range.clone(), self.f.lean_name(&l.code[n.range.clone()], n, self.w("declared_in"))));
            }
        }
        marks.sort_by_key(|(r, _)| r.start);
        let mut out = String::new();
        let mut pos = 0;
        for (r, html) in marks {
            if r.start < pos {
                continue;
            }
            out.push_str(&self.f.text(&l.code[pos..r.start]));
            out.push_str(&html);
            pos = r.end;
        }
        out.push_str(&self.f.text(&l.code[pos..]));
        self.f.code(&out)
    }

    /// A name in an expression with the fields read after it: `owner.age` as "Owner ▸ Age", each part a link. Labels may
    /// hold dots, commas and colons, and "›" beside a comparison reads as "greater than"; hence the sign.
    fn path(&self, file: usize, p: &verkodo_syntax::ast::Path) -> String {
        let Some(fields) = self.a.fields.get(&(file, p.span)) else {
            return self.sym_ref_at(file, p.span, &p.joined(), true);
        };
        let first = p.segments.first().map_or("", |s| s.text.as_str());
        let mut out = self.sym_ref_at(file, p.span, first, true);
        for f in fields {
            out += &format!("{}{} {}", self.f.nbsp(), self.f.text("▸"), self.sym_ref(*f, &self.label(*f)));
        }
        out
    }

    fn number(&self, n: &str) -> String {
        let n = n.replace('_', "");
        let (int, frac) = n.split_once('.').unwrap_or((&n, ""));
        let (group, dec) = if self.lang == "de" { ('.', ',') } else { (',', '.') };
        let mut grouped = String::new();
        for (i, c) in int.chars().enumerate() {
            if i > 0 && (int.len() - i) % 3 == 0 {
                grouped.push(group);
            }
            grouped.push(c);
        }
        if frac.is_empty() { grouped } else { format!("{grouped}{dec}{frac}") }
    }

    fn expr(&self, file: usize, e: &Expr) -> String {
        match &e.kind {
            ExprKind::Ref(p) => self.path(file, p),
            ExprKind::Money(n, unit) if unit.text != "EUR" => {
                format!(
                    "{}{}{}",
                    self.f.text(&self.number(n)),
                    self.f.nbsp(),
                    self.sym_ref_at(file, unit.span, &unit.text, true)
                )
            }
            ExprKind::Money(n, cur) => {
                let sym = if cur.text == "EUR" { "€" } else { &cur.text };
                if self.lang == "de" {
                    format!("{}{}{}", self.f.text(&self.number(n)), self.f.nbsp(), self.f.text(sym))
                } else {
                    self.f.text(&format!("{sym}{}", self.number(n)))
                }
            }
            ExprKind::Number(n) => self.f.text(&self.number(n)),
            ExprKind::Percent(n) => {
                let sep = if self.lang == "de" { self.f.nbsp() } else { "" };
                format!("{}{sep}{}", self.f.text(&self.number(n)), self.f.text("%"))
            }
            ExprKind::Bool(b) => self.t(if *b { "true" } else { "false" }),
            ExprKind::Date(d) => self.f.text(d),
            ExprKind::Unary(UnOp::Not, x) => format!("{} {}", self.t("not"), self.expr(file, x)),
            ExprKind::Unary(UnOp::Neg, x) => format!("{}{}", self.f.text("−"), self.expr(file, x)),
            ExprKind::Paren(x) => format!("{}{}{}", self.f.text("("), self.expr(file, x), self.f.text(")")),
            ExprKind::If(c, x, y) => format!(
                "{} {}{} {} {}{} {} {}",
                self.t("if"),
                self.expr(file, c),
                self.f.text(","),
                self.t("then"),
                self.expr(file, x),
                self.f.text(","),
                self.t("else"),
                self.expr(file, y)
            ),
            ExprKind::Call(p, args) => {
                let args: Vec<String> = args.iter().map(|x| self.expr(file, x)).collect();
                format!(
                    "{}{}{}",
                    self.f.text(&format!("{}(", p.joined())),
                    args.join(&self.f.text(", ")),
                    self.f.text(")")
                )
            }
            ExprKind::Binary(op, l, r) => {
                let op = match op {
                    BinOp::And => self.w("and"),
                    BinOp::Or => self.w("or"),
                    BinOp::Lt => "<",
                    BinOp::Le => "≤",
                    BinOp::Gt => ">",
                    BinOp::Ge => "≥",
                    BinOp::Eq => "=",
                    BinOp::Ne => "≠",
                    BinOp::Add => "+",
                    BinOp::Sub => "−",
                    BinOp::Mul => "·",
                    BinOp::Div => "∕",
                };
                let sep = if matches!(e.kind, ExprKind::Binary(BinOp::And | BinOp::Or, ..)) {
                    self.f.linebreak()
                } else {
                    " "
                };
                format!("{}{sep}{} {}", self.expr(file, l), self.f.text(op), self.expr(file, r))
            }
            ExprKind::Aggregate(agg) => {
                let word = match agg.func.text.as_str() {
                    "all" => "agg_all",
                    "any" => "agg_any",
                    other => other,
                };
                let mut out = format!("{}{}", self.t(word), self.f.text("("));
                if let Some(b) = &agg.body {
                    out += &format!("{} {} ", self.expr(file, b), self.t("for_each"));
                }
                out += &format!("{} {} {}", self.f.text(&agg.var.text), self.t("in"), self.expr(file, &agg.list));
                if let Some(f) = &agg.filter {
                    out += &format!(" {} {}", self.t("where"), self.expr(file, f));
                }
                out + &self.f.text(")")
            }
            ExprKind::Apply(p, args) => {
                let args: Vec<String> = args
                    .iter()
                    .map(|(n, x)| {
                        format!(
                            "{} {} {}",
                            self.sym_ref_at(file, n.span, &n.text, true),
                            self.f.text("="),
                            self.expr(file, x)
                        )
                    })
                    .collect();
                format!(
                    "{}{}{}{}",
                    self.sym_ref_at(file, p.span, &p.joined(), true),
                    self.f.text("("),
                    args.join(&self.f.text(", ")),
                    self.f.text(")")
                )
            }
            ExprKind::List(elements) => {
                let parts: Vec<String> = elements
                    .iter()
                    .map(|el| {
                        let mut out = self.expr(file, &el.value);
                        if let Some((var, list)) = &el.over {
                            let var = self.f.text(&var.text);
                            out += &format!(" {} {var} {} {}", self.t("for_each"), self.t("in"), self.expr(file, list));
                        }
                        if let Some(f) = &el.filter {
                            out += &format!(" {} {}", self.t("where"), self.expr(file, f));
                        }
                        out
                    })
                    .collect();
                let simple = elements.iter().all(|el| el.over.is_none() && el.filter.is_none());
                let sep = if simple { " ".into() } else { self.f.linebreak().to_string() };
                let sep = format!("{}{sep}", self.f.text(","));
                format!("{}{}{}", self.f.text("["), parts.join(&sep), self.f.text("]"))
            }
            ExprKind::Table(tbl) => {
                let mut out = format!("{} {}", self.t("by"), self.expr(file, &tbl.subject));
                for r in &tbl.rows {
                    let key = match &r.key {
                        RowKey::UpTo(b) => format!("{} {}", self.t("up_to"), self.expr(file, b)),
                        RowKey::Value(p) => self.sym_ref_at(file, p.span, &p.joined(), true),
                    };
                    out += &format!("{}{key}{} {}", self.f.linebreak(), self.f.text(":"), self.expr(file, &r.value));
                }
                if let Some(o) = &tbl.otherwise {
                    out +=
                        &format!("{}{}{} {}", self.f.linebreak(), self.t("else"), self.f.text(":"), self.expr(file, o));
                }
                out
            }
            ExprKind::Error => self.f.text("?"),
        }
    }

    fn sources(&self, meta: &Meta) -> String {
        meta.sources
            .iter()
            .map(|(s, _)| {
                let url = self.a.citation(self.ws, s).and_then(|c| c.url);
                self.f.source(self.w("source"), s, url.as_deref())
            })
            .collect()
    }

    fn row(&self, key: &str, value: &str) -> String {
        self.f.row(&self.t(key), value)
    }

    // ---- Lean's verdict ----

    /// How Lean judged a part; without a report only whether a proof is given.
    fn status(&self, key: Key, given: bool) -> String {
        let span = |class: &str, word: &str| self.f.status(class, self.w(word));
        match self.report {
            None if given => self.t("proof_given"),
            None => span("open", "proof_open"),
            Some(r) => match r.get(key) {
                Some(Status::Checked) => span("ok", "checked"),
                Some(Status::Open) => span("open", "proof_open"),
                Some(Status::Failed(errors)) => format!(
                    "{}{}",
                    self.f.status("open", self.w("rejected")),
                    self.f.error(errors.first().map(String::as_str).unwrap_or_default())
                ),
                None => self.t("unchecked"),
            },
        }
    }

    #[cfg(any(feature = "html", feature = "typst"))]
    /// For a theorem on a path page: whether it holds for the variants this path chose.
    fn in_path(&self, sym: usize, path: usize) -> String {
        let (Some(r), SymKind::Theorem | SymKind::Example) = (self.report, self.a.symbols[sym].kind) else {
            return String::new();
        };
        let key = Key::Transport { theorem: sym, path };
        let how = match r.transports.get(&(sym, path)) {
            Some(pairs) => {
                let via: Vec<String> = pairs
                    .iter()
                    .map(|&(from, to)| {
                        format!(
                            "{}{}{}",
                            self.sym_ref(from, &self.label(from)),
                            self.f.text(if self.a.defines_object(self.ws, from) { " = " } else { " ⟺ " }),
                            self.sym_ref(to, &self.label(to))
                        )
                    })
                    .collect();
                format!("{} {}", self.t("carried"), via.join(&self.f.text(", ")))
            }
            None => self.t("as_written"),
        };
        self.row("in_path", &format!("{how}{}{}", self.f.text(" – "), self.status(key, true)))
    }

    // ---- bodies ----

    /// A version of a norm by its label and when it begins, e.g. "Kleinunternehmer (ab 2020-01-01)".
    fn version_label(&self, norm: usize) -> String {
        let from = match self.a.symbols[norm].loc {
            Loc::Item { file, item } => match &self.ws.asts[file].items[item] {
                Item::Norm(n) => n.valid_from.as_ref().map(|(d, _)| d.clone()),
                _ => None,
            },
            _ => None,
        };
        match from {
            Some(d) => format!("{} ({} {d})", self.label(norm), self.w("valid_from")),
            None => self.label(norm),
        }
    }

    fn body(&self, sym: usize) -> String {
        self.body_with(sym, false)
    }

    /// The body of a declaration; in an article (`article`) without the list of its parts, which follow it there.
    fn body_with(&self, sym: usize, article: bool) -> String {
        let s = &self.a.symbols[sym];
        let ws = self.ws;
        let mut out = String::new();
        match s.loc {
            Loc::Item { file, item } => match &ws.asts[file].items[item] {
                Item::Concept(c) => {
                    if let Some(p) = &c.params {
                        out += &self.row("params", &self.lean(file, p));
                    }
                    if let Some(t) = &c.ty {
                        out += &self.row("type", &self.lean(file, t));
                    }
                    for v in c.variants.iter().filter(|_| !article) {
                        let vid = format!("{}.{}", s.id, v.name.text);
                        let Some(&vs) = self.a.by_id.get(&vid) else {
                            continue;
                        };
                        let def = v.def.as_ref().map(|d| self.lean(file, d)).unwrap_or_default();
                        out += &self.f.row(&self.sym_ref(vs, &self.label(vs)), &def);
                    }
                    for (index, b) in c.bridges.iter().enumerate() {
                        let status = self.status(Key::Bridge { concept: sym, index }, b.proof.is_some());
                        let l = self.sym_ref_at(file, b.left.span, &b.left.text, true);
                        let r = self.sym_ref_at(file, b.right.span, &b.right.text, true);
                        let (op, word) = if b.eq { (" = ", "bridge_eq") } else { (" ⟺ ", "bridge") };
                        let line = format!("{l}{}{r} {}", self.f.text(op), self.f.note(&status));
                        out += &self.row(word, &line);
                    }
                    out += &self.sources(&c.meta);
                }
                Item::Theorem(t) => {
                    if let Some(p) = &t.params {
                        out += &self.row("params", &self.lean(file, p));
                    }
                    if let Some(st) = &t.statement {
                        out += &self.row("statement", &self.lean(file, st));
                    }
                    let status = self.status(Key::Theorem(sym), t.proof.is_some());
                    out += &match &t.proof {
                        Some(p) => self.row("proof", &self.f.details(&status, &self.lean(file, p))),
                        None => self.row("proof", &status),
                    };
                    out += &self.sources(&t.meta);
                }
                Item::Remark(r) => {
                    let about: Vec<String> =
                        r.about.iter().map(|p| self.sym_ref_at(file, p.span, &p.joined(), true)).collect();
                    if !about.is_empty() {
                        out += &self.row("about", &about.join(&self.f.text(", ")));
                    }
                    if let Some(t) = self.a.text_in(self.ws, sym, verkodo_core::Field::Text, self.lang) {
                        out += &self.f.para(&t);
                    }
                    out += &self.sources(&r.meta);
                }
                Item::Norm(n) => {
                    out += &self.sources(&n.meta);
                    if let Some((d, _)) = &n.valid_from {
                        let mut v = self.f.text(d);
                        if let Some((t, _)) = &n.valid_to {
                            let _ = write!(v, " {} {}", self.t("valid_to"), self.f.text(t));
                        }
                        out += &self.row("valid_from", &v);
                    }
                    if let Some(&old) = self.a.replaces.get(&sym) {
                        out += &self.row("replaces", &self.sym_ref(old, &self.version_label(old)));
                    }
                    if let Some(&new) = self.a.replaced_by.get(&sym) {
                        out += &self.row("replaced_by", &self.sym_ref(new, &self.version_label(new)));
                    }
                    let members: Vec<String> = n
                        .members
                        .iter()
                        .filter_map(|m| self.a.by_id.get(&format!("{}.{}", s.id, m.name.text)))
                        .map(|&m| self.sym_ref(m, &self.label(m)))
                        .collect();
                    if !article {
                        out += &self.row("members", &members.join(&self.f.text(" · ")));
                    }
                    if self.report.is_some() {
                        out += &self.row("lean", &self.status(Key::Norm(sym), true));
                    }
                }
                Item::Path(d) => {
                    let steps: Vec<String> =
                        d.steps.iter().map(|p| self.sym_ref_at(file, p.span, &p.joined(), true)).collect();
                    out += &self.f.ordered(&steps);
                }
                Item::Enum(e) => {
                    let values: Vec<String> = e
                        .values
                        .iter()
                        .filter_map(|v| self.a.by_id.get(&format!("{}.{}", s.id, v.name.text)))
                        .map(|&v| self.sym_ref(v, &self.label(v)))
                        .collect();
                    if !article {
                        out += &self.row("values", &values.join(&self.f.text(" · ")));
                    }
                    out += &self.sources(&e.meta);
                }
                Item::Unit(u) => out += &self.sources(&u.meta),
                Item::Document(d) => {
                    let cites: Vec<String> = d.cites.iter().map(|(c, _)| self.f.mono(c)).collect();
                    if !cites.is_empty() {
                        out += &self.row("cite", &cites.join(&self.f.text(" · ")));
                    }
                    if let Some((u, _)) = &d.url {
                        let shown = if is_web_address(u) { self.f.link(u, u) } else { self.f.text(u) };
                        out += &self.row("url", &shown);
                    }
                    if let Some((r, _)) = &d.retrieved {
                        out += &self.row("retrieved", &self.f.text(r));
                    }
                    out += &self.sources(&d.meta);
                }
                Item::Record(r) => {
                    let fields: Vec<String> = r
                        .fields
                        .iter()
                        .filter_map(|f| self.a.by_id.get(&format!("{}.{}", s.id, f.name.text)))
                        .map(|&f| self.sym_ref(f, &self.label(f)))
                        .collect();
                    if !article {
                        out += &self.row("fields", &fields.join(&self.f.text(" · ")));
                    }
                    out += &self.sources(&r.meta);
                }
            },
            Loc::Variant { file, item, variant } => {
                let Item::Concept(c) = &ws.asts[file].items[item] else {
                    return out;
                };
                let v = &c.variants[variant];
                if let Some(p) = &c.params {
                    out += &self.row("params", &self.lean(file, p));
                }
                if let Some(t) = &c.ty {
                    out += &self.row("type", &self.lean(file, t));
                }
                if let Some(d) = &v.def {
                    out += &self.row("variant", &self.lean(file, d));
                }
                if self.report.is_some() {
                    out += &self.row("lean", &self.status(Key::Variant(sym), true));
                }
                let others: Vec<String> = c
                    .variants
                    .iter()
                    .filter(|o| o.name.text != v.name.text)
                    .filter_map(|o| self.a.by_id.get(&format!("{}.{}", s.id.rsplit_once('.').unwrap().0, o.name.text)))
                    .map(|&o| {
                        let note = match (self.a.bridged(ws, sym, o), c.ty.is_some()) {
                            (true, true) => self.w("bridged_eq"),
                            (true, false) => self.w("bridged"),
                            (false, _) => self.w("unbridged"),
                        };
                        format!("{} {}", self.sym_ref(o, &self.label(o)), self.f.note(&self.f.text(note)))
                    })
                    .collect();
                if !others.is_empty() {
                    out += &self.row("other_variants", &others.join(&self.f.text(", ")));
                }
                out += &self.sources(&v.meta);
            }
            Loc::Member { file, item, member } => {
                let type_row = |ty: &TypeRef| {
                    let name = match self.a.refs.get(&(file, ty.name.span)) {
                        Some(_) => self.sym_ref_at(file, ty.name.span, &ty.name.joined(), true),
                        None => self.f.mono(&ty.name.joined()),
                    };
                    let list = if ty.list { format!("{} ", self.f.mono("list")) } else { String::new() };
                    self.row("type", &format!("{list}{name}"))
                };
                let n = match &ws.asts[file].items[item] {
                    Item::Norm(n) => n,
                    Item::Record(r) => {
                        out += &type_row(&r.fields[member].ty);
                        out += &self.sources(&r.fields[member].meta);
                        return out;
                    }
                    Item::Enum(e) => {
                        if let Some(p) = self.a.parent(sym) {
                            out += &self.row("enum", &self.sym_ref(p, &self.label(p)));
                        }
                        out += &self.sources(&e.values[member].meta);
                        return out;
                    }
                    _ => return out,
                };
                let m = &n.members[member];
                out += &type_row(&m.ty);
                match &m.kind {
                    MemberKind::Input => {}
                    MemberKind::Judgement { .. } => {
                        if let Some(t) = self.a.text_in(self.ws, sym, verkodo_core::Field::Criteria, self.lang) {
                            out += &self.row("criteria", &self.f.text(&t));
                        }
                        out += &self.f.para(self.w("judgement_note"));
                    }
                    MemberKind::Constant(e) => out += &self.row("constant", &self.expr(file, e)),
                    MemberKind::Rule { default, unless } => {
                        if let Some(e) = default {
                            let word = if m.modality.is_some() { "when" } else { "default" };
                            out += &self.row(word, &self.expr(file, e));
                        }
                        for u in unless {
                            let line = format!(
                                "{} {} {}{}",
                                self.expr(file, &u.cond),
                                self.f.key(self.w("then")),
                                self.expr(file, &u.value),
                                self.sources(&u.meta)
                            );
                            out += &self.row("unless", &line);
                        }
                    }
                }
                if matches!(m.kind, MemberKind::Rule { .. } | MemberKind::Constant(_)) {
                    let behind: Vec<String> =
                        self.a.judgements_behind(sym).into_iter().map(|j| self.sym_ref(j, &self.label(j))).collect();
                    if !behind.is_empty() {
                        out += &self.row("depends_on_judgement", &behind.join(&self.f.text(", ")));
                    }
                }
                if self.report.is_some() && matches!(m.kind, MemberKind::Rule { .. } | MemberKind::Constant(_)) {
                    out += &self.row("lean", &self.status(Key::Member(sym), true));
                }
                out += &self.sources(&m.meta);
            }
        }
        out
    }

    /// The kind of a declaration as a key: its modality for a rule that is one, else its kind.
    #[cfg(feature = "html")]
    fn kind_key(&self, sym: usize) -> &'static str {
        match self.modality(sym) {
            Some(m) => m.keyword(),
            None => self.a.symbols[sym].kind.keyword(),
        }
    }

    /// The kind with its symbol, for HTML: hovering it explains the kind (`help_<kind>`); `data-fam` is its family,
    /// which a frame shows ([`family`]).
    #[cfg(feature = "html")]
    fn kind_badge(&self, sym: usize, class: &str) -> String {
        self.badge(self.kind_key(sym), class)
    }

    #[cfg(feature = "html")]
    fn badge(&self, key: &'static str, class: &str) -> String {
        format!(
            r##"<span class="{class} kb" data-kind="{key}" data-fam="{}" tabindex="0"><svg class="ki" aria-hidden="true"><use href="#k-{}"></use></svg>{}</span>"##,
            family(key),
            icon(key),
            format::esc(self.w(key))
        )
    }

    #[cfg(any(feature = "typst", feature = "markdown"))]
    fn kind_word(&self, sym: usize) -> &'static str {
        match self.modality(sym) {
            Some(m) => self.w(m.keyword()),
            None => self.w(self.a.symbols[sym].kind.keyword()),
        }
    }

    /// Whether a rule is an obligation, a permission or a prohibition.
    fn modality(&self, sym: usize) -> Option<Modality> {
        let Loc::Member { file, item, member } = self.a.symbols[sym].loc else { return None };
        let Item::Norm(n) = &self.ws.asts[file].items[item] else { return None };
        n.members[member].modality
    }

    fn title(&self, sym: usize) -> String {
        match self.a.symbols[sym].kind {
            SymKind::Variant => {
                let concept = self.a.parent(sym).map(|c| self.label(c)).unwrap_or_default();
                format!("{} ({})", concept, self.label(sym))
            }
            _ => self.label(sym),
        }
    }

    #[cfg(feature = "html")]
    fn card(&self, sym: usize) -> String {
        format!(
            r#"<div>{}</div><div class="title">{}</div><div class="id">{}</div>{}"#,
            self.kind_badge(sym, "kind"),
            esc(&self.title(sym)),
            esc(&self.a.symbols[sym].id),
            self.body(sym)
        )
    }
}

#[cfg(feature = "html")]
/// The family of a kind, which its frame shows: what defines (`def`), what claims (`claim`), a case (`case`), a data
/// type (`type`), an explanation (`note`), a path (`path`), a document (`doc`).
pub(crate) fn family(key: &str) -> &'static str {
    match key {
        "theorem" | "obligation" | "permission" | "prohibition" => "claim",
        "example" => "case",
        "enum" | "value" | "unit" | "record" | "field" => "type",
        "remark" => "note",
        "path" => "path",
        "document" => "doc",
        _ => "def",
    }
}

#[cfg(feature = "html")]
/// The symbol of a kind: an id in [`assets::SPRITE`].
pub(crate) fn icon(key: &'static str) -> &'static str {
    match key {
        "obligation" | "permission" | "prohibition" => "duty",
        "concept" | "variant" | "theorem" | "example" | "remark" | "norm" | "input" | "judgement" | "constant"
        | "rule" | "path" | "enum" | "value" | "unit" | "record" | "field" | "document" => key,
        _ => "concept",
    }
}

#[cfg(feature = "html")]
/// The kinds in the order the page on how to read explains them.
pub(crate) const KINDS: &[&str] = &[
    "concept",
    "variant",
    "theorem",
    "example",
    "remark",
    "norm",
    "input",
    "judgement",
    "constant",
    "rule",
    "obligation",
    "permission",
    "prohibition",
    "enum",
    "value",
    "record",
    "field",
    "unit",
    "path",
    "document",
];

#[cfg(all(test, feature = "html", feature = "typst", feature = "markdown"))]
mod tests {
    use super::*;

    /// The same document and its source in every format: the site with its cards, one page, a card, Typst, Markdown.
    fn outputs(url: &str) -> Vec<(&'static str, String)> {
        let src = format!(
            "module m original en\ndocument d {{ label en \"D\" cite \"D\" url \"{url}\" section \"{url}#{{n}}\" }}\n\
             remark r {{ label en \"R\" source \"§ 1 D\" source \"D\" text en \"x\" }}\n\
             path p {{ label en \"P\" step d step r }}"
        );
        let ws = Sources::from_sources(vec![("m.vk".into(), src)]);
        let a = verkodo_core::analyze(&ws);
        assert!(a.diags.iter().all(|d| d.severity == verkodo_syntax::Severity::Warning), "{:?}", a.diags);
        let (d, r, p) = (a.by_id["m.d"], a.by_id["m.r"], a.by_id["m.p"]);
        let layout = site::Layout::new(&ws, &a, "en", false);
        let html = Html { hrefs: layout.hrefs.clone(), card: false };
        let pages = R { ws: &ws, a: &a, report: None, lang: "en", f: &html };
        vec![
            ("article", pages.article(&layout, &layout.modules[0], "t")),
            ("reading", pages.reading(&layout, p, false, "t")),
            ("cards", pages.cards_json().replace("\\\"", "\"").replace("\\u003c", "<")),
            ("index", index_html(&ws, &a, None, "en")),
            ("path", path_html(&ws, &a, None, p, "en")),
            ("card", card_html(&ws, &a, None, d, "en") + &card_html(&ws, &a, None, r, "en")),
            ("typst", path_document(&ws, &a, None, p, "en", false)),
            ("markdown", symbol_hover(&ws, &a, None, d, "en") + &symbol_hover(&ws, &a, None, r, "en")),
        ]
    }

    /// How a link to an address outside begins in each format.
    fn outside(name: &str) -> &'static str {
        match name {
            "typst" => "#link(\"",
            "markdown" => "](",
            _ => r#"<a class="ext""#,
        }
    }

    #[test]
    fn an_address_is_a_link_in_every_format() {
        for url in ["https://example.org/x", "HTTP://example.org/x"] {
            for (name, out) in outputs(url) {
                assert!(out.contains(outside(name)), "{name}: {url}\n{out}");
                assert!(out.contains(&format!("{url}#1")), "{name}: the section of {url}\n{out}");
            }
        }
    }

    #[test]
    fn what_is_no_web_address_is_text_in_every_format() {
        for url in [
            "javascript:x()",
            "JaVaScRiPt:x()",
            " javascript:x()",
            "\u{1}javascript:x()",
            "java\tscript:x()",
            "java\nscript:x()",
            "javascript://https://x",
            "data:text/html,x",
            "vbscript:x",
            "//example.org",
            "ftp://example.org",
        ] {
            for (name, out) in outputs(url) {
                assert!(!out.contains(outside(name)), "{name}: {url:?}\n{out}");
            }
        }
    }

    #[test]
    fn an_address_does_not_end_its_link_early() {
        for url in ["https://x>) [y](z:1) (<", "https://x\u{E010}>) [y](z:1)", "https://x) [y](z:1)"] {
            let (_, out) = outputs(url).pop().unwrap();
            assert!(!out.contains(">) [y](z:1)"), "{out}");
            // Every link of the document: an address in angle brackets that nothing in it closes.
            for (at, _) in out.match_indices("](<") {
                let link = &out[at + 3..];
                assert!(link[..link.find('>').unwrap()].contains("z:1"), "{out}");
            }
        }
        let (_, typst) = outputs(r#"https://x\\\") #y(\""#).swap_remove(6);
        assert!(typst.contains(r#"#link("https://x\\\") #y(\"")["#), "{typst}");
    }

    #[test]
    fn text_with_the_mark_of_code_stays_text_in_markdown() {
        let src = "module m original en\nremark r { label en \"\u{E010}[y](z:1)\" text en \"a \u{E010}[y](z:1)\" }";
        let ws = Sources::from_sources(vec![("m.vk".into(), src.into())]);
        let a = verkodo_core::analyze(&ws);
        let out = symbol_hover(&ws, &a, None, a.by_id["m.r"], "en");
        assert!(!out.contains("[y](") && out.matches("\\[y\\](z:1)").count() == 2, "{out}");
    }
}
