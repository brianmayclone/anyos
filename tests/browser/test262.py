#!/usr/bin/env python3
"""Run a test262 checkout against libjs via surf-host's js-run binary.

test262.py CHECKOUT [--filter TEXT] [--jobs N] [--out FILE] [--sample N]
Each non-strict script test runs in its own process with a time limit.
"""
import argparse, collections, concurrent.futures as cf, os, pathlib, re, subprocess, tempfile

ROOT = pathlib.Path(__file__).resolve().parents[2]
RUN = ROOT / 'tools/surf-host/target/x86_64-unknown-linux-gnu/release/js-run'
SKIP_FEATURES = {'Temporal', 'ShadowRealm', 'decorators', 'import-defer', 'source-phase-imports',
    'Atomics.pause', 'explicit-resource-management', 'tail-call-optimization', 'IsHTMLDDA',
    'cross-realm', 'host-gc-required', 'immutable-arraybuffer', 'joint-iteration', 'await-dictionary'}

def meta(text):
    m = re.search(r'/\*---(.*?)---\*/', text, re.S)
    block = m.group(1) if m else ''
    def items(key):
        m = re.search(key + r':\s*\[(.*?)\]', block, re.S)
        if m: return [x.strip() for x in m.group(1).split(',') if x.strip()]
        m = re.search(key + r':\s*\n((?:\s+- .*\n)+)', block + '\n')
        return re.findall(r'- (\S+)', m.group(1)) if m else []
    neg = re.search(r'negative:\s*\n\s+phase:\s*(\w+)\s*\n\s+type:\s*(\w+)', block) or \
          re.search(r'negative:.*?type:\s*()(\w+)', block, re.S)
    return items('includes'), set(items('flags')), set(items('features')), neg and neg.groups()

def one(job):
    path, suite, tmp = job
    text = path.read_text(errors='replace')
    includes, flags, features, neg = meta(text)
    if features & SKIP_FEATURES or flags & {'module', 'CanBlockIsFalse', 'CanBlockIsTrue'}:
        return path, 'skip', ''
    harness = suite / 'harness'
    names = [] if 'raw' in flags else ['assert.js', 'sta.js'] + includes
    if 'async' in flags: names.append('doneprintHandle.js')
    if 'onlyStrict' in flags: text = '"use strict";\n' + text
    body = tmp / f'{os.getpid()}-{abs(hash(path))}.js'
    pre = '' if 'raw' in flags else 'var print = function(v) { console.log(String(v)); };\n'
    body.write_text(pre + '\n'.join((harness / n).read_text() for n in names) + '\n' + text)
    try:
        done = subprocess.run([RUN, '--steps', '60000000', body], capture_output=True, text=True,
                              errors='replace', timeout=20)
        out, code = done.stdout, done.returncode
    except subprocess.TimeoutExpired:
        out, code = 'timeout', 99
    finally:
        body.unlink(missing_ok=True)
    if neg:
        ok = code == 1 and f'uncaught {neg[1]}' in out
    elif 'async' in flags:
        ok = code == 0 and 'Test262:AsyncTestComplete' in out
    else:
        ok = code == 0
    if ok: return path, 'pass', ''
    if code not in (0, 1, 99): out = f'crash {code} ' + done.stderr[-200:]
    return path, 'fail', re.sub(r' \[/.*?\]', '', (out.strip().splitlines() or [''])[0])[:200]

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('checkout', type=pathlib.Path)
    ap.add_argument('--filter', action='append', default=[])
    ap.add_argument('--jobs', type=int, default=12)
    ap.add_argument('--out', type=pathlib.Path)
    ap.add_argument('--sample', type=int, default=1, help='run every Nth test')
    a = ap.parse_args()
    base = a.checkout / 'test'
    files = [p for d in ('language', 'built-ins', 'annexB') for p in sorted((base / d).rglob('*.js'))
             if '_FIXTURE' not in p.name and (not a.filter or any(f in str(p) for f in a.filter))][::a.sample]
    total, groups, fails = collections.Counter(), collections.defaultdict(collections.Counter), []
    with tempfile.TemporaryDirectory() as tmp, cf.ThreadPoolExecutor(a.jobs) as pool:
        for path, result, why in pool.map(one, ((p, a.checkout, pathlib.Path(tmp)) for p in files)):
            rel = path.relative_to(base)
            total[result] += 1
            groups['/'.join(rel.parts[:3 if rel.parts[0] == 'language' else 2])][result] += 1
            if result == 'fail': fails.append(f'{rel}\t{why}')
    for name, c in sorted(groups.items(), key=lambda g: -g[1]['fail'])[:45]:
        if c['fail']: print(f"{c['fail']:5} fail {c['pass']:5} pass  {name}")
    print(dict(total))
    if a.out: a.out.write_text('\n'.join(fails) + '\n')

if __name__ == '__main__':
    main()
