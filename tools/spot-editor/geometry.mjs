export function bounds(row) {
  const [startX, startY] = row.start;
  const [endX, endY] = row.end;
  const left = Math.min(startX, endX);
  const top = Math.min(startY, endY);
  const right = Math.max(startX, endX);
  const bottom = Math.max(startY, endY);
  return { left, top, right, bottom, width: right - left + 1, height: bottom - top + 1 };
}

export function shiftZone(row, dx, dy) {
  const { left, top, right, bottom } = bounds(row);
  // The map spans cells 0 to 255; clamping the delta keeps the size.
  const stepX = Math.min(Math.max(dx, -left), 255 - right);
  const stepY = Math.min(Math.max(dy, -top), 255 - bottom);
  const shift = ([x, y]) => [x + stepX, y + stepY];
  return { ...row, start: shift(row.start), end: shift(row.end) };
}

export function resizeBy(row, corner, dx, dy) {
  const { left, right, top, bottom } = bounds(row);
  const x = corner.endsWith('e') ? right : left;
  const y = corner.startsWith('s') ? bottom : top;
  return resizeZone(row, corner, x + dx, y + dy);
}

export function resizeZone(row, corner, x, y) {
  const start = [...row.start];
  const end = [...row.end];
  const target = [x, y];
  const towardMax = [corner.endsWith('e'), corner.startsWith('s')];
  for (const axis of [0, 1]) {
    // On a tie, start holds the low side and end the high side.
    const startIsHigh = start[axis] > end[axis];
    const moving = towardMax[axis] === startIsHigh ? start : end;
    moving[axis] = Math.min(Math.max(target[axis], 0), 255);
  }
  return { ...row, start, end };
}

export function hitZones(rows, x, y) {
  const area = (row) => bounds(row).width * bounds(row).height;
  const contains = (row) => {
    const { left, top, right, bottom } = bounds(row);
    return x >= left && x <= right && y >= top && y <= bottom;
  };
  return rows.filter(contains).sort((first, second) => area(first) - area(second));
}

export function zoomAt(view, x, y, factor) {
  return {
    x: x - (x - view.x) * factor,
    y: y - (y - view.y) * factor,
    scale: view.scale * factor,
  };
}
