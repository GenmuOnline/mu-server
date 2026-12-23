import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

import { countCells, formatSpawns, parseSpawns, validateSpawns, withIds } from "./catalog.mjs";

const content = new URL("../../generations/season-1/content/", import.meta.url);
const read = (name) => readFileSync(new URL(name, content), "utf8");

const open = "0".repeat(65536);
const wall = "1".repeat(65536);
const openCells = (...cells) => {
  const terrain = [...wall];
  for (const [x, y] of cells) terrain[y * 256 + x] = "0";
  return terrain.join("");
};

const monsters = [{ key: "budge_dragon" }, { key: "hound" }];
const maps = [{ number: 0, key: "lorencia", terrain: open }];
const zone = (changes = {}) => ({
  id: "spot_001",
  monster: "budge_dragon",
  map: 0,
  distance: 5,
  start: [10, 20],
  end: [11, 21],
  facing: 255,
  count: 15,
  ...changes,
});
const messages = (rows, catalogMaps = maps) => validateSpawns(rows, monsters, catalogMaps);
const assertRejects = (changes, pattern) => {
  const errors = messages([zone(changes)]);
  assert.equal(errors.length, 1, JSON.stringify(errors));
  assert.equal(errors[0].index, 0);
  assert.match(errors[0].message, pattern);
};

test("parses spawn blocks with comments, spacing and line endings", () => {
  const text = [
    "# header",
    "",
    "  [[spawn]]  # first",
    'id = "a_1" # trailing',
    "monster='budge_dragon'",
    "map = 0",
    "start = [ 1 , 2, ] # corner",
    "count = 1_000",
    "[[ spawn ]]",
    'monster = "hound # not a comment"',
  ].join("\r\n");
  assert.deepEqual(parseSpawns(text), [
    { id: "a_1", monster: "budge_dragon", map: 0, start: [1, 2], count: 1000 },
    { monster: "hound # not a comment" },
  ]);
});

test("an empty or comment-only file has no zones", () => {
  assert.deepEqual(parseSpawns(""), []);
  assert.deepEqual(parseSpawns("# nothing\n\n"), []);
});

test("leaves semantic checks to validation", () => {
  assert.deepEqual(parseSpawns('[[spawn]]\nmap = -1\ncount = "many"\nstart = [300]\n'), [
    { map: -1, count: "many", start: [300] },
  ]);
});

for (const [name, text] of [
  ["unknown key", "[[spawn]]\nradius = 3"],
  ["prototype key", "[[spawn]]\n__proto__ = 3"],
  ["quoted key", '[[spawn]]\n"map" = 0'],
  ["duplicate key", "[[spawn]]\nmap = 0\nmap = 0"],
  ["key outside a block", "map = 0"],
  ["other table", "[[monster]]"],
  ["plain table", "[spawn]"],
  ["missing value", "[[spawn]]\nmap ="],
  ["trailing text", "[[spawn]]\nmap = 0 1"],
  ["float", "[[spawn]]\nmap = 1.5"],
  ["boolean", "[[spawn]]\nmap = true"],
  ["leading zero", "[[spawn]]\nmap = 01"],
  ["bad underscore", "[[spawn]]\ncount = 1__0"],
  ["integer beyond exact range", "[[spawn]]\ncount = 9007199254740993"],
  ["unterminated string", '[[spawn]]\nmonster = "hound'],
  ["string escape", '[[spawn]]\nmonster = "a\\n"'],
  ["multiline array", "[[spawn]]\nstart = [1,\n2]"],
  ["unclosed array", "[[spawn]]\nstart = [1, 2"],
  ["empty array element", "[[spawn]]\nstart = [1,,2]"],
  ["bare carriage return", "[[spawn]]\rmap = 0"],
  ["control character in a comment", "# a\u0000b"],
]) {
  test(`rejects ${name} and names the line`, () => {
    assert.throws(() => parseSpawns(text), /^Error: line \d+: /);
  });
}

test("fills missing ids from the original position without collisions", () => {
  const rows = [{}, { id: "spot_001" }, {}, { id: "spot_005" }, {}, {}];
  assert.deepEqual(
    withIds(rows).map((row) => row.id),
    ["spot_002", "spot_001", "spot_003", "spot_005", "spot_006", "spot_007"],
  );
});

test("assigning ids leaves the source rows untouched", () => {
  const rows = [{ start: [1, 2] }];
  const [copy] = withIds(rows);
  copy.start[0] = 9;
  assert.deepEqual(rows, [{ start: [1, 2] }]);
});

