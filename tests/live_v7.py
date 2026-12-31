"""Opt-in live V7 test. Retunes all bands and finishes on 40 m with no pad."""
import array
import datetime
import os
from pathlib import Path
import struct
import subprocess
import tempfile
import time
import urllib.request

exe = os.getenv("EXE", "target/dist/SimpSDRdrv/SimpSDRdrv.exe")
with tempfile.TemporaryDirectory() as home:
    rx = subprocess.Popen(
        [exe, "--headless"], stdout=subprocess.PIPE,
        env=dict(os.environ, APPDATA=home, XDG_CONFIG_HOME=home, SIMPSDR_RECORDINGS=home),
    )
    try:
        startup = rx.stdout.readline().decode().split()
        if not startup:
            raise RuntimeError("Receiver failed to start. Check stderr and close other instances.")
        url = startup[-1]
        events = urllib.request.urlopen(url + "events", timeout=10)

        def post(path):
            req = urllib.request.Request(url + path, method="POST", headers={
                "Origin": url.rstrip("/"), "X-SimpSDR": "1",
            })
            with urllib.request.urlopen(req, timeout=5) as response:
                assert response.status == 204

        def wait(prefix, seconds=12):
            deadline = time.monotonic() + seconds
            for line in events:
                event = line.decode().strip().removeprefix("data: ")
                if event.startswith("health|"):
                    health = event.split("|")
                    assert health[1] == health[3] == "0", health
                if event.startswith(("live|", "health|", "pll|", "wait|", "record|")):
                    print(event, flush=True)
                if event.startswith(prefix):
                    return event
                if time.monotonic() > deadline:
                    break
            raise AssertionError("Missing " + prefix)

        wait("live|7042000|96000|0|0|CW FT8 FT4 WSPR")
        for hz in (14054000, 21054000, 28042000, 7042000):
            post(f"tune/{hz}")
            wait(f"live|{hz}|96000|")
            wait("fft|")
        for setting, expected in [("pad/20", "20|0"), ("filter/20", "20|20"),
                                  ("filter/0", "20|0"), ("pad/0", "0|0")]:
            post(setting)
            wait(f"live|7042000|96000|{expected}|")
        post("relock/1")
        wait("pll|Relocking")
        wait("pll|Locked")
        # The optional replay harness requires FT8 coverage without WSPR.
        if os.getenv("REPLAY"):
            post("tune/28042000")
            wait("live|28042000|96000|")
        post("record/1")
        while int(wait("record|1|").split("|")[-1]) < 32:
            pass
        post("record/0")
        wait("record|0|Saved")
        post("tune/7042000")
        wait("live|7042000|96000|0|0|")
        wav, = Path(home).glob("*.wav")
        with wav.open("rb") as stream:
            header = stream.read(44)
            assert struct.unpack_from("<HHI", header, 20) == (3, 2, 96000)
            samples = array.array("f")
            samples.fromfile(stream, 192000)
            assert len(set(samples[::2])) > 100 and len(set(samples[1::2])) > 100
            assert samples[::2] != samples[1::2]
        print("Stereo IQ frames", (wav.stat().st_size - 44) // 8, flush=True)
        if os.getenv("REPLAY"):
            stamp = datetime.datetime.strptime(wav.name.split("Z_")[0][:-3],
                                               "IQ_%Y_%m_%d_%H%M%S_%f")
            phase = stamp.second % 15 * 1000 + stamp.microsecond // 1000
            subprocess.run(["cargo", "+stable-gnu", "test", "--profile", "compact",
                            "--features", "windows-portable", "--test",
                            "recordings", "replay", "--", "--ignored", "--nocapture"],
                           env=dict(os.environ, IQ=str(wav), CENTER="28042000",
                                    PHASE_MS=str(phase)), check=True)
    finally:
        rx.terminate()
        rx.wait(timeout=5)
