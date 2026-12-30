---
title: Design
nav_order: 5
---

# Design

How verkodo is thought out, and how it relates to other projects. Why it exists and what it wants to become is in the
[whitepaper](https://github.com/verkodo/whitepaper); the language itself is described in [The language](language.md), what is
planned in the [roadmap](roadmap.md).

## One source, everything derived

verkodo describes knowledge once, formally, and derives everything else from it.

- **Concepts with variants and bridges.** A concept can have several definitions (variants). A bridge proves two variants
  equivalent. A theorem says which variant it is written for; over a bridge it holds for the other variant, too – checked, not
  assumed.
- **Paths.** A lecture, a guide or a commentary is an order of steps, each choosing a variant. verkodo checks that every step uses
  only what the path has introduced before.
- **Generated text.** Text, PDF and web pages come from the formalisation, in any language a term has a label for. Every term is
  linked to where it comes from – on the web by hovering, on paper by a reference to its step or to an appendix. **OPEN:** words in
  informal remarks; the links are those of verkodo's own terms and of the names in formulas.
- **Checked by machine.** Mathematical statements and proofs are checked by Lean 4. Rules of law are typed, can be run on cases, and
  their properties are proved. What is not proved yet is marked open – in the source and in every page made from it.
- **Two logic profiles on one knowledge layer.** Mathematics and law share concepts, labels, sources, remarks, paths and stable
  ids, but not their logic: mathematics uses Lean 4 and Mathlib, law a small typed rule language with defaults and exceptions. One
  logic for everything would serve neither.

## From a `.vk` file to Lean and back

`verkodo prove` turns each module into a Lean file: every variant becomes a definition, every bridge a theorem that the two
definitions are equal. For a path that uses the ε-N variant of convergence, a theorem written for filters is carried over along
the bridge and checked again by Lean. Lean's verdict (checked, open, rejected) comes back onto the line of the `.vk` file. verkodo
also asks Lean which constant each name in a formula stands for, so Mathlib names such as `tendsto_nhds_unique` explain
themselves with their type and documentation, like verkodo's own terms.

A norm becomes Lean functions of its inputs, so properties of the law are ordinary theorems – "a waiver always excludes the
exemption", "at the limit the business is still exempt". If a rule changes so that such a property no longer holds, Lean rejects the
proof, and the error lands on the theorem in the `.vk` file. Amounts are exact, and rounding is part of the language, as the law
prescribes it. Undetermined legal terms are judgements: inputs someone has to assess, with their criteria.

Lean checks that a proof is right. It cannot check that a rule was read rightly: whether the formal version says what the statute
says remains for people to judge, which is why every declaration names its source.

## Related work

verkodo takes ideas from several projects and differs from each in one point. The projects' own pages were read on 2026-11-06;
Lean Blueprint, Verso, Catala and OpenFisca again on 2026-12-30.

| Project | What it does | How verkodo differs |
|---|---|---|
| [AMBOSS](https://support.amboss.com/hc/en-us/articles/360044236212-About-AMBOSS) | medical knowledge platform; terms in articles linked to their definitions | links come from the formalisation, not from editors; contents are checked |
| [nLab](https://ncatlab.org/nlab/show/About) | collaborative wiki for research mathematics, strong on category theory | formal and checked; several definitions of a concept joined by proved bridges |
| [MMT / OMDoc](https://arxiv.org/abs/1105.0548) | module system for formal knowledge: theories as nodes of a graph, views mapping one into another | verkodo takes the concepts – theory graphs, views as bridges – and binds them to one prover (Lean) and to generated text |
| [Lean Blueprint](https://github.com/PatrickMassot/leanblueprint) | LaTeX document of a formalisation project with a dependency graph and the Lean status of each node | the text is generated from the formal source instead of being written next to it; paths instead of one document |
| [Verso](https://github.com/leanprover/verso) | Lean's authoring tool: documents are Lean files, Lean code shown with hovers | verkodo is written for readers who do not write Lean, and for law as well as mathematics |
| [Catala](https://github.com/CatalaLang/catala) | programming language for the law, written next to the statute's text | verkodo shares law and mathematics on one knowledge layer and proves properties of rules in Lean |
| [OpenFisca](https://openfisca.org/en/) | engine for rules as code: calculates taxes and benefits, simulates reforms | verkodo also generates the text and its explanations from the rules, and proves properties of them |
| [Lean 4](https://lean-lang.org/about/) and [Mathlib](https://mathlib.org/mathlib_stats.html) | prover and its library of formal mathematics | verkodo builds on them; it adds variants, bridges, paths and text |

**OPEN:** the wording on AMBOSS, nLab and MMT checked with someone who uses them.
