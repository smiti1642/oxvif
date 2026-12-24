// What holds for the modules as a set.

import assert from 'node:assert/strict';
import { readdir } from 'node:fs/promises';
import { test } from 'node:test';

const SOURCES = new URL('../js/', import.meta.url);
/** The one module that touches the page while it loads. */
const ENTRY = 'main.mjs';

const modules = (await readdir(SOURCES, { recursive: true }))
  .map((name) => name.replaceAll('\\', '/'))
  .filter((name) => name.endsWith('.mjs'))
  .sort();

test('every module but the entry loads without a page', async () => {
  assert.ok(modules.includes(ENTRY));
  assert.ok(modules.length > 10, `${modules.length} modules found`);
  for (const name of modules.filter((each) => each !== ENTRY)) {
    // Loading links the imports, so a name that a module does not export fails here.
    await assert.doesNotReject(import(new URL(name, SOURCES)), name);
  }
});

test('the entry needs a page', async () => {
  await assert.rejects(import(new URL(ENTRY, SOURCES)), { name: 'ReferenceError', message: /document/ });
});

test('every page of Setup can be found by an id of its own', async () => {
  const { FIRST_PAGE, GROUPS, findPage } = await import(new URL('pages/index.mjs', SOURCES));
  const pages = GROUPS.flatMap((group) => group.pages);
  assert.equal(pages.length, 15);
  assert.equal(new Set(pages.map((page) => page.id)).size, pages.length);
  for (const page of pages) {
    assert.match(page.id, /^[a-z]+(-[a-z]+)*$/);
    assert.ok(page.title, page.id);
    assert.equal(typeof page.view, 'function', page.id);
    assert.equal(findPage(page.id), page);
  }
  assert.equal(findPage(FIRST_PAGE).id, 'basic-info');
  assert.equal(findPage('no-such-page-81'), undefined);
  // A page with buttons of its own edits no draft, so it has nothing to check before a save.
  assert.deepEqual(
    pages.filter((page) => page.tool).map((page) => page.id),
    ['maintenance', 'faults', 'requests'],
  );
});
