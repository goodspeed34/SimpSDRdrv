# SimpSDRdrv for SimpSDR V7

Connect one V7 and launch **SimpSDRdrv** (SimpSDRdrv.exe on Windows). The app opens a local WebView, tunes 40 m, bypasses the attenuator and starts receiving. It retries automatically after disconnection. Close other SDR programs first. Keep the PC clock synchronized for digital decoding.

## Stream to SDR++ or SDR Console

Click **Start SpyServer** in the toolbar. On the same computer, choose **SpyServer** in SDR++ or **Airspy (SPY Server)** in SDR Console. Connect to `127.0.0.1` on port `5555` and start reception. Choose Float32 if offered. The status bar shows listening, connected or streaming. Click the status for connection details. The server starts off and accepts one local client at a time.

- **Driver locked** keeps the V7 center frequency under SimpSDRdrv control. Match the client display to the driver's center if the client does not follow updates.
- **SpyServer client** hands center tuning to the connected client. Local tuning returns on disconnect or as soon as you select Driver locked.
- **Stop SpyServer** closes the client connection and listener while reception continues. **Stop decoding** releases the skimmers while keeping the spectrum, waterfall and server available.

The server implements SpyServer 2.0 I/Q streaming at the V7 capture rate in UInt8, Int16, Int24 or Float32. It has no server-side decimation or FFT stream. SDR++ 1.3.2 was tested on Linux with live V7 I/Q. SDR Console has not been tested.

## Using the receiver

The upper display shows relative signal level in dBFS and a waterfall. Point at a trace to read its frequency. Vail follows simultaneous CW signals across the passband. The digital activity log lists receive time in UTC, mode, SNR, timing offset in seconds, absolute frequency and message. These are local receive results. Nothing is uploaded.

Select a band to retune. Green modes are running. A **Tune** button moves the receiver to a signal window outside the current passband. Selecting the band again restores its primary window. Retuning starts new decoder slots. Allow a complete slot for digital decoding.

| Band | Center MHz | FT8 USB MHz | FT4 USB MHz | WSPR USB MHz | Digital modes at startup on this band |
| --- | ---: | ---: | ---: | ---: | --- |
| 40 m | 7.042 | 7.074 | 7.0475 | 7.0386 | All three |
| 20 m | 14.054 | 14.074 | 14.080 | 14.0956 | All three |
| 15 m | 21.054 | 21.074 | 21.140 | 21.0946 | FT8 and WSPR |
| 10 m | 28.042 | 28.074 | 28.180 | 28.1246 | FT8 |

One V7 captures 96 kHz at a time. The 15 m alternate center of 21.114 MHz covers all three digital modes. On 10 m, 28.154 MHz covers FT4 and WSPR together. Coverage is recalculated if a V7 reports 48 kHz. CW reception is limited to the current window. The display suppresses CW fragments below 0 dB SNR and within 40 Hz of DC to limit false text.

**Receiver → Receiver settings** opens a dialog for manual tuning in 1 Hz steps, 0 or 20 dB attenuation, a filter override and LO error correction. Enter positive ppm if the oscillator runs high. The default is zero. Use a measured value for your board. New tuning restores automatic filtering. Settings last until the app closes. Exiting leaves the radio at its last settings.

Press F to tune or Ctrl+, for receiver settings. Drag the divider to resize the decoder panels. The View menu controls the waterfall, decoder panels and layout reset.

## Firmware recovery

When no V7 is available, the app looks for a mounted RP2040 USB drive with a matching INFO_UF2.TXT. Mount the drive if the OS does not do this automatically. An RP2040 bootloader cannot identify the attached radio model. Disconnect unrelated boot drives and confirm **Install on my V7** only for a V7. The app writes the included UF2, waits for the board to restart and resumes discovery. Cancel leaves the drive unchanged. If a write fails, check drive access and reconnect the board before retrying.

The embedded v7.uf2 comes from the local SimpSDRfw_v7/build/simpsdr.uf2 bench build, SHA-256 `9df08013600bbb56a4569be3f986c113a34e204ee0f129c38acc82ac3d96f324`. This targets the 2 MiB RP2040-Zero V7 and USB cafe:4015.

## Build and run

Use a recent stable Rust toolchain, a GNU-compatible C compiler with pthreads, PortAudio, HIDAPI and single-precision FFTW. On Debian or Ubuntu the native packages include build-essential, portaudio19-dev, libhidapi-dev and libfftw3-dev. For the Linux WebView use python3-gi and gir1.2-webkit2-4.1. Alternatively install pywebview with a working backend. The default browser opens if the native window is unavailable.

```sh
cargo build --release
./target/release/SimpSDRdrv
```

Keep morsedec, ft8dec, ft4dec and wsprdec beside SimpSDRdrv. Cargo builds the four native helpers during a native build. Use the build directory directly. The optional window launcher is embedded in the Rust binary. Browser mode needs no Python. Use --browser to open the browser, --headless to print the loopback URL, or --demo to run a synthetic +12.5 kHz signal without touching any USB device. Stop the browser or headless server with Ctrl+C in its terminal.

Linux tries the V7 USB serial port first, then HID. The account needs access to the serial port or hidraw and the stereo input. On macOS and Windows the control path uses HID. Grant microphone access for the V7 input. For macOS use a native compiler with the libraries on the header and link search paths. For Windows use a native MinGW-w64 GNU Rust environment with pthreads and matching libraries. Only Linux has been tested on hardware. The computer must expose a stereo input containing SimpSDR v7 in its name.

## Implementation and checks

Rust owns discovery, tuning, audio capture, FFT, USB sideband extraction, process supervision, firmware writes and the loopback HTTP server. The HTML client uses Server-Sent Events for status, spectra and text. Digital workers receive 12 kHz mono from overlapping 20 ms Hann windows. Vail receives interleaved float I/Q. The app uses the V7 firmware's current slot order. No per-board I/Q balancing or automatic frequency calibration is applied.

```sh
cargo test --release
cargo clippy --all-targets -- -D warnings
(cd target/release && python3 ../../engines/tests/signals.py)
```

Tests include an accelerated two-minute wideband I/Q fixture, separate decoder fixtures, command validation, boot image structure and a temporary boot volume. No test writes to physical firmware.

Decoder adapters, the band plan and test vectors were adapted from the local openskimd project. The adapters use standalone version and number parsing and Windows binary input. See [decoder sources and licenses](engines/vendor/README.md) and [GPL terms](engines/COPYING). The CW fixture runs at 96 kHz.
