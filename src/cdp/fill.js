// The look before typing, in one call so that the page cannot move under it:
// whether `this` takes text, then the focus and the clear. It declares nothing
// `visible.js` has, and runs after it inside one function. It answers `[{}]` or
// `[{error}]`; nothing is cleared when it answers an error.

// `WebDriver` types into a field that only `opacity: 0` hides.
opacityHides = false;
const refuse = (why) => [{error: `${tag(this)}: ${why}`}];

if (!['input', 'textarea', 'select', 'button'].includes(this.localName)) {
  // The attribute: Obscura has no `isContentEditable`, and 0.2.9 loses what is
  // typed into such an element.
  const editable = this.closest('[contenteditable]');
  const on = editable && editable.getAttribute('contenteditable') !== 'false';
  return refuse(on ? 'typing into a contenteditable is not supported on obscura' : 'it is not a field that takes text');
}
// Obscura answers `type` as it is written.
const type = this.localName === 'input' ? this.type.toLowerCase() : this.localName;
if (['checkbox', 'radio', 'file', 'button', 'submit', 'reset', 'image', 'select'].includes(type)) return refuse(`it is a ${type}, which takes no text`);
if (isDisabled(this)) return refuse('it is disabled');
if (this.hasAttribute('readonly')) return refuse('it is read-only');
if (!displayed(this)) return refuse('it is not displayed');

this.focus();
// The first `value` setter above the element, never its own: React puts one
// there to know the value, and does not see a change made through it. On
// Obscura a `textarea` inherits its setter from `Element.prototype`.
let above = Object.getPrototypeOf(this);
while (!Object.getOwnPropertyDescriptor(above, 'value')?.set) above = Object.getPrototypeOf(above);
Object.getOwnPropertyDescriptor(above, 'value').set.call(this, '');
this.dispatchEvent(new Event('input', {bubbles: true, composed: true}));
return [{}];
