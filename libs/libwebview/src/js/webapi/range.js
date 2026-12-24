// The parts of Range that walk or change the tree (DOM Standard, 5.5).
(function (w) {
  'use strict';
  var proto = Range.prototype;
  function method(name, value) { Object.defineProperty(proto, name, { value: value, writable: true, enumerable: true, configurable: true }); }
  function fail(name, message) { throw new DOMException(message, name); }
  function size(node) { var t = node.nodeType; return t === 10 ? 0 : t === 3 || t === 4 || t === 7 || t === 8 ? node.data.length : node.childNodes.length; }
  function text(node) { var t = node.nodeType; return t === 3 || t === 4 || t === 7 || t === 8; }
  function index(node) { return Array.prototype.indexOf.call(node.parentNode.childNodes, node); }
  function parent(node) { return node.parentNode || fail('InvalidNodeTypeError', 'The node has no parent'); }
  function inside(node, ancestor) { for (; node; node = node.parentNode) if (node === ancestor) return true; return false; }
  function path(node) { var out = []; for (; node.parentNode; node = node.parentNode) out.unshift(index(node)); return out; }
  // -1, 0 or 1 for the first boundary point against the second.
  function order(a, x, b, y) {
    if (a === b) return x < y ? -1 : x > y ? 1 : 0;
    var p = path(a), q = path(b), i = 0;
    while (i < p.length && i < q.length && p[i] === q[i]) i++;
    if (i === p.length) return x <= q[i] ? -1 : 1;
    if (i === q.length) return p[i] < y ? -1 : 1;
    return p[i] < q[i] ? -1 : 1;
  }
  function common(range) { var node = range.startContainer; while (!inside(range.endContainer, node)) node = node.parentNode; return node; }
  function piece(node, from, to) { var copy = node.cloneNode(false); copy.data = node.data.slice(from, to); return copy; }
  function cut(node, from, to) { node.data = node.data.slice(0, from) + node.data.slice(to); }

  Object.defineProperty(proto, 'commonAncestorContainer', { get: function () { return common(this); }, enumerable: true, configurable: true });
  method('setStartBefore', function setStartBefore(node) { this.setStart(parent(node), index(node)); });
  method('setStartAfter', function setStartAfter(node) { this.setStart(parent(node), index(node) + 1); });
  method('setEndBefore', function setEndBefore(node) { this.setEnd(parent(node), index(node)); });
  method('setEndAfter', function setEndAfter(node) { this.setEnd(parent(node), index(node) + 1); });
  method('detach', function detach() {});
  method('compareBoundaryPoints', function compareBoundaryPoints(how, source) {
    if (how !== 0 && how !== 1 && how !== 2 && how !== 3) fail('NotSupportedError', 'Unknown comparison');
    var mine = how === 0 || how === 3 ? 'start' : 'end', other = how === 0 || how === 1 ? 'start' : 'end';
    return order(this[mine + 'Container'], this[mine + 'Offset'], source[other + 'Container'], source[other + 'Offset']);
  });
  method('comparePoint', function comparePoint(node, offset) {
    if (offset > size(node)) fail('IndexSizeError', 'The offset is larger than the node');
    if (order(node, offset, this.startContainer, this.startOffset) < 0) return -1;
    return order(node, offset, this.endContainer, this.endOffset) > 0 ? 1 : 0;
  });
  method('isPointInRange', function isPointInRange(node, offset) {
    return node.getRootNode() === this.startContainer.getRootNode() && this.comparePoint(node, offset) === 0;
  });
  method('intersectsNode', function intersectsNode(node) {
    if (node.getRootNode() !== this.startContainer.getRootNode()) return false;
    if (!node.parentNode) return true; var at = index(node);
    return order(node.parentNode, at, this.endContainer, this.endOffset) < 0 && order(node.parentNode, at + 1, this.startContainer, this.startOffset) > 0;
  });

  // Clone, extract and delete share one walk over the affected children.
  function process(range, keep, remove) {
    var out = keep ? document.createDocumentFragment() : null, a = range.startContainer, x = range.startOffset, b = range.endContainer, y = range.endOffset;
    if (a === b && x === y) return out;
    if (a === b && text(a)) { if (keep) out.appendChild(piece(a, x, y)); if (remove) { cut(a, x, y); range.setStart(a, x); range.collapse(true); } return out; }
    var top = common(range), first = null, last = null, node, home = a, at = x;
    if (top !== a) { for (first = a; first.parentNode !== top;) first = first.parentNode; }
    if (top !== b) { for (last = b; last.parentNode !== top;) last = last.parentNode; }
    if (remove && !inside(b, a)) { for (node = a; !inside(b, node.parentNode);) node = node.parentNode; home = node.parentNode; at = index(node) + 1; }
    var list = Array.from(top.childNodes), from = first ? index(first) + 1 : x, to = last ? index(last) : y, whole = list.slice(from, to);
    function part(edge, startSide) {
      if (!edge) return;
      if (text(edge)) {
        var lo = startSide ? x : 0, hi = startSide ? size(edge) : y;
        if (keep) out.appendChild(piece(edge, lo, hi)); if (remove) cut(edge, lo, hi); return;
      }
      var sub = document.createRange();
      if (startSide) { sub.setStart(a, x); sub.setEnd(edge, size(edge)); } else { sub.setStart(edge, 0); sub.setEnd(b, y); }
      var inner = process(sub, keep, remove);
      if (keep) { var copy = edge.cloneNode(false); copy.appendChild(inner); out.appendChild(copy); }
    }
    part(first, true);
    whole.forEach(function (child) { if (keep) out.appendChild(remove ? child : child.cloneNode(true)); else top.removeChild(child); });
    part(last, false);
    if (remove) { range.setStart(home, at); range.collapse(true); }
    return out;
  }
  method('cloneContents', function cloneContents() { return process(this, true, false); });
  method('extractContents', function extractContents() { return process(this, true, true); });
  method('deleteContents', function deleteContents() { process(this, false, true); });
  method('insertNode', function insertNode(node) {
    var at = this.startContainer, offset = this.startOffset, empty = this.collapsed, before;
    if (at.nodeType === 8 || at.nodeType === 7 || at === node) fail('HierarchyRequestError', 'The node cannot be inserted here');
    if (text(at)) { before = offset === 0 ? at : offset === at.data.length ? at.nextSibling : at.splitText(offset); at = parent(at); }
    else before = at.childNodes[offset] || null;
    if (before === node) before = node.nextSibling;
    if (node.parentNode) node.parentNode.removeChild(node);
    var count = node.nodeType === 11 ? node.childNodes.length : 1, end = (before ? index(before) : at.childNodes.length) + count;
    at.insertBefore(node, before); if (empty) this.setEnd(at, end);
  });
  method('surroundContents', function surroundContents(wrapper) {
    var a = this.startContainer, b = this.endContainer;
    if (a !== b && (text(a) ? a.parentNode : a) !== (text(b) ? b.parentNode : b)) fail('InvalidStateError', 'The range selects a part of an element');
    var content = this.extractContents(); while (wrapper.firstChild) wrapper.removeChild(wrapper.firstChild);
    this.insertNode(wrapper); wrapper.appendChild(content); this.selectNode(wrapper);
  });
})(globalThis);
