#!/usr/bin/env python3
"""Build a binary clientbound `commands` packet from a Mojang data-generator
reports/commands.json and reports/registries.json (parser protocol IDs).

Used to create the 26.3 (protocol 777) test fixture for the command tree
sanitizer. Node order follows vanilla ClientboundCommandsPacket.enumerateNodes
(breadth-first over children, then redirect). The report omits redirects to
the root (e.g. `execute run`): a non-root node without children, executable
flag or redirect is serialized as a redirect to the root, as on the wire.
Nodes with "permissions" get the allows_restricted flag (0x20).

Usage: python3 -I tools/commands_json_to_packet.py COMMANDS_JSON REGISTRIES_JSON PACKET_ID OUT
"""
import argparse
import json
import pathlib
import struct
from collections import deque


def varint(n):
    n &= 0xFFFFFFFF
    out = bytearray()
    while True:
        b = n & 0x7F
        n >>= 7
        if n:
            out.append(b | 0x80)
        else:
            out.append(b)
            return bytes(out)


def string(s):
    b = s.encode()
    return varint(len(b)) + b


def properties(parser, props):
    if parser in ('brigadier:float', 'brigadier:integer', 'brigadier:double', 'brigadier:long'):
        fmt = {'brigadier:float': '>f', 'brigadier:integer': '>i',
               'brigadier:double': '>d', 'brigadier:long': '>q'}[parser]
        flags = (1 if 'min' in props else 0) | (2 if 'max' in props else 0)
        out = bytes([flags])
        for key in ('min', 'max'):
            if key in props:
                out += struct.pack(fmt, props[key])
        return out
    if parser == 'brigadier:string':
        return varint({'word': 0, 'phrase': 1, 'greedy': 2}[props['type']])
    if parser == 'minecraft:entity':
        return bytes([(1 if props['amount'] == 'single' else 0) | (2 if props['type'] == 'players' else 0)])
    if parser == 'minecraft:score_holder':
        return bytes([1 if props['amount'] == 'multiple' else 0])
    if parser == 'minecraft:time':
        return struct.pack('>i', props['min'])
    if parser in ('minecraft:resource_or_tag', 'minecraft:resource_or_tag_key', 'minecraft:resource',
                  'minecraft:resource_key', 'minecraft:resource_selector'):
        return string(props['registry'])
    if props:
        raise ValueError(f'Unknown properties for {parser}: {props}')
    return b''


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('commands')
    ap.add_argument('registries')
    ap.add_argument('packet_id', type=int)
    ap.add_argument('out')
    a = ap.parse_args()
    tree = json.loads(pathlib.Path(a.commands).read_text())
    parsers = {name: e['protocol_id'] for name, e in
               json.loads(pathlib.Path(a.registries).read_text())['minecraft:command_argument_type']['entries'].items()}

    def resolve(path):
        node = tree
        for part in path:
            node = node['children'][part]
        return node

    index = {}
    order = []
    queue = deque([tree])
    while queue:
        node = queue.popleft()
        if id(node) in index:
            continue
        index[id(node)] = len(order)
        order.append(node)
        queue.extend(node.get('children', {}).values())
        if 'redirect' in node:
            queue.append(resolve(node['redirect']))
        elif node is not tree and not node.get('children') and not node.get('executable'):
            queue.append(tree)

    names = {}
    for node in order:
        for name, child in node.get('children', {}).items():
            names[id(child)] = name

    body = bytearray(varint(len(order)))
    for node in order:
        kind = {'root': 0, 'literal': 1, 'argument': 2}[node['type']]
        flags = kind
        if node.get('executable'):
            flags |= 0x04
        redirect = None
        if 'redirect' in node:
            redirect = index[id(resolve(node['redirect']))]
        elif node is not tree and not node.get('children') and not node.get('executable'):
            redirect = 0
        if redirect is not None:
            flags |= 0x08
        if node.get('permissions'):
            flags |= 0x20
        body.append(flags)
        children = list(node.get('children', {}).values())
        body += varint(len(children))
        for child in children:
            body += varint(index[id(child)])
        if redirect is not None:
            body += varint(redirect)
        if kind:
            body += string(names[id(node)])
        if kind == 2:
            body += varint(parsers[node['parser']])
            body += properties(node['parser'], node.get('properties', {}))
    body += varint(0)
    pathlib.Path(a.out).write_bytes(varint(a.packet_id) + bytes(body))
    print(f'{len(order)} nodes, {len(body)} bytes')


if __name__ == '__main__':
    main()
