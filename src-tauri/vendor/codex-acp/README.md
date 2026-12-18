# Vendored Codex ACP adapter

- Package: `@agentclientprotocol/codex-acp`
- Version: `2.16.1`
- Source: npm registry tarball (`dist/index.js`, single-file bundle)
- License: Apache-2.0 (see `LICENSE`)

Nookmoor spawns this bundle with Node and points `CODEX_PATH` at the locally installed
`codex` CLI, so the desktop app does not depend on `npx` at runtime. The user's Codex
login and proxy configuration stay entirely on the local machine.
