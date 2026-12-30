#!/usr/bin/env python3
"""Turn public block lists into sorted 64 bit hashes, so the app never holds a readable list of adult sites.
Usage: build_lists.py <folder with raw lists> <output folder>"""
import sys, struct, re, pathlib
raw, out = map(pathlib.Path, sys.argv[1:3])
SALT = b"haven-v1:"
def h(s):
    x = 0xcbf29ce484222325
    for b in SALT + s.encode(): x = ((x ^ b) * 0x100000001b3) & 0xffffffffffffffff
    return x
ok = re.compile(r'^[a-z0-9_-]+(\.[a-z0-9_-]+)+$')
def read(name, hosts=False):
    for l in (raw / name).read_text(errors='ignore').splitlines():
        l = l.split('#')[0].strip().lower()
        if hosts:
            p = l.split()
            if len(p) < 2 or p[0] != '0.0.0.0': continue
            l = p[1][4:] if p[1].startswith('www.') else p[1]
        l = l.removeprefix('*.')
        if ok.match(l): yield l
def prune(s):
    keep = set()
    for d in s:
        p = d.split('.')
        if not any('.'.join(p[i:]) in s for i in range(1, len(p) - 1)): keep.add(d)
    return keep
def write(name, s):
    v = sorted({h(d) for d in s}); assert len(v) == len(s), 'hash collision'
    (out / name).write_bytes(struct.pack(f'<{len(v)}Q', *v)); print(name, len(v), 'domains')
write('adult.bin', prune(set(read('hagezi-nsfw.txt')) | set(read('oisd.txt')) | set(read('sb.txt', True))))
write('bypass.bin', prune(set(read('hagezi-bypass.txt'))))
