"""Audit the configured anyOS bundle and MCP descriptor inventory offline."""
import argparse
import json
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parents[2]


def builtins():
    """Parse the same fixed read-only adapter metadata as svc and ai."""
    table = ROOT / 'libs/libconf_schema/src/bundles.tsv'
    vocabulary = (ROOT / 'libs/libanyui/src/accessibility.rs').read_text(encoding='utf-8')
    vocabulary = vocabulary.split('fn kind_name(', 1)[1].split('\n}', 1)[0]
    allowed = set(re.findall(r'ControlKind::\w+ => "([^"]+)"', vocabulary))
    allowed -= {'TextField', 'Password', 'Terminal', 'AutoCompleteTextField'}
    catalog = {}
    for row in table.read_text(encoding='utf-8').splitlines():
        cargo, identity, path, key, roles, description = row.split('\t')
        selectors = roles.split(',')
        if not (cargo == 'screenshot' and roles == '-'):
            if set(selectors) - allowed or len(set(selectors)) != len(selectors):
                raise ValueError(f'{cargo}: unsupported or duplicate semantic roles: {roles}')
        prefix = cargo.replace('-', '').replace('_', '')
        if (cargo in catalog or not key.startswith(prefix + '_')
                or not re.fullmatch('[a-z0-9]{1,48}(_[a-z0-9]+)+', key)
                or not description):
            raise ValueError(f'Invalid bundled MCP view: {row}')
        catalog[cargo] = (identity, path, key)
    return catalog


def inventory(build):
    adapters = builtins()
    ids, bundles, names, tools = set(), set(), set(), set()
    rows = (build / 'mcp-bundles.tsv').read_text(encoding='utf-8').splitlines()
    if not rows:
        raise ValueError('Empty bundle inventory')
    for row in rows:
        name, source, bundle = row.split('\t')
        folder = ROOT / source
        info = (folder / 'Info.conf').read_text(encoding='utf-8')
        app_id = next((s[3:].strip() for s in info.splitlines() if s.startswith('id=')), '')
        if not app_id or app_id in ids or bundle in bundles or name in names:
            raise ValueError(f'Invalid or duplicate app identity: {row}')
        ids.add(app_id)
        bundles.add(bundle)
        names.add(name)
        manifest = folder / 'mcp.json'
        entry = dict(name=name, app_id=app_id, source=source, bundle=bundle, tools=[])
        if name in adapters:
            expected_id, expected_path, key = adapters[name]
            if (expected_id, expected_path) != (app_id, bundle) or key in tools or manifest.is_file():
                raise ValueError(f'Stale or duplicate built-in MCP view: {name}')
            tools.add(key)
            entry.update(daemon='ai mcp --bundle', tools=[key])
        elif manifest.is_file():
            spec = json.loads(manifest.read_text(encoding='utf-8'))
            daemon = spec['daemon']
            if not re.fullmatch('[a-z0-9]{1,48}', daemon) or not daemon.endswith('mcpd'):
                raise ValueError(f'{name}: invalid daemon')
            entry['daemon'] = daemon
            for tool in spec['tools']:
                key = tool['name']
                if key in tools or not re.fullmatch('[a-z0-9]{1,48}(_[a-z0-9]+)+', key):
                    raise ValueError(f'{name}: duplicate or invalid tool {key}')
                if len(key.split('_', 1)[1]) > 48 or not tool['description'].strip() or tool['inputSchema']['type'] != 'object':
                    raise ValueError(f'{name}: invalid descriptor {key}')
                tools.add(key)
                entry['tools'].append(key)
            if not entry['tools']:
                raise ValueError(f'{name}: empty descriptor')
        yield entry


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('build', type=Path, help='CMake build directory')
    parser.add_argument('--json', action='store_true')
    parser.add_argument('--require-all', action='store_true', help='fail on bundles without a descriptor')
    args = parser.parse_args()
    apps = list(inventory(args.build))
    missing = [app['name'] for app in apps if not app['tools']]
    if args.json:
        print(json.dumps(apps, indent=2))
    else:
        print(f'{len(apps)} bundles, {len(apps) - len(missing)} with descriptors')
        print('Missing descriptors:', ', '.join(missing) or 'none')
    return int(args.require_all and bool(missing))


if __name__ == '__main__':
    raise SystemExit(main())
