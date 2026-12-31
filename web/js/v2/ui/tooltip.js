export function tooltip(root, signal) {
  const tip = root.querySelector('[role=tooltip]');
  let timer, anchor;
  function hide() {
    clearTimeout(timer);
    anchor?.removeAttribute('aria-describedby');
    tip.hidden = true;
    anchor = null;
  }
  function show(e) {
    const a = e.target.closest('[data-tip]');
    if (!a || anchor === a) return;
    hide();
    anchor = a;
    timer = setTimeout(() => {
      if (!a.isConnected) return hide();
      a.setAttribute('aria-describedby', tip.id);
      tip.textContent = a.dataset.tip;
      tip.hidden = false;
      const r = a.getBoundingClientRect();
      tip.style.left = Math.max(8, Math.min(r.x, innerWidth - tip.offsetWidth - 12)) + 'px';
      tip.style.top =
        (r.bottom + tip.offsetHeight + 12 > innerHeight ? r.y - tip.offsetHeight - 6 : r.bottom + 6) + 'px';
    }, 220);
  }
  for (const name of ['pointerover', 'focusin']) root.addEventListener(name, show, { signal });
  for (const name of ['pointerout', 'focusout'])
    root.addEventListener(
      name,
      (e) => {
        if (anchor?.contains(e.target) && !anchor.contains(e.relatedTarget)) hide();
      },
      { signal },
    );
  signal.addEventListener('abort', hide);
  return hide;
}
