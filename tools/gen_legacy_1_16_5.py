#!/usr/bin/env python3
"""Generate 1.16.5 (754) -> 1.21.11 (774) id tables.

Inputs:
  reports  directory produced by the 1.16.5 server:
           java -cp server.jar net.minecraft.data.Main --reports --output gen
  pumbo    pumbo-data tables/774 directory (blocks.txt, registries.txt)
  entities minecraft-data pc/1.21.11/entities.json (metadata key lists)
  output   assets/v1_16_5/mappings.bin

Format: repeated tables of
  u8 name length, name bytes, u32 LE count, count * u16 LE values.
0xFFFF means "no counterpart".
"""
import json
import struct
import sys
from pathlib import Path

NONE = 0xFFFF

BLOCK_RENAMES = {"grass": "short_grass", "grass_path": "dirt_path", "chain": "iron_chain"}
ITEM_RENAMES = {"grass": "short_grass", "grass_path": "dirt_path", "scute": "turtle_scute", "chain": "iron_chain"}
ENTITY_RENAMES = {"boat": "oak_boat", "potion": "splash_potion"}


def short(name):
    return name.removeprefix("minecraft:")


def load_774(pumbo):
    blocks = {}
    for line in (pumbo / "blocks.txt").read_text().splitlines():
        parts = line.split()
        if len(parts) < 3:
            continue
        name, first, default = parts[0], int(parts[1]), int(parts[2])
        props = []
        for p in parts[3:]:
            k, v = p.split("=", 1)
            props.append((k, v.split(",")))
        blocks[name] = (first, default, props)
    registries = {}
    current = None
    for line in (pumbo / "registries.txt").read_text().splitlines():
        if line.startswith("registry "):
            current = line.split()[1]
            registries[current] = []
        elif current and line.strip():
            registries[current].append(line.strip())
    return blocks, registries


def state_values(props, offset):
    values = [None] * len(props)
    for i in range(len(props) - 1, -1, -1):
        n = len(props[i][1])
        values[i] = props[i][1][offset % n]
        offset //= n
    return values


def state_id(block, wanted):
    first, default, props = block
    defaults = state_values(props, default)
    offset = 0
    for (name, values), d in zip(props, defaults):
        v = wanted.get(name, d)
        if v not in values:
            v = d
        offset = offset * len(values) + values.index(v)
    return first + offset


def main():
    reports, pumbo, entities, out = (Path(a) for a in sys.argv[1:5])
    blocks774, reg774 = load_774(pumbo)
    blocks754 = json.loads((reports / "blocks.json").read_text())
    reg754 = json.loads((reports / "registries.json").read_text())
    tables = {}
    missing = {}

    # Block states and block ids.
    state_count = max(s["id"] for b in blocks754.values() for s in b["states"]) + 1
    states = [NONE] * state_count
    block_names_774 = list(blocks774)
    block_ids = []
    for name, block in blocks754.items():
        n = short(name)
        target = BLOCK_RENAMES.get(n, n)
        for s in block["states"]:
            props = dict(s.get("properties", {}))
            t = target
            if n == "cauldron" and props.get("level", "0") != "0":
                t = "water_cauldron"
            elif n == "cauldron":
                props.pop("level", None)
            if t not in blocks774:
                missing.setdefault("block", set()).add(n)
                states[s["id"]] = blocks774["stone"][0]
                continue
            states[s["id"]] = state_id(blocks774[t], props)
        block_ids.append(block_names_774.index(target) if target in blocks774 else 1)
    tables["block_state"] = states
    tables["block"] = block_ids

    def registry(name754, name774, renames=None, fallback=None):
        entries754 = sorted(reg754["minecraft:" + name754]["entries"].items(), key=lambda e: e[1]["protocol_id"])
        entries774 = reg774[name774]
        index = {n: i for i, n in enumerate(entries774)}
        result = []
        for full, _ in entries754:
            n = short(full)
            n = (renames or {}).get(n, n)
            if n in index:
                result.append(index[n])
            else:
                missing.setdefault(name774, set()).add(n)
                result.append(index[fallback] if fallback else NONE)
        return result, entries754, index

    tables["item"], items754, item_index = registry("item", "item", ITEM_RENAMES, "stone")
    reverse = [0] * len(reg774["item"])
    for old, new in enumerate(tables["item"]):
        reverse[new] = old if reverse[new] == 0 else reverse[new]
    stone754 = next(i for i, (n, _) in enumerate(items754) if n == "minecraft:stone")
    renamed_back = {v: k for k, v in ITEM_RENAMES.items()}
    for i, n in enumerate(reg774["item"]):
        if reverse[i] == 0 and n != "air":
            old = "minecraft:" + renamed_back.get(n, n)
            reverse[i] = next((j for j, (m, _) in enumerate(items754) if m == old), stone754)
    tables["item_reverse"] = reverse
    tables["entity_type"], _, _ = registry("entity_type", "entity_type", ENTITY_RENAMES)
    tables["sound"], _, _ = registry("sound_event", "sound_event")
    tables["menu"], _, _ = registry("menu", "menu")
    tables["mob_effect"], _, _ = registry("mob_effect", "mob_effect")
    tables["block_entity_type"], _, _ = registry("block_entity_type", "block_entity_type")
    tables["particle"], _, _ = registry("particle_type", "particle_type")

    # Entity data layout classes of 1.21.11 entity types.
    keys = {e["name"]: e.get("metadataKeys") or [] for e in json.loads(entities.read_text())}
    classes = []
    for name in reg774["entity_type"]:
        k = keys.get(name, [])
        c = 0
        if "living_entity_flags" in k:
            c |= 1
        if "mob_flags" in k:
            c |= 2
        if name == "player":
            c |= 4
        if name == "armor_stand":
            c |= 8
        if name == "item":
            c |= 16
        if name in ("item_frame", "glow_item_frame"):
            c |= 32
        if name == "falling_block":
            c |= 64
        if not k:
            missing.setdefault("entity_class", set()).add(name)
        classes.append(c)
    tables["entity_class"] = classes

    out.parent.mkdir(parents=True, exist_ok=True)
    with out.open("wb") as f:
        for name, values in tables.items():
            f.write(bytes([len(name)]) + name.encode())
            f.write(struct.pack("<I", len(values)))
            f.write(struct.pack(f"<{len(values)}H", *values))
    for k, v in missing.items():
        print(f"missing {k} ({len(v)}): {' '.join(sorted(v))[:400]}")
    print({k: len(v) for k, v in tables.items()})


if __name__ == "__main__":
    main()
