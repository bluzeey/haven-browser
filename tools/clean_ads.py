"""Drop ad rules that name adult sites (they can't open anyway), so the app holds no readable list of them."""
import sys, json, re, pathlib, struct, bisect
from collections import Counter
src, adult, out = map(pathlib.Path, sys.argv[1:4])
b = adult.read_bytes(); L = struct.unpack(f'<{len(b)//8}Q', b)
def h(s):
    x = 0xcbf29ce484222325
    for c in b"haven-v1:" + s.encode(): x = ((x ^ c) * 0x100000001b3) & 0xffffffffffffffff
    return x
def bad(d):
    d = d.lstrip('*.').lower()
    while '.' in d:
        i = bisect.bisect_left(L, h(d))
        if i < len(L) and L[i] == h(d): return True
        d = d.split('.', 1)[1]
    return False
word = re.compile(r'porn|xxx|hentai|xvideo|xhamster|sex|milf|nude|xnxx', re.I)
keep = []
for r in json.loads(src.read_text()):
    t = r['trigger']; skip = False
    for k in ('if-domain', 'unless-domain'):
        if t.get(k):
            left = [d for d in t[k] if not bad(d) and not word.search(d)]
            if not left:
                if k == 'if-domain': skip = True
                else: t.pop(k)
            else: t[k] = left
    if skip or word.search(t['url-filter']): continue
    if any(bad(m) for m in re.findall(r'[a-z0-9-]+(?:\.[a-z0-9-]+)+', t['url-filter'].replace('\\', ''))): continue
    keep.append({'trigger': {k: v for k, v in t.items() if v is not None}, 'action': {k: v for k, v in r['action'].items() if v is not None}})
out.write_text(json.dumps(keep, separators=(',', ':')))
print(len(keep), 'ad rules', out.stat().st_size // 1024, 'KB', Counter(r['action']['type'] for r in keep))
