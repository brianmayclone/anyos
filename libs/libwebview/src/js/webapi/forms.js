(function (w) {
  'use strict';
  function method(proto, name, fn) { if (proto) Object.defineProperty(proto, name, { value: fn, writable: true, enumerable: true, configurable: true }); }
  function property(proto, name, get, set) { if (proto) Object.defineProperty(proto, name, { get: get, set: set, enumerable: true, configurable: true }); }
  function P(name) { return w['HTML' + name + 'Element'] && w['HTML' + name + 'Element'].prototype; }
  function collection(items) {
    var out = items; items.forEach(function (n) { [n.id, n.getAttribute('name')].forEach(function (k) { if (k && !(k in out)) Object.defineProperty(out, k, { value: n, configurable: true }); }); });
    Object.defineProperty(out, 'item', { value: function (i) { return out[i] || null; }, configurable: true });
    Object.defineProperty(out, 'namedItem', { value: function (k) { return Array.prototype.find.call(items, function (n) { return n.id === k || n.getAttribute('name') === k; }) || null; }, configurable: true });
    return Object.setPrototypeOf(out, w.HTMLCollection.prototype);
  }
  // Controls with one name count as one (HTML 2.6.2.2).
  class RadioNodeList {}
  Object.setPrototypeOf(RadioNodeList.prototype, w.NodeList.prototype);
  Object.defineProperty(RadioNodeList.prototype, Symbol.toStringTag, { value: 'RadioNodeList', configurable: true });
  Object.defineProperty(w, 'RadioNodeList', { value: RadioNodeList, writable: true, configurable: true, enumerable: false });
  class HTMLFormControlsCollection {}
  Object.setPrototypeOf(HTMLFormControlsCollection.prototype, w.HTMLCollection.prototype);
  Object.defineProperty(HTMLFormControlsCollection.prototype, Symbol.toStringTag, { value: 'HTMLFormControlsCollection', configurable: true });
  Object.defineProperty(w, 'HTMLFormControlsCollection', { value: HTMLFormControlsCollection, writable: true, configurable: true, enumerable: false });
  function radio(n) { return n.localName === 'input' && n.type === 'radio'; }
  property(RadioNodeList.prototype, 'value', function () { var on = Array.prototype.find.call(this, function (n) { return radio(n) && n.checked; }); return on ? on.value : ''; },
    function (v) { var on = Array.prototype.find.call(this, function (n) { return radio(n) && n.value === String(v); }); if (on) on.checked = true; });
  function named(items, name) {
    var found = Array.prototype.filter.call(items, function (n) { return n.id === name || n.getAttribute('name') === name; });
    return found.length > 1 ? Object.setPrototypeOf(found, RadioNodeList.prototype) : found[0] || null;
  }
  function controls(items) {
    var out = collection(items);
    Array.prototype.forEach.call(items, function (n) { [n.id, n.getAttribute('name')].forEach(function (k) { if (k && Object.prototype.hasOwnProperty.call(out, k) && out[k] !== n && isNaN(k)) Object.defineProperty(out, k, { value: named(items, k), configurable: true }); }); });
    Object.defineProperty(out, 'namedItem', { value: function (k) { return k === '' ? null : named(items, String(k)); }, configurable: true });
    return Object.setPrototypeOf(out, HTMLFormControlsCollection.prototype);
  }
  function children(node, names) { return Array.prototype.filter.call(node.children, function (c) { return names.indexOf(c.localName) >= 0; }); }
  function index(node) { return node.parentNode ? Array.prototype.indexOf.call(node.parentNode.children, node) : -1; }

  // Validation (HTML 4.10.20).
  class ValidityState {}
  w.ValidityState && Object.defineProperty(w, 'ValidityState', { value: ValidityState, writable: true, configurable: true, enumerable: false });
  var messages = new WeakMap();
  function barred(node) {
    var type = node.type;
    var readOnly = node.readOnly && (node.localName === 'textarea' ||
      /^(text|search|url|tel|email|password|date|month|week|time|datetime-local|number)$/.test(type));
    return readOnly || type === 'hidden' || type === 'button' || type === 'reset' ||
      node.matches(':disabled') || !!node.closest('datalist');
  }
  function trimAddress(m) { return m.replace(/^[\t\n\f\r ]+|[\t\n\f\r ]+$/g, ''); }
  function state(node) {
    var v = new ValidityState(), value = node.value === undefined || node.value === null ? '' : String(node.value), type = node.type, input = node.localName === 'input';
    if (type === 'email') value = trimAddress(value);
    var text = input && /^(text|search|url|tel|email|password)$/.test(type);
    var pattern = text && node.getAttribute('pattern'), min = node.getAttribute('min'), max = node.getAttribute('max'), number = type === 'number' || type === 'range';
    v.valueMissing = false;
    if (node.hasAttribute('required')) {
      if (type === 'checkbox') v.valueMissing = !node.checked;
      else if (type === 'radio') {
        var name = node.getAttribute('name'), owner = node.form;
        v.valueMissing = !node.checked && (!name || !Array.prototype.some.call(
          node.getRootNode().querySelectorAll('input[type=radio i]'), function (r) {
            return r.getAttribute('name') === name && r.form === owner && r.checked;
          }));
      }
      else if (node.localName === 'select') {
        var index = node.selectedIndex;
        v.valueMissing = index < 0 || (!node.multiple && index === 0 && value === '' &&
          !(+node.getAttribute('size') > 1) && node.options[0].parentNode === node);
      } else v.valueMissing = value === '';
    }
    // Email lists share the same trimmed entries for syntax and pattern checks.
    var values = type === 'email' && node.hasAttribute('multiple') ?
      value.split(',').map(trimAddress) : [value];
    v.typeMismatch = value !== '' && (type === 'email' ? !values.every(function (m) {
      return /^[a-zA-Z0-9.!#$%&'*+\/=?^_`{|}~-]+@[a-zA-Z0-9](?:[a-zA-Z0-9-]{0,61}[a-zA-Z0-9])?(?:\.[a-zA-Z0-9](?:[a-zA-Z0-9-]{0,61}[a-zA-Z0-9])?)*$/.test(m);
    }) : type === 'url' ? !/^[a-z][a-z0-9+.-]*:\S+$/i.test(value) : false);
    v.patternMismatch = false;
    // An empty pattern matches only the empty string. A missing or invalid
    // pattern imposes no constraint.
    if (text && pattern !== null && value !== '') {
      var constraint;
      try {
        new RegExp(pattern, 'v');
        constraint = new RegExp('^(?:' + pattern + ')$', 'v');
      } catch (e) {}
      if (constraint) v.patternMismatch = values.some(function (entry) {
        return entry !== '' && !constraint.test(entry);
      });
    }
    var length = value.length, longest = parseInt(node.getAttribute('maxlength'), 10), shortest = parseInt(node.getAttribute('minlength'), 10);
    var edited = (text || node.localName === 'textarea') && !!node['\0userEdited'];
    v.tooLong = edited && longest >= 0 && length > longest;
    v.tooShort = edited && shortest >= 0 && length > 0 && length < shortest;
    v.rangeUnderflow = value !== '' && min !== null && min !== '' && (number ? +value < +min : /^(date|month|week|time|datetime-local)$/.test(type) && value < min);
    v.rangeOverflow = value !== '' && max !== null && max !== '' && (number ? +value > +max : /^(date|month|week|time|datetime-local)$/.test(type) && value > max);
    var step = node.getAttribute('step'), size = step === null || !(+step > 0) ? 1 : +step;
    var base = min !== null && min !== '' && isFinite(+min) ? +min : +node.getAttribute('value') || 0;
    var delta = +value - base;
    v.stepMismatch = number && value !== '' && step !== 'any' && Math.abs(Math.round(delta / size) * size - delta) > 1e-9;
    v.badInput = number && value !== '' && isNaN(+value);
    v.customError = !!messages.get(node);
    v.valid = !(v.valueMissing || v.typeMismatch || v.patternMismatch || v.tooLong || v.tooShort || v.rangeUnderflow || v.rangeOverflow || v.stepMismatch || v.badInput || v.customError);
    return v;
  }
  function message(node) {
    if (barred(node)) return ''; var v = state(node);
    return v.valid ? '' : v.customError ? messages.get(node) : v.valueMissing ? 'Bitte füllen Sie dieses Feld aus.' : v.typeMismatch ? (node.type === 'email' ? 'Bitte geben Sie eine E-Mail-Adresse ein.' : 'Bitte geben Sie eine URL ein.') : 'Bitte korrigieren Sie die Eingabe.';
  }
  // Snapshot failures before firing invalid. Canceling the event suppresses
  // reporting for that field, but never turns a failure into a valid entry.
  function validate(fields, show) {
    var bad = fields.filter(function (n) { return !barred(n) && !state(n).valid; });
    var first;
    bad.forEach(function (n) {
      if (n.dispatchEvent(new Event('invalid', { cancelable: true })) && !first) first = n;
    });
    if (show && first && first.focus) first.focus();
    return bad.length === 0;
  }
  function check() { return validate([this], false); }
  function report() { return validate([this], true); }
  ['Input', 'TextArea', 'Select', 'Button'].forEach(function (name) {
    var proto = P(name);
    property(proto, 'validity', function () { return state(this); });
    property(proto, 'validationMessage', function () { return message(this); });
    property(proto, 'willValidate', function () { return !barred(this); });
    method(proto, 'checkValidity', check); method(proto, 'reportValidity', report);
    method(proto, 'setCustomValidity', function (text) { messages.set(this, String(text)); });
    property(proto, 'labels', function () { var self = this; return Object.setPrototypeOf(Array.prototype.filter.call(document.getElementsByTagName('label'), function (l) { return l.control === self; }), w.NodeList.prototype); });
    if (name === 'TextArea') property(proto, 'defaultValue', function () { return this.textContent; }, function (v) { this.textContent = v; });
    else property(proto, 'defaultValue', function () { return this.getAttribute('value') || ''; }, function (v) { this.setAttribute('value', v); });
  });
  var input = P('Input');
  property(input, 'defaultChecked', function () { return this.hasAttribute('checked'); }, function (v) { this.toggleAttribute('checked', !!v); });
  property(input, 'valueAsNumber', function () { return /^(date|month|week)$/.test(this.type) ? Date.parse(this.value) : this.value === '' ? NaN : +this.value; },
    function (v) { this.value = this.type === 'date' ? new Date(v).toISOString().slice(0, 10) : isNaN(v) ? '' : String(v); });
  property(input, 'valueAsDate', function () { var t = Date.parse(this.value); return isNaN(t) ? null : new Date(t); }, function (v) { this.value = v ? v.toISOString().slice(0, 10) : ''; });
  function step(sign) { return function (n) { var s = +this.getAttribute('step') || 1, v = (+this.value || 0) + sign * s * (n === undefined ? 1 : n), a = this.getAttribute('min'), b = this.getAttribute('max'); if (a) v = Math.max(v, +a); if (b) v = Math.min(v, +b); this.value = String(+v.toFixed(10)); }; }
  method(input, 'stepUp', step(1)); method(input, 'stepDown', step(-1));
  property(input, 'list', function () { var id = this.getAttribute('list'); return id ? document.getElementById(id) : null; });
  var picked = new WeakMap();
  property(input, 'files', function () { if (this.type !== 'file') return null; if (!picked.has(this) || !this.value) picked.set(this, new FileList()); return picked.get(this); }, function (v) { if (this.type !== 'file' || !v) return; picked.set(this, v); this.value = v.length ? v[0].name : ''; });
  var mixed = new WeakMap();
  property(input, 'indeterminate', function () { return !!mixed.get(this); }, function (v) { mixed.set(this, !!v); });
  property(P('TextArea'), 'textLength', function () { return this.value.length; });

  var CONTROLS = 'button,fieldset,input,object,output,select,textarea', form = P('Form');
  property(form, 'elements', function () {
    var self = this, root = this.id && this.isConnected ? this.getRootNode() : this;
    var found = Array.prototype.filter.call(root.querySelectorAll(CONTROLS), function (n) {
      return n.type !== 'image' && n.form === self;
    });
    return controls(found);
  });
  Object.defineProperty(form, '\0field', { value: function (fields, name) {
    return /^\d+$/.test(name) ? fields[name] : named(fields, name) || named(this.querySelectorAll('img'), name);
  } });
  property(form, 'length', function () { return this.elements.length; });
  // Forms and selection lists count their entries (Web IDL, 3.7.10).
  [form, P('Select')].forEach(function (proto) {
    Object.defineProperty(proto, Symbol.iterator, { value: function values() { return Array.from(this.options || this.elements)[Symbol.iterator](); }, writable: true, configurable: true });
  });
  [['FieldSet', 'elements', CONTROLS], ['DataList', 'options', 'option'], ['Map', 'areas', 'area']].forEach(function (p) {
    property(P(p[0]), p[1], function () { return collection(Array.from(this.querySelectorAll(p[2]))); });
  });
  // Addresses and keywords of a submission (HTML 4.10.19.6).
  function submission(proto, prefix, fallback) {
    function name(key) { return prefix ? prefix + key[0].toUpperCase() + key.slice(1) : key; }
    function word(key, known) {
      property(proto, name(key), function () { var v = this.getAttribute(prefix + key); if (v === null) return fallback ? known[0] : ''; v = v.toLowerCase(); return known.indexOf(v) < 0 ? known[0] : v; },
        function (v) { this.setAttribute(prefix + key, v); });
    }
    property(proto, name('action'), function () { var v = this.getAttribute(prefix + 'action'); if (!v) return document.URL; try { return new URL(v, document.baseURI).href; } catch (e) { return v; } },
      function (v) { this.setAttribute(prefix + 'action', v); });
    word('method', ['get', 'post', 'dialog']);
    var types = ['application/x-www-form-urlencoded', 'multipart/form-data', 'text/plain'];
    word('enctype', types);
    if (!prefix) Object.defineProperty(proto, 'encoding', Object.getOwnPropertyDescriptor(proto, 'enctype'));
  }
  submission(form, '', true); submission(P('Input'), 'form', false); submission(P('Button'), 'form', false);
  function validateForm(form, show) {
    return validate(Array.from(form.elements).filter(function (n) {
      return /^(input|textarea|select|button)$/.test(n.localName);
    }), show);
  }
  method(form, 'checkValidity', function () { return validateForm(this, false); });
  method(form, 'reportValidity', function () { return validateForm(this, true); });
  Object.defineProperty(form, '\0validate', { value: function () {
    return validateForm(this, true);
  }});

  // Native selection and script selection both mark the option itself.
  // Its position distinguishes options even when their values are identical.
  var chosen = new WeakMap(), select = P('Select'), option = P('Option');
  function options(node) { return Array.prototype.slice.call(node.querySelectorAll('option')); }
  function current(node) {
    var all = options(node), marked = -1, picked = chosen.get(node);
    all.forEach(function (o, i) { if (o.hasAttribute('selected')) marked = i; });
    if (!node.multiple) {
      if (marked >= 0) return marked;
      if (node.hasAttribute('\0selectempty') || +node.getAttribute('size') > 1) return -1;
      return all.findIndex(function (o) { return !o.hasAttribute('disabled') && !(o.parentNode !== node && o.parentNode.hasAttribute('disabled')); });
    }
    var shown = node.getAttribute('value');
    if (shown !== null && (!picked || picked.shown !== shown)) { var hit = all.findIndex(function (o) { return o.value === shown; }); if (hit >= 0) return hit; }
    if (picked) { if (picked.option === null) return -1; var at = all.indexOf(picked.option); if (at >= 0) return at; }
    return marked;
  }
  function choose(node, picked) {
    // A single selection lives on the option. Remember only an explicit
    // empty selection so removing an option cannot restore an older choice.
    if (node.multiple) chosen.set(node, { option: picked, shown: node.getAttribute('value') });
    else if (node.hasAttribute('\0selectempty') !== !picked) w.__selectEmpty(node, !picked);
    options(node).forEach(function (o) { if (o === picked) o.setAttribute('selected', ''); else if (!node.multiple && o.hasAttribute('selected')) o.removeAttribute('selected'); });
  }
  property(select, 'value', function () { var o = options(this)[current(this)]; return o ? o.value : ''; }, function (v) { v = String(v); choose(this, options(this).find(function (o) { return o.value === v; }) || null); });
  property(select, 'selectedIndex', function () { return current(this); }, function (i) { choose(this, options(this)[i] || null); });
  property(select, 'selectedOptions', function () {
    var all = options(this);
    if (this.multiple) return collection(all.filter(function (o) { return o.hasAttribute('selected'); }));
    var picked = all[current(this)];
    return collection(picked ? [picked] : []);
  });
  property(select, 'length', function () { return options(this).length; }, function (n) { var all = options(this); for (var i = all.length; i > n; i--) all[i - 1].remove(); for (i = all.length; i < n; i++) this.appendChild(document.createElement('option')); });
  method(select, 'item', function (i) { return options(this)[i] || null; });
  method(select, 'namedItem', function (k) { return collection(options(this)).namedItem(k); });
  method(select, 'add', function (node, before) { before = typeof before === 'number' ? options(this)[before] : before; if (before) before.parentNode.insertBefore(node, before); else this.appendChild(node); });
  property(option, 'selected', function () { var s = this.closest('select'); return s && !s.multiple ? options(s)[current(s)] === this : this.hasAttribute('selected'); }, function (v) {
    var s = this.closest('select'); if (s && !s.multiple) { if (v) choose(s, this); else if (this.selected) { this.removeAttribute('selected'); chosen.delete(s); } } else this.toggleAttribute('selected', !!v);
  });
  property(option, 'value', function () { var v = this.getAttribute('value'); return v === null ? this.textContent.trim().replace(/\s+/g, ' ') : v; }, function (v) { this.setAttribute('value', v); });
  property(option, 'text', function () { return this.textContent.trim().replace(/\s+/g, ' '); }, function (v) { this.textContent = v; });
  property(option, 'index', function () { var s = this.closest('select'); return s ? options(s).indexOf(this) : 0; });
  property(option, 'form', function () { return this.closest('form'); });
  property(option, 'label', function () { var l = this.getAttribute('label'); return l === null ? this.textContent.trim().replace(/\s+/g, ' ') : l; }, function (v) { this.setAttribute('label', v); });
  property(P('Label'), 'control', function () { var id = this.getAttribute('for'); if (id !== null) { var n = id && document.getElementById(id); return n && n.matches('button,input:not([type=hidden]),meter,output,progress,select,textarea') ? n : null; } return this.querySelector('button,input:not([type=hidden]),meter,output,progress,select,textarea'); });
  property(P('Label'), 'form', function () { return this.control ? this.control.form || null : null; });

  // Tables (HTML 4.9).
  var table = P('Table'), section = P('TableSection'), row = P('TableRow');
  function sections(node) { return children(node, ['thead', 'tbody', 'tfoot']); }
  property(table, 'rows', function () {
    var head = [], body = [], foot = [];
    Array.prototype.forEach.call(this.children, function (c) { var n = c.localName; if (n === 'tr') body.push(c); else if (n === 'thead') head = head.concat(children(c, ['tr'])); else if (n === 'tbody') body = body.concat(children(c, ['tr'])); else if (n === 'tfoot') foot = foot.concat(children(c, ['tr'])); });
    return collection(head.concat(body, foot));
  });
  property(table, 'tBodies', function () { return collection(children(this, ['tbody'])); });
  [['caption', 'Caption', 'caption'], ['tHead', 'THead', 'thead'], ['tFoot', 'TFoot', 'tfoot']].forEach(function (p) {
    function find(node) { return children(node, [p[2]])[0] || null; }
    function place(node, part) {
      if (p[2] === 'caption') node.insertBefore(part, node.firstChild);
      else if (p[2] === 'thead') node.insertBefore(part, Array.prototype.find.call(node.children, function (c) { return c.localName !== 'caption' && c.localName !== 'colgroup'; }) || null);
      else node.appendChild(part);
      return part;
    }
    property(table, p[0], function () { return find(this); }, function (part) { var old = find(this); if (old) old.remove(); if (part) place(this, part); });
    method(table, 'create' + p[1], function () { return find(this) || place(this, document.createElement(p[2])); });
    method(table, 'delete' + p[1], function () { var part = find(this); if (part) part.remove(); });
  });
  method(table, 'createTBody', function () { var body = document.createElement('tbody'), last = this.tBodies[this.tBodies.length - 1]; this.insertBefore(body, last ? last.nextSibling : null); return body; });
  function range(i, n, last) { if (i < -1 || i > n || (last && i === n)) throw new DOMException('The index provided (' + i + ') is outside the range.', 'IndexSizeError'); }
  method(table, 'insertRow', function (i) {
    var rows = this.rows, tr = document.createElement('tr'); i = i === undefined ? -1 : i; range(i, rows.length);
    if (!rows.length) { var body = this.tBodies[this.tBodies.length - 1] || this.createTBody(); body.appendChild(tr); }
    else if (i === -1 || i === rows.length) rows[rows.length - 1].parentNode.appendChild(tr);
    else rows[i].parentNode.insertBefore(tr, rows[i]);
    return tr;
  });
  function drop(name) { return function (i) { var list = this[name]; range(i, list.length, true); var node = list[i === -1 ? list.length - 1 : i]; if (node) node.remove(); }; }
  method(table, 'deleteRow', drop('rows')); method(section, 'deleteRow', drop('rows')); method(row, 'deleteCell', drop('cells'));
  property(section, 'rows', function () { return collection(children(this, ['tr'])); });
  method(section, 'insertRow', function (i) { var tr = document.createElement('tr'), rows = this.rows; i = i === undefined ? -1 : i; range(i, rows.length); this.insertBefore(tr, i === -1 ? null : rows[i] || null); return tr; });
  property(row, 'cells', function () { return collection(children(this, ['td', 'th'])); });
  property(row, 'rowIndex', function () { var t = this.closest('table'); return t ? Array.prototype.indexOf.call(t.rows, this) : -1; });
  property(row, 'sectionRowIndex', function () { var p = this.parentNode; return p && p.children ? children(p, ['tr']).indexOf(this) : -1; });
  method(row, 'insertCell', function (i) { var td = document.createElement('td'), cells = this.cells; i = i === undefined ? -1 : i; range(i, cells.length); this.insertBefore(td, i === -1 ? null : cells[i] || null); return td; });
  property(P('TableCell'), 'cellIndex', function () { var p = this.parentNode; return p && p.localName === 'tr' ? children(p, ['td', 'th']).indexOf(this) : -1; });

  // Links.
  function parsed(node) { try { return new URL(node.href, document.baseURI); } catch (e) { return null; } }
  ['Anchor', 'Area'].forEach(function (name) {
    var proto = P(name);
    property(proto, 'origin', function () { var u = parsed(this); return u ? u.origin : ''; });
    ['protocol', 'host', 'hostname', 'port', 'pathname', 'search', 'hash', 'username', 'password'].forEach(function (key) { property(proto, key, function () { var u = parsed(this); return u ? u[key] : key === 'protocol' ? ':' : ''; }, function (v) { var u = parsed(this); if (u) { u[key] = v; this.href = u.href; } }); });
    method(proto, 'toString', function () { return this.href; });
  });
  // Attributes that are sets of words. `known` lists the words Surf acts on.
  [['Anchor', 'relList', 'rel', /^(noopener|noreferrer)$/i], ['Area', 'relList', 'rel', /^(noopener|noreferrer)$/i],
    ['Form', 'relList', 'rel', /^(noopener|noreferrer)$/i], ['Link', 'relList', 'rel', /^(stylesheet|icon|modulepreload)$/i],
    ['Link', 'sizes', 'sizes'], ['IFrame', 'sandbox', 'sandbox', /^$/], ['Output', 'htmlFor', 'for']].forEach(function (row) {
    var lists = new WeakMap(), key = row[1], attribute = row[2], known = row[3];
    property(P(row[0]), key, function () {
      var node = this, list = lists.get(node); if (list) return list;
      var text = function () { return node.getAttribute(attribute) || ''; };
      var read = function () { return Array.from(new Set(text().split(/\s+/).filter(Boolean))); };
      var write = function (v) { if (v.length || node.hasAttribute(attribute)) node.setAttribute(attribute, v.join(' ')); };
      var check = function (words) {
        return Array.prototype.map.call(words, function (word) {
          word = String(word);
          if (!word) throw new DOMException('The token provided must not be empty.', 'SyntaxError');
          if (/\s/.test(word)) throw new DOMException('The token provided contains whitespace.', 'InvalidCharacterError');
          return word;
        });
      };
      list = Object.create(w.DOMTokenList.prototype);
      var own = {
        contains: function (t) { return read().indexOf(String(t)) >= 0; }, item: function (i) { return read()[i] || null; },
        add: function () { write(Array.from(new Set(read().concat(check(arguments))))); },
        remove: function () { var gone = check(arguments); write(read().filter(function (t) { return gone.indexOf(t) < 0; })); },
        toggle: function (t, force) { var on = force === undefined ? !this.contains(t) : !!force; this[on ? 'add' : 'remove'](t); return on; },
        replace: function (a, b) {
          var both = check([a, b]), v = read(), at = v.indexOf(both[0]); if (at < 0) return false;
          v[at] = both[1]; write(Array.from(new Set(v))); return true;
        },
        supports: function (t) { if (!known) throw new TypeError('This list has no supported tokens.'); return known.test(t); },
        forEach: function (f, self) { read().forEach(function (t, i) { f.call(self, t, i, list); }); }, toString: text,
        keys: function () { return read().keys(); }, values: function () { return read().values(); }, entries: function () { return read().entries(); }
      };
      Object.keys(own).forEach(function (name) { Object.defineProperty(list, name, { value: own[name], configurable: true, writable: true }); });
      Object.defineProperty(list, 'length', { get: function () { return read().length; } });
      Object.defineProperty(list, 'value', { get: text, set: function (v) { node.setAttribute(attribute, v); } });
      Object.defineProperty(list, Symbol.iterator, { value: own.values });
      lists.set(node, list); return list;
    }, function (v) { this.setAttribute(attribute, v); });
  });

  // Images.
  var image = P('Image');
  ['width', 'height'].forEach(function (key) {
    property(image, key, function () {
      if (this.isConnected) { var r = this.getBoundingClientRect(); if (r[key]) return Math.round(r[key]); }
      var n = parseInt(this.getAttribute(key), 10); return n >= 0 ? n : this[key === 'width' ? 'naturalWidth' : 'naturalHeight'];
    }, function (v) { this.setAttribute(key, String(v >>> 0)); });
  });
  property(image, 'x', function () { return Math.round(this.getBoundingClientRect().left + w.scrollX); });
  property(image, 'y', function () { return Math.round(this.getBoundingClientRect().top + w.scrollY); });
  method(image, 'decode', function () {
    var node = this;
    return new Promise(function (resolve, reject) {
      var failed = function () { reject(new DOMException('The source image cannot be decoded.', 'EncodingError')); };
      if (node.complete) return node.naturalWidth ? resolve() : failed();
      node.addEventListener('load', function () { resolve(); }, { once: true }); node.addEventListener('error', failed, { once: true });
    });
  });
  // Slots (DOM, 4.2.2.3). The first slot of a name takes the host's children.
  function slotName(node) { return node.nodeType === 1 ? node.getAttribute('slot') || '' : node.nodeType === 3 ? '' : null; }
  function slotIn(root, name) { return Array.prototype.find.call(root.querySelectorAll('slot'), function (s) { return (s.getAttribute('name') || '') === name; }) || null; }
  function assigned(slot, flatten) {
    var root = slot.getRootNode(), name = slot.getAttribute('name') || '';
    if (!root.host) return [];
    var nodes = slotIn(root, name) === slot ? Array.prototype.filter.call(root.host.childNodes, function (n) { return slotName(n) === name; }) : [];
    if (!flatten) return nodes;
    if (!nodes.length) nodes = Array.from(slot.childNodes).filter(function (n) { return n.nodeType === 1 || n.nodeType === 3; });
    return nodes.flatMap(function (n) { return n.localName === 'slot' && n.getRootNode().host ? assigned(n, true) : [n]; });
  }
  method(P('Slot'), 'assignedNodes', function (o) { return assigned(this, !!(o && o.flatten)); });
  method(P('Slot'), 'assignedElements', function (o) { return assigned(this, !!(o && o.flatten)).filter(function (n) { return n.nodeType === 1; }); });
  property(P('Slot'), 'name', function () { return this.getAttribute('name') || ''; }, function (v) { this.setAttribute('name', v); });
  // Compare the slots of every touched tree with what they last reported.
  var reported = new WeakMap();
  Object.defineProperty(w, '__slotChange', { configurable: true, value: function (nodes) {
    var roots = new Set(), changed = [];
    nodes.forEach(function (node) { var root = node.localName === 'slot' ? node.getRootNode() : node; if (root.host) roots.add(root); });
    roots.forEach(function (root) {
      Array.prototype.forEach.call(root.querySelectorAll('slot'), function (slot) {
        var now = assigned(slot, false), old = reported.get(slot) || [];
        reported.set(slot, now);
        if (now.length !== old.length || now.some(function (n, i) { return n !== old[i]; })) changed.push(slot);
      });
    });
    changed.forEach(function (slot) { slot.dispatchEvent(new Event('slotchange', { bubbles: true })); });
  } });
  property(w.Element.prototype, 'assignedSlot', function () {
    var root = this.parentNode && this.parentNode.shadowRoot; return root && root.mode === 'open' ? slotIn(root, slotName(this)) : null;
  });

  property(w.HTMLElement.prototype, 'contentEditable', function () { var v = this.getAttribute('contenteditable'); return v === null ? 'inherit' : v === '' ? 'true' : v.toLowerCase(); }, function (v) { if (String(v) === 'inherit') this.removeAttribute('contenteditable'); else this.setAttribute('contenteditable', v); });
  property(w.HTMLElement.prototype, 'isContentEditable', function () { for (var n = this; n && n.nodeType === 1; n = n.parentElement) { var v = n.getAttribute('contenteditable'); if (v !== null) return v.toLowerCase() !== 'false'; } return false; });
})(globalThis);
