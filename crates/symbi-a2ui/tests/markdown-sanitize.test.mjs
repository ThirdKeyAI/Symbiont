import { readFile } from 'node:fs/promises';
import assert from 'node:assert/strict';
import test from 'node:test';
import ts from 'typescript';

// Execute the production module without introducing a second browser build pipeline.
const source = await readFile(
  new URL('../src/components/panels/coordinator-chat/markdown-sanitize.ts', import.meta.url),
  'utf8',
);
const compiled = ts.transpileModule(source, {
  compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.ESNext },
}).outputText;
const { MARKDOWN_SANITIZE_CONFIG: config } = await import(
  `data:text/javascript;base64,${Buffer.from(compiled).toString('base64')}`
);

test('chat markdown is sanitized against an allowlist that excludes UI and styling elements', () => {
  for (const tag of ['form', 'style', 'input', 'button', 'iframe', 'script']) {
    assert.ok(!config.ALLOWED_TAGS.includes(tag), `${tag} must not be allowed`);
  }
  for (const tag of ['form', 'style', 'input', 'button', 'iframe']) {
    assert.ok(config.FORBID_TAGS.includes(tag), `${tag} must be explicitly forbidden`);
  }
  assert.ok(!config.ALLOWED_ATTR.includes('style'));
  assert.ok(config.FORBID_ATTR.includes('style'));
  assert.equal(config.ALLOW_DATA_ATTR, false);
});

test('chat markdown keeps links, images and ordinary formatting', () => {
  for (const tag of ['a', 'img', 'p', 'code', 'pre', 'ul', 'ol', 'li', 'table', 'strong', 'em']) {
    assert.ok(config.ALLOWED_TAGS.includes(tag), `${tag} must stay allowed`);
  }
  for (const attr of ['href', 'src', 'alt', 'title']) {
    assert.ok(config.ALLOWED_ATTR.includes(attr), `${attr} must stay allowed`);
  }
});
