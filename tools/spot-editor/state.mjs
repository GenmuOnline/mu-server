// PostgreSQL may reorder fields inside a record. Row order and array order still matter.
function sameRecords(left, right) {
  if (left === right) return true;
  return left.length === right.length && left.every((entry, index) => {
    const other = right[index];
    if (entry === other) return true;
    const keys = Object.keys(entry);
    return keys.length === Object.keys(other).length &&
      keys.every(key => JSON.stringify(entry[key]) === JSON.stringify(other[key]));
  });
}

// Edits always replace rows. Selection and navigation travel with the edit.
export class Draft {
  constructor(rows, monsters = []) {
    this.monsters = monsters;
    this.baseline = monsters;
    this.original = rows;
    this.rows = rows;
    this.map = rows[0]?.map ?? 0;
    this.selected = rows[0]?.id ?? null;
    this.used = new Set(rows.map(row => row.id));
    this.past = [];
    this.future = [];
  }

  get dirty() {
    return !sameRecords(this.rows, this.original) || !sameRecords(this.monsters, this.baseline);
  }
  get canUndo() { return this.past.length > 0; }
  get canRedo() { return this.future.length > 0; }
  get current() { return this.rows.find(row => row.id === this.selected); }

  snapshot() {
    return { monsters: this.monsters, rows: this.rows, selected: this.selected, map: this.map };
  }

  commit(rows, map, selected, monsters = this.monsters) {
    if (sameRecords(rows, this.rows) && sameRecords(monsters, this.monsters)) return;
    this.past.push(this.snapshot());
    if (this.past.length > 100) this.past.shift();
    this.future = [];
    rows.forEach(row => this.used.add(row.id));
    Object.assign(this, {rows, map, selected, monsters});
  }

  undo() {
    if (!this.canUndo) return;
    this.future.push(this.snapshot());
    Object.assign(this, this.past.pop());
  }

  redo() {
    if (!this.canRedo) return;
    this.past.push(this.snapshot());
    Object.assign(this, this.future.pop());
  }
}

export function nextSpotId(used) {
  const parts = new Uint32Array(3);
  let id;
  do {
    crypto.getRandomValues(parts);
    id = 'spot_' + Array.from(parts, n => n.toString(16).padStart(8, '0')).join('');
  } while (used.has(id));
  return id;
}
