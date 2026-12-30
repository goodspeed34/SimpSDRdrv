# SimpSDRdrv for SimpSDR V7

Connect one V7 and launch **SimpSDRdrv** (SimpSDRdrv.exe on Windows). The app opens a local WebView, tunes 40 m, bypasses the attenuator and starts receiving. It retries automatically after disconnection. Close other SDR programs first. Keep the PC clock synchronized for digital decoding.

## Stream to SDR++ or SDR Console

Click **Start SpyServer** in the toolbar. On the same computer, choose **SpyServer** in SDR++ or **Airspy (SPY Server)** in SDR Console. Connect to `127.0.0.1` on port `5555` and start reception. Choose Float32 if offered. The status bar shows listening, connected or streaming. Click the status for connection details. The server starts off and accepts one local client at a time.

- The lock segment of the SpyServer button switches tuning ownership without stopping the stream. **Locked** keeps the V7 center frequency under SimpSDRdrv control. Match the client display to the driver's center if the client does not follow updates.
- **Client** hands center tuning to the connected client. Local tuning returns on disconnect or as soon as you select Locked.
- **Stop SpyServer** closes the client connection and listener while reception continues. **Stop decoding** releases the skimmers while keeping the spectrum, waterfall and server available.

The server implements SpyServer 2.0 I/Q streaming at the V7 capture rate in UInt8, Int16, Int24 or Float32. It has no server-side decimation or FFT stream. SDR++ 1.3.2 was tested on Linux with live V7 I/Q. SDR Console has not been tested.

## Connect a logger to the DX cluster

SimpSDRdrv starts a read-only Telnet DX cluster at **127.0.0.1:7300**. Add that host and port to your logger, connect and enter your callsign at the prompt. No password is needed. Live spots start immediately. Click **DX Cluster** in the status bar to see the endpoint, connection count, spot count and latest spot.

- The driver combines CW from background Vail and the open Morse Skimmer window with FT8, FT4 and WSPR. It feeds all connected clients regardless of the selected display or CQ filter. Digital spots identify the transmitting call in directed exchanges and use the UTC slot time. Reports without a recognizable sender are skipped. CW calls are estimates. Repeats within 20 Hz and 10 seconds are combined unless a new CQ is detected.
- **DX Cluster → Connection and settings** changes the spotter ID (default `SIMPSDR`) and TCP port for the session. Changing port or network scope disconnects clients. For a logger on a trusted LAN, enable **Allow connections from other computers** and connect using the receiver computer's IPv4 address. This opens an unencrypted, unauthenticated feed on all IPv4 interfaces. No spot upload, public upstream connection, or remote tuning is enabled.
- Up to 16 clients may log in. `SH/DX 20` returns the 20 newest spots from a 500-spot history. `SET/NODX` pauses live delivery for that client, `SET/DX` resumes it and `BYE` disconnects. Retuning or stopping the listener keeps history. **Skimmer → Clear activity** clears it.
- Keep Morse Skimmer's independent CW-only Telnet server off or assign it a different port. The driver feed works with both decoder windows closed.

## Using the receiver

The main spectrum uses a fixed vertical scale. Select **Scale** to change the upper limit. The blue shading marks the nominal CW range. Green, violet and amber mark FT8, FT4 and WSPR. Point to a trace to read the frequency.

Click **CW** below the waterfall to open Morse Skimmer. **FT8**, **FT4** and **WSPR** share a separate digital results window. Both windows can stay open at once. Closing either leaves the receiver, background decoding and SpyServer running. **Skimmer → Clear activity** clears the current history and resets the open CW session.

### Morse Skimmer

