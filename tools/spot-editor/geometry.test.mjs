import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bounds, hitZones, resizeBy, resizeZone, shiftZone, zoomAt } from './geometry.mjs';

function zone(start, end, id = 'zone') {
  return { id, start, end };
}

test('bounds counts both ends of the rectangle', () => {
  assert.deepEqual(bounds(zone([10, 20], [12, 20])), {
    left: 10, top: 20, right: 12, bottom: 20, width: 3, height: 1,
  });
});

test('bounds orders inverted ends', () => {
  assert.deepEqual(bounds(zone([255, 9], [0, 4])), {
    left: 0, top: 4, right: 255, bottom: 9, width: 256, height: 6,
  });
});

test('shifting moves both ends and keeps the other fields', () => {
  assert.deepEqual(shiftZone(zone([10, 20], [15, 25]), 3, -4), zone([13, 16], [18, 21]));
});

test('shifting stops at the low edge without changing the size', () => {
  assert.deepEqual(shiftZone(zone([2, 3], [6, 9]), -50, -50), zone([0, 0], [4, 6]));
});

test('shifting stops at the high edge and keeps inverted ends inverted', () => {
  assert.deepEqual(shiftZone(zone([250, 240], [245, 230]), 50, 50), zone([255, 255], [250, 245]));
});

test('shifting leaves the original zone untouched', () => {
  const row = zone([10, 20], [15, 25]);
  const moved = shiftZone(row, 0, 0);
  moved.start[0] = 99;
  moved.end[1] = 99;
  assert.deepEqual(row, zone([10, 20], [15, 25]));
});

for (const [corner, start, end] of [
  ['nw', [1, 2], [20, 30]],
  ['ne', [10, 2], [1, 30]],
  ['sw', [1, 20], [20, 2]],
  ['se', [10, 20], [1, 2]],
]) {
  test(`resizing the ${corner} corner keeps the opposite corner`, () => {
    assert.deepEqual(resizeZone(zone([10, 20], [20, 30]), corner, 1, 2), zone(start, end));
  });
}

for (const [corner, start, end] of [
  ['nw', [20, 30], [1, 2]],
  ['ne', [1, 30], [10, 2]],
  ['sw', [20, 2], [1, 20]],
  ['se', [1, 2], [10, 20]],
]) {
  test(`resizing the ${corner} corner of an inverted zone moves the end drawn there`, () => {
    assert.deepEqual(resizeZone(zone([20, 30], [10, 20]), corner, 1, 2), zone(start, end));
  });
}

test('resizing chooses the moving end for each axis on its own', () => {
  assert.deepEqual(resizeZone(zone([20, 20], [10, 30]), 'nw', 5, 6), zone([20, 6], [5, 30]));
});

test('each drag frame resizes from the original, even after crossing the opposite corner', () => {
  const original = zone([10, 10], [20, 20]);
  assert.deepEqual(resizeZone(original, 'nw', 30, 40), zone([30, 40], [20, 20]));
  assert.deepEqual(resizeZone(original, 'nw', 15, 15), zone([15, 15], [20, 20]));
  assert.deepEqual(original, zone([10, 10], [20, 20]));
});

test('resizing a single cell grows toward the dragged corner', () => {
  const cell = zone([10, 10], [10, 10]);
  assert.deepEqual(resizeZone(cell, 'nw', 8, 7), zone([8, 7], [10, 10]));
  assert.deepEqual(resizeZone(cell, 'se', 12, 13), zone([10, 10], [12, 13]));
});

test('resizing cannot leave the map', () => {
  const row = zone([10, 10], [20, 20]);
  assert.deepEqual(resizeZone(row, 'nw', -5, 300), zone([0, 255], [20, 20]));
});

test('a click on any corner of an inverted zone hits it', () => {
  const row = zone([12, 22], [10, 20]);
  for (const [x, y] of [[10, 20], [12, 20], [10, 22], [12, 22]]) {
    assert.deepEqual(hitZones([row], x, y), [row]);
  }
});

test('a click one cell outside any side hits nothing', () => {
  const row = zone([10, 20], [12, 22]);
  for (const [x, y] of [[9, 21], [13, 21], [11, 19], [11, 23]]) {
    assert.deepEqual(hitZones([row], x, y), []);
  }
});

test('overlapping zones come smallest first, ties in list order', () => {
  const large = zone([0, 0], [9, 9], 'large');
  const first = zone([4, 4], [5, 5], 'first');
  const second = zone([5, 5], [4, 4], 'second');
  const rows = [large, first, second];
  const hits = hitZones(rows, 5, 5);
  assert.deepEqual(hits.map((row) => row.id), ['first', 'second', 'large']);
  assert.equal(hits[0], first);
  assert.deepEqual(rows, [large, first, second]);
});

test('zooming keeps the point under the cursor in place', () => {
  const view = { x: 100, y: 50, scale: 4 };
  assert.deepEqual(zoomAt(view, 140, 70, 2), { x: 60, y: 30, scale: 8 });
  assert.deepEqual(zoomAt(view, 140, 70, 0.5), { x: 120, y: 60, scale: 2 });
  assert.deepEqual(view, { x: 100, y: 50, scale: 4 });
});

test('dragging a far edge along one axis preserves the other inclusive end', () => {
  const row = zone([20, 10], [15, 12]);
  assert.deepEqual(resizeBy(row, 'se', 0, 3), zone([20, 10], [15, 15]));
  assert.deepEqual(resizeBy(row, 'se', -2, 0), zone([18, 10], [15, 12]));
});
