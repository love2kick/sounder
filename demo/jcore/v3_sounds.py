"""The new instruments of v3: the chip (seven tracks with MDRC) and the robot (a vocoder)."""
from v3_studio import AUDIO

MDRC, SUPERNOVA = "plugin:org.sounder.chip", "plugin:org.sounder.supernova"
CHIP_TRACKS = ["Chip arp", "Chip bass", "Chip lead", "Chip kick", "Chip snare", "Chip hat", "Coin"]
SYNTH_TRACKS = ["Bass", "Reese", "Hook", "Saw layer", "Piano", "FM chip", "FM bells", "Mono arp", "Cloud", "Pad", "Whistle"]
ROBOT_TRACKS = ["Robot words", "Robot vowels"]


def make_chip(st):
    # The pitch table plays one held key in each frame: 50 notes in one second sound as a chord.
    st.track("Chip arp", MDRC)
    st.patch("Chip arp", params={
        "Voice mode": "Mono", "Osc 1 wave": "Pulse", "Osc 1 to filter": "On", "Osc 1 attack": "2 ms", "Osc 1 decay": "750 ms",
        "Osc 1 sustain": "9", "Osc 1 release": "72 ms", "Cutoff": "75 %", "Resonance": "25 %"},
        frame_tables={"pitch": {"steps": ["k1", "k2", "k3", "k4"], "speed": 1, "loop": 1, "oscillators": [1]},
                      "pulse": {"steps": ["=900", "+22*70", "-22*70"], "speed": 1, "loop": 2, "oscillators": [1]}})
    st.eq("Chip arp", (1, "Low cut 24", "200 Hz", 0))
    st.track("Chip bass", MDRC, "org.sounder.chip/Brick Stomp")
    # The lead starts each note one octave higher for one frame, then the pulse gets wide and thin.
    st.track("Chip lead", MDRC)
    st.patch("Chip lead", params={
        "Voice mode": "Mono", "Osc 1 wave": "Pulse", "Osc 1 to filter": "Off", "Osc 1 attack": "2 ms", "Osc 1 decay": "750 ms",
        "Osc 1 sustain": "11", "Osc 1 release": "72 ms", "Vibrato depth": "24.0 ct", "Vibrato rate": "6.50 Hz",
        "Vibrato delay": "200 ms"},
        frame_tables={"pitch": {"steps": ["+12", "+0"], "speed": 1, "oscillators": [1]},
                      "pulse": {"steps": ["=700", "+40*34", "-40*34"], "speed": 1, "loop": 2, "oscillators": [1]}})
    st.eq("Chip lead", (1, "Low cut 24", "240 Hz", 0))
    st.track("Chip kick", MDRC, "org.sounder.chip/Cellar Kick")
    st.track("Chip snare", MDRC, "org.sounder.chip/Gated Shed")
    st.track("Chip hat", MDRC, "org.sounder.chip/Sand Hat")
    st.track("Coin", MDRC, "org.sounder.chip/Small Reward")


def make_robot(st):
    """The words and the vowels open the bands of the vocoder. The carrier plays the chords. Its track is
    mute: only the vocoder hears it."""
    st.track("Robot carrier", SUPERNOVA, "org.sounder.supernova/Unison Lead")
    st.patch("Robot carrier", params={
        "Osc 1 wave": "Supersaw", "Osc 1 control 1": "34 %", "Osc 1 control 2": "55 %", "Cutoff": "16.0 kHz",
        "Filter env": "0.00 oct", "Amp attack": "5 ms", "Amp decay": "300 ms", "Amp sustain": "100 %", "Amp release": "120 ms",
        "Voice mode": "Poly", "Unison": "1", "Velocity to amp": "20 %", "Volume": "-8.0 dB"})
    st.track("Robot words", "instrument:drums")
    track = st.number["Robot words"]
    parts = [(1, "vocal_check_this_out", 3, 82), (2, "vocal_word_up", 3, 18.5), (3, "vocal_word_up", 20, 39),
             (4, "vocal_count_in", 26.7, 48)]
    for pad, sample, start, end in parts:
        st.call("device_add", key=f"sample:{AUDIO}{sample}.wav", track=track, pad=pad)
        for name, value in (("Start", f"{start} %"), ("End", f"{end} %"), ("Sustain", "100 %"), ("Filter", "Off"),
                            ("Choke", "None"), ("Tune", "0 st"), ("Velocity to level", "30 %")):
            st.call("param_set", track=track, param=f"Pad {pad} {name}", value=value)
    for pad in (2, 3):
        st.call("param_set", track=track, param=f"Pad {pad} Level", value="6 dB")
    st.track("Robot vowels", preset="builtin.synth2/Init")
    st.call("wavetable_make", track=st.number["Robot vowels"], osc=1, factory="Vowels AEIOU")
    st.patch("Robot vowels", params={
        "Osc 1 level": "100 %", "Osc 1 shape": "0 %", "Osc 2 level": "0 %", "Noise level": "4 %", "Filter 1 type": "Low 12",
        "Filter 1 cutoff": "18.0 kHz", "Filter 1 env": "0.0 oct", "Amp attack": "20 ms", "Amp decay": "300 ms",
        "Amp sustain": "90 %", "Amp release": "90 ms", "Amp velocity": "0 %", "Voice mode": "Mono", "Volume": "0.0 dB"})
    # The velocity of a note is the vowel.
    st.call("mod_route", track=st.number["Robot vowels"], source="Velocity", target="Osc 1 shape", amount=1.0)


def make_all(st):
    make_chip(st)
    make_robot(st)
