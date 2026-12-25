#!/usr/bin/env python3
"""Make the short sounds of the app: python3 assets/sounds/make.py

Every sound is a few bell notes, each its own melody, so they can be told apart without looking at the screen.
"""
import array
import math
import os
import wave

RATE = 32000
# (start in seconds, pitch in Hz, how long it rings, loudness)
SOUNDS = {
    # a video is finished: up and up
    'render': [(0.00, 523.25, 0.5, 0.7), (0.11, 659.25, 0.5, 0.7), (0.22, 783.99, 0.6, 0.75), (0.36, 1046.5, 1.0, 0.9)],
    # the narration is ready: two calm notes
    'narration': [(0.00, 392.00, 0.6, 0.8), (0.18, 587.33, 0.9, 0.9)],
    # the script was changed: a quick double tap
    'revision': [(0.00, 880.00, 0.18, 0.6), (0.10, 1174.66, 0.4, 0.7)],
    # it did not work out: down
    'failed': [(0.00, 329.63, 0.45, 0.8), (0.20, 246.94, 0.8, 0.8)],
}
# overtones of a wooden bar: how much higher, how loud, how much sooner they are gone
TONES = [(1.0, 1.0, 1.0), (2.0, 0.25, 0.6), (3.93, 0.12, 0.25)]

here = os.path.dirname(os.path.abspath(__file__))
for name, notes in SOUNDS.items():
    samples = [0.0] * int(RATE * max(start + ring for start, _, ring, _ in notes))
    for start, pitch, ring, loud in notes:
        first = int(start * RATE)
        for i in range(min(int(ring * RATE), len(samples) - first)):
            t = i / RATE
            soft = min(1.0, t / 0.004) * min(1.0, (ring - t) / 0.05)
            tone = sum(v * math.exp(-5.0 * t / (ring * short)) * math.sin(2 * math.pi * pitch * up * t) for up, v, short in TONES)
            samples[first + i] += loud * soft * tone
    top = max(abs(s) for s in samples)
    data = array.array('h', (int(s / top * 0.42 * 32767) for s in samples))
    with wave.open(os.path.join(here, name + '.wav'), 'wb') as out:
        out.setnchannels(1)
        out.setsampwidth(2)
        out.setframerate(RATE)
        out.writeframes(data.tobytes())
    print(name, f'{len(samples) / RATE:.2f} s')
