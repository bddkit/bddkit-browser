// XPath 1.0 over the DOM, for the CDP backend: the XPath built into
// Obscura silently drops the conditions it does not know and returns the wrong
// element. Takes an expression and a context node, answers with the first
// matching element in document order or `null`, and throws `SyntaxError` on an
// expression it cannot answer with an element. Nothing is left on `window`.
(source, context) => {
  const fail = (what) => {
    throw new SyntaxError(what + ' in XPath ' + JSON.stringify(source));
  };
  const HTML = 'http://www.w3.org/1999/xhtml';
  const XML = 'http://www.w3.org/XML/1998/namespace';
  const [ELEMENT, ATTRIBUTE, TEXT, CDATA, PI, COMMENT, DOCUMENT, DOCTYPE] = [1, 2, 3, 4, 7, 8, 9, 10];

  // ---- Tokens: {number}, {string}, {op} or {name}. ----

  const pattern = /\s*(?:(\d+(?:\.\d*)?|\.\d+)|"([^"]*)"|'([^']*)'|(\.\.|::|\/\/|!=|<=|>=|[.@()[\],/|+\-=<>*$])|([A-Za-z_\u00C0-\uFFFF][\w.\-\u00B7-\uFFFF]*(?::(?!:)[A-Za-z_*][\w.\-]*)?))/y;
  const tokens = [];
  const text = source.trim();
  while (pattern.lastIndex < text.length) {
    const at = pattern.lastIndex;
    const match = pattern.exec(text);
    if (!match) fail('unexpected ' + JSON.stringify(text.slice(at).trim()[0]));
    const [, number, double, single, op, name] = match;
    if (number !== undefined) tokens.push({ number: +number });
    else if (double !== undefined) tokens.push({ string: double });
    else if (single !== undefined) tokens.push({ string: single });
    else tokens.push(op ? { op } : { name });
  }
  let next = 0;
  const peek = (ahead = 0) => tokens[next + ahead] || {};
  const eat = (op) => peek().op === op && (next++, true);
  const need = (op) => eat(op) || fail('expected ' + op);

  // ---- Nodes. ----

  const parent = (node) => (node.nodeType === ATTRIBUTE ? node.ownerElement : node.parentNode);
  const children = (node) => (node.nodeType === ATTRIBUTE ? [] : [...node.childNodes].filter((child) => child.nodeType !== DOCTYPE));
  const descendants = (node, found = []) => {
    for (const child of children(node)) {
      found.push(child);
      descendants(child, found);
    }
    return found;
  };
  const subtree = (node) => descendants(node, [node]);
  const ancestors = (node) => {
    const found = [];
    for (let up = parent(node); up; up = parent(up)) found.push(up);
    return found;
  };
  // Nearest first.
  const siblings = (node, direction) => {
    const found = [];
    for (let other = node.nodeType === ATTRIBUTE ? null : node[direction]; other; other = other[direction]) {
      if (other.nodeType !== DOCTYPE) found.push(other);
    }
    return found;
  };
  // Each axis in its own order, which is what `position()` counts.
  const axes = {
    self: (node) => [node],
    child: children,
    parent: (node) => (parent(node) ? [parent(node)] : []),
    descendant: (node) => descendants(node),
    'descendant-or-self': subtree,
    ancestor: ancestors,
    'ancestor-or-self': (node) => [node, ...ancestors(node)],
    attribute: (node) => (node.nodeType === ELEMENT ? [...node.attributes] : []),
    namespace: () => [],
    'following-sibling': (node) => siblings(node, 'nextSibling'),
    'preceding-sibling': (node) => siblings(node, 'previousSibling'),
    // ponytail: both walk the rest of the document once per context node, so
    // `//td/following::a[1]` over 1,000 rows takes seconds. One indexed list of
    // the document, sliced per node, if a real lookup needs it.
    following: (node) => [
      // What an element holds comes after its attributes.
      ...(node.nodeType === ATTRIBUTE ? descendants(node.ownerElement) : []),
      ...[node, ...ancestors(node)].flatMap((from) => siblings(from, 'nextSibling').flatMap(subtree)),
    ],
    preceding: (node) => [node, ...ancestors(node)].flatMap((from) =>
      siblings(from, 'previousSibling').flatMap((sibling) => subtree(sibling).reverse())),
  };
  // A node-set: each node once, in document order.
  const inOrder = (nodes) => [...new Set(nodes)].sort((a, b) => {
    const [ownerA, ownerB] = [a, b].map((node) => (node.nodeType === ATTRIBUTE ? node.ownerElement : node));
    if (ownerA === ownerB) return (a.nodeType === ATTRIBUTE) - (b.nodeType === ATTRIBUTE);
    return ownerA.compareDocumentPosition(ownerB) & Node.DOCUMENT_POSITION_FOLLOWING ? -1 : 1;
  });

  // ---- Values: a node-set (an array), a string, a number or a boolean. ----

  const nodeSet = (value) => (Array.isArray(value) ? value : fail('expected a node-set'));
  const stringValue = (node) => {
    if (node.nodeType === ATTRIBUTE) return node.value;
    if (node.nodeType === DOCUMENT) return node.documentElement ? node.documentElement.textContent : '';
    return node.nodeType === ELEMENT ? node.textContent : node.nodeValue;
  };
  const string = (value) => {
    if (!Array.isArray(value)) return String(value);
    return value.length ? stringValue(value[0]) : '';
  };
  const number = (value) => {
    if (typeof value === 'number') return value;
    if (typeof value === 'boolean') return +value;
    const trimmed = string(value).trim();
    return /^-?(\d+(\.\d*)?|\.\d+)$/.test(trimmed) ? +trimmed : NaN;
  };
  const boolean = (value) => {
    if (Array.isArray(value)) return value.length > 0;
    return typeof value === 'number' ? value !== 0 && !Number.isNaN(value) : value !== '' && value !== false;
  };
  const compare = (op, a, b) => {
    const equality = op === '=' || op === '!=';
    // A node-set holds when any one of its nodes does, except against a boolean.
    if (Array.isArray(a) && typeof b !== 'boolean') return a.some((node) => compare(op, stringValue(node), b));
    if (Array.isArray(b) && typeof a !== 'boolean') return b.some((node) => compare(op, a, stringValue(node)));
    if (equality) {
      let as = string;
      if ([typeof a, typeof b].includes('number')) as = number;
      if ([typeof a, typeof b].includes('boolean') || Array.isArray(a) || Array.isArray(b)) as = boolean;
      return (op === '=') === (as(a) === as(b));
    }
    const [left, right] = [a, b].map((value) => number(Array.isArray(value) ? boolean(value) : value));
    return { '<': left < right, '>': left > right, '<=': left <= right, '>=': left >= right }[op];
  };

  // ---- The core function library. ----

  const normalize = (value) => string(value).replace(/[ \t\r\n]+/g, ' ').replace(/^ | $/g, '');
  const round = (value) => Math.floor(number(value) + 0.5);
  const named = (nodes, part) => (nodeSet(nodes).length ? part(nodes[0]) || '' : '');
  const qualified = (node) => {
    if (node.nodeType === ELEMENT) return node.namespaceURI === HTML ? node.nodeName.toLowerCase() : node.nodeName;
    return node.nodeType === ATTRIBUTE || node.nodeType === PI ? node.nodeName : '';
  };
  // [fewest arguments, most, function of the context and the argument values]
  const functions = {
    last: [0, 0, (at) => at.size],
    position: [0, 0, (at) => at.position],
    count: [1, 1, (at, set) => nodeSet(set).length],
    id: [1, 1, (at, value) => {
      const ids = Array.isArray(value) ? value.map(stringValue).join(' ') : string(value);
      return inOrder(ids.split(/\s+/).map((id) => id && document.getElementById(id)).filter(Boolean));
    }],
    'local-name': [0, 1, (at, set = [at.node]) => named(set, (node) => node.localName)],
    name: [0, 1, (at, set = [at.node]) => named(set, qualified)],
    'namespace-uri': [0, 1, (at, set = [at.node]) => named(set, (node) => node.namespaceURI)],
    string: [0, 1, (at, value = [at.node]) => string(value)],
    concat: [2, Infinity, (at, ...values) => values.map(string).join('')],
    'starts-with': [2, 2, (at, value, start) => string(value).startsWith(string(start))],
    contains: [2, 2, (at, value, part) => string(value).includes(string(part))],
    'substring-before': [2, 2, (at, value, mark) => {
      const found = string(value).indexOf(string(mark));
      return found < 0 ? '' : string(value).slice(0, found);
    }],
    'substring-after': [2, 2, (at, value, mark) => {
      const found = string(value).indexOf(string(mark));
      return found < 0 ? '' : string(value).slice(found + string(mark).length);
    }],
    substring: [2, 3, (at, value, start, length) => {
      const from = round(start);
      const to = length === undefined ? Infinity : from + round(length);
      return [...string(value)].filter((_, index) => index + 1 >= from && index + 1 < to).join('');
    }],
    'string-length': [0, 1, (at, value = [at.node]) => [...string(value)].length],
    'normalize-space': [0, 1, (at, value = [at.node]) => normalize(value)],
    translate: [3, 3, (at, value, from, to) => {
      const [old, replacement] = [[...string(from)], [...string(to)]];
      return [...string(value)].map((char) => {
        const found = old.indexOf(char);
        return found < 0 ? char : replacement[found] || '';
      }).join('');
    }],
    boolean: [1, 1, (at, value) => boolean(value)],
    not: [1, 1, (at, value) => !boolean(value)],
    true: [0, 0, () => true],
    false: [0, 0, () => false],
    // As in a browser, only `xml:lang` counts, not the `lang` of HTML.
    lang: [1, 1, (at, wanted) => {
      // Obscura has no `hasAttributeNS`.
      const declared = [at.node, ...ancestors(at.node)]
        .map((node) => (node.nodeType === ELEMENT ? node.getAttributeNS(XML, 'lang') : null))
        .find((value) => value !== null);
      if (declared === undefined) return false;
      const [value, language] = [declared, string(wanted)].map((s) => s.toLowerCase());
      return value === language || value.startsWith(language + '-');
    }],
    number: [0, 1, (at, value = [at.node]) => number(value)],
    sum: [1, 1, (at, set) => nodeSet(set).reduce((total, node) => total + number(stringValue(node)), 0)],
    floor: [1, 1, (at, value) => Math.floor(number(value))],
    ceiling: [1, 1, (at, value) => Math.ceil(number(value))],
    round: [1, 1, (at, value) => round(value)],
  };

  // ---- The parser: each rule returns a function of the context. ----

  const predicates = () => {
    const found = [];
    while (eat('[')) {
      found.push(expression());
      need(']');
    }
    return found;
  };
  const filter = (nodes, wanted) => {
    for (const predicate of wanted) {
      nodes = nodes.filter((node, index) => {
        const value = predicate({ node, position: index + 1, size: nodes.length });
        return typeof value === 'number' ? value === index + 1 : boolean(value);
      });
    }
    return nodes;
  };

  const NODE_TYPES = { node: 0, text: TEXT, comment: COMMENT, 'processing-instruction': PI };
  const nodeTest = (axis) => {
    const principal = axis === 'attribute' ? ATTRIBUTE : ELEMENT;
    const token = tokens[next++] || {};
    if (token.op === '*') return (node) => node.nodeType === principal;
    if (token.name === undefined) fail('expected a step');
    if (eat('(')) {
      if (!Object.hasOwn(NODE_TYPES, token.name)) fail('unknown node test ' + token.name);
      const type = NODE_TYPES[token.name];
      const target = type === PI && peek().string !== undefined ? tokens[next++].string : null;
      need(')');
      return (node) => (!type || node.nodeType === type || (type === TEXT && node.nodeType === CDATA))
        && (target === null || node.nodeName === target);
    }
    if (token.name.includes(':')) fail('unknown namespace prefix of ' + token.name);
    const lower = token.name.toLowerCase();
    // HTML names match in any case; others exactly, and only without a namespace.
    return (node) => {
      if (node.nodeType !== principal) return false;
      const element = principal === ATTRIBUTE ? node.ownerElement : node;
      if (element.namespaceURI === HTML) return node.nodeName.toLowerCase() === lower;
      return node.nodeName === token.name && !node.namespaceURI;
    };
  };

  // A step takes one node to the nodes it selects from it.
  const step = () => {
    if (eat('.')) return axes.self;
    if (eat('..')) return axes.parent;
    let axis = eat('@') ? 'attribute' : 'child';
    // `@` already names the axis: no `::` may follow it.
    if (axis === 'child' && peek(1).op === '::') {
      axis = peek().name;
      if (!Object.hasOwn(axes, axis)) fail('unknown axis ' + axis);
      next += 2;
    }
    const test = nodeTest(axis);
    const wanted = predicates();
    return (node) => filter(axes[axis](node).filter(test), wanted);
  };
  // `a/b//c`, as a list of steps.
  const steps = () => {
    const found = [step()];
    for (;;) {
      if (eat('//')) found.push(subtree, step());
      else if (eat('/')) found.push(step());
      else return found;
    }
  };
  const walk = (list, set) => list.reduce((nodes, one) => inOrder(nodes.flatMap(one)), set);
  const startsStep = () => peek().name !== undefined || ['.', '..', '@', '*'].includes(peek().op);
  // An absolute path answers the same from every node, so it runs once: one
  // inside a predicate would otherwise run for every node of the outer path.
  const absolute = (list) => {
    let found;
    return (at) => (found ||= walk(list, [at.node.ownerDocument || at.node]));
  };

  const call = () => {
    const name = tokens[next++].name;
    if (!Object.hasOwn(functions, name)) fail('unknown function ' + name);
    const [fewest, most, run] = functions[name];
    need('(');
    const args = [];
    if (!eat(')')) {
      do args.push(expression());
      while (eat(','));
      need(')');
    }
    if (args.length < fewest || args.length > most) fail('wrong number of arguments of ' + name);
    return (at) => run(at, ...args.map((argument) => argument(at)));
  };

  const path = () => {
    const token = peek();
    if (next >= tokens.length) fail('unexpected end');
    if (eat('//')) return absolute([subtree, ...steps()]);
    if (eat('/')) return absolute(startsStep() ? steps() : []);
    let primary;
    if (token.number !== undefined || token.string !== undefined) {
      next++;
      primary = () => token.number ?? token.string;
    } else if (eat('(')) {
      primary = expression();
      need(')');
    } else if (token.name !== undefined && peek(1).op === '(' && !Object.hasOwn(NODE_TYPES, token.name)) {
      primary = call();
    } else {
      const list = steps();
      return (at) => walk(list, [at.node]);
    }
    const wanted = predicates();
    let more = [];
    if (eat('//')) more = [subtree, ...steps()];
    else if (eat('/')) more = steps();
    if (!wanted.length && !more.length) return primary;
    return (at) => walk(more, filter(nodeSet(primary(at)), wanted));
  };

  // One level of left-associative binary operators.
  const binary = (operand, operators, apply) => () => {
    let left = operand();
    for (;;) {
      const op = peek().op || peek().name;
      if (!operators.includes(op)) return left;
      next++;
      const [a, b] = [left, operand()];
      left = (at) => apply(op, () => a(at), () => b(at));
    }
  };
  const union = binary(path, ['|'], (op, a, b) => inOrder([...nodeSet(a()), ...nodeSet(b())]));
  const unary = () => {
    let minus = 0;
    while (eat('-')) minus++;
    const operand = union();
    return minus ? (at) => (minus % 2 ? -1 : 1) * number(operand(at)) : operand;
  };
  const multiplicative = binary(unary, ['*', 'div', 'mod'], (op, a, b) => {
    const [left, right] = [number(a()), number(b())];
    if (op === '*') return left * right;
    return op === 'div' ? left / right : left % right;
  });
  const additive = binary(multiplicative, ['+', '-'], (op, a, b) => (op === '+' ? number(a()) + number(b()) : number(a()) - number(b())));
  const relational = binary(additive, ['<', '>', '<=', '>='], (op, a, b) => compare(op, a(), b()));
  const equality = binary(relational, ['=', '!='], (op, a, b) => compare(op, a(), b()));
  const and = binary(equality, ['and'], (op, a, b) => boolean(a()) && boolean(b()));
  const or = binary(and, ['or'], (op, a, b) => boolean(a()) || boolean(b()));
  function expression() {
    return or();
  }

  const parsed = expression();
  if (next < tokens.length) fail('unexpected ' + JSON.stringify(Object.values(tokens[next])[0]));
  const [first = null] = nodeSet(parsed({ node: context, position: 1, size: 1 }));
  if (first && first.nodeType !== ELEMENT) fail('the first match is not an element');
  return first;
}
