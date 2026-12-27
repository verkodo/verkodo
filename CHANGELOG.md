<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
# Changelog

What changes from release to release, for those who use verkodo and those who build on its crates. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/); versions follow [Semantic Versioning](https://semver.org) –
before 1.0, a minor version (0.7) may change the language, the crates and the API. Releases up to 0.6.1 are not listed
here; the commits between their tags say what changed.

## [Unreleased]

### Changed

- **The command line reads its arguments with `kernoid-runtime`** instead of clap: the same commands, options, defaults
  and exit codes; help and error messages are worded and laid out differently. An argument that is not expected is
  counted in the error, not repeated.
- **The crate `verkodo-sdk` is now `verkodo-service`:** the same code under the name every falkOSS project uses for the
  layer of commands and queries. Programs that build it in change the dependency in `Cargo.toml` and `verkodo_sdk::` to
  `verkodo_service::`; nothing else changes – the command line, the language server and the API stay as they are.
- **Licences:** the documentation's text is under CC BY 4.0 and the API's description (`api/openapi.json`) under MIT, so
  that text can move and every client may generate code from it. The software stays under AGPL-3.0-or-later.
