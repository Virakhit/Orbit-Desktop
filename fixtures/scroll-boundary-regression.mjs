#!/usr/bin/env node
// Regression check for the target-visibility boundary in fixtures/scroll.html.
//
// This executes the page's actual inline script against an in-memory DOM and
// synthetic geometry. It does NOT render CSS, drive scrolling, or test Orbit.
// Use a real desktop browser for the visual/manual check in fixtures/README.md.

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import vm from 'node:vm';

const fixturePath = path.join(path.dirname(fileURLToPath(import.meta.url)), 'scroll.html');
const html = readFileSync(fixturePath, 'utf8');
const scripts = [...html.matchAll(/<script>([\s\S]*?)<\/script>/g)];
assert.equal(scripts.length, 1, 'scroll.html must contain exactly one inline script');

// Synthetic layout in CSS pixels, modelled on the fixture's 2 px border:
// outer box is 400 px tall; inner client viewport is 400 - (2 + 2) = 396 px.
// At scrollTop 0 the target sits below the fold. Its top moves up one-for-one
// with scrollTop. Its border box is 56 px tall.
const geometry = Object.freeze({
  regionTop: 100,
  regionLeft: 0,
  regionWidth: 1200,
  regionHeight: 400,
  border: 2,
  clientHeight: 396,
  scrollHeight: 1816,
  targetHeight: 56,
  targetTopAtScrollZero: 1850
});

const outputIds = [
  'scroll-top',
  'scroll-percent',
  'scroll-progress',
  'scroll-max',
  'scroll-height',
  'scroll-viewport',
  'target-status',
  'target-status-mark',
  'target-status-text',
  'live-status'
];
const elements = Object.fromEntries(outputIds.map((id) => [id, {
  textContent: '',
  value: '',
  dataset: {}
}]));
const handlers = { scroll: null, resize: null, reset: null };
const region = {
  scrollTop: 0,
  scrollHeight: geometry.scrollHeight,
  clientHeight: geometry.clientHeight,
  clientLeft: geometry.border,
  clientTop: geometry.border,
  addEventListener(type, handler) {
    if (type === 'scroll') handlers.scroll = handler;
  },
  getBoundingClientRect() {
    return {
      top: geometry.regionTop,
      left: geometry.regionLeft,
      bottom: geometry.regionTop + geometry.regionHeight,
      right: geometry.regionLeft + geometry.regionWidth,
      width: geometry.regionWidth,
      height: geometry.regionHeight
    };
  }
};
const target = {
  getBoundingClientRect() {
    const top = geometry.targetTopAtScrollZero - region.scrollTop;
    return {
      top,
      bottom: top + geometry.targetHeight,
      height: geometry.targetHeight
    };
  }
};
elements['scroll-region'] = region;
elements['scroll-target'] = target;
elements['reset-button'] = {
  addEventListener(type, handler) {
    if (type === 'click') handlers.reset = handler;
  }
};

const window = {
  addEventListener(type, handler) {
    if (type === 'resize') handlers.resize = handler;
  },
  setTimeout() {
    return 0;
  },
  clearTimeout() {}
};
const document = {
  getElementById(id) {
    assert.ok(elements[id], `unexpected getElementById(${id})`);
    return elements[id];
  }
};
const context = vm.createContext({ window, document, Math, String });
new vm.Script(scripts[0][1], { filename: 'fixtures/scroll.html (inline script)' })
  .runInContext(context, { timeout: 1000 });

const status = elements['target-status'];
const scrollTo = (top) => {
  assert.equal(typeof handlers.scroll, 'function', 'scroll handler must be registered');
  region.scrollTop = top;
  handlers.scroll();
};
const assertNotFound = (label) => {
  assert.equal(status.dataset.found, 'false', `${label}: data-found`);
  assert.equal(elements['target-status-mark'].textContent, '○', `${label}: mark`);
  assert.equal(elements['target-status-text'].textContent, 'ยังไม่พบเป้าหมาย: เลื่อนลงเพื่อดู SC-30', `${label}: text`);
};
const assertFound = (label) => {
  assert.equal(status.dataset.found, 'true', `${label}: data-found`);
  assert.equal(elements['target-status-mark'].textContent, '✓', `${label}: mark`);
  assert.equal(elements['target-status-text'].textContent, 'พบเป้าหมายแล้ว: เห็น SC-30 ครบทั้งแถว', `${label}: text`);
};

const results = [];
const test = (name, run) => {
  try {
    run();
    results.push({ name, ok: true });
  } catch (error) {
    results.push({ name, ok: false, message: error.message });
  }
};

test('initial position is at top and not found', () => {
  assert.equal(elements['scroll-top'].textContent, '0');
  assert.equal(elements['scroll-percent'].textContent, '0%');
  assert.equal(elements['scroll-progress'].value, 0);
  assertNotFound('initial');
});

test('3 px clipped below the inner client edge stays not found', () => {
  // row.bottom = 501, inner bottom = 100 + 2 + 396 = 498.
  scrollTo(1405);
  assert.equal(target.getBoundingClientRect().bottom, 501);
  assertNotFound('scrollTop=1405');
});

test('2 px clipped below the inner client edge stays not found', () => {
  // row.bottom = 500; this is still inside the outer border box's ±1 px band,
  // but 2 px below the visible inner edge.
  scrollTo(1406);
  assert.equal(target.getBoundingClientRect().bottom, 500);
  assertNotFound('scrollTop=1406');
});

test('fully visible inside the inner client edge is found', () => {
  // row.bottom = 498, equal to the inner bottom.
  scrollTo(1408);
  assertFound('scrollTop=1408');
});

test('maximum scroll remains found at 100%', () => {
  scrollTo(1420);
  assert.equal(elements['scroll-top'].textContent, '1420');
  assert.equal(elements['scroll-percent'].textContent, '100%');
  assert.equal(elements['scroll-progress'].value, 100);
  assertFound('scrollTop=1420');
});

test('scrolling back until clipped again clears found', () => {
  scrollTo(1406);
  assertNotFound('scrollTop=1406 after found');
});

test('reset from bottom returns to top and not found', () => {
  scrollTo(1420);
  assertFound('before reset');
  assert.equal(typeof handlers.reset, 'function', 'reset handler must be registered');
  handlers.reset();
  assert.equal(region.scrollTop, 0);
  assert.equal(elements['scroll-top'].textContent, '0');
  assert.equal(elements['scroll-percent'].textContent, '0%');
  assert.equal(elements['scroll-progress'].value, 0);
  assertNotFound('after reset');
});

let failed = 0;
for (const result of results) {
  if (result.ok) {
    console.log(`PASS ${result.name}`);
  } else {
    failed += 1;
    console.log(`FAIL ${result.name}: ${result.message}`);
  }
}
console.log(`${results.length - failed}/${results.length} synthetic-DOM checks passed (fixture only; no browser layout or Orbit/OS test).`);
if (failed > 0) process.exitCode = 1;