- The native window uses Morse Skimmer 0.5.0 and Vail. Click a trace or bandmap label to read its transcript. Shift-click to pin a frequency through gaps. Click **Unpin frequency** to release it. Drag or scroll the waterfall to pan. **View** includes level, text size and bandmap controls.
- **F2** pauses or resumes the native receiver. **F3** opens Band Scope, **F4** opens Callsigns and **F5** opens Stats. **Ctrl+F** tunes the V7. **QSY** tunes to a selection. When you configure an external CAT radio, the radio receives these tuning commands. The V7 always respects SpyServer tuning ownership.
- Click a marker on the main spectrum to bring up Morse Skimmer centered and pinned on that signal. **Esc** in the main window clears the driver selection. A new selection in the skimmer stays local to that window.
- The linked window receives 48 or 96 kHz stereo I/Q directly from the driver. Its own session starts when opened. The main spectrum's background Vail instance continues independently, so the two can show different histories and callsigns. Callsigns can contain errors. The linked window follows V7 input, rate and center changes. Profiles are separate from the standalone app. Auxiliary radio and logger integrations may require their own software.
- On a Linux host without a graphical display, the browser offers the simpler CW station list and transcript.

### Digital results

- FT8 and FT4 display **Band Activity** and **Rx Frequency** below the audio spectrum and waterfall. Rows show the UTC slot start, integer dB, DT in seconds, audio frequency in Hz, a mode marker (`~` or `+`) and message. Double-click a decode or click the graph to set Rx. The right pane includes signals within 10 Hz and calls to **My Call**. Enter a callsign for red highlighting. Green identifies CQ and QRZ messages. Country names come from the embedded prefix list.
- WSPR uses one pane with UTC, dB, DT, RF frequency in MHz, drift, call, grid and dBm. Enter **My Grid** to display distance in km when a locator is decoded.
- FT8 and FT4 span 0–3000 Hz with 2.5 Hz bins. WSPR spans 1400–1600 Hz with 0.5 Hz bins. Switching in-range modes leaves all decoders running. **Tune** moves the receiver and starts new slots. Up to 900 recent decoder events are retained per tuning. **Erase** clears the visible mode locally.
- These receive displays follow the WSJT-X 3.0 manual examples. The FT engines use ft8_lib. Decoding sensitivity, SNR estimates, highlighting and lookup results can differ from WSJT-X. No transmit or online reporting controls are included in the digital window.

Select a band to restore its primary window. Move or resize the decoder window independently of the receiver.

| Band | Center MHz | FT8 USB MHz | FT4 USB MHz | WSPR USB MHz | Digital modes at startup on this band |
| --- | ---: | ---: | ---: | ---: | --- |
| 40 m | 7.042 | 7.074 | 7.0475 | 7.0386 | All three |
| 20 m | 14.054 | 14.074 | 14.080 | 14.0956 | All three |
| 15 m | 21.054 | 21.074 | 21.140 | 21.0946 | FT8 and WSPR |
| 10 m | 28.042 | 28.074 | 28.180 | 28.1246 | FT8 |

One V7 captures 96 kHz at a time. The 15 m alternate center of 21.114 MHz covers all three digital modes. On 10 m, 28.154 MHz covers FT4 and WSPR together. Coverage is recalculated if a V7 reports 48 kHz. CW reception is limited to the current window. The display suppresses CW fragments below 0 dB SNR and within 40 Hz of DC to limit false text.

**Receiver → Receiver settings** opens a dialog for manual tuning in 1 Hz steps, 0 or 20 dB attenuation, a filter override and LO error correction. Enter positive ppm if the oscillator runs high. The default is zero. Use a measured value for your board. New tuning restores automatic filtering. Settings last until the app closes. Exiting leaves the radio at its last settings.

Press F to tune or Ctrl+, for receiver settings. The View menu controls the waterfall, decoder window and layout reset.

## Oscillator status and recovery

The footer shows the V7 PLL status. After a tune the driver checks for two consecutive good frequency and lock reports before opening audio. During reception it checks every 500 ms. **PLL checking** means a readback was unexpected. Audio continues while the driver checks again every 30 ms. A single transient SYS_INIT flag does not restart the radio.

Five consecutive bad reports trigger **PLL relocking**. The driver mutes the LO, reprograms the clocks, verifies lock, restores the selected filter and attenuator, and resumes capture. SpyServer stays connected during successful recovery, with a brief gap in samples. **Receiver → Relock oscillator** performs the same reset manually. If recovery fails, automatic USB discovery resumes. The PLL indicator reflects firmware status and cannot measure absolute frequency error or I/Q phase.

