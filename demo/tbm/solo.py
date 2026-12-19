import os
import json, sys
sys.path.insert(0, __import__("os").path.dirname(__import__("os").path.abspath(__file__)))
from mcp import Sounder
s = Sounder(files=[os.path.join(os.path.dirname(os.path.abspath(__file__)), "tbm.sounder")])
rng = sys.argv[1]
def short(r):
    a = json.loads(r)["files"][0]["analysis"]
    b = " ".join(f"{x['band'].split()[0]}:{x['percent']}" for x in a["bands"])
    return f"LUFS {a['loudness_lufs']} peak {a['peak_dbfs']} rms {a['rms_dbfs']} pitch {a['pitch_note']} | {b}"
print("MIX", short(s.call("render", quiet=True, range=rng, tail_seconds=0)))
info = json.loads(s.call("project_info", quiet=True))
for t in info["tracks"]:
    s.call("track_set", quiet=True, track=t["track"], solo=True)
    try:
        print(f"{t['track']} {t['name']:6}", short(s.call("render", quiet=True, range=rng, tail_seconds=0)))
    except Exception as e:
        print(t["name"], "ERR", e)
    s.call("track_set", quiet=True, track=t["track"], solo=False)
s.close()
