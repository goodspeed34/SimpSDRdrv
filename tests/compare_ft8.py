"""Compare two aligned FT8 slots on identical PCM without saving messages."""
import os
from pathlib import Path
import subprocess
import tempfile

import numpy as np
from scipy import signal
from scipy.io import wavfile


def compare():
    center = int(os.environ["CENTER"])
    dial = int(os.environ["DIAL"])
    skip = (-int(os.environ["PHASE_MS"]) % 15000) * 96
    raw = subprocess.check_output([
        "ffmpeg", "-v", "error", "-i", os.environ["IQ"], "-t", "46",
        "-ar", "96000", "-ac", "2", "-f", "f32le", "-",
    ])
    iq = np.frombuffer(raw, "<c8")[skip:skip + 30 * 96000]
    assert len(iq) == 30 * 96000
    # Independently mix the dial to zero, reject the lower sideband, then
    # convert to mono. Apply the same gain to both 15-second slots.
    baseband = iq * np.exp(-2j * np.pi * (dial - center) / 96000 * np.arange(len(iq)))
    audio = signal.resample_poly(baseband, 1, 8)
    usb = signal.firwin(1201, 1850, fs=12000) * np.exp(
        2j * np.pi * 1925 / 12000 * np.arange(-600, 601)
    )
    audio = signal.fftconvolve(audio, usb, mode="same").real
    scale = max(np.percentile(abs(audio), 99.999), 1e-12)
    pcm = np.clip(audio * 16000 / scale, -32767, 32767).astype("<i2")
    env = dict(os.environ, SKIM_STREAM="af", SKIM_FORMAT="s16le",
               SKIM_SAMPLE_RATE="12000", SKIM_CENTER_HZ=str(dial), SKIM_SIDEBAND="usb")
    exe = Path("target/release/SimpSDRdrv").resolve()
    with tempfile.TemporaryDirectory() as work:
        for i, slot in enumerate(np.split(pcm, 2)):
            name = f"261208_0700{i * 15:02}.wav"
            wavfile.write(Path(work) / name, 12000, slot)
            reference = subprocess.check_output(
                ["jt9", "--ft8", "-p", "15", name], cwd=work, timeout=60
            ).decode()
            result = subprocess.check_output(
                [exe, "--decoder", "FT8", "--aligned"], input=slot.tobytes(),
                env=env, cwd=work, timeout=60
            ).decode()
            jt9 = {" ".join(line.split(" ~ ", 1)[1].split())
                   for line in reference.splitlines() if " ~ " in line}
            app = {" ".join(line.split("|")[4].split())
                   for line in result.splitlines() if line.startswith("MSG|")}
            print(f"slot {i}  jt9 {len(jt9)}  embedded {len(app)}  shared {len(jt9 & app)}")


if __name__ == "__main__":
    compare()
