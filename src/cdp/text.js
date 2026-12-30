// The text of an element as `WebDriver` reads it, after the Selenium atom
// `bot.dom.getVisibleText`: not `innerText`, which Obscura gives without
// `text-transform`. Declares `textOf(element)`; needs `visible.js`.

// The two patterns of the atom that `chromedriver` 159 ships: Latin and
// enclosed letters only, so no capital outside them, and no new word after an
// apostrophe. The second capitalizes a run opened by `_` or `*`.
const LETTERS = 'A-Za-z\\u00C0-\\u02AF\\u1E00-\\u1EFF\\u24B6-\\u24E9';
const WORD = `'_0-9${LETTERS}`;
const WORD_START = new RegExp(`(^|[^${WORD}\\u0300-\\u036F\\u1AB0-\\u1AFF\\u1DC0-\\u1DFF])([${LETTERS}])`, 'g');
const RUN_START = new RegExp(`(^|[^${WORD}])([_*])([${LETTERS}])`, 'g');

const transform = (text, how) => {
  if (how === 'uppercase') return text.toUpperCase();
  if (how === 'lowercase') return text.toLowerCase();
  if (how !== 'capitalize') return text;
  return text
    .replace(WORD_START, (_, before, letter) => before + letter.toUpperCase())
    .replace(RUN_START, (_, before, mark, letter) => before + mark + letter.toUpperCase());
};

const textOf = (root) => {
  const lines = [''];
  const last = () => lines[lines.length - 1];
  const breakLine = () => {
    if (last().trim()) lines.push('');
  };
  const add = (node, parent) => {
    const space = css(parent, 'whiteSpace');
    let text = node.nodeValue.replace(/[\u200b\u200e\u200f]/g, '').replace(/\r\n?/g, '\n');
    if (space === 'normal' || space === 'nowrap') text = text.replace(/\n/g, ' ');
    // A non-breaking space stands for a kept one until the end.
    text = space.startsWith('pre') && space !== 'pre-line'
      ? text.replace(/[ \f\t\v\u2028\u2029]/g, '\xa0')
      : text.replace(/[ \f\t\v\u2028\u2029]+/g, ' ');
    text = transform(text, css(parent, 'textTransform'));
    if (last().endsWith(' ') && text.startsWith(' ')) text = text.slice(1);
    lines[lines.length - 1] += text;
  };
  const walk = (e) => {
    if (e.localName === 'br') {
      lines.push('');
      return;
    }
    const display = css(e, 'display');
    // Obscura calls a cell `block` and an option `none`: go by the tag.
    const cell = e.localName === 'td' || e.localName === 'th' || display === 'table-cell';
    const option = e.localName === 'option' || e.localName === 'optgroup';
    const inline = ['inline', 'inline-block', 'inline-table', 'none', 'table-column', 'table-column-group'];
    // A slot is `contents` too, but breaks no line on `WebDriver`.
    const block = !cell && e.localName !== 'slot' && (option || !inline.includes(display));
    if (block) breakLine();
    for (const child of childrenOf(e)) {
      if (child.nodeType === Node.ELEMENT_NODE) walk(child);
      // Asked only of an element with text: the answer costs a layout read.
      else if (child.nodeType === Node.TEXT_NODE && child.nodeValue && displayed(e)) add(child, e);
    }
    if (cell && last() && !last().endsWith(' ')) lines[lines.length - 1] += ' ';
    if (block) breakLine();
  };
  walk(root);
  const trim = (s) => s.replace(/^[^\S\xa0]+|[^\S\xa0]+$/g, '');
  return trim(lines.map(trim).join('\n')).replace(/\xa0/g, ' ');
};
