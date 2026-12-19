import json, sys, os
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from mcp import Sounder
proj = sys.argv[1]
what = sys.argv[2:]
s = Sounder(files=[proj])
def bands(a):
    return " ".join(f"{x['band'].split()[0]}:{x['percent']}" for x in a["bands"])
for w in what:
    if w.startswith("mix:"):
        rng = w[4:]
        r = s.rpc("tools/call", {"name": "render", "arguments": {"range": rng, "images": True, "stems": True, "tail_seconds": 0}})
        for c in r["content"]:
            if c["type"] == "text":
                d = json.loads(c["text"])
                a = d["files"][0]["analysis"]
                print("MIX", rng, "LUFS", a["loudness_lufs"], "TP", a["true_peak_dbtp"], "LRA", a["loudness_range_lu"], "|", bands(a))
                stems = d.get("stems", [])
                stems = stems.get("stems", stems) if isinstance(stems, dict) else stems
                for st in stems:
                    main = max(st["bands"], key=lambda x: x["percent"])
                    print(f"  {st['name']:11} LUFS {st['loudness_lufs']:6} share {st['share_percent']:5}% peak {st['peak_dbfs']:6} pitch {st['pitch_note']} main {main['band']} {main['percent']}%")
                pics = [f for f in json.dumps(d).split('"') if f.endswith(".png")]
                print("PICS", pics[:4])
    elif w.startswith("masking:"):
        print(s.call("masking", quiet=True, range=w[8:])[:2500])
    elif w.startswith("music:"):
        print(s.call("music_check", quiet=True, range=w[6:])[:1800])
    elif w.startswith("sound:"):
        t, rng = w[6:].split("@")
        print(s.call("sound_check", quiet=True, track=int(t), range=rng)[:1200])
s.close()
