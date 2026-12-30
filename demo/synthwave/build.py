"""Build "Cartridge Sunset" (synthwave with a chiptune part, 108 BPM, 96 bars) through the MCP server.

Run it from the root of the repository, after `cargo build --release`:

    python3 demo/synthwave/build.py [PROJECT]

It writes `demo/synthwave/cartridge_sunset.sounder`, or the project that you name. The modules:
`score.py` has the harmony and the melodies, `drums.py` the beats, `chip.py` the chiptune, `sounds.py`
the instruments, `arrange.py` the parts of the song, `mix.py` the mix and the automation, and
`studio.py` and `mcp.py` the way to Sounder.
"""
import os
import sys

import arrange
import chip
import mix
import sounds
from score import SECTIONS, TEMPO
from studio import Studio

PROJECT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "cartridge_sunset.sounder")


def build(project=PROJECT):
    project = os.path.abspath(project)
    st = Studio(allow=[os.path.dirname(project)])
    try:
        st.call("project_new")
        st.call("transport", tempo=TEMPO, signature="4/4", metronome=False)
        st.call("scale_set", root="D", scale="minor")
        st.call("project_save", path=project)
        tracks = sounds.make_all(st)
        chip.make_all(st, tracks)
        arrange.make_all(st, tracks)
        for bar, name in SECTIONS:
            st.console(f"loc {bar} {name}")
        mix.make(st, tracks)
        # One scene for each part, for the Session view.
        for number in range(1, len(SECTIONS) + 1):
            st.console(f"sectiontoscene {number}")
        st.call("project_save")
        print(st.console("tracks"))
    finally:
        st.sounder.close()


if __name__ == "__main__":
    build(*sys.argv[1:2])
