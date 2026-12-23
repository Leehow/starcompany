/**
 * Zero-Dependency In-Place DOM Morphing Helper (Anti-Flicker Presentation Layer)
 * -------------------------------------------------------------------------------
 * Patches an existing container element to match an HTML string WITHOUT tearing
 * down unchanged DOM subtrees (`<img>`, `<svg>`, `<details>`, `<button>`, scroll
 * containers, or CSS backdrop-filter layers). Eliminates image re-decode flashes
 * and button/HUD flickering on clicks and live WebSocket state patches.
 */

function syncAttributes(dst, src) {
  // Remove stale attributes
  for (let i = dst.attributes.length - 1; i >= 0; i--) {
    const name = dst.attributes[i].name;
    if (!src.hasAttribute(name)) {
      // Preserve live user-toggled <details open> when incoming has same fold key
      if (dst.tagName === 'DETAILS' && name === 'open' && dst.dataset.foldKey) continue;
      dst.removeAttribute(name);
    }
  }
  // Set added or changed attributes
  for (let i = 0; i < src.attributes.length; i++) {
    const { name, value } = src.attributes[i];
    if (dst.getAttribute(name) !== value) {
      dst.setAttribute(name, value);
    }
  }

  // Keep form control DOM properties aligned without clobbering active typing
  const isFocused = document.activeElement === dst;
  if (dst.tagName === 'INPUT') {
    if (dst.type === 'checkbox' || dst.type === 'radio') {
      const wantChecked = src.hasAttribute('checked');
      if (dst.checked !== wantChecked) dst.checked = wantChecked;
    } else if (!isFocused) {
      const wantVal = src.getAttribute('value') ?? '';
      if (dst.value !== wantVal) dst.value = wantVal;
    }
  } else if (dst.tagName === 'TEXTAREA' && !isFocused) {
    const wantVal = src.textContent ?? '';
    if (dst.value !== wantVal) dst.value = wantVal;
  } else if (dst.tagName === 'SELECT' && !isFocused) {
    const selOpt = src.querySelector('option[selected]');
    const wantVal = selOpt ? selOpt.getAttribute('value') ?? selOpt.textContent : '';
    if (selOpt && dst.value !== wantVal) dst.value = wantVal;
  }
}

function sameNodeShape(a, b) {
  if (a.nodeType !== b.nodeType) return false;
  if (a.nodeType !== Node.ELEMENT_NODE) return true;
  if (a.tagName !== b.tagName) return false;
  if (a.namespaceURI !== b.namespaceURI) return false;
  const keyA = a.getAttribute('data-morph-key');
  const keyB = b.getAttribute('data-morph-key');
  if (keyA !== keyB) return false;
  if (a.tagName === 'INPUT' && a.getAttribute('type') !== b.getAttribute('type')) return false;
  return true;
}

function morphChildren(dstParent, srcParent) {
  const srcNodes = Array.from(srcParent.childNodes);
  let dstIdx = 0;

  for (let i = 0; i < srcNodes.length; i++) {
    const srcNode = srcNodes[i];
    const dstNode = dstParent.childNodes[dstIdx];

    if (!dstNode) {
      dstParent.appendChild(srcNode.cloneNode(true));
      dstIdx++;
      continue;
    }

    if (sameNodeShape(dstNode, srcNode)) {
      if (dstNode.nodeType === Node.TEXT_NODE || dstNode.nodeType === Node.COMMENT_NODE) {
        if (dstNode.nodeValue !== srcNode.nodeValue) {
          dstNode.nodeValue = srcNode.nodeValue;
        }
      } else if (dstNode.nodeType === Node.ELEMENT_NODE) {
        // For SVGs whose markup changed, replace cleanly in one shot so SVG namespace stays crisp
        if (dstNode.tagName === 'svg' || dstNode.tagName === 'SVG') {
          if (dstNode.outerHTML !== srcNode.outerHTML) {
            dstParent.replaceChild(srcNode.cloneNode(true), dstNode);
          }
        } else {
          syncAttributes(dstNode, srcNode);
          if (dstNode.tagName !== 'TEXTAREA') {
            morphChildren(dstNode, srcNode);
          }
          // After options are morphed on a <select>, re-sync its selected value
          if (dstNode.tagName === 'SELECT' && document.activeElement !== dstNode) {
            const selOpt = srcNode.querySelector('option[selected]');
            if (selOpt) {
              const wantVal = selOpt.getAttribute('value') ?? selOpt.textContent ?? '';
              if (dstNode.value !== wantVal) dstNode.value = wantVal;
            }
          }
        }
      }
      dstIdx++;
    } else {
      dstParent.replaceChild(srcNode.cloneNode(true), dstNode);
      dstIdx++;
    }
  }

  // Trim extra trailing nodes
  while (dstParent.childNodes.length > srcNodes.length) {
    dstParent.removeChild(dstParent.lastChild);
  }
}

/**
 * Morph `container`'s children in place to match `html`.
 * Returns `true` if any DOM patching ran, `false` if skipped by exact HTML cache.
 */
export function morphHtml(container, html) {
  if (!container) return false;
  const next = String(html ?? '');
  if (container.__lastMorphHtml === next) return false;

  const tpl = document.createElement('template');
  tpl.innerHTML = next;
  morphChildren(container, tpl.content);
  container.__lastMorphHtml = next;
  return true;
}

/** Reset cached morph string (call if container was externally cleared). */
export function resetMorphCache(container) {
  if (container) delete container.__lastMorphHtml;
}
