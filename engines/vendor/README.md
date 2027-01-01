# Decoder source provenance

The build uses only the files in this tree and local system libraries.
The following snapshots were imported on 2026-12-29. Upstream copyright
and license notices remain in the respective subdirectories. Whitespace
and line endings are normalized. License identifiers were added where absent.

* [Vail](https://github.com/TheRealKamisama/vail-decoder/tree/08d14ffd5ef28e88fcb0ce888684fbd5c5b656c7)
  provides the CW and IQ engine under GPL-3.0-or-later. The bundled copy
  clamps language-model odds before integer conversion and reorders an
  equivalent loop condition for Clang. The new-channel search allowance
  scales with the live CW workload budget on busy bands.
* [ft8_lib](https://github.com/kgoba/ft8_lib/tree/9fec6ca39886edbf96f4f5e71edc76da5074e871)
  provides FT8 and FT4 under MIT. Its KISS FFT backend uses BSD-3-Clause.
  The build uses the portable message code from SkimMasterGo, with adjusted
  debug format arguments and a quieter monitor. The executable adapter
  derives its signal estimator from SkimMasterGo's GPL-3.0-or-later adapter.
* [WSJT-X wsprd](https://github.com/WSJTX/wsjtx/tree/967c85a6119110788b0df3782cf796485b2cee14/lib/wsprd)
  provides the WSPR-2 decoder under GPL-3.0-or-later. The in-memory Fano
  variant uses a direct message callback, bounded string formatting and
  heap storage for the large power matrix. The Windows portable build uses
  ft8_lib's KISS FFT for the real, inverse and windowed transforms. Other
  builds use the host's single-precision FFTW library.

The FT and WSPR sources and the five known symbol sequences in
`tests/tones.txt` came from SkimMasterGo revision
`a3ef252833c8693ef2316e82ccb9bbeb63067adc`. The sequences are FT8 and
FT4 for `CQ K1ABC FN42`, FT8 and FT4 for `CQ W9XYZ EN50`, and WSPR for
`K1ABC FN42 37`. The tests synthesize baseband samples from those fixed
symbols and generate Morse timing independently.

## Digital display data

* `cty.dat` is Jim Reisert AD1C's country file from the local Debian
  hamradio-files package, as used by WSJT-X. See [its license](cty.LICENSE).
  The results view is an independent HTML implementation based on the
  FT8, FT4 and WSPR examples in the installed WSJT-X 3.0.0-rc1 manual.

The CW validation logic in `src/validation.rs`, Vail word translation in
`engines/src/decoders/morse.c` and CW spot suppression in `src/cluster`
are adapted from [Morse Skimmer 0.5.0](https://github.com/goodspeed34/morseskimmer/tree/7684738/src)
under GPL-3.0-or-later (settings.cpp, bandmap_labels.cpp, vail_decoder.cpp
and spot_filter.h). Callsign databases are supplied separately by the user.