## Firmware recovery

When no V7 is available, the app looks for a mounted RP2040 USB drive with a matching INFO_UF2.TXT. Mount the drive if the OS does not do this automatically. An RP2040 bootloader cannot identify the attached radio model. Disconnect unrelated boot drives and confirm **Install on my V7** only for a V7. The app writes the included UF2, waits for the board to restart and resumes discovery. Cancel leaves the drive unchanged. If a write fails, check drive access and reconnect the board before retrying.

The embedded v7.uf2 comes from the local SimpSDRfw_v7/build/simpsdr.uf2 bench build, SHA-256 `9df08013600bbb56a4569be3f986c113a34e204ee0f129c38acc82ac3d96f324`. This targets the 2 MiB RP2040-Zero V7 and USB cafe:4015.

## Build and run

Use a recent stable Rust toolchain, GNU Make, C and C++17 compilers, pthreads, gettext, pkg-config and wx-config. Debian/Ubuntu packages include `build-essential gettext pkg-config libwxgtk3.2-dev libboost-dev libgl-dev libcairo2-dev libcurl4-openssl-dev libpulse-dev portaudio19-dev libhidapi-dev libfftw3-dev`. For the Linux WebView use python3-gi and gir1.2-webkit2-4.1. Alternatively install pywebview with a working backend. The default browser opens if the native window is unavailable.

```sh
cargo build --release
./target/release/SimpSDRdrv
```

Distribute only **SimpSDRdrv**. The binary contains all four decoder entry points, the native CW window, firmware, digital interface and country data. The driver starts copies of itself for isolated decoder processes. The plain Cargo executable uses host shared libraries. For a single Linux x86-64 AppImage, install squashfs-tools and run `APPIMAGE_RUNTIME=/path/to/type2-runtime packaging/linux.sh` with an XZ-enabled runtime. Ship `target/dist/SimpSDRdrv`. The package includes wxWidgets, PortAudio, HIDAPI, FFTW and JACK. It expects a compatible Linux desktop with GTK 3, OpenGL, PulseAudio libraries, libcurl and FUSE or AppImage extraction support.

The optional window launcher is embedded in the Rust binary. Browser mode needs no Python. Use --browser to open the browser, --headless to print the loopback URL, or --demo to run a synthetic +12.5 kHz signal without touching any USB device. Stop the browser or headless server with Ctrl+C in its terminal.

Linux tries the V7 USB serial port first, then HID. The account needs access to the serial port or hidraw and the stereo input. On macOS and Windows the control path uses HID. Grant microphone access for the V7 input. For macOS use a native compiler with the libraries on the header and link search paths. For Windows use a native MinGW-w64 GNU Rust environment with pthreads and matching libraries. Only Linux has been tested on hardware. The computer must expose a stereo input containing SimpSDR v7 in its name.

## Implementation and checks

Rust owns discovery, tuning, audio capture, FFT, USB sideband extraction, process supervision, firmware writes and the loopback HTTP server. The HTML client uses Server-Sent Events for status, spectra and text. Digital workers receive 12 kHz mono from overlapping 20 ms Hann windows. Vail receives interleaved float I/Q. The app uses the V7 firmware's current slot order. No per-board I/Q balancing or automatic frequency calibration is applied.

```sh
cargo test --release
cargo clippy --release --all-targets -- -D warnings
node tests/results.cjs
tests/window.sh  # Linux, with Xvfb, xdotool, curl and xauth
(cd target/release && python3 ../../engines/tests/signals.py)
```

Tests include an accelerated two-minute wideband I/Q fixture, separate decoder fixtures, command validation, boot image structure and a temporary boot volume. No test writes to physical firmware.

Decoder adapters, the band plan and test vectors were adapted from the local openskimd project. The adapters use standalone version and number parsing and Windows binary input. See [decoder sources and licenses](engines/vendor/README.md) and [GPL terms](engines/COPYING). The CW fixture runs at 96 kHz.
