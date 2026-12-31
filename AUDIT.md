# SimpSDRdrv review and replay tests

Linux x86-64, 2026-12-31. Review started at a6fe162. This covers the receiver lifecycle, decoder adapters and queues, web and cluster state, local network services, tests and Linux packaging. The recordings and individual station messages stay local.

## Follow-up after receiver and decoder changes

The tables below describe the earlier baseline. The new decoder was checked with the same five recordings and the two-slot comparison command at the end of this document. Totals count distinct payloads per slot. Results on these ten slots do not establish general decoder sensitivity or a false-positive rate.

| Center Hz | Start phase ms | Embedded | Shared | jt9 |
| ---: | ---: | ---: | ---: | ---: |
| 21038000 | 2504 | 36 | 36 | 43 |
| 14040000 | 13152 | 29 | 29 | 34 |
| 21038000 | 9242 | 26 | 26 | 38 |
| 21038000 | 4573 | 18 | 18 | 25 |
| 14038800 | 1000 | 16 | 16 | 25 |
| **Total** | | **125** | **125** | **165** |

The earlier embedded total was 113. With the deeper search, cancellation and drift trials enabled, a separate accelerated 173.50-second replay at 14.040 MHz produced 162 FT8 events and 14 FT4 events, compared with 140 and 14 previously. This whole-recording test counts decode events, including repeated payloads. A separate signal fixture verified rejection of an out-of-span CW station and its lock request.

The Linux package passed the headless browser, desktop and services tests. Independent FFmpeg inspection of stereo WAV and FLAC demo captures found the expected −12.5 kHz carrier in both files. The FLAC integrity check passed. The listening stream measured 650 Hz with a 650 Hz pitch setting. Hamlib rigctl read and set the center. A local UDP listener received the WSJT-X heartbeat. A local Telnet test checked the Aggregator greeting, CW limits and mode filter.

A simulated V7 with isolated device nodes verified a stalled read, red tray state and automatic reconnection. A separate restart restored the tuned center, station options and display data. No test published spots. Official RBN Aggregator interoperability, live NTP offset checks, end-to-end third-party logging software, real hardware calibration, Windows and macOS remain unverified for this revision.

## Earlier findings

- **High, fixed.** A crowded 20-second IQ segment took 26.7 seconds to process with a fixed Vail search budget. Live CW now measures processing time excluding input waits and adjusts search depth every 16 frames. A first attempt still ran 1.45 seconds late over a minute. The 128 frequency slices each reserved extra work for new channels. Scaling that reserve too brought the same minute within the test deadline. Reduced search depth can miss weak stations on an overloaded machine.
- **High, fixed.** One stalled worker previously reset every decoder and interrupted long digital slots. Each mode now owns its result queue. The receiver delivers each block to the other modes and replaces the failed worker alone. A failed replacement launch still falls back to rebuilding the group. Killing CW and then FT8 in the packaged demo confirmed that only the affected PID changed each time. The new CW worker acknowledged the original pin.
- **Medium, fixed.** Reused track IDs could append text to a stale transcript or show an obsolete pin after a same-frequency restart. A new receiver session now expires the previous replay even at identical settings. A CW-only reset removes just CW history, clears partial cluster words and resets connected HTML views.
- **Medium, fixed.** Idle SSE subscriptions could persist after disconnect until new data arrived. The server unregisters them on stream exit, limits simultaneous HTTP handlers to 64 and binds the requested HTTP port before starting radio discovery or the cluster. Tested failed initial writes and startup on an occupied port.
- **Open, FT8 sensitivity.** On identical independently filtered PCM for ten slots, the embedded decoder recovered **113** distinct per-slot payloads. All 113 appeared in WSJT-X's jt9 output, which contained **165**. A trial increasing candidate count and iterations produced no additional matches and was discarded. These counts measure agreement on a small sample. The recordings have no authoritative message list.
- **Open, spot quality and delivery.** CW identification uses a callsign pattern and can accept noise or an addressed station. A candidate is not a verified transmitter. Cluster forwarding uses a bounded nonblocking channel, so overload can lose events. The optional LAN feed is unauthenticated and unencrypted. The default listeners are loopback only.

