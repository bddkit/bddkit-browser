// The look before a click, in one call so that the page cannot move under it:
// whether `this` can be clicked, a box for it if it has none, the scroll, the
// point and what lies on it. It declares nothing `visible.js` has, and runs
// after it inside one function. It answers `[{x, y}]`, `[{disabled: true}]` or
// `[{error}]`, each with `restore` when a style was given. An `option` is
// chosen here instead, and answers `[{chosen: true}]` or `[{unselectable}]`.

// `WebDriver` clicks an element that only `opacity: 0` hides, although it
// reports it as not displayed.
opacityHides = false;
const element = this;
const refuse = (why) => [{error: `${tag(element)} ${why}`, restore}];
let restore = null;

// An option has no box on Obscura, so it is not clicked: it is chosen.
const choose = () => {
  const select = element.closest('select');
  if (!select) return refuse('is not in a select');
  const no = (why) => [{unselectable: `${tag(select)}: ${why}`}];
  if (isDisabled(select)) return no('it is disabled');
  if (element.hasAttribute('disabled') || element.closest('optgroup[disabled]')) return no('the option is disabled');
  if (!displayed(select)) return no('it is not displayed');
  const at = [...select.options].indexOf(element);
  // The attribute: 0.2.9 has no `select.multiple`.
  const multiple = select.hasAttribute('multiple');
  if (multiple ? element.selected : select.selectedIndex === at) return [{chosen: true}];
  // Not `selected` in a single select: on 0.2.9 it does not take when another
  // option was selected that way, as React does.
  if (multiple) element.selected = true;
  else select.selectedIndex = at;
  // Read back before the events: a handler may well move the choice on.
  if (!element.selected) return no('the option did not take');
  select.dispatchEvent(new Event('input', {bubbles: true, composed: true}));
  select.dispatchEvent(new Event('change', {bubbles: true}));
  return [{chosen: true}];
};
if (element.localName === 'option') return choose();
if (element.localName === 'optgroup') return refuse('is a group of options, which cannot be clicked');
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
// `WebDriver`: Obscura would run its `onclick`.
const control = element.matches('button, input, select, textarea') ? element : element.closest('button');
if (control && isDisabled(control)) return [{disabled: true, restore}];
return [{...point, restore}];
