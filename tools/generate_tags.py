#!/usr/bin/env python3
"""Build Update Tags (configuration 0x0d), using vanilla 1.21.11 data.
Static numeric IDs come from minecraft-data; dynamic IDs match our registry blob.
"""
import io
import json
import tarfile
import urllib.request
from generate_registries import ROOT, URL, vi, string

DATA = 'https://raw.githubusercontent.com/PrismarineJS/minecraft-data/master/data/pc/1.21.11/'
ARCHIVE = 'https://codeload.github.com/misode/mcmeta/tar.gz/refs/tags/1.21.11-data'

def build():
    login = json.load(urllib.request.urlopen(URL))
    ids = {name: {e['key']: i for i, e in enumerate(r['entries'])}
           for name, r in login['dimensionCodec'].items()}
    for registry, filename in [('block','blocks'), ('item','items'), ('entity_type','entities')]:
        entries = json.load(urllib.request.urlopen(DATA + filename + '.json'))
        ids['minecraft:' + registry] = {'minecraft:' + e['name']: e['id'] for e in entries}
    ids['minecraft:fluid'] = {'minecraft:' + name: i for i, name in enumerate(['empty','flowing_water','water','flowing_lava','lava'])}
    raw = urllib.request.urlopen(ARCHIVE).read()
    tags = {}
    with tarfile.open(fileobj=io.BytesIO(raw)) as archive:
        for member in archive:
            if '/tags/' not in member.name or not member.name.endswith('.json'):
                continue
            path = member.name.split('/tags/', 1)[1][:-5]
            for registry in ids:
                prefix = registry.removeprefix('minecraft:') + '/'
                if path.startswith(prefix):
                    tags.setdefault(registry, {})['minecraft:' + path[len(prefix):]] = json.load(archive.extractfile(member))['values']
                    break
    cache = {}
    def resolve(registry, name, stack=()):
        key = (registry, name)
        if key in cache:
            return cache[key]
        if key in stack:
            raise ValueError(f'Cyclic tag {key}')
        result = set()
        for entry in tags[registry][name]:
            required = True
            if isinstance(entry, dict):
                required = entry.get('required', True)
                entry = entry['id']
            try:
                if entry.startswith('#'):
                    result.update(resolve(registry, entry[1:], stack + (key,)))
                else:
                    result.add(ids[registry][entry])
            except KeyError:
                if required:
                    raise
        cache[key] = sorted(result)
        return cache[key]
    packet = vi(0x0d) + vi(len(tags))
    for registry, values in tags.items():
        packet += string(registry) + vi(len(values))
        for name in sorted(values):
            entries = resolve(registry, name)
            packet += string(name) + vi(len(entries)) + b''.join(vi(n) for n in entries)
    (ROOT / 'assets/tags-1.21.11.bin').write_bytes(packet)
    print(f'{len(tags)} registries, {sum(map(len,tags.values()))} tags, {len(packet)} bytes')
    assert resolve('minecraft:item', 'minecraft:enchantable/head_armor')
    assert resolve('minecraft:enchantment', 'minecraft:exclusive_set/damage')

if __name__ == '__main__':
    build()