test("serializes fields in canonical order and omits absent overrides", () => {
  const rows = [{ respawn_seconds: 30, ...zone() }, zone({ id: "b", life: 7 })];
  assert.equal(
    formatSpawns(rows),
    [
      "[[spawn]]",
      'id = "spot_001"',
      'monster = "budge_dragon"',
      "map = 0",
      "distance = 5",
      "start = [10, 20]",
      "end = [11, 21]",
      "facing = 255",
      "count = 15",
      "respawn_seconds = 30",
      "",
      "[[spawn]]",
      'id = "b"',
      'monster = "budge_dragon"',
      "map = 0",
      "distance = 5",
      "start = [10, 20]",
      "end = [11, 21]",
      "facing = 255",
      "count = 15",
      "life = 7",
      "",
    ].join("\n"),
  );
  assert.equal(formatSpawns([]), "");
});

test("refuses to serialize what it could not read back", () => {
  for (const changes of [{ radius: 1 }, { monster: 'a"b' }, { count: 1.5 }, { count: null }]) {
    assert.throws(() => formatSpawns([zone(changes)]), Error);
  }
});

test("counts attribute-zero cells with inclusive and inverted bounds", () => {
  const terrain = openCells([0, 0], [255, 255], [2, 1]);
  assert.equal(countCells({ start: [255, 255], end: [0, 0] }, terrain), 3);
  assert.equal(countCells({ start: [2, 0], end: [0, 1] }, terrain), 2);
  assert.equal(countCells({ start: [1, 2], end: [1, 2] }, terrain), 0);
});

test("counts no cells for bounds outside the grid", () => {
  assert.equal(countCells({ start: [0, 0], end: [1e9, 1e9] }, open), 0);
});

test("accepts range extremes, both special facings and optional overrides", () => {
  const rows = [
    zone({ id: "a".repeat(64), distance: 0, start: [0, 0], end: [255, 255], facing: 254, count: 1 }),
    zone({ id: "_", distance: 255, facing: 255, count: 65535, life: 1, respawn_seconds: 4294967295 }),
    zone({ id: "9", facing: 0, life: 4294967295, respawn_seconds: 1 }),
  ];
  assert.deepEqual(messages(rows), []);
});

for (const field of ["id", "monster", "map", "distance", "start", "end", "facing", "count"]) {
  test(`requires ${field}`, () => {
    assertRejects({ [field]: undefined }, new RegExp(`\\b${field}\\b`));
  });
}

for (const [field, value] of [
  ["id", ""],
  ["id", "a".repeat(65)],
  ["id", "Spot-1"],
  ["id", 1],
  ["monster", "dragon"],
  ["map", 3],
  ["map", "0"],
  ["distance", -1],
  ["distance", 256],
  ["start", [256, 0]],
  ["start", [1]],
  ["end", [0, -1]],
  ["end", [1, 2, 3]],
  ["facing", 256],
  ["facing", 1.5],
  ["count", 0],
  ["count", 65536],
  ["life", 0],
  ["life", 4294967296],
  ["respawn_seconds", 0],
  ["respawn_seconds", "10"],
  ["radius", 1],
]) {
  test(`rejects ${field} = ${JSON.stringify(value)}`, () => {
    assertRejects({ [field]: value }, new RegExp(`\\b${field}\\b`));
  });
}

test("rejects an area without a cell to be born on", () => {
  const errors = messages([zone()], [{ number: 0, key: "lorencia", terrain: wall }]);
  assert.equal(errors.length, 1);
  assert.match(errors[0].message, /no cell/);
});

test("reports a repeated id on the later zone", () => {
  const errors = messages([zone(), zone()]);
  assert.deepEqual(errors.map((error) => error.index), [1]);
  assert.match(errors[0].message, /duplicate id/);
});

test("round-trips the generation catalog, which is valid", () => {
  const rows = withIds(parseSpawns(read("spawns.toml")));
  const keys = [...read("monsters.toml").matchAll(/^key = "(\w+)"/gm)].map((match) => ({ key: match[1] }));
  const grids = [[0, "lorencia"], [3, "noria"]].map(([number, key]) => ({
    number,
    key,
    terrain: read(`maps/${key}.cells`).replace(/\r?\n/g, ""),
  }));
  const plazas = (map) => rows.filter((row) => row.map === map).reduce((sum, row) => sum + row.count, 0);

  assert.equal(rows.length, 26);
  assert.deepEqual([plazas(0), plazas(3)], [516, 415]);
  assert.deepEqual(validateSpawns(rows, keys, grids), []);
  assert.deepEqual(parseSpawns(formatSpawns(rows)), rows);
  assert.equal(formatSpawns(parseSpawns(formatSpawns(rows))), formatSpawns(rows));
});

test('drafts can reopen empty or blocked zones, but broken links still fail', () => {
  const blocked = [{ number: 0, terrain: wall }];
  assert.deepEqual(validateSpawns([], monsters, blocked, {draft: true}), []);
  assert.deepEqual(validateSpawns([zone()], monsters, blocked, {draft: true}), []);
  assert.match(validateSpawns([zone()], monsters, blocked)[0].message, /no cell/);
  assert.match(validateSpawns([zone({ monster: 'missing' })], monsters, blocked, {draft: true})[0].message, /unknown monster/);
});