## Recorded IQ

Four 16-bit stereo WAVs at 96 kHz and one 24-bit stereo WAV at 78,125 Hz. FFmpeg converted both channels to float at 96 kHz. The lower-rate capture retains its original RF bandwidth. File timestamps supplied the offset into a 15-second slot. The test discarded leading partial slots, fed complete 10 ms IQ blocks into the Rust channelizer and drained the embedded workers at EOF. Digital workers used aligned offline slots. CW covered the first aligned minute of each recording, with real-time pacing enabled for that minute. The rest ran accelerated.

| RF center Hz | Start phase ms | IQ seconds fed | FT8 messages | FT4 messages | FT8 spot candidates |
|---:|---:|---:|---:|---:|---:|
| 21038000 | 2504 | 432.37 | 439 | — | 436 |
| 14040000 | 13152 | 173.50 | 140 | 14 | 136 |
| 21038000 | 9242 | 745.16 | 588 | — | 558 |
| 21038000 | 4573 | 1850.94 | 1393 | — | 1347 |
| 14038800 | 1000 | 646.00 | 298 | — | 298 |
| **Total** | | **3847.97** | **2858** | **14** | **2775** |

All five paced runs passed. Maximum input lateness was 0.79 ms. The five minutes produced 3,663 CW text fragments and 578 callsign candidates before duplicate suppression. The busiest minute accounted for 546 candidates, so station verification remains important. Adaptive search can change those counts between runs.

Only the 14.040 MHz recording covers the FT4 dial. All 14 messages yielded spot candidates. WSPR was outside every recorded passband. Candidate counts precede network delivery. CW text fragments are variable-length events and cannot be compared to complete digital messages. No recorded signal was transmitted or posted to a public cluster.

## Checks and limits

- Release Rust tests, formatting, strict Clippy and JavaScript result formatting passed. The 25 passing Rust test invocations include repeated DSP checks in integration targets. The optional replay runs separately.
- Known-symbol fixtures recovered CW, FT8, FT4 and WSPR. The two-minute wideband fixture checked simultaneous channel extraction. AddressSanitizer and UndefinedBehaviorSanitizer reported no errors on synthetic decoder fixtures in a separate C build.
- The Linux AppImage ran from an otherwise empty folder. Headless Chromium verified the waterfall, lock across multiple views, synthetic transcript rendering, mode switching and unchanged worker PIDs. Local Telnet checked login, history commands, retuning, skimmer toggling and server reconfiguration. SpyServer tests used a local protocol peer.
- No V7 was attached. PLL and bootloader checks used simulated responses, UF2 structure checks and a temporary volume. Physical tuning, USB timing, live UTC alignment, firmware installation, 48 kHz capture, SDR++ and SDR Console interoperability, macOS and Windows remain unverified in this run. No exhaustive review of third-party source or dependency advisory scan was performed.

## Reproduction

Run the standard checks in README first. Set IQ to a local stereo WAV and use the table above for CENTER and PHASE_MS. Set DIAL to 14074000 or 21074000 as appropriate. The optional reference comparison uses NumPy, SciPy, FFmpeg and jt9. It mixes to the dial, isolates the USB audio with a complex FIR and compares normalized message text from two complete slots.

```sh
export IQ="/path/to/recording.wav" CENTER=14040000 PHASE_MS=13152 DIAL=14074000
SIMP_CW_REALTIME=1 PACE_CW=1 EXPECT_FT8=1 cargo test --release --test recordings -- --ignored --nocapture replay
python3 tests/compare_ft8.py
```

The replay defaults to 60 seconds of CW. Set CW_SECONDS to change that duration. Omit PACE_CW for accelerated playback. The paced check measures input scheduling delay with bounded blocking test queues and fails above 100 ms. It cannot measure physical audio buffer overruns. The harness targets FT8 captures without WSPR coverage.
