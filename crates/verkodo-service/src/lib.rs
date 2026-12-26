// SPDX-License-Identifier: AGPL-3.0-or-later
//! The service layer of verkodo: every command and query on knowledge written in verkodo – reading `.vk` files,
//! checking them, letting Lean check them, rendering, formatting, hover and definitions for editors. The command line,
//! the language server, the API and IDEs build on it, never on the parts below on their own.

pub mod knowledge;
