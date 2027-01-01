#!/usr/bin/env python3
"""Recover known messages from generated PCM and wideband IQ."""
from array import array
import math
import os
from pathlib import Path
import subprocess
import tempfile
import re
import sys

tones = Path(__file__).with_name('tones.txt').read_text().split()
modes = os.environ.get('SKIM_TEST_MODES', 'ft8 ft4 wspr cw').split()


def run(mode, samples, side='usb', rate=12000, framed=False, span=None):
    iq = mode == 'cw'
    name = 'morsedec' if iq else mode + 'dec'
    cmd = ['./SimpSDRdrv', '--decoder', mode.upper()]
    cmd += ['--snr', '0'] if iq else ['--aligned']
    env = dict(os.environ, SKIM_RECEIVER='rx0', SKIM_CENTER_HZ='14000000',
               SKIM_FORMAT='cf32' if iq else 's16le', SKIM_STREAM='iq' if iq else 'af',
               SKIM_SAMPLE_RATE=str(rate), SKIM_SIDEBAND=side)
    if span:
        env.update(SIMP_CW_LOW=str(span[0]), SIMP_CW_HIGH=str(span[1]))
    if sys.byteorder != 'little':
        samples.byteswap()
    data = samples.tobytes()
    if framed:
        env['SIMP_CW_PIN'] = '1'
        size = rate // 100 * 8
        def target(block):
            if 300 <= block < 800:
                return 13996500
            if 800 <= block < 1300:
                return 14002800
            return 0
        data = b"".join(target(i // size).to_bytes(4, 'little') + data[i:i+size]
                        for i in range(0, len(data), size))
    result = subprocess.run(cmd, input=data, env=env,
                            capture_output=True, check=True, timeout=90)
    if sys.byteorder != 'little':
        samples.byteswap()
    assert b'runtime error:' not in result.stderr, result.stderr
    lines = result.stdout.decode().splitlines()
    assert lines.pop(0) == f'HELLO|1|{name}|{mode.upper()}'
    return lines


def digital(mode):
    index, count, symbol, start = {
        'ft8': (0, 180000, 1920, 6000), 'ft4': (1, 90000, 576, 6000),
        'wspr': (4, 1440000, 8192, 12000)}[mode]
    signals = [(1500, 'K1ABC FN42 37')] if mode == 'wspr' else [
        (1000, 'CQ K1ABC FN42'), (1800, 'CQ W9XYZ EN50')]
    samples = array('h', [0])*count
    assert not run(mode, samples)
    for freq, text in signals:
        at, angle = start, 0
        for digit in tones[index]:
            offset = int(digit) - (1.5 if mode == 'wspr' else 0)
            increment = 2 * math.pi * (freq/12000 + offset/symbol)
            for _ in range(symbol):
                samples[at] += round(6000 * math.sin(angle))
                at += 1
                angle += increment
        index += 2
    for side in (['usb', 'lsb'] if mode == 'ft8' else ['usb']):
        reports = run(mode, samples, side)
        print(mode, side, reports)
        for freq, text in signals:
            hz = 14000000 + (freq if side == 'usb' else -freq)
            assert any(row[0] == 'MSG' and abs(int(row[1])-hz) <= 10 and
                       math.isfinite(float(row[2])) and row[4] == text
                       for row in (s.split('|') for s in reports)), (reports, text)


for mode in modes:
    if mode != 'cw':
        digital(mode)


def cw():
    code = dict(zip('CQDEK1ABW9XYZ',
                    '-.-. --.- -.. . -.- .---- .- -... .-- ----. -..- -.-- --..'.split()))
    rate = 96000
    samples = array('f', [0]) * (2 * 18 * rate)
    signals = [(-3500, 'K1ABC'), (2800, 'W9XYZ')]
    for hz, call in signals:
        text = 'CQ CQ DE ' + call + ' ' + call + ' K'
        keyed = '0000000'.join('000'.join('0'.join(
            '1' if x == '.' else '111' for x in code[letter])
            for letter in word) for word in text.split())
        pos = rate
        dot = int(.06*rate)
        for key in keyed:
            for j in range(dot):
                if key == '1':
                    angle = 2 * math.pi * hz * pos / rate
                    samples[2*pos] += .2 * math.cos(angle)
                    samples[2*pos+1] += .2 * math.sin(angle)
                pos += 1
    framed = run('cw', samples, rate=rate, framed=True)
    assert [r for r in framed if r.startswith("PIN|")] == [
        "PIN|13996500", "PIN|14002800", "PIN|0"]
    for offset, call in signals:
        assert call in ''.join(r.split('|')[-1] for r in framed if r.startswith('TEXT|') and
                               abs(int(r.split('|')[2]) - 14000000 - offset) < 15), framed
        assert any(r.startswith('WORDS|') and
                   abs(int(r.split('|')[2]) - 14000000 - offset) < 15 and
                   f'G1CQ G1CQ G1DE C1{call} C1{call} ' in r for r in framed), framed
    # Replay the same two calls through an unaligned, restricted Vail grid.
    limited = run('cw', samples, rate=rate, framed=True, span=(14000000, 14006000))
    rows = [r.split('|') for r in limited if r.startswith('TEXT|')]
    assert all(14000000 <= int(r[2]) < 14006000 for r in rows), limited
    assert 'W9XYZ' in ''.join(r[5] for r in rows if abs(int(r[2])-14002800) < 15), limited
    assert [r for r in limited if r.startswith('PIN|')] == ['PIN|14002800', 'PIN|0']
    channels = {}
    for row in run('cw', samples, rate=rate):
        fields = row.split('|')
        if fields[0] == 'TEXT':
            channel = fields[1]
            freq, text = channels.get(channel, (int(fields[2]), ''))
            channels[channel] = freq, text + fields[5]
    print('cw', channels)
    for hz, call in signals:
        assert any(abs(freq-14000000-hz) < 15 and call in text for freq, text in channels.values())


if 'cw' in modes:
    cw()
