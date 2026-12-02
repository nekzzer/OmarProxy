#!/usr/bin/env python3
"""Generate pumbo-format tables (meta, registries, blocks) for releases without
pumbo-data tables, from vanilla server reports.

usage: gen_version_tables.py <work dir> <output dir> [version ...]
Downloads each server jar from Mojang, runs the data generator (--reports) and
writes <output>/<protocol>/{meta,registries,blocks}.txt.gz.
Needs Java 21 and network access.
"""
import gzip
import json
import subprocess
import sys
import urllib.request
from pathlib import Path

# release -> protocol (one release per protocol, the latest patch).
RELEASES = {
    "1.13": 393, "1.13.1": 401, "1.13.2": 404,
    "1.14": 477, "1.14.1": 480, "1.14.2": 485, "1.14.3": 490, "1.14.4": 498,
    "1.15": 573, "1.15.1": 575, "1.15.2": 578,
    "1.16": 735, "1.16.1": 736, "1.16.2": 751, "1.16.3": 753, "1.16.5": 754,
    "1.17": 755, "1.17.1": 756, "1.18.1": 757, "1.18.2": 758,
    "1.19": 759, "1.19.2": 760, "1.19.3": 761, "1.19.4": 762,
    "1.20.1": 763, "1.20.2": 764, "1.20.4": 765, "1.20.6": 766,
}

MANIFEST = "https://launchermeta.mojang.com/mc/game/version_manifest_v2.json"


def fetch_json(url):
    with urllib.request.urlopen(url, timeout=60) as r:
        return json.load(r)


def short(name):
    return name.removeprefix("minecraft:")


def reports(version, work, versions):
    d = work / version
    rep = d / "gen" / "reports"
    if (rep / "blocks.json").exists():
        return rep
    d.mkdir(parents=True, exist_ok=True)
    jar = d / "server.jar"
    if not jar.exists():
        meta = fetch_json(versions[version])
        urllib.request.urlretrieve(meta["downloads"]["server"]["url"], jar)
    # 1.18+ server jars are bundlers; both forms accept this entry point.
    cmd = ["java", "-DbundlerMainClass=net.minecraft.data.Main", "-jar", str(jar), "--reports", "--output", "gen"]
    r = subprocess.run(cmd, cwd=d, capture_output=True, text=True, timeout=600)
    if not (rep / "blocks.json").exists():
        cmd = ["java", "-cp", str(jar), "net.minecraft.data.Main", "--reports", "--output", "gen"]
        r = subprocess.run(cmd, cwd=d, capture_output=True, text=True, timeout=600)
    if not (rep / "blocks.json").exists():
        raise RuntimeError(f"{version}: no reports\n{r.stdout[-2000:]}\n{r.stderr[-2000:]}")
    return rep


MCDATA = Path("/tmp/mctest/node_modules/minecraft-data/minecraft-data/data")


def mcdata_registries(version):
    """Registries from minecraft-data, for releases whose reports lack them (1.13)."""
    paths = json.loads((MCDATA / "dataPaths.json").read_text())["pc"][version]
    def load(kind):
        return json.loads((MCDATA / paths[kind] / f"{kind}.json").read_text())
    regs = {}
    def add(name, entries, base=0):
        regs["minecraft:" + name] = {"entries": {
            "minecraft:" + e["name"]: {"protocol_id": e["id"] - base} for e in entries}}
    add("item", load("items"))
    add("entity_type", load("entities"))
    add("mob_effect", load("effects"), 1)
    add("biome", load("biomes"))
    if "particles" in paths:
        add("particle_type", load("particles"))
    if "sounds" in paths:
        add("sound_event", load("sounds"))
    return regs


def convert(version, protocol, rep, out):
    blocks = json.loads((rep / "blocks.json").read_text())
    reg_file = rep / "registries.json"
    regs = json.loads(reg_file.read_text()) if reg_file.exists() else mcdata_registries(version)
    lines = []
    for name, b in blocks.items():
        states = b["states"]
        first = min(s["id"] for s in states)
        default = next((s["id"] for s in states if s.get("default")), first) - first
        props = b.get("properties", {})
        # State order: properties sorted by name, last one varies fastest.
        names = sorted(props)
        props = {p: props[p] for p in names}
        for s in states:
            off = 0
            for p in names:
                vals = props[p]
                off = off * len(vals) + vals.index(s["properties"][p])
            if first + off != s["id"]:
                raise RuntimeError(f"{version}: state order mismatch in {name}")
        fields = [short(name), str(first), str(default)]
        fields += [f"{p}={','.join(v)}" for p, v in props.items()]
        lines.append(" ".join(fields))
    reg_lines = []
    for rname, r in sorted(regs.items()):
        entries = sorted(r["entries"].items(), key=lambda e: e[1]["protocol_id"])
        reg_lines.append(f"registry {short(rname)} {len(entries)}")
        reg_lines += [short(n) for n, _ in entries]
    d = out / str(protocol)
    d.mkdir(parents=True, exist_ok=True)
    files = {
        "meta.txt": f"protocol {protocol}\nrelease {version} 0 0\n",
        "registries.txt": "\n".join(reg_lines) + "\n",
        "blocks.txt": "\n".join(lines) + "\n",
    }
    for f, text in files.items():
        (d / (f + ".gz")).write_bytes(gzip.compress(text.encode(), 9))
    print(version, protocol, len(lines), "blocks", len(regs), "registries", flush=True)


def main():
    work, out = Path(sys.argv[1]), Path(sys.argv[2])
    wanted = sys.argv[3:] or list(RELEASES)
    versions = {v["id"]: v["url"] for v in fetch_json(MANIFEST)["versions"]}
    for v in wanted:
        try:
            convert(v, RELEASES[v], reports(v, work, versions), out)
        except Exception as e:  # keep going with the others
            print("FAILED", v, e, flush=True)


if __name__ == "__main__":
    main()
