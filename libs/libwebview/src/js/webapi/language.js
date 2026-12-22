(function (w) {
  'use strict';
  function define(target, name, value) { Object.defineProperty(target, name, { value: value, writable: true, enumerable: false, configurable: true }); }
  define(Promise, 'withResolvers', function withResolvers() { var out = {}; out.promise = new this(function (a, b) { out.resolve = a; out.reject = b; }); return out; });
  define(Promise, 'try', function (callback) { var args = Array.prototype.slice.call(arguments, 1); return new this(function (resolve) { resolve(callback.apply(undefined, args)); }); });
  define(Object, 'groupBy', function groupBy(items, callback) {
    var out = Object.create(null), i = 0;
    for (var item of items) { var key = callback(item, i++); key = typeof key === 'symbol' ? key : String(key); (out[key] || (out[key] = [])).push(item); }
    return out;
  });
  define(Map, 'groupBy', function groupBy(items, callback) {
    var out = new Map(), i = 0;
    for (var item of items) { var key = callback(item, i++), list = out.get(key); if (list) list.push(item); else out.set(key, [item]); }
    return out;
  });
  define(Array, 'fromAsync', async function fromAsync(items, map, self) {
    var out = [], i = 0;
    if (items[Symbol.asyncIterator] || items[Symbol.iterator]) { for await (var item of items) out.push(map ? await map.call(self, item, i++) : item); }
    else for (; i < items.length; i++) { var value = await items[i]; out.push(map ? await map.call(self, value, i) : value); }
    return out;
  });
  define(BigInt, 'asUintN', function asUintN(bits, value) { var m = 1n << BigInt(bits); return ((BigInt(value) % m) + m) % m; });
  define(BigInt, 'asIntN', function asIntN(bits, value) { if (!bits) return 0n; var m = 1n << BigInt(bits), v = ((BigInt(value) % m) + m) % m; return v >= m >> 1n ? v - m : v; });

  // Internationalisation without the full locale database: German and English
  // in detail, the rules of other languages where they are simple.
  function canonical(tag) {
    tag = String(tag); if (!/^[a-z]{2,8}(-[a-z0-9]{1,8})*$/i.test(tag)) throw new RangeError('Incorrect locale information provided');
    var extension = false;
    return tag.split('-').map(function (part, i) {
      if (i === 0) return part.toLowerCase(); if (part.length === 1) extension = true; if (extension) return part.toLowerCase();
      return part.length === 4 && /^[a-z]/i.test(part) ? part[0].toUpperCase() + part.slice(1).toLowerCase() : part.length === 2 ? part.toUpperCase() : part.toLowerCase();
    }).join('-');
  }
  function list(locales) { if (locales === undefined) return []; if (typeof locales === 'string' || locales instanceof Locale) return [canonical(locales)]; return Array.from(new Set(Array.from(locales, canonical))); }
  function pick(locales) { return list(locales)[0] || navigator.language || 'de-DE'; }
  function base(locale) { return locale.split('-')[0]; }
  function plural(lang, n, ordinal) {
    var i = Math.floor(Math.abs(n)), whole = n === i || -n === i, t = i % 10, h = i % 100;
    if (ordinal) {
      if (lang === 'en') return t === 1 && h !== 11 ? 'one' : t === 2 && h !== 12 ? 'two' : t === 3 && h !== 13 ? 'few' : 'other';
      if (lang === 'fr') return n === 1 ? 'one' : 'other';
      return 'other';
    }
    if (/^(ja|zh|ko|vi|th|id|ms)$/.test(lang)) return 'other';
    if (/^(fr|pt)$/.test(lang)) return i < 2 ? 'one' : 'other';
    if (/^(ru|uk|be)$/.test(lang)) return !whole ? 'other' : t === 1 && h !== 11 ? 'one' : t >= 2 && t <= 4 && (h < 12 || h > 14) ? 'few' : 'many';
    if (lang === 'pl') return !whole ? 'other' : n === 1 ? 'one' : t >= 2 && t <= 4 && (h < 12 || h > 14) ? 'few' : 'many';
    if (/^(cs|sk)$/.test(lang)) return !whole ? 'many' : n === 1 ? 'one' : i >= 2 && i <= 4 ? 'few' : 'other';
    if (lang === 'ar') return n === 0 ? 'zero' : n === 1 ? 'one' : n === 2 ? 'two' : h >= 3 && h <= 10 ? 'few' : h >= 11 ? 'many' : 'other';
    return n === 1 ? 'one' : 'other';
  }
  function base_class(name, defaults) {
    var Class = ({ [name]: class {
      constructor(locales, options) {
        define(this, '_locale', pick(locales)); var chosen = {}; options = options || {};
        for (var key in defaults) chosen[key] = options[key] !== undefined ? options[key] : defaults[key];
        define(this, '_o', chosen);
      }
      resolvedOptions() { var out = { locale: this._locale }; for (var k in this._o) if (this._o[k] !== undefined) out[k] = this._o[k]; return out; }
      static supportedLocalesOf(locales) { return list(locales); }
    } })[name];
    Object.defineProperty(Class.prototype, Symbol.toStringTag, { value: 'Intl.' + name, configurable: true });
    define(Intl, name, Class); return Class;
  }
  function method(Class, name, fn) { define(Class.prototype, name, fn); }

  var Collator = base_class('Collator', { usage: 'sort', sensitivity: 'variant', ignorePunctuation: false, collation: 'default', numeric: false, caseFirst: 'false' });
  Object.defineProperty(Collator.prototype, 'compare', { get: function () {
    var o = this._o, fn = function (a, b) {
      a = String(a); b = String(b);
      if (o.ignorePunctuation) { a = a.replace(/[\s\p{P}]/gu, ''); b = b.replace(/[\s\p{P}]/gu, ''); }
      return a.localeCompare(b, undefined, o);
    };
    define(this, 'compare', fn); return fn;
  }, configurable: true });
  // Unlike the later formatters, Collator is also callable without new.
  var callable = function Collator(locales, options) { return new Class(locales, options); }, Class = Collator;
  callable.prototype = Class.prototype; callable.supportedLocalesOf = Class.supportedLocalesOf;
  define(Class.prototype, 'constructor', callable); define(Intl, 'Collator', callable);

  var PluralRules = base_class('PluralRules', { type: 'cardinal', minimumIntegerDigits: 1, minimumFractionDigits: 0, maximumFractionDigits: 3 });
  method(PluralRules, 'select', function (n) { return plural(base(this._locale), +n, this._o.type === 'ordinal'); });
  method(PluralRules, 'selectRange', function (a, b) { return this.select(b); });

  var ListFormat = base_class('ListFormat', { type: 'conjunction', style: 'long' });
  method(ListFormat, 'formatToParts', function (values) {
    var items = Array.from(values), lang = base(this._locale), or = this._o.type === 'disjunction', unit = this._o.type === 'unit', out = [];
    var word = unit ? ', ' : { de: [' und ', ' oder '], en: [' and ', ' or '], fr: [' et ', ' ou '], es: [' y ', ' o '], it: [' e ', ' o '], nl: [' en ', ' of '], pt: [' e ', ' ou '] }[lang] || [', ', ', '];
    if (!unit) word = word[or ? 1 : 0];
    items.forEach(function (item, i) {
      if (i) out.push({ type: 'literal', value: i < items.length - 1 ? ', ' : (lang === 'en' && items.length > 2 && !unit ? ',' : '') + word });
      out.push({ type: 'element', value: item });
    });
    return out;
  });
  method(ListFormat, 'format', function (values) { return this.formatToParts(values).map(function (p) { return p.value; }).join(''); });

  var UNITS = {
    de: { second: ['Sekunde', 'Sekunden'], minute: ['Minute', 'Minuten'], hour: ['Stunde', 'Stunden'], day: ['Tag', 'Tagen'], week: ['Woche', 'Wochen'], month: ['Monat', 'Monaten'], quarter: ['Quartal', 'Quartalen'], year: ['Jahr', 'Jahren'] },
    en: { second: ['second', 'seconds'], minute: ['minute', 'minutes'], hour: ['hour', 'hours'], day: ['day', 'days'], week: ['week', 'weeks'], month: ['month', 'months'], quarter: ['quarter', 'quarters'], year: ['year', 'years'] }
  };
  var NEAR = {
    de: { day: { '-2': 'vorgestern', '-1': 'gestern', 0: 'heute', 1: 'morgen', 2: 'übermorgen' }, week: { '-1': 'letzte Woche', 0: 'diese Woche', 1: 'nächste Woche' }, month: { '-1': 'letzten Monat', 0: 'diesen Monat', 1: 'nächsten Monat' }, quarter: { '-1': 'letztes Quartal', 0: 'dieses Quartal', 1: 'nächstes Quartal' }, year: { '-1': 'letztes Jahr', 0: 'dieses Jahr', 1: 'nächstes Jahr' }, hour: { 0: 'in dieser Stunde' }, minute: { 0: 'in dieser Minute' }, second: { 0: 'jetzt' } },
    en: { day: { '-1': 'yesterday', 0: 'today', 1: 'tomorrow' }, week: { '-1': 'last week', 0: 'this week', 1: 'next week' }, month: { '-1': 'last month', 0: 'this month', 1: 'next month' }, quarter: { '-1': 'last quarter', 0: 'this quarter', 1: 'next quarter' }, year: { '-1': 'last year', 0: 'this year', 1: 'next year' }, hour: { 0: 'this hour' }, minute: { 0: 'this minute' }, second: { 0: 'now' } }
  };
  var RelativeTimeFormat = base_class('RelativeTimeFormat', { style: 'long', numeric: 'always', numberingSystem: 'latn' });
  method(RelativeTimeFormat, 'format', function (value, unit) {
    value = +value; if (!isFinite(value)) throw new RangeError('Invalid time value');
    unit = String(unit).replace(/s$/, ''); var lang = UNITS[base(this._locale)] ? base(this._locale) : 'en', names = UNITS[lang][unit];
    if (!names) throw new RangeError("Invalid unit argument for format() '" + unit + "'");
    if (this._o.numeric === 'auto' && NEAR[lang][unit][value]) return NEAR[lang][unit][value];
    var past = value < 0 || Object.is(value, -0), n = Math.abs(value), text = n.toLocaleString(this._locale) + ' ' + names[n === 1 ? 0 : 1];
    return lang === 'de' ? (past ? 'vor ' : 'in ') + text : past ? text + ' ago' : 'in ' + text;
  });
  method(RelativeTimeFormat, 'formatToParts', function (value, unit) { return [{ type: 'literal', value: this.format(value, unit) }]; });

  var NAMES = {
    region: { de: { DE: 'Deutschland', AT: 'Österreich', CH: 'Schweiz', FR: 'Frankreich', IT: 'Italien', ES: 'Spanien', GB: 'Vereinigtes Königreich', US: 'Vereinigte Staaten', NL: 'Niederlande', BE: 'Belgien', PL: 'Polen', DK: 'Dänemark', SE: 'Schweden', NO: 'Norwegen', FI: 'Finnland', PT: 'Portugal', CZ: 'Tschechien', JP: 'Japan', CN: 'China', TR: 'Türkei', RU: 'Russland', UA: 'Ukraine', LU: 'Luxemburg' },
      en: { DE: 'Germany', AT: 'Austria', CH: 'Switzerland', FR: 'France', IT: 'Italy', ES: 'Spain', GB: 'United Kingdom', US: 'United States', NL: 'Netherlands', BE: 'Belgium', PL: 'Poland', DK: 'Denmark', SE: 'Sweden', NO: 'Norway', FI: 'Finland', PT: 'Portugal', CZ: 'Czechia', JP: 'Japan', CN: 'China', TR: 'Türkiye', RU: 'Russia', UA: 'Ukraine', LU: 'Luxembourg' } },
    language: { de: { de: 'Deutsch', en: 'Englisch', fr: 'Französisch', it: 'Italienisch', es: 'Spanisch', nl: 'Niederländisch', pl: 'Polnisch', pt: 'Portugiesisch', ru: 'Russisch', tr: 'Türkisch', ja: 'Japanisch', zh: 'Chinesisch', ar: 'Arabisch' },
      en: { de: 'German', en: 'English', fr: 'French', it: 'Italian', es: 'Spanish', nl: 'Dutch', pl: 'Polish', pt: 'Portuguese', ru: 'Russian', tr: 'Turkish', ja: 'Japanese', zh: 'Chinese', ar: 'Arabic' } },
    currency: { de: { EUR: 'Euro', USD: 'US-Dollar', GBP: 'Britisches Pfund', CHF: 'Schweizer Franken' }, en: { EUR: 'Euro', USD: 'US Dollar', GBP: 'British Pound', CHF: 'Swiss Franc' } }
  };
  var DisplayNames = base_class('DisplayNames', { type: undefined, style: 'long', fallback: 'code' });
  method(DisplayNames, 'of', function (code) {
    var table = NAMES[this._o.type] || {}, names = table[base(this._locale)] || table.en || {};
    return names[code] || (this._o.fallback === 'none' ? undefined : String(code));
  });

  class Locale {
    constructor(tag, options) {
      tag = canonical(tag); var parts = tag.split('-u-')[0].split('-'); options = options || {};
      this.language = options.language || parts[0];
      this.script = options.script || parts.find(function (p) { return p.length === 4; });
      this.region = options.region || parts.slice(1).find(function (p) { return /^([A-Z]{2}|\d{3})$/.test(p); });
      this.baseName = [this.language, this.script, this.region].filter(Boolean).join('-');
      define(this, '_tag', this.baseName + (tag.indexOf('-u-') > 0 ? tag.slice(tag.indexOf('-u-')) : ''));
      this.calendar = options.calendar; this.numberingSystem = options.numberingSystem; this.hourCycle = options.hourCycle;
    }
    maximize() { return this; } minimize() { return new Locale(this.language); }
    toString() { return this._tag; }
    get textInfo() { return { direction: /^(ar|he|fa|ur)$/.test(this.language) ? 'rtl' : 'ltr' }; }
    getTextInfo() { return this.textInfo; }
  }
  define(Intl, 'Locale', Locale);

  var Segmenter = base_class('Segmenter', { granularity: 'grapheme' });
  method(Segmenter, 'segment', function (input) {
    input = String(input); var kind = this._o.granularity, out = [], at = 0, parts;
    if (kind === 'word') parts = input.match(/[\p{L}\p{N}\p{M}_]+(?:['’.][\p{L}\p{N}\p{M}_]+)*|\s+|[^]/gu);
    else if (kind === 'sentence') parts = input.match(/[^.!?]+[.!?]*\s*|[.!?]+\s*/g);
    else parts = input.match(/\r\n|\p{RI}\p{RI}|[^](?:[\p{M}\u200d\ufe0f]|[\u{1f3fb}-\u{1f3ff}]|(?<=\u200d)[^])*/gu);
    (parts || []).forEach(function (part) {
      var entry = { segment: part, index: at, input: input }; if (kind === 'word') entry.isWordLike = /[\p{L}\p{N}]/u.test(part);
      out.push(entry); at += part.length;
    });
    out.containing = function (index) { index = index || 0; return out.find(function (e) { return index >= e.index && index < e.index + e.segment.length; }); };
    return out;
  });
  define(Intl, 'getCanonicalLocales', list);
  define(Intl, 'supportedValuesOf', function supportedValuesOf(key) {
    var values = { calendar: ['gregory'], collation: ['default'], currency: Object.keys(NAMES.currency.en).sort(), numberingSystem: ['latn'], timeZone: ['Europe/Berlin', 'UTC'], unit: ['day', 'hour', 'minute', 'month', 'second', 'week', 'year'] }[key];
    if (!values) throw new RangeError('Invalid key : ' + key); return values;
  });
})(window);
