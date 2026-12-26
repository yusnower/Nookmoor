# Vendored Codex ACP adapter

Nookmoor embeds a patched copy of [@agentclientprotocol/codex-acp 2.16.1](https://www.npmjs.com/package/@agentclientprotocol/codex-acp/v/2.16.1) from [agentclientprotocol/codex-acp](https://github.com/agentclientprotocol/codex-acp). The upstream [Apache-2.0 license](LICENSE) is unchanged.

The desktop app starts this bundle with Node.js and points `CODEX_PATH` at the installed Codex CLI. It verifies cached adapter bytes against the embedded bundle and atomically replaces stale copies, including older builds of the same upstream version. Launching the adapter requires no npm download.

## Nookmoor changes

- Zod uses its built-in interpreted object parser. The bundle omits the JIT override, string compilation and the dynamic code probe. Optional non-strict compilation uses Zod’s normal fallback to the original schema.
- Each model catalog gets a fresh private directory and an exclusively created file (`wx`, mode `0600` on Unix). Failed writes remove the new directory. Successful files live until the process exits. Provider updates compare SHA-256 filenames to recognize identical catalogs across directories.
- A new task can opt in with `_meta["nookmoor/task-metadata"] = true` on its first ACP v1 `session/prompt`. The adapter sends only the final user text block to its existing ephemeral, read-only title generator. That same turn returns a title only; the task prompt and structured output schema request only `title`. The adapter publishes only `{ title }` to the original session in a `session_info_update` under `_meta["nookmoor/task-metadata"]` (legacy `project` fields in model output are ignored) and retains the usual thread rename. This adds no separate ACP conversation. Ordinary chat keeps its existing title prompt and output format.

## Verify or reproduce

Run these commands from the repository root. The [patch script](../../../scripts/patch-codex-acp.mjs) verifies both upstream files before applying the local changes. It does not execute package code.

```sh
work=$(mktemp -d)
npm pack @agentclientprotocol/codex-acp@2.16.1 --ignore-scripts --pack-destination "$work"
archive="$work/agentclientprotocol-codex-acp-2.16.1.tgz"
test "$(openssl dgst -sha512 -binary "$archive" | openssl base64 -A)" = 'N37j29uZeTTd56RZEIkAAMUy8ptRGstpopBOQAg6dVdlJcdp2DLsNSfa+SUw4EFcalQhJg75ZOOxd8xjvpn7uw==' || exit 1
tar -xzf "$archive" -C "$work" package/dist/index.js package/LICENSE
node scripts/patch-codex-acp.mjs "$work/package" > "$work/patched.mjs"
cmp "$work/patched.mjs" src-tauri/vendor/codex-acp/index.js
cmp "$work/package/LICENSE" src-tauri/vendor/codex-acp/LICENSE
node --disallow-code-generation-from-strings --test tests/codex-acp.test.mjs
```

| File | SHA-256 |
| --- | --- |
| Upstream `dist/index.js` | `a9ba016bbf8fff2ff4f070bd9937d143660838f0612133dfb73793cc47291df3` |
| Upstream `LICENSE` | `72ea310b40e1ee2c4aa61935d22065155c50bfde288b114c9cfd3e1fa34f8049` |
| Patched `index.js` | `0ffb0c06f775e0c338abdda85636031ad3d27726f77899e1a6fa2877c84278ba` |

For a new upstream version, verify the registry integrity and review the license and source changes. Retire any patch already covered upstream, update the remaining transforms and checksums, and regenerate the bundle in a temporary directory before replacing `index.js`. Update the adapter filename in `src-tauri/src/store.rs` and the documented version. Run `pnpm test` and `cargo test --manifest-path src-tauri/Cargo.toml --lib --locked`. The adapter tests use a local app-server fixture with an isolated home directory.
