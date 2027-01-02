# SimpSDRdrv for SimpSDR V7

Connect one V7 and launch **SimpSDRdrv** (SimpSDRdrv.exe on Windows). The receiver opens in a desktop WebView. You can also open the printed URL in a browser. On first launch the driver tunes 40 m and bypasses the attenuator. Later launches restore the saved receiver settings. Reception starts even with no browser open. It retries automatically after disconnection. Close other SDR programs first. Keep the PC clock synchronized for digital decoding.

If a USB unplug leaves the audio backend stuck, the driver stops the capture process after 750 ms without a complete block during reception. Initial audio startup has a five-second deadline. The tray turns red, receiver controls switch off, and device discovery resumes. Connect the V7 again to resume reception automatically.

Only one driver instance runs per user. A second launch warns you and exits, even with a different `--port`. The original receiver keeps running. Use **Show receiver** in the tray or open the existing URL in another browser tab. In headless mode the warning goes to standard error and the second launch exits with status 1. The operating system releases the lock on exit or crash.

## Desktop and tray

On a desktop, launch without flags. The receiver and the separate decoder WebView use the same HTML and SSE as the browser. All windows share one receiver and one set of decoders.

- A **green circle** indicates a V7 delivering live samples. **Red** indicates scanning, bootloader mode, a disconnected device or demo mode. The tray menu also shows a text status.
- Open the tray menu to show the receiver, start or stop SpyServer, change tuning ownership, start or stop decoding, or quit. Controls follow changes made in the browser and become available when reception starts.
- Closing the receiver hides it when a tray is available. **Show receiver** restores it. **Quit SimpSDRdrv** stops the driver. Closing a decoder window leaves decoding running.
- Linux desktop mode uses GTK 3 and WebKitGTK 4.1 at runtime. Install the Ayatana AppIndicator GTK 3 library and enable tray support in your desktop panel. A legacy GTK status icon is used if the indicator library is missing. Without a tray host, closing the main window exits. Without a display or WebKitGTK the HTTP server stays available at the printed URL. Windows uses WebView2 and macOS uses WKWebView.

## Headless operation

Use `--headless` to skip the WebView and tray entirely. The HTML interface and Server-Sent Events (SSE) work without a display or desktop session. By default the server selects a free loopback port. Use a fixed port for a service or an SSH tunnel.

```sh
./SimpSDRdrv --headless --port 8080
```

Open `http://127.0.0.1:8080/`. To use a different computer, run `ssh -N -L 8080:127.0.0.1:8080 user@receiver` there and open the same URL on that computer. The receiver controls stay on loopback. Use `--browser` for an external browser instead of the desktop window and tray. If both options are given, `--headless` wins. Use `--demo` for a synthetic tone 12.5 kHz below center without accessing USB. Ctrl+C stops the server.

## Record raw IQ

Select **WAV** or **FLAC** by the spectrum and click **● IQ**. The elapsed time replaces the button label. Click the button again to stop and finalize. **Receiver → Receiver health** shows the filename. Files go to **SimpSDRdrv/Recordings** in the receiver account's home directory. Set the environment variable `SIMPSDR_RECORDINGS` before launching to change the destination. With a remote browser, files stay on the receiver computer.

- WAV preserves stereo 32-bit floating-point samples. Allow about 46 MB/min at 96 kHz or 23 MB/min at 48 kHz.
- FLAC stores signed 24-bit PCM. The conversion rounds the incoming float samples and clips to full scale. Compression is lossless for those integer samples. File size depends on the signal.
- Both formats store I first and Q second, at the original sample rate, before either IQ correction stage. Filenames contain UTC start time and center in Hz. A retune or receiver reconfiguration opens a fresh file. Long recordings split after about 2 GB of uncompressed float data per segment. Check free space before unattended use.
- Recording stops on disconnect or if the disk falls behind. Stop recording before killing the process or shutting down the computer. An abrupt exit can leave an incomplete last segment. Recording never starts automatically on launch. There is no playback mode.

## Station, timing and receiver health

Open **Receiver → Station and schedule**. Settings apply to the shared receiver and are saved on the receiver computer.

