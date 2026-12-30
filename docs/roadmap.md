---
title: Roadmap
nav_order: 6
---

# Roadmap

What comes next. There are no dates, and the order may change. Why all this is in the
[whitepaper](https://github.com/verkodo/whitepaper), what changed so far in the
[changelog](https://github.com/verkodo/verkodo/blob/main/CHANGELOG.md), open questions of the language in
[The language](language.md#open-design-questions).

## Where it stands

verkodo is at its beginning. It reads, checks and formats `.vk` files, lets Lean check them, computes norms for given
inputs, writes a site and PDFs, and has a language server, an extension for VS Code and a web editor. The examples in the
repository show the language; the knowledge itself grows in [sciaro](https://github.com/verkodo/sciaro).

## What is planned

1. **Libraries of knowledge** – `.vk` files outside the tool, checked by CI like Mathlib: begun with *sciaro*, first a core of
   German tax law; then projects that depend on such libraries.
2. **Law in Lean** – cases that span a change of the law, transitional provisions, who bears an obligation, periods as a notion of
   their own.
3. **Output** – LaTeX next to HTML, Typst and Markdown.
4. **First content** – a lecture and a guide to a statute written in verkodo from start to end, with people who teach and apply
   them.
5. **Exchange** with the communities behind MMT, Lean and Catala.
