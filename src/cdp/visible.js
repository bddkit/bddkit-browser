// `WebDriver`'s visibility, with the Selenium `is-displayed` atom as the
// reference. Declares `css(element, property)` and `displayed(element)`, and for
// the steps that act on an element `tag` and `isDisabled`. It is sent
// inside one function call, so both caches live for one look at the page.

// `click.js` and `fill.js` turn it off: what `opacity: 0` hides is still clicked
// and typed into.
let opacityHides = true;

// One `getComputedStyle` per element: on Obscura it is the dear part, as 0.3.0
// scans the page for running animations on every one.
const styles = new Map();
const css = (e, property) => {
  if (!styles.has(e)) styles.set(e, getComputedStyle(e));
  return styles.get(e)[property];
};
const pageScroll = {x: scrollX, y: scrollY};
const scrollSize = {width: document.documentElement.scrollWidth, height: document.documentElement.scrollHeight};
const rects = new Map();
const rectOf = (e) => {
  if (!rects.has(e)) rects.set(e, e.getBoundingClientRect());
  return rects.get(e);
};

const clips = (overflow) => overflow === 'hidden' || overflow === 'clip';

// What `e` renders: its shadow tree instead of its own children, and what a
// slot was given instead of the slot's.
const childrenOf = (e) => {
  if (e.shadowRoot) return [...e.shadowRoot.childNodes];
  const given = e.localName === 'slot' ? e.assignedNodes() : [];
  return given.length ? given : [...e.childNodes];
};
// Up, out of a shadow tree too.
const parentOf = (e) => e.parentElement || (e.parentNode && e.parentNode.host) || null;

const attributeOf = (e, name) => (e.getAttribute(name) ? ` ${name}="${e.getAttribute(name)}"` : '');
// How an error names an element.
const tag = (e) => `<${e.localName}${attributeOf(e, 'id')}${attributeOf(e, 'class')}>`;

// `:disabled` on 0.3.0 misses a `fieldset`, so the walk is ours.
const offByFieldset = (n) => {
  for (let parent = n.parentElement; parent; n = parent, parent = parent.parentElement) {
    if (parent.localName === 'fieldset' && parent.hasAttribute('disabled') && n !== [...parent.children].find((c) => c.localName === 'legend')) return true;
  }
  return false;
};
const isDisabled = (control) => control.hasAttribute('disabled') || offByFieldset(control);

const hasText = (e) => childrenOf(e).some((n) => n.nodeType === Node.TEXT_NODE && /\S/.test(n.nodeValue));

// Does `e` take room on the screen, itself or by content that overflows it?
const hasSize = (e) => {
  const rect = rectOf(e);
  if (rect.width > 0 && rect.height > 0) return true;
  if (clips(css(e, 'overflowX')) || clips(css(e, 'overflowY'))) return false;
  return childrenOf(e).some((n) => n.nodeType === Node.TEXT_NODE || (n.nodeType === Node.ELEMENT_NODE && hasSize(n)));
};

// The ancestor whose overflow applies to `e`; a positioned element escapes
// the ones that do not contain it.
const clipper = (e) => {
  const position = css(e, 'position');
  const root = document.documentElement;
  if (position === 'fixed') return e === root ? null : root;
  let parent = parentOf(e);
  while (parent && parent !== root) {
    const display = css(parent, 'display');
    const contains = !display.startsWith('inline') && display !== 'contents';
    if (contains && !(position === 'absolute' && css(parent, 'position') === 'static')) break;
    parent = parentOf(parent);
  }
  return parent;
};

const unset = (e) => css(e, 'overflowX') === 'visible' && css(e, 'overflowY') === 'visible';

// Does `e` or an ancestor declare an overflow that could cut anything off?
const clipping = new Map();
const mayClip = (e) => {
  if (!e) return false;
  if (!clipping.has(e)) clipping.set(e, !unset(e) || mayClip(parentOf(e)));
  return clipping.get(e);
};

// Does the window cut `rect` off by the page's own `overflow`, past its right
// or bottom edge?
// The two answers are read once: every element asks.
let pageClips = null;
const pageCuts = (rect) => {
  if (!pageClips) {
    const root = document.documentElement;
    // The body's overflow is the page's when the root declares none.
    const page = unset(root) && document.body ? document.body : root;
    pageClips = {x: clips(css(page, 'overflowX')), y: clips(css(page, 'overflowY'))};
  }
  return (pageClips.x && rect.left >= innerWidth) || (pageClips.y && rect.top >= innerHeight);
};

