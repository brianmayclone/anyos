'use strict';

/// The name of a C# function as it was written. The compiler gives Main, local,
/// asynchronous and nameless functions other names, with < and >.
function written(name) {
  let text = name.replace(/\(.*\)$/, '');
  if (!/[.+]<|^</.test(text)) return name;
  text = text
    // An asynchronous function or iterator is a class with this one function.
    .replace(/[.+]<(.+)>d(__\d+)?(`\d+)?\.MoveNext$/, '.$1')
    // The class around functions that use variables from outside.
    .replace(/[.+]<>c(__DisplayClass\d+_\d+)?(?=[.+])/g, '');
  const local = /g__(\w+)\|\d+_\d+/.exec(text);
  if (local) return text.replace(/([.+]|^)<.*$/, `$1${local[1]}`);
  const nameless = /<b__/.test(text) || />b__\w+/.test(text);
  text = text.replace(/>b__\w+$/, '').replace(/[<>$]/g, '');
  return nameless ? `${text} (lambda)` : text;
}

module.exports = { written };