- **Calibrated IQ correction** is on by default, including when loading older settings. Live reception uses the V7 bridge profile measured on board `5055207930C2AA9C` to suppress mirror signals before display, listening, decoding and SpyServer. It adds 512 samples of delay. Results can vary on other boards and outside measured bands. At 48 kS/s the driver uses the same profile at the corresponding frequency offsets. Demo mode skips the hardware profile.
- **Automatic IQ balance** optionally estimates gain and quadrature mismatch over time after calibration. It defaults to off. Clear both boxes for an untouched live stream.
- To estimate oscillator error, enter the frequency in Hz of a stable, known reference carrier inside the capture window. Start within 50 Hz of the expected frequency. A coherent nearby signal is required. Check the measured error before selecting **Apply correction**, which retunes the receiver. An unrelated carrier or a drifting transmitter can bias this measurement.
- Enter daily UTC times and bands such as `00:00 40, 06:30 20, 15:00 15, 18:30 10`. Each entry selects the primary center during that minute, unless a SpyServer client owns tuning. Clear the field and save to disable. A band switch interrupts ongoing digital slots.
- **Health** shows input overflow events, peak queued decoder blocks over the last update period, worker restarts, PLL relocks and connected viewers. An overflow counts one capture warning. The hardware does not supply an exact count of missing samples. Counters restart on USB reconnection. The diagnostic log rotates at about 500 KB with one previous copy.
- **Check UTC** makes a one-time request to pool.ntp.org and warns about absolute offsets above 500 ms. It never sets the operating system clock. A blocked UDP port 123 can prevent the measurement.

Settings and logs live under `SimpSDRdrv` in the user's configuration directory (`~/.config` or XDG_CONFIG_HOME on Linux, Application Support on macOS, APPDATA on Windows). Display choices persist across browser ports. Demo mode does not change saved settings. Public reporting, the Aggregator feed, LAN sharing and SpyServer need explicit activation each launch. SpyServer start and tuning ownership choices survive a USB reconnect during the same run.

## Local logging software

In **Station and schedule**, enter a port to enable each interface, or clear it to disable. Both use IPv4 loopback. These settings persist and local programs can access the enabled ports.

