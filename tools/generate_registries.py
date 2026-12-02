#!/usr/bin/env python3
"""Regenerate embedded 1.21.11 registry packets from MIT-licensed minecraft-data."""
import json
import pathlib
import struct
import urllib.request

ROOT = pathlib.Path(__file__).resolve().parents[1]
URL = 'https://raw.githubusercontent.com/PrismarineJS/minecraft-data/master/data/pc/1.21.11/loginPacket.json'
TYPES = {'end': 0, 'byte': 1, 'short': 2, 'int': 3, 'long': 4, 'float': 5,
         'double': 6, 'byteArray': 7, 'string': 8, 'list': 9, 'compound': 10,
         'intArray': 11, 'longArray': 12}

def vi(n):
    out = bytearray()
    n &= 0xffffffff
    while n > 127:
        out.append((n & 127) | 128)
        n >>= 7
    out.append(n)
    return bytes(out)

def string(s):
    b = s.encode('utf-8')
    return vi(len(b)) + b

def nbtstr(s):
    b = s.encode('utf-8')
    return struct.pack('>H', len(b)) + b

def payload(t, v):
    if t in ('byte', 'short', 'int', 'float', 'double'):
        return struct.pack('>' + {'byte':'b','short':'h','int':'i','float':'f','double':'d'}[t], v)
    if t == 'long':
        if isinstance(v, list):
            return struct.pack('>II', v[0] & 0xffffffff, v[1] & 0xffffffff)
        return struct.pack('>q', v)
    if t == 'string':
        return nbtstr(v)
    if t == 'compound':
        return b''.join(bytes([TYPES[x['type']]]) + nbtstr(k) + payload(x['type'], x['value']) for k, x in v.items()) + b'\0'
    if t == 'list':
        return bytes([TYPES[v['type']]]) + struct.pack('>i', len(v['value'])) + b''.join(payload(v['type'], x) for x in v['value'])
    if t in ('byteArray','intArray','longArray'):
        return struct.pack('>i', len(v)) + b''.join(payload({'byteArray':'byte','intArray':'int','longArray':'long'}[t], x) for x in v)
    raise ValueError(t)

def main():
    data = json.load(urllib.request.urlopen(URL))
    out = bytearray()
    for name, registry in data['dimensionCodec'].items():
        p = vi(7) + string(name) + vi(len(registry['entries']))
        for e in registry['entries']:
            tag = e['value']
            p += string(e['key']) + b'\1' + bytes([TYPES[tag['type']]]) + payload(tag['type'], tag['value'])
        out += vi(len(p)) + p
    (ROOT / 'assets').mkdir(exist_ok=True)
    (ROOT / 'assets/registries-1.21.11.bin').write_bytes(out)
    print(f'{len(data["dimensionCodec"])} registries, {len(out)} bytes')

if __name__ == '__main__':
    main()
