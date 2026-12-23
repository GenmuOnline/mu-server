// Edits always replace rows. Selection and navigation travel with the edit.
export class Draft {
  constructor(rows) {
    this.original = rows;
    this.rows = rows;
    this.map = rows[0]?.map ?? 0;
    this.selected = rows[0]?.id ?? null;
    this.used = new Set(rows.map(row => row.id));
    this.past = [];
    this.future = [];
  }

  get dirty() { return JSON.stringify(this.rows) !== JSON.stringify(this.original); }
  get canUndo() { return this.past.length > 0; }
  get canRedo() { return this.future.length > 0; }
  get current() { return this.rows.find(row => row.id === this.selected); }

  snapshot() {
    return { rows: this.rows, selected: this.selected, map: this.map };
  }

  commit(rows, map, selected) {
    if (JSON.stringify(rows) === JSON.stringify(this.rows)) return;
    this.past.push(this.snapshot());
    if (this.past.length > 100) this.past.shift();
    this.future = [];
    rows.forEach(row => this.used.add(row.id));
    Object.assign(this, {rows, map, selected});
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
  let i = used.size + 1;
  while (used.has(key(i))) i++;
  return key(i);

  function key(n) { return 'spot_' + String(n).padStart(3,'0'); }
}