- **Hamlib TCP** accepts the receive-side subset of the [rigctld protocol](https://hamlib.sourceforge.net/html/rigctld.1.html) for the receiver center. Try port 4532 and `rigctl -m 2 -r 127.0.0.1:4532 f`. Use `F 14054000` to change center. The server also reports VFO A, USB, the 3000 Hz digital passband and PTT off. It rejects retuning under SpyServer client control. It cannot transmit.
- **WSJT-X UDP** sends [schema 2](https://github.com/WSJTX/wsjtx/blob/master/Network/NetworkMessage.hpp) heartbeat, status, Decode and WSPRDecode packets to a local logging program, typically on port 2237. Each active digital mode has its own ID. This is outbound only. Use a different destination if another application already occupies the logger's port.

## Stream to SDR++ or SDR Console

Click **Start SpyServer** in the toolbar. On the same computer, choose **SpyServer** in SDR++ or **Airspy (SPY Server)** in SDR Console. Connect to `127.0.0.1` on port `5555` and start reception. Choose Float32 if offered. The status bar shows listening, connected or streaming. Click the status for connection details. The server starts off and accepts one local client at a time.

- The lock segment of the SpyServer button switches tuning ownership without stopping the stream. **Locked** keeps the V7 center frequency under SimpSDRdrv control. Match the client display to the driver's center if the client does not follow updates.
- **Client** hands center tuning to the connected client. Local tuning returns on disconnect or as soon as you select Locked.
- **Stop SpyServer** closes the client connection and listener while reception continues. **Stop decoding** releases the skimmers while keeping the spectrum, waterfall and server available.

The server implements SpyServer 2.0 I/Q streaming at the V7 capture rate in UInt8, Int16, Int24 or Float32. It has no server-side decimation or FFT stream. SDR++ 1.3.2 was tested on Linux with live V7 I/Q. SDR Console has not been tested.

## Connect a logger to the DX cluster

SimpSDRdrv starts a read-only Telnet DX cluster at **127.0.0.1:7300**. Add that host and port to your logger, connect and enter your callsign at the prompt. No password is needed. Live spots start immediately. Click **DX Cluster** in the status bar to see the endpoint, connection count, spot count and latest spot.

- The driver combines the shared Vail CW stream with FT8, FT4 and WSPR. It feeds all connected clients regardless of the selected display or CQ filter. Digital spots identify the transmitting call in directed exchanges and use the UTC slot time. Reports without a recognizable sender are skipped. CW spots use the shared validation settings. By default only CW CQ spots reach Telnet clients. Repeats within 100 Hz are suppressed for five minutes, with an exception for an upgrade to CQ.
- **DX Cluster → Connection and settings** changes the spotter ID (default `SIMPSDR`) and TCP port for the session. Changing port or network scope disconnects clients. For a logger on a trusted LAN, enable **Allow connections from other computers** and connect using the receiver computer's IPv4 address. This opens an unencrypted, unauthenticated feed on all IPv4 interfaces. Public reporting has its own switches. Telnet clients cannot tune or submit spots.
- Up to 16 clients may log in. `SH/DX 20` returns the 20 newest spots from a 500-spot history. `SET/NODX` pauses live delivery for that client, `SET/DX` resumes it and `BYE` disconnects. Retuning or stopping the listener keeps history. **Skimmer → Clear activity** clears it.
- The feed works with all browser windows closed.

## Report spots online

Open **DX Cluster → Spot reporting…**. Enter your receiver callsign and four- or six-character Maidenhead locator. Check either service or both and click **Apply**. These settings are shared by all browser windows for this driver session. Both services start off. Demo mode blocks public uploads.

- **PSK Reporter** receives FT8, FT4 and CW via [IPFIX over UDP](https://pskreporter.info/pskdev.html) on port 4739. CW reporting requires a validated call with two clear copies and CQ or DE evidence, or repeated validated detections within 90 seconds and 20 Hz with that evidence. Each sender is reported at most once per band per five minutes. Packets go out every five minutes or when full. The sent count tracks local UDP sends. There is no delivery acknowledgment.
- **WSPRnet** receives standard WSPR spots with callsign, locator and power over HTTPS using the [WSJT-X report fields](https://github.com/WSJTX/wsjtx/blob/master/Network/wsprnet.cpp). The dialog counts positive server confirmations. Each station is submitted once per two-minute slot.
- Reports disclose the receiving callsign and locator as well as decoded station data. Uploads continue with all browser windows closed and the Telnet listener stopped. Only new spots are eligible. **Stop all reporting** clears the session settings. Changing settings or exiting discards queued reports and resets counters. An upload in progress may finish. Check the dialog for dropped or failed reports.

## Using the receiver

Drag **Low** and **High** to set the spectrum limits and waterfall colors in dBFS. **Auto** fits both limits once to recent signal levels and holds them steady. It becomes available when samples arrive. The receiver and each decoder mode keep independent settings that are saved when adjusted. In CW, Auto uses the visible frequency span. The blue shading marks the nominal CW range. Green, violet and amber mark FT8, FT4 and WSPR. Point to a trace to read the frequency.

Click **CW**, **FT8**, **FT4** or **WSPR** to open a separate browser window. You can also open `/#decoder-CW` directly, replacing CW with the desired mode. Closing a page leaves reception, decoding and enabled network services running.

### CW skimmer

One Vail worker decodes only the blue CW span within the captured passband. The limits are 7.000–7.040, 14.000–14.060, 21.000–21.060 and 28.000–28.070 MHz, with the upper edge excluded. When the receiver misses that span, Vail stops and **Tune CW** returns to the band's primary center. The receiver page, CW pages and DX cluster share the same calls and one frequency lock. New pages replay up to 900 recent events for the current tuning. Changing the lock in any page changes it for everyone. **Skimmer → Clear activity** resets the shared history and lock.

- Click a trace or station label to lock and read its transcript. Shift-click to pin the exact frequency. Press **Esc** to unpin. Click inside the transcript to pause scrolling while reading.
- The waterfall shows frequency vertically and time horizontally. Drag or scroll to pan. Click the band scope to move within the CW span. **Full CW span** shows the entire portion being decoded. Span, colors and transcript font are local display settings.
- **F2** toggles decoding for all modes. **F3** toggles the scope, **F4** lists stations and **F5** opens statistics. **Ctrl+F** tunes the V7. **QSY** tunes to the selected station if the driver owns tuning.

#### CW callsign validation

Open **CW → Settings → Callsign validation**. One validator serves the receiver, decoder windows, DX cluster and RBN feed, including in headless mode. The transcript keeps unverified text. Labels require a complete Vail callsign word and a plausible callsign. A single weak character disqualifies that copy. Counts come from the current decoder channel, so adjacent carriers, repeated snapshots and old tunings cannot contribute extra copies.

| Level | Clear copies for a listed call | Clear copies for an unlisted call |
| --- | --- | --- |
| Minimal | 1 | 1 |
| Normal (default) | 1 | 2 |
| Aggressive | 1 | 3 |
| Paranoid | 2 | Never |

**Update SCP** fetches the Super Check Partial list on demand. **Import list** adds a local SCP or text file with one call per line, or a binary MASTER.DTA file (16 MiB maximum). A new import replaces the previous import. The driver also reads Master.dta in its settings directory. On Linux, it uses Morse Skimmer’s local SuperCheckPartial.scp when no driver copy exists. The count shows unique entries. Portable calls require an exact match including the slash. With no database, every call is unlisted.

**Infer CQ from contest exchanges** enables contextual CQ detection. It starts off. The CW CQ-only setting affects Telnet feeds independently of the display and PSK Reporter. Applying changes updates active labels without submitting historical spots. Demo mode keeps validation settings and imports in memory and disables downloads.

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

**Receiver → Receiver settings** opens a dialog for manual tuning in 1 Hz steps, 0 or 20 dB attenuation, a filter override and LO error correction. Enter positive ppm if the oscillator runs high. The default is zero. Use a measured value for your board. New tuning restores automatic filtering. The driver saves the last successful center, filter, attenuator, calibration and decoding switch. Exiting leaves the radio at its last settings.

Press F to tune or Ctrl+, for receiver settings. The View menu controls the waterfall, decoder window and layout reset.

Choose **Language → Follow system** (the default), **English** or **简体中文**. Follow system uses the browser or desktop WebView locale and falls back to English for unsupported languages. Changes apply to all open receiver and decoder windows. The receiver saves the choice across restarts except in demo mode.

## Spectrum, listening and decode tools

- Scroll over the spectrum or waterfall to zoom around the pointer. Drag to pan. Click the zoom factor or double-click the plot to restore the full bandwidth. Above 4× the display requests the 10 Hz FFT. **Peak** holds maxima until turned off or retuned. **View → Spectrum and waterfall** controls trace averaging, scroll speed, palette, highlight rules and optional click tuning. A center change affects every connected user.
- In the CW window, click a station and choose **Listen**. Use the volume slider and **Settings** for pitch, filter bandwidth and automatic listening. **Zero beat** searches within 80 Hz of the selected frequency. Shift-click bypasses automatic peak selection. Listen uses a 12 kHz mono PCM stream and Web Audio over the same local server. Remote listeners can use the SSH tunnel above. Up to eight streams share the selected carrier and Vail session.
- **Callsigns** shows country, continent, CQ zone and the number of clear copies. A master tag indicates a database match. CW settings control validation and how long inactive markers fade. Highlight lists use comma-separated calls, prefixes ending in * and country names. Main and CW windows have separate highlight lists.
- **Hide repeats** filters matching digital messages in the same 10 Hz frequency bucket. **Statistics** counts retained messages by mode and UTC slot. **ADIF** downloads identifiable senders for the selected mode as shortwave-listener records. The file can include repeats even when hidden. No contacts or transmissions are implied.
- FT8 and FT4 use ft8_lib with a wider search, a second pass after subtracting decoded tone tracks, and linear drift trials in both directions. The trials cover ±6 Hz per FT8 slot and ±12 Hz per FT4 slot. These are discrete hypotheses. Sensitivity varies with the recording and CPU.

## Cluster history and Reverse Beacon Network

**DX Cluster → Spot history** lists up to 500 recent spots. Filter by mode or text, refresh, inspect logged-in clients and disconnect by callsign. A Telnet client can use `SET/FILTER CW`, `SET/FILTER FT8`, `SET/FILTER FT4`, `SET/FILTER WSPR` or `CLEAR/FILTER` for its live and historical feed.

The same dialog has a separate, optional CW Telnet feed for [RBN Aggregator](https://data.reversebeacon.net/downloads/aggregator/Using%20Aggregator%2010.pdf). Enter your station callsign and Maidenhead grid and click **Start feed**. Connect Aggregator to 127.0.0.1 port 7301 as a secondary skimmer. The greeting discloses the configured identity to local clients. The feed answers `SKIMMER/SETT` with the active validation level, CQ filter and CW limits, sends live CW spots only and stays off in demo mode. Configure forwarding in Aggregator. Test locally before enabling public uploads. This interface was tested with a local Telnet client. Official Aggregator compatibility and RBN acceptance remain unverified.

## Oscillator status and recovery

The footer shows the V7 PLL status. After a tune the driver checks for two consecutive good frequency and lock reports before opening audio. During reception it checks every 500 ms. **PLL checking** means a readback was unexpected. Audio continues while the driver checks again every 30 ms. A single transient SYS_INIT flag does not restart the radio.

Five consecutive bad reports trigger **PLL relocking**. The driver mutes the LO, reprograms the clocks, verifies lock, restores the selected filter and attenuator, and resumes capture. SpyServer stays connected during successful recovery, with a brief gap in samples. **Receiver → Relock oscillator** performs the same reset manually. If recovery fails, automatic USB discovery resumes. The PLL indicator reflects firmware status and cannot measure absolute frequency error or I/Q phase.

## Firmware recovery

When no V7 is available, the app looks for a mounted RP2040 USB drive with a matching INFO_UF2.TXT. Mount the drive if the OS does not do this automatically. An RP2040 bootloader cannot identify the attached radio model. Disconnect unrelated boot drives and confirm **Install on my V7** only for a V7. The app writes the included UF2, waits for the board to restart and resumes discovery. Cancel leaves the drive unchanged. If a write fails, check drive access and reconnect the board before retrying.

The embedded v7.uf2 comes from the local SimpSDRfw_v7/build/simpsdr.uf2 bench build, SHA-256 `9df08013600bbb56a4569be3f986c113a34e204ee0f129c38acc82ac3d96f324`. This targets the 2 MiB RP2040-Zero V7 and USB cafe:4015.

## Windows x64

Extract the Windows ZIP into a writable folder and launch **SimpSDRdrv.exe**. Keep **WebView2Loader.dll** beside it. These are the only two files in the ZIP. Desktop mode requires the Microsoft Edge WebView2 Runtime. Enable microphone access for desktop apps. The V7 appears as **SimpSDR Control** on HID and **IQ Capture** on WASAPI, sometimes with a localized microphone label and port number. Use stereo at the board's sample rate. No COM port selection or USB driver replacement is required.

To build, install Rustup and MSYS2. Install native dependencies in the MSYS2 UCRT64 shell.

```sh
pacman -S --needed make mingw-w64-ucrt-x86_64-{gcc,pkgconf,flac,hidapi,portaudio}
```

Run these commands from the repository root in PowerShell. The script accepts `-Msys` for a nondefault MSYS2 location and leaves the default Rust toolchain unchanged.

```powershell
rustup toolchain install stable-gnu --profile minimal --component clippy,rustfmt
.\packaging\windows.ps1
.\target\dist\SimpSDRdrv\SimpSDRdrv.exe
```

Quit from the tray before testing. The Cargo checks work without a radio. **live_v7.py** requires one 96 kHz V7 and Python 3. It retunes all four bands, changes the pad and filter, relocks the oscillator and checks a temporary 32-second stereo recording. A successful run leaves the radio on 7.042 MHz with automatic filtering and 0 dB attenuation. Set `$env:REPLAY='1'` to capture on 10 m and run the optional replay check with FFmpeg on PATH. Replay checks processing even when no station is on the air.

```powershell
$env:Path = "C:\msys64\ucrt64\bin;C:\msys64\usr\bin;$env:Path"
$env:PKG_CONFIG_PATH = 'C:\msys64\ucrt64\lib\pkgconfig'
cargo +stable-gnu test --profile compact --features windows-portable --locked
cargo +stable-gnu clippy --release --features windows-portable --all-targets -- -D warnings
py -X utf8 tests/live_v7.py
```

For the service and browser tests below, set `EXE` to the absolute path of the packaged executable. Set `RIGCTL` to the path of `rigctl-wsjtx.exe` if using WSJT-X, and `CHROMIUM` to the Edge executable. Run decoder fixtures from `target/dist/SimpSDRdrv` with `py ../../../engines/tests/signals.py`.

## Build and run

Use stable Rust, GNU Make, a GNU-compatible C compiler with pthreads and pkg-config. Debian/Ubuntu packages include `build-essential cmake pkg-config portaudio19-dev libhidapi-dev libfftw3-dev libflac-dev`.

```sh
cargo build --release
./target/release/SimpSDRdrv
```

The Windows script builds **SimpSDRdrv.exe** with the compact Cargo profile and the windows-portable feature. It links PortAudio, HIDAPI, FLAC, Ogg and winpthreads statically and uses the bundled KISS FFT for WSPR. This executable contains the four decoder entry points, web interface, firmware and country data. The driver uses the same executable for a supervised V7 audio input process and one worker per active mode. Only the receiver starts workers. Browser connections subscribe to existing streams.

The plain Cargo executable uses host shared libraries. For a Linux x86-64 AppImage, install squashfs-tools and run `APPIMAGE_RUNTIME=/path/to/type2-runtime packaging/linux.sh` with an XZ-enabled runtime. Ship `target/dist/SimpSDRdrv`. It includes PortAudio, HIDAPI, FFTW, JACK, FLAC and its Ogg dependency and needs a compatible Linux system with audio libraries and FUSE or AppImage extraction support.

Linux tries the V7 USB serial port first, then HID. The account needs access to the serial port or hidraw and the stereo input. On macOS and Windows the control path uses HID. Grant microphone access for the V7 input. For macOS use a native compiler with the libraries on the header and link search paths. Linux and Windows x64 have been tested with V7 hardware. Outside Windows the stereo input name must contain SimpSDR v7.

## Implementation and checks

Rust owns discovery, tuning, audio capture, FFT, USB sideband extraction, process supervision, firmware writes and the loopback HTTP server. The HTML client uses Server-Sent Events for status, spectra and text. Digital workers receive 12 kHz mono from overlapping 20 ms Hann windows. Vail receives interleaved float I/Q. The app uses the V7 firmware's current slot order. No per-board I/Q balancing or automatic frequency calibration is applied.

```sh
cargo test --release
cargo clippy --release --all-targets -- -D warnings
node tests/results.cjs
python3 tests/services.py  # local demo, requires ffmpeg, flac and rigctl
node tests/browser.cjs  # optional Linux or Windows test with playwright-core and CHROMIUM set to a Chromium executable
# Optional Linux tray and WebView test with python3-dbus, python3-gi, Xvfb and xdotool
dbus-run-session -- xvfb-run -a -s '-screen 0 1440x950x24' /usr/bin/python3 tests/desktop.py
# With USB serial hardware disconnected, simulate a blocked audio read and reconnect
TEST_UNPLUG=1 dbus-run-session -- xvfb-run -a -s '-screen 0 1440x950x24' /usr/bin/python3 tests/desktop.py
(cd target/release && python3 ../../engines/tests/signals.py)
```

Tests include an accelerated two-minute wideband I/Q fixture, separate decoder fixtures, command validation, boot image structure and a temporary boot volume. No test writes to physical firmware.

Decoder adapters, the band plan and test vectors were adapted from the local openskimd project. The adapters use standalone version and number parsing and Windows binary input. See [decoder sources and licenses](engines/vendor/README.md) and [GPL terms](engines/COPYING). The CW fixture runs at 96 kHz.

See the [review and recorded IQ tests](AUDIT.md) for the optional replay harness, FT8 reference comparison and remaining limitations.
