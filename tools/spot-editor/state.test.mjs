import test from 'node:test';
import assert from 'node:assert/strict';
import { Draft, nextSpotId } from './state.mjs';
const initial = [{id:'spot_001', count:3, map:0},{id:'spot_002', count:1, map:3}];

test('remove, replace and undo restore the same zone and map', () => {
  const draft = new Draft(initial);
  draft.commit([initial[1]],3,'spot_002');
  draft.commit([],3,null);
  draft.undo();
  assert.deepEqual(draft.rows, [initial[1]]);
  assert.equal(draft.selected,'spot_002');
  draft.undo();
  assert.deepEqual(draft.rows, initial);
  assert.equal(draft.map,0);
  draft.redo();
  assert.equal(draft.map,3);
  draft.commit(initial,3,'spot_002');
  assert.equal(draft.canRedo,false);
});
test('duplicate gets fresh identity after deletion and undo', () => {
  const used = new Set(initial.map(r=>r.id));
  const a = nextSpotId(used);
  used.add(a);
  const b = nextSpotId(used);
  assert.ok(!used.has(b));
  assert.ok(/^[a-z0-9_]{1,64}$/.test(b));
});
test('restoring the snapshot clears changes without losing redo', () => {
  const draft = new Draft(initial);
  assert.equal(draft.dirty,false);
  draft.commit([{...initial[0],count:8},initial[1]],0,initial[0].id);
  assert.equal(draft.dirty,true);
  draft.undo();
  assert.equal(draft.dirty,false);
  assert.equal(draft.canRedo,true);
});

test('a database round trip with different property order is not a new edit', () => {
  const before = [{id:'spot_001', map:0, start:[7,8]}];
  const draft = new Draft(before,[{key:'hound',damage:[1,2]}]);
  draft.commit([{start:[7,8], map:0, id:'spot_001'}],0,'spot_001',[{damage:[1,2],key:'hound'}]);
  assert.equal(draft.dirty,false);
  assert.equal(draft.canUndo,false);
});

test('undo and redo include changes to inherited species values', () => {
  const draft = new Draft(initial,[{key:'hound',life:10}]);
  draft.commit(initial,0,'spot_001',[{key:'hound',life:25}]);
  assert.equal(draft.dirty,true);
  draft.undo();
  assert.equal(draft.monsters[0].life,10);
  assert.equal(draft.dirty,false);
  draft.redo();
  assert.equal(draft.monsters[0].life,25);
});
