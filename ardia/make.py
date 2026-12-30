#!/usr/bin/python3
"""Builds "Ardia Haven": an official Ardia.app with Haven's work safe filter built in.

  ardia/make.py <official Ardia.app> <output .app>

The input must carry the Ardia makers' own signature. The output is signed for this Mac only.
"""
import json, os, plistlib, shutil, struct, subprocess, sys

HERE = os.path.dirname(os.path.abspath(__file__))
TEAM = "U5L5T3NGVV"
LIB = "@executable_path/../Frameworks/h.dylib"


def run(*a, **k):
    return subprocess.run(a, check=True, text=True, capture_output=True, **k)


def one(text, old, new, what):
    if text.count(old) != 1:
        sys.exit(f"{what}: expected exactly one {old!r}. This Ardia version needs a look first.")
    return text.replace(old, new)


def add_library(path):
    """Adds a load command for our library in the free space after the Mach-O header."""
    with open(path, "r+b") as f:
        head = f.read(32)
        magic, cpu, _, _, ncmds, size, flags, _ = struct.unpack("<8I", head)
        if magic != 0xFEEDFACF or cpu != 0x100000C:
            sys.exit("the main program is not a plain Apple silicon program")
        cmds, at, first = f.read(size), 0, 1 << 62
        for _ in range(ncmds):
            cmd, n = struct.unpack_from("<2I", cmds, at)
            if cmd == 0x19:
                count = struct.unpack_from("<I", cmds, at + 64)[0]
                for s in range(count):
                    off, = struct.unpack_from("<I", cmds, at + 72 + s * 80 + 48)
                    if off:
                        first = min(first, off)
            at += n
        name = LIB.encode() + b"\0"
        n = (24 + len(name) + 7) // 8 * 8
        new = struct.pack("<6I", 0xC, n, 24, 2, 0x10000, 0x10000) + name.ljust(n - 24, b"\0")
        if 32 + size + n > first:
            sys.exit("no room in the program header for Haven's library")
        f.seek(32 + size)
        if f.read(n).strip(b"\0"):
            sys.exit("the space after the program header is not empty")
        f.seek(32 + size)
        f.write(new)
        f.seek(16)
        f.write(struct.pack("<2I", ncmds + 1, size + n))


def main():
    src, out = (os.path.abspath(p) for p in sys.argv[1:3])
    run("codesign", "--verify", "--deep", "--strict", "-R", f'=anchor apple generic and certificate leaf[subject.OU] = "{TEAM}"', src)
    if os.path.exists(out):
        sys.exit(f"{out} exists already")
    for extra in ([], ["--target", "wasm32-unknown-unknown"]):
        run("cargo", "build", "--release", "--target-dir", "target", *extra, cwd=HERE)
    run("cp", "-cR", src, out)
    c = os.path.join(out, "Contents")

    ext = os.path.join(c, "Resources/Extensions/ublock")
    own = os.path.join(ext, "haven")
    os.mkdir(own)
    for f in ("haven.js", "blocked.html", "blocked.css", "blocked.js"):
        shutil.copy(os.path.join(HERE, "ext", f), own)
    shutil.copy(os.path.join(HERE, "target/wasm32-unknown-unknown/release/haven_ardia.wasm"), os.path.join(own, "rules.wasm"))
    with open(os.path.join(own, "guard.js"), "w") as f:
        for p in (os.path.join(HERE, "ext/bridge.js"), os.path.join(HERE, "../ui/guard.js")):
            f.write(open(p).read())
    p = os.path.join(ext, "background.html")
    html = one(open(p).read(), '<script src="lib/lz4/', '<script src="haven/haven.js"></script>\n<script src="lib/lz4/', "background.html")
    open(p, "w").write(html)
    p = os.path.join(ext, "manifest.json")
    m = json.load(open(p))
    m["content_security_policy"] = one(m["content_security_policy"], "script-src 'self'", "script-src 'self' 'wasm-unsafe-eval'", "manifest")
    m["web_accessible_resources"] += ["/haven/blocked.html", "/haven/blocked.css", "/haven/blocked.js"]
    m["content_scripts"].append({"matches": ["http://*/*", "https://*/*"], "js": ["/haven/guard.js"], "run_at": "document_start"})
    json.dump(m, open(p, "w"), indent=2)

    # the same fingerprint Ardia's own build writes
    mark = run("bash", "-c", "find . -type f ! -path './_metadata/*' -print0 | LC_ALL=C sort -z | xargs -0 shasum -a 256 | shasum -a 256 | cut -d' ' -f1", cwd=ext).stdout
    open(ext + ".fingerprint", "w").write(mark)

    shutil.copy(os.path.join(HERE, "target/release/libhaven_ardia.dylib"), os.path.join(c, "Frameworks/h.dylib"))
    program = os.path.join(c, "MacOS", os.listdir(os.path.join(c, "MacOS"))[0])
    add_library(program)

    p = os.path.join(c, "Info.plist")
    info = plistlib.load(open(p, "rb"))
    info["CFBundleDisplayName"] = "Ardia Haven"
    for k in [k for k in info if k.startswith("SU")]:   # Ardia's own updates would remove the filter
        del info[k]
    plistlib.dump(info, open(p, "wb"))
    if os.path.exists(os.path.join(c, "embedded.provisionprofile")):
        os.remove(os.path.join(c, "embedded.provisionprofile"))

    rights = plistlib.loads(run("codesign", "-d", "--entitlements", "-", "--xml", src).stdout.encode())
    rights = {k: v for k, v in rights.items() if k.startswith("com.apple.security.")}
    ent = out + ".entitlements"
    plistlib.dump(rights, open(ent, "wb"))
    try:
        run("codesign", "-f", "-s", "-", os.path.join(c, "Frameworks/h.dylib"))
        run("codesign", "-f", "-s", "-", "--entitlements", ent, out)
    finally:
        os.remove(ent)
    run("codesign", "--verify", "--strict", out)
    print("made", out, info["CFBundleShortVersionString"])


main()
