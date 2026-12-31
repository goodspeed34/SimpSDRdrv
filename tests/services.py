"""Exercise the packaged demo receiver locally without radio or network reports."""

import http.client
import os
from pathlib import Path
import socket
import struct
import subprocess as sp
import tempfile
import time
from urllib.parse import urlparse

with tempfile.TemporaryDirectory() as home:
    rx = sp.Popen(
        [os.getenv("EXE", "target/release/SimpSDRdrv"), "--demo", "--headless"],
        env=dict(os.environ, HOME=home, LOCALAPPDATA=home, APPDATA=home,
                 SIMPSDR_RECORDINGS=home),
        stdout=sp.PIPE,
    )
    try:
        url = rx.stdout.readline().decode().split()[-1]

        def request(path, settings="", method="POST"):
            conn = http.client.HTTPConnection(urlparse(url).netloc, timeout=5)
            conn.request(
                method,
                "/" + path,
                headers={
                    "Origin": url.rstrip("/"),
                    "X-SimpSDR": "1",
                    "X-Settings": settings,
                },
            )
            return conn.getresponse()

        def post(path, settings=""):
            r = request(path, settings)
            assert r.status == 204, (path, r.status)
            r.close()

        with socket.socket() as s:
            s.bind(("127.0.0.1", 0))
            port = s.getsockname()[1]
        with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as udp:
            udp.bind(("127.0.0.1", 0))
            udp.settimeout(4)
            post("options", f"1/{port}/{udp.getsockname()[1]}/7029500/")
            payload = udp.recv(2048)
            assert payload.startswith(bytes.fromhex("adbccbda0000000200000000"))
        time.sleep(0.3)
        post("record/1")
        post("pin/7029500")
        audio = request("listen/650/200", method="GET")
        assert audio.status == 200
        pcm = audio.read(24000)
        audio.close()
        values = struct.unpack("<%dh" % (len(pcm) // 2), pcm)
        rate = sum(a < 0 <= b for a, b in zip(values, values[1:])) * 12000 / len(values)
        assert abs(rate - 650) < 8, rate
        post("record/0")
        time.sleep(0.3)
        (wav,) = Path(home).glob("*.wav")
        head = wav.read_bytes()[:44]
        assert struct.unpack_from("<HHI", head, 20) == (3, 2, 96000)
        assert struct.unpack_from("<I", head, 40)[0] + 44 == wav.stat().st_size > 100000
        post("record/2")
        time.sleep(0.6)
        post("record/0")
        time.sleep(0.3)
        (flac,) = Path(home).glob("*.flac")
        sp.check_call(["flac", "-t", "-s", flac])
        for path in (wav, flac):
            frame = sp.check_output(
                ["ffmpeg", "-v", "error", "-i", path, "-t", "0.1", "-f", "f32le", "-"]
            )
            assert len(frame) == 9600 * 8
            iq = struct.unpack("<19200f", frame)
            z = [complex(i, q) for i, q in zip(iq[::2], iq[1::2])]
            import cmath

            tone = (
                cmath.phase(sum(a.conjugate() * b for a, b in zip(z, z[1:])))
                * 96000
                / (2 * cmath.pi)
            )
            assert abs(tone + 12500) < 1, tone
        print("PCM audio", rate, "Hz, stereo WAV and FLAC IQ verified")

        def rig(*args):
            return sp.check_output(
                [os.getenv("RIGCTL", "rigctl"), "-m", "2", "-r",
                 "127.0.0.1:" + str(port), *args], timeout=8
            ).strip()

        assert rig("f") == b"7042000"
        rig("F", "14054000")
        assert rig("f") == b"14054000"
        now = time.gmtime()
        minute = now.tm_hour * 60 + now.tm_min
        post("options", f"0/{port}/0/0/{minute}:10,{(minute+1)%1440}:10")
        for _ in range(20):
            if rig("f") == b"28042000":
                break
            time.sleep(0.1)
        assert rig("f") == b"28042000"
        print("Hamlib tuning, UTC schedule and WSJT-X heartbeat passed")
    finally:
        rx.terminate()
        rx.wait(timeout=5)
