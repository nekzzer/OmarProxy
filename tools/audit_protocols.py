#!/usr/bin/env python3
"""Generate a protocol audit, NOT an operational translator.
Compares named packet schemas including recursively referenced shared types.
"""
import hashlib
import json
import pathlib
import urllib.request

BASE = 'https://raw.githubusercontent.com/PrismarineJS/minecraft-data/master/data/'
VERSIONS = ['1.21.11', '1.21.4', '1.16.5', '26.3']

def fetch(path):
    return json.load(urllib.request.urlopen(BASE + path))

def signature(schema, types):
    seen = {}
    def visit(value):
        if isinstance(value, str) and value in types and value not in seen:
            seen[value] = types[value]
            visit(types[value])
        elif isinstance(value, list):
            for entry in value:
                visit(entry)
        elif isinstance(value, dict):
            for entry in value.values():
                visit(entry)
    visit(schema)
    return hashlib.sha256(json.dumps([schema, seen], sort_keys=True).encode()).hexdigest()

def packets(protocol, state, direction):
    local = protocol.get(state, {}).get(direction, {}).get('types', {})
    types = dict(protocol.get('types', {}), **local)
    packet = local.get('packet')
    if not packet:
        return {}
    mappings = packet[1][0]['type'][1]['mappings']
    return {name: {'id': key, 'schema_hash': signature(types.get('packet_' + name), types)}
            for key, name in mappings.items()}

def main():
    paths = fetch('dataPaths.json')['pc']
    source = fetch(paths['1.21.11']['protocol'] + '/protocol.json')
    report = {'source': '1.21.11', 'warning': 'Matching schemas do not imply matching registry IDs or semantics.', 'targets': {}}
    for version in VERSIONS[1:]:
        if version not in paths:
            report['targets'][version] = {'status': 'schema unavailable; do not guess protocol number'}
            continue
        target = fetch(paths[version]['protocol'] + '/protocol.json')
        result = {'version': fetch(paths[version]['version'] + '/version.json'), 'states': {}}
        for state in ['login', 'configuration', 'play']:
            for direction in ['toClient', 'toServer']:
                a, b = packets(source, state, direction), packets(target, state, direction)
                result['states'][state + '/' + direction] = {
                    name: {'source_id': value['id'], 'target_id': b.get(name, {}).get('id'),
                           'schema_equal': value['schema_hash'] == b.get(name, {}).get('schema_hash')}
                    for name, value in a.items()}
        report['targets'][version] = result
    out = pathlib.Path(__file__).resolve().parents[1] / 'assets/protocol-audit.json'
    out.write_text(json.dumps(report, indent=2) + '\n')
    print(out)

if __name__ == '__main__':
    main()
