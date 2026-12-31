// Screen coordinates only. All values, thresholds and units come from the seat.
export function spark(row) {
  if (row?.availability !== 'ok' || row.points.length < 2) return '';
  const values = row.points.map(([, n]) => n);
  const min = Math.min(...values),
    range = Math.max(...values) - min;
  const points = values.map((n, i) =>
    [(i * 56) / (values.length - 1), range ? 22 - ((n - min) * 20) / range : 12].join(','),
  );
  return `<svg class="spark" viewBox="0 0 56 24" aria-hidden="true"><polyline fill="none" stroke="currentColor" stroke-width="1.6" points="${points.join(' ')}"/></svg>`;
}
export function gauge(g) {
  if (g?.availability !== 'ok' || !g.bands?.length || g.scale.max <= g.scale.min || g.value_num == null)
    return '';
  const x = (n) => Math.max(0, Math.min(100, ((n - g.scale.min) * 100) / (g.scale.max - g.scale.min)));
  return `<svg class="gauge" viewBox="0 0 100 8" preserveAspectRatio="none" aria-hidden="true">
    ${g.bands.map((b) => `<rect class="${b.tone}" x="${x(b.from)}" width="${x(b.to) - x(b.from)}" y="3" height="3"/>`).join('')}
    ${g.markers.map((m) => `<path stroke="currentColor" d="M${x(m.value)} 0v8"/>`).join('')}
    <circle fill="currentColor" cx="${x(g.value_num)}" cy="4" r="3"/></svg>`;
}
export function bar(n, values) {
  const max = Math.max(...values.map(Math.abs));
  return max ? `<progress value="${Math.abs(n)}" max="${max}"></progress>` : '';
}