// Is `rect`, the box of `e` or of a scroller around it, out of sight for good?
// What can be scrolled to is not. `fixed` says a fixed element was met on the
// way up.
const cutOff = (e, rect, fixed) => {
  const root = document.documentElement;
  for (let inner = e, box = clipper(e); box; inner = box, box = clipper(box)) {
    fixed = fixed || css(inner, 'position') === 'fixed';
    if (box === root) {
      if (rect.right + pageScroll.x < 0 || rect.bottom + pageScroll.y < 0) return true;
      // A fixed element past the edge of the window is not scrolled to. The
      // second comparison, a right edge against a height, is the atom's own.
      if (fixed && (rect.left >= innerWidth || rect.top >= innerHeight) && beyondScroll(rect)) return true;
      return pageCuts(rect);
    }
    if (unset(box) || (box === document.body && unset(root))) continue;
    const [x, y] = [css(box, 'overflowX'), css(box, 'overflowY')];
    const area = rectOf(box);
    if (area.width === 0 || area.height === 0) return true;
    const before = [rect.right < area.left, rect.bottom < area.top];
    const after = [rect.left >= area.right, rect.top >= area.bottom];
    if ((clips(x) && (before[0] || after[0])) || (clips(y) && (before[1] || after[1]))) return true;
    // Out of a scroller's view: it is seen if the scroller is, unless it is
    // before the start, where no scrolling goes.
    if (rect.right < area.left - box.scrollLeft || rect.bottom < area.top - box.scrollTop) return true;
    if (before[0] || after[0] || before[1] || after[1]) return cutOff(box, area, fixed);
  }
  return false;
};

const beyondScroll = (rect) => rect.left >= scrollSize.width - pageScroll.x || rect.right >= scrollSize.height - pageScroll.y;

// Does the box of `e` lie inside the box of every ancestor up to the body? Then
// none of them can cut it off, and none is asked for its `overflow`. The two
// strict comparisons keep out a box of no width or height on the right or
// bottom edge of its parent, which `cutOff` counts as cut off.
// One exception: a scroller at a negative scroll offset can hide a box inside its
// own. Obscura 0.3.0 keeps the offset at 0.
const inside = new Map();
const within = (e) => {
  if (e === document.body) return true;
  if (!inside.has(e)) inside.set(e, isWithin(e));
  return inside.get(e);
};
const isWithin = (e) => {
  const parent = parentOf(e);
  if (!parent) return false;
  const [r, p] = [rectOf(e), rectOf(parent)];
  return p.width > 0 && p.height > 0 && r.left >= p.left && r.left < p.right && r.right <= p.right && r.top >= p.top && r.top < p.bottom && r.bottom <= p.bottom && within(parent);
};

const overflowed = (e) => {
  const rect = rectOf(e);
  // The usual page, spared the walk: it is on it and nothing cuts it off.
  // Inside every box up to the body, only the window can; elsewhere, no
  // ancestor may declare an overflow.
  const onPage = !beyondScroll(rect) && rect.right + pageScroll.x >= 0 && rect.bottom + pageScroll.y >= 0;
  if (onPage && (within(e) ? !pageCuts(rect) : !mayClip(parentOf(e)))) return false;
  return cutOff(e, rect, false);
};

// Clipped away, and nothing in it sticks out. An element without a box has no
// place of its own: only what it holds counts.
const cutAway = (e) => (!e.getClientRects().length || overflowed(e)) && [...e.children].every((c) => cutAway(c) || !hasSize(c));

// Does `e`, which has a box, take room that can be seen?
const hasRoom = (e) => e === document.body || e === document.documentElement || (hasSize(e) && !cutAway(e));

const shown = new Map();
const displayed = (e) => {
  if (!shown.has(e)) shown.set(e, isShown(e));
  return shown.get(e);
};

const isShown = (e) => {
  if (e === document.body || e === document.documentElement) return true;
  // An option has no box of its own: it is as visible as its `select`.
  if (e.localName === 'option' || e.localName === 'optgroup') {
    const select = e.closest('select');
    return !!select && displayed(select);
  }
  // `checkVisibility` covers `display`, `visibility` and `opacity`, the
  // ancestors' included, but says no to `display: contents`: such an element
  // is asked for its own `visibility`, and the box around it for the rest.
  if (css(e, 'display') === 'contents') {
    if (css(e, 'visibility') !== 'visible') return false;
    let around = parentOf(e);
    while (around && css(around, 'display') === 'contents') around = parentOf(around);
    if (around && !around.checkVisibility({opacityProperty: opacityHides})) return false;
  } else if (!e.checkVisibility({visibilityProperty: true, opacityProperty: opacityHides})) return false;
  if (e.getClientRects().length) return hasRoom(e);
  // Obscura gives no box to some visible elements, a link beside an image for
  // one, and no browser gives one to `display: contents`. The size and
  // clipping rules need a box: its own content and the box around it decide.
  if (!hasText(e) && !childrenOf(e).some((n) => n.nodeType === Node.ELEMENT_NODE && displayed(n))) return false;
  let boxed = parentOf(e);
  while (boxed && !boxed.getClientRects().length) boxed = parentOf(boxed);
  return !boxed || hasRoom(boxed);
};
