// This file is inlined into the editor page, so it has no imports and only exports functions.

export function parseSpawns(text) {
  const rows = [];
  const lines = text.replace(/^\uFEFF/, "").split(/\r?\n/);
  lines.forEach((line, number) => {
    try {
      parseLine(line, rows);
    } catch (error) {
      throw new Error(`line ${number + 1}: ${error.message}`);
    }
  });
  return rows;
}

export function withIds(rows) {
  const taken = new Set(rows.map((row) => row.id));
  return rows.map((row, index) => {
    const copy = structuredClone(row);
    if (copy.id !== undefined) return copy;
    let number = index + 1;
    const candidate = () => `spot_${String(number).padStart(3, "0")}`;
    while (taken.has(candidate())) number += 1;
    taken.add(candidate());
    return { id: candidate(), ...copy };
  });
}

export function formatSpawns(rows) {
  const order = spawnFields();
  const block = (row) => {
    const unknown = Object.keys(row).find((key) => !order.includes(key));
    if (unknown !== undefined) throw new Error(`cannot write unknown key ${unknown}`);
    const lines = order.filter((key) => row[key] !== undefined).map((key) => `${key} = ${formatValue(row[key])}`);
    return ["[[spawn]]", ...lines, ""].join("\n");
  };
  return rows.map(block).join("\n");
}

export function countCells(row, terrain) {
  if (!isCell(row.start) || !isCell(row.end)) return 0;
  const [left, right] = [row.start[0], row.end[0]].sort((a, b) => a - b);
  const [top, bottom] = [row.start[1], row.end[1]].sort((a, b) => a - b);
  let count = 0;
  for (let y = top; y <= bottom; y += 1) {
    for (let x = left; x <= right; x += 1) {
      if (terrain[y * 256 + x] === "0") count += 1;
    }
  }
  return count;
}

export function validateSpawns(rows, monsters, maps, {draft = false} = {}) {
  const species = new Set(monsters.map((monster) => monster.key));
  const grids = new Map(maps.map((map) => [map.number, map.terrain]));
  const ids = new Set();
  return rows.flatMap((row, index) => {
    const problems = [...fieldProblems(row), ...referenceProblems(row, species, grids, draft)];
    if (ids.has(row.id)) problems.push(`duplicate id ${JSON.stringify(row.id)}`);
    if (row.id !== undefined) ids.add(row.id);
    return problems.map((message) => ({ index, message }));
  });
}

function spawnFields() {
  return ["id", "monster", "map", "distance", "start", "end", "facing", "count", "life", "respawn_seconds"];
}

function parseLine(line, rows) {
  if (/[\u0000-\u0008\u000A-\u001F\u007F]/.test(line)) throw new Error("control character");
  if (/^[ \t]*(#.*)?$/.test(line)) return;
  if (/^[ \t]*\[\[[ \t]*spawn[ \t]*\]\][ \t]*(#.*)?$/.test(line)) {
    rows.push({});
    return;
  }
  const pair = /^[ \t]*([A-Za-z0-9_-]+)[ \t]*=(.*)$/.exec(line);
  if (!pair) throw new Error("unsupported syntax");
  const [, key, rest] = pair;
  const row = rows.at(-1);
  if (!row) throw new Error(`key ${key} outside a [[spawn]] block`);
  if (!spawnFields().includes(key)) throw new Error(`unknown key ${key}`);
  if (Object.hasOwn(row, key)) throw new Error(`duplicate key ${key}`);
  row[key] = parseValue(rest);
}

function parseValue(text) {
  const value = /^[ \t]*("[^"\\]*"|'[^'"\\]*'|\[[^\]]*\]|[^ \t#"'[]+)[ \t]*(#.*)?$/.exec(text);
  if (!value) throw new Error("unsupported value");
  const token = value[1];
  if (token.startsWith('"') || token.startsWith("'")) return token.slice(1, -1);
  return token.startsWith("[") ? parseArray(token.slice(1, -1)) : parseInteger(token);
}

function parseArray(body) {
  const items = body.split(",").map((item) => item.replace(/^[ \t]+|[ \t]+$/g, ""));
  if (items.at(-1) === "") items.pop();
  return items.map(parseInteger);
}

function parseInteger(token) {
  if (!/^[+-]?(0|[1-9](_?[0-9])*)$/.test(token)) throw new Error(`unsupported value ${JSON.stringify(token)}`);
  const number = Number(token.replaceAll("_", ""));
  if (!Number.isSafeInteger(number)) throw new Error(`integer ${token} is too large`);
  return number;
}

function formatValue(value) {
  if (Array.isArray(value)) return `[${value.map(formatInteger).join(", ")}]`;
  if (typeof value !== "string") return formatInteger(value);
  if (/["\\\u0000-\u001F\u007F]/.test(value)) throw new Error(`cannot write string ${JSON.stringify(value)}`);
  return `"${value}"`;
}

function formatInteger(value) {
  if (!Number.isSafeInteger(value)) throw new Error(`cannot write ${String(value)} as an integer`);
  return String(value);
}

function isInteger(value, min, max) {
  return Number.isInteger(value) && value >= min && value <= max;
}

function isCell(value) {
  return Array.isArray(value) && value.length === 2 && value.every((axis) => isInteger(axis, 0, 255));
}

function fieldProblems(row) {
  const u32 = 4294967295;
  const problems = Object.keys(row)
    .filter((key) => !spawnFields().includes(key))
    .map((key) => `unknown key ${key}`);
  const check = (field, valid, expected) => {
    if (!valid(row[field])) problems.push(`${field} must be ${expected}`);
  };
  const range = (field, min, max) =>
    check(field, (value) => isInteger(value, min, max), `an integer from ${min} to ${max}`);
  check("id", (value) => typeof value === "string" && /^[a-z0-9_]{1,64}$/.test(value), "1 to 64 of a-z, 0-9 or _");
  range("distance", 0, 255);
  range("facing", 0, 255);
  range("count", 1, 65535);
  check("start", isCell, "[x, y] with each from 0 to 255");
  check("end", isCell, "[x, y] with each from 0 to 255");
  for (const field of ["life", "respawn_seconds"]) {
    if (row[field] !== undefined) range(field, 1, u32);
  }
  return problems;
}

function referenceProblems(row, species, grids, draft) {
  const problems = [];
  if (!species.has(row.monster)) problems.push(`unknown monster ${JSON.stringify(row.monster) ?? "(missing)"}`);
  if (!grids.has(row.map)) {
    problems.push(`unknown map ${JSON.stringify(row.map) ?? "(missing)"}`);
  } else if (!draft && isCell(row.start) && isCell(row.end) && countCells(row, grids.get(row.map)) === 0) {
    problems.push("the area has no cell to be born on");
  }
  return problems;
}
