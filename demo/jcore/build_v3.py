"""Build "Neon Sakura Overdrive" v3 (J-Core, 180 BPM, 146 bars) from the project v2 through the MCP server.

Run it from the root of the repository, after `cargo build --release`:

    python3 demo/jcore/build_v3.py [PROJECT]

It opens `neon_sakura_overdrive.sounder` and saves the result as `neon_sakura_overdrive_v3.sounder`, or as
the project that you name. The project v2 does not change. The instruments, the hook, the Amen and the
grooves come from v2. The modules: `v3_score.py` has the form and the new notes, `v3_sounds.py` the new
instruments, `v3_arrange.py` the arrangement, `v3_mix.py` the mix and the automation, `v3_studio.py` and
`mcp.py` the way to Sounder.
"""
import os
import sys

import v3_arrange
import v3_mix
import v3_sounds
from v3_score import SECTIONS
from v3_studio import Studio

HERE = os.path.dirname(os.path.abspath(__file__))
SOURCE = os.path.join(HERE, "neon_sakura_overdrive.sounder")
PROJECT = os.path.join(HERE, "neon_sakura_overdrive_v3.sounder")


def build(project=PROJECT):
    project = os.path.abspath(project)
    st = Studio(SOURCE, allow=[os.path.dirname(project)])
    try:
        # First the new name: the project v2 stays as it is.
        st.call("project_save", path=project)
        clips = st.read_clips()
        st.clear_arrangement()
        v3_sounds.make_all(st)
        v3_arrange.make_all(st, clips)
        v3_mix.make_all(st)
        for number in range(1, len(SECTIONS) + 1):
            st.call("section_to_scene", section=number)
        st.console("removescene 1")
        st.call("project_save")
        st.console(f'exportsong "{os.path.splitext(project)[0]}.mid"')
    finally:
        st.close()


if __name__ == "__main__":
    build(*sys.argv[1:2])
