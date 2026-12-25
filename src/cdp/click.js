// The look before a click, in one call so that the page cannot move under it:
// whether `this` can be clicked, a box for it if it has none, the scroll, the
// point and what lies on it. It declares nothing `visible.js` has, and runs
// after it inside one function. It answers `[{x, y}]`, `[{disabled: true}]` or
// `[{error}]`, each with `restore` when a style was given.

// `WebDriver` clicks an element that only `opacity: 0` hides, although it
// reports it as not displayed.
opacityHides = false;
const element = this;
const attribute = (n, name) => (n.getAttribute(name) ? ` ${name}="${n.getAttribute(name)}"` : '');
const tag = (n) => `<${n.localName}${attribute(n, 'id')}${attribute(n, 'class')}>`;
const refuse = (why) => [{error: `${tag(element)} ${why}`, restore}];
let restore = null;

// An option has no box and is chosen, not clicked.
if (element.localName === 'option' || element.localName === 'optgroup') return refuse('cannot be chosen: not supported on obscura yet');
if (!displayed(element)) return refuse('is not displayed');

// Obscura gives no box to some visible elements, a link beside an image for
// one: without one there is no point to click and nothing to hit.
if (!element.getClientRects().length) {
  // Written as the attribute: `setProperty` on 0.2.9 drops the priority.
  const had = element.getAttribute('style');
  const [value, priority] = [element.style.getPropertyValue('display'), element.style.getPropertyPriority('display')];
  element.setAttribute('style', `${had ? `${had};` : ''}display: inline-block !important`);
  restore = [had, element.getAttribute('style'), value, priority];
}

const seen = element.getBoundingClientRect();
const onScreen = seen.left >= 0 && seen.top >= 0 && seen.right <= innerWidth && seen.bottom <= innerHeight;
// `nearest` still scrolls a scroller around the element; `center` keeps what
// was off screen clear of what sticks to an edge.
const to = onScreen ? 'nearest' : 'center';
element.scrollIntoView({block: to, inline: to, behavior: 'instant'});

const box = element.getBoundingClientRect();
if (!box.width || !box.height) return refuse('has no size');

// Obscura hit-tests straight past an open modal dialog and into an `inert`
// subtree, so both are asked about here.
const modals = [...document.querySelectorAll('dialog[open]')].filter((d) => d.matches(':modal'));
if (!modals.some((d) => d.contains(element))) {
  if (modals.length) return refuse(`is covered by ${tag(modals[modals.length - 1])}`);
  const inert = element.closest('[inert]');
  if (inert) return refuse(`is inside an inert ${tag(inert)}`);
}

const width = document.documentElement.clientWidth;
const height = document.documentElement.clientHeight;
// The centre of the part of `r` in the viewport.
const centre = (r) => {
  const [left, right] = [Math.max(r.left, 0), Math.min(r.right, width)];
  const [top, bottom] = [Math.max(r.top, 0), Math.min(r.bottom, height)];
  return right > left && bottom > top ? {x: (left + right) / 2, y: (top + bottom) / 2} : null;
};
const ours = (n) => {
  while (n && n !== element) n = n.assignedSlot || parentOf(n);
  return !!n;
};

// The box first: Obscura hit-tests an inline element by it and reports rects of
// zero width for some lines of a wrapped link. Then each rect, for the link
// whose box has something else in the middle.
let point = null;
let blocker = null;
for (const r of [box, ...element.getClientRects()]) {
  const p = centre(r);
  if (!p) continue;
  const hit = document.elementFromPoint(p.x, p.y);
  if (ours(hit)) {
    point = p;
    break;
  }
  blocker = blocker || hit;
}
if (!point) return refuse(blocker ? `is covered by ${tag(blocker)}` : 'is outside the viewport');

// A disabled control, or what a disabled button holds, gets no events, as on
// `WebDriver`: Obscura would run its `onclick`. `:disabled` on 0.2.9 misses a
// `fieldset`, so the walk is ours.
const control = element.matches('button, input, select, textarea') ? element : element.closest('button');
const offByFieldset = (n) => {
  for (let parent = n.parentElement; parent; n = parent, parent = parent.parentElement) {
    if (parent.localName === 'fieldset' && parent.hasAttribute('disabled') && n !== [...parent.children].find((c) => c.localName === 'legend')) return true;
  }
  return false;
};
if (control && (control.hasAttribute('disabled') || offByFieldset(control))) return [{disabled: true, restore}];
return [{...point, restore}];
