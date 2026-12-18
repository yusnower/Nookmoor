// Reproduce Nookmoor's security changes to @agentclientprotocol/codex-acp 2.16.1.
// Input is the unpacked npm tarball. See src-tauri/vendor/codex-acp/README.md.
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

const root = process.argv[2];
if (!root) throw new Error('Pass the unpacked upstream package directory.');

function verified(file, expected) {
  const bytes = readFileSync(join(root, file));
  if (createHash('sha256').update(bytes).digest('hex') !== expected) {
    throw new Error('Unexpected upstream contents in ' + file);
  }
  return bytes.toString('utf8');
}

verified('LICENSE', '72ea310b40e1ee2c4aa61935d22065155c50bfde288b114c9cfd3e1fa34f8049');
let source = verified('dist/index.js', 'a9ba016bbf8fff2ff4f070bd9937d143660838f0612133dfb73793cc47291df3');

function replaceSection(start, end, replacement) {
  const from = source.indexOf(start);
  const to = source.indexOf(end, from + start.length);
  if (from < 0 || to < 0 || source.lastIndexOf(start) !== from) {
    throw new Error('Unexpected bundle structure at ' + start);
  }
  source = source.slice(0, from) + replacement + source.slice(to);
}

replaceSection('#!/usr/bin/env node\n', 'import { createRequire', `#!/usr/bin/env node
// Modified by Nookmoor: use interpreted Zod validation and exclusive catalog writes.
// Upstream @agentclientprotocol/codex-acp 2.16.1, Apache-2.0. See README.md and LICENSE.
`);

// Zod's own object parser handles the jitless and asynchronous cases. Keep its
// constructor traits, omit the JIT override and remove both compiler entry points.
replaceSection('var allowsEval = ', 'function isPlainObject(', 'var allowsEval = cached(() => false);\n');
replaceSection('\n  compile() {\n    const F = Function;', '\n};\n\n// node_modules/zod/v4/core/versions.js', '');
replaceSection('  const superParse = inst._zod.parse;\n  const _normalized = cached(() => normalizeDef(def));',
  '});\nfunction handleUnionResults(', '  // Nookmoor uses the base object parser for all requests.\n');
replaceSection('function compileFn(schema, options) {', 'function addConstant(', `function compileFn() {
  // The standard non-strict z.compile fallback returns the interpreted schema.
  throw new ZodCompileUnsupportedError("dynamic compilation in Nookmoor");
}
`);

// Catalog paths are unique. Preserve the provider's in-place update optimization
// by comparing the content hashes in their filenames, not the random directories.
replaceSection('   * Whether the app-server already has the model catalog file', '  /** `providers/set`: replaces', `   * Compare content hashes even though each write uses a new private directory.
   */
  hasModelCatalog(gatewayConfig) {
    const current = this.gatewayConfig?.modelCatalog;
    const next = gatewayConfig.modelCatalog;
    if (!current || !next) return current === next;
    return path13.basename(current) === path13.basename(next);
  }
`);
replaceSection('import { existsSync, mkdtempSync, rmSync, writeFileSync }', ' from "node:fs";',
  'import { mkdtempSync, rmSync, writeFileSync }');
replaceSection('  const hash3 = createHash4("sha256")', '\n}\n\n// src/async-tasks/', `  const hash3 = createHash4("sha256").update(content).digest("hex");
  const revision = mkdtempSync(path13.join(catalogDirectory, "revision-"));
  const file2 = path13.join(revision, hash3 + ".json");
  try {
    writeFileSync(file2, content, { flag: "wx", mode: 0o600 });
    return file2;
  } catch (error62) {
    rmSync(revision, { recursive: true, force: true });
    throw error62;
  }`);

process.stdout.write(source);
