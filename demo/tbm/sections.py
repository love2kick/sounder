import os
import json, sys
sys.path.insert(0, __import__("os").path.dirname(__import__("os").path.abspath(__file__)))
from mcp import Sounder
s = Sounder(files=[os.path.join(os.path.dirname(os.path.abspath(__file__)), "tbm.sounder")])
for rng in sys.argv[1:]:
    a = json.loads(s.call("render", quiet=True, range=rng, tail_seconds=0 if rng != "all" else 2))["files"][0]["analysis"]
    b = " ".join(f"{x['band'].split()[0]}:{x['percent']}" for x in a["bands"])
    print(f"{rng:6} LUFS {a['loudness_lufs']} TP {a['true_peak_dbtp']} LRA {a['loudness_range_lu']} clip {a['clipped_samples']} corr {a['stereo_correlation']} tempo {a['tempo_bpm']} | {b}")
s.close()
