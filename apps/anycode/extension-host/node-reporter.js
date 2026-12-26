'use strict';
// Node.js gives the results of its tests to this reporter, and it writes them
// into a file for anyOS Studio. The output of the tests stays as it is.
const fs = require('node:fs');
const { fileURLToPath } = require('node:url');

/** What went wrong, and the first place of it in a file. */
function about(error) {
  const cause = error?.cause ?? error;
  const inner = error?.failureType === 'subtestsFailed';
  const text = typeof cause === 'object' && cause ? cause.message ?? String(cause) : String(cause);
  const place = /(?:\(|at )(?:async )?(file:\/\/\S+|\/[^\n()]+):(\d+):\d+\)?$/m.exec(typeof cause?.stack === 'string' ? cause.stack : '');
  if (!place) return { text, inner };
  return { text, inner, file: place[1].startsWith('file:') ? fileURLToPath(place[1]) : place[1], line: Number(place[2]) };
}

/** How often each line ran. Node.js also counts those without code. */
function covered({ files }) {
  return files.map(({ path, lines }) => {
    const texts = fs.existsSync(path) ? fs.readFileSync(path, 'utf8').split(/\r?\n/) : [];
    let comment = false;
    const empty = texts.map((text) => {
      let rest = text.trim();
      if (comment) {
        const end = rest.indexOf('*/');
        if (end < 0) return true;
        comment = false;
        rest = rest.slice(end + 2).trim();
      }
      while (rest.startsWith('/*')) {
        const end = rest.indexOf('*/', 2);
        if (end < 0) return (comment = true);
        rest = rest.slice(end + 2).trim();
      }
      return !rest || rest.startsWith('//') || rest.startsWith('#!');
    });
    return { path, lines: lines.filter(({ line }) => empty[line - 1] === false).map(({ line, count }) => [line, count]) };
  });
}

const write = (one) => fs.appendFileSync(process.env.ANYCODE_TESTS, `${JSON.stringify(one)}\n`);

module.exports = async function* report(source) {
  for await (const { type, data } of source) {
    const kind = type.slice(5);
    if (kind === 'coverage') write({ kind, files: covered(data.summary) });
    if (!['start', 'pass', 'fail'].includes(kind)) continue;
    const { name, nesting, details, line, skip, todo } = data;
    const skipped = skip === undefined || skip === false ? (todo === undefined || todo === false ? undefined : 'todo') : String(skip);
    write({ kind, name, nesting, line, millis: details?.duration_ms, skipped, error: kind === 'fail' ? about(details?.error) : undefined });
  }
};
