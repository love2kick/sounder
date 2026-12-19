import sys, json, os
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from mcp import Sounder
s = Sounder(files=[sys.argv[1]])
for rng in sys.argv[2:]:
    r = s.rpc("tools/call", {"name": "render", "arguments": {"range": rng, "stems": True, "images": True, "tail_seconds": 0}})
    d = json.loads([c["text"] for c in r["content"] if c["type"] == "text"][0])
    a = d["files"][0]["analysis"]
    print("MIX", rng, "LUFS", a["loudness_lufs"], "TP", a["true_peak_dbtp"], " ".join(f"{x['band'].split()[0]}:{x['percent']}" for x in a["bands"]))
    st = d["stems"]; st = st.get("stems", st) if isinstance(st, dict) else st
    for x in st:
        if isinstance(x, str): continue
        m = max(x["bands"], key=lambda b: b["percent"])
        print(f"  {x['name']:11} LUFS {x['loudness_lufs']:6} share {x['share_percent']:5}% main {m['band']} {m['percent']}%")
    print("  PICS", [f for f in json.dumps(d).split('"') if f.endswith("spectrogram.png")])
s.close()
