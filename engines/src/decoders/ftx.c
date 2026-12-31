/* SPDX-License-Identifier: GPL-3.0-or-later */
/* Adapted from the ft8_lib adapter in SkimMasterGo. */
#include "input.h"
#include "audio.h"
#include <common/monitor.h>
#include <ft8/message.h>
#include <ft8/encode.h>
static monitor_t mon;
static const int ft4 = FT4_MODE;
static const size_t length = FT4_MODE ? 90000 : 180000;
// Reconstruct the decoded tone track. Compare mean on-track power to
// nearby noise (median exponential power / ln 2), normalized to 2500 Hz.
static double
estimate(const ftx_candidate_t *c, const ftx_message_t *msg)
{
	uint8_t tones[105];
	if (ft4)
		ft4_encode(msg->payload, tones);
	else
		ft8_encode(msg->payload, tones);
	const ftx_waterfall_t *w = &mon.wf;
	int hist[256] = {0}, samples = 0, count = 0;
	double power = 0;
	for (int i = ft4; i < (ft4 ? 104 : 79); ++i) {
		int t = c->time_offset + i;
		int bin = c->freq_offset + tones[i];
		if (t < 0 || t >= w->num_blocks || bin < 0 ||
		    bin >= w->num_bins)
			continue;
		const uint8_t *p =
		    w->mag + ((t * w->time_osr + c->time_sub) * w->freq_osr +
			      c->freq_sub) *
				 w->num_bins;
		power += pow(10., p[bin] / 20.);
		count++;
		for (int k = -16; k <= 23; k++) {
			int j = c->freq_offset + k;
			if ((k < -2 || k > 9) && j >= 0 && j < w->num_bins) {
				hist[p[j]]++;
				samples++;
			}
		}
	}
	if (!count || !samples)
		return NAN;
	int mid = 0, rank = samples / 2;
	while (rank >= hist[mid])
		rank -= hist[mid++];
	double floor_power = pow(10., mid / 20.) / log(2.);
	double ratio = power / count / floor_power - 1.;
	// Hann equivalent noise bandwidth = 1.5 FFT bins.
	return ratio > 0 ? 10 * log10(ratio * 1.5 * 12000 / mon.nfft / 2500.)
			 : NAN;
}
// Project each CRC-verified tone onto sine and cosine over its symbol.
// A fresh fit per symbol follows slow phase changes. Taper the subtraction
// near symbol boundaries where the Gaussian frequency transitions occur.
static void
subtract_track(float *audio, const ftx_message_t *msg, double hz, double start)
{
	uint8_t tones[105];
	if (ft4)
		ft4_encode(msg->payload, tones);
	else
		ft8_encode(msg->payload, tones);
	int n = mon.block_size;
	for (int k = ft4; k < (ft4 ? 104 : 79); k++) {
		int pos = lround(start * 12000) + k * n;
		if (pos < 0 || pos + n > (int)length)
			continue;
		double w = 2 * M_PI * (hz + tones[k] / mon.symbol_period) / 12000;
		double re = 0, im = 0, c = 1, s = 0, dc = cos(w), ds = sin(w);
		float x[2048], y[2048];
		for (int j = 0; j < n; j++) {
			x[j] = c;
			y[j] = s;
			re += c * audio[pos + j];
			im += s * audio[pos + j];
			double next = c * dc - s * ds;
			s = s * dc + c * ds;
			c = next;
		}
		for (int j = 0; j < n; j++) {
			double taper = fmin(1., 12. * fmin(j, n-1-j) / n);
			audio[pos + j] -= taper * (1.8 / n) * (re*x[j] + im*y[j]);
		}
	}
}

static void
analyse(const float *audio)
{
	monitor_reset(&mon);
	memset(mon.last_frame, 0, mon.nfft * sizeof(*mon.last_frame));
	for (size_t j = 0; j + mon.block_size <= length; j += mon.block_size)
		monitor_process(&mon, audio + j);
}

// Resample the oversampled FFT grid along a linear drift hypothesis.
// Keep the reported frequency anchored to the middle of the slot.
static void
deshear(const uint8_t *original, double drift)
{
	ftx_waterfall_t *w = &mon.wf;
	int rows = w->num_blocks * w->time_osr;
	int stride = w->freq_osr * w->num_bins;
	for (int t = 0; t < rows; t++) {
		const uint8_t *row = original + t * stride;
		double shift = (t / (double)rows - .5) * drift * mon.symbol_period * w->freq_osr;
		int whole = floor(shift);
		double frac = shift - whole;
		for (int k = 0; k < stride; k++) {
			int j = k + whole;
			int dest = (k % w->freq_osr) * w->num_bins + k / w->freq_osr;
			int a = j >= 0 && j < stride ? row[(j % w->freq_osr)*w->num_bins + j/w->freq_osr] : 0;
			j++;
			int b = j >= 0 && j < stride ? row[(j % w->freq_osr)*w->num_bins + j/w->freq_osr] : 0;
			w->mag[t*stride + dest] = (1-frac)*a + frac*b + .5;
		}
	}
}

static void
decode(const int16_t *pcm)
{
	static float residual[180000];
	for (size_t i = 0; i < length; i++)
		residual[i] = pcm[i] / 32768.f;
	ftx_candidate_t cand[240];
	ftx_message_t seen[256];
	double frequencies[256];
	int used = 0;
	analyse(residual);
	size_t bytes = mon.wf.num_blocks * mon.wf.block_stride;
	uint8_t *base = malloc(bytes);
	if (!base)
		return;
	for (int pass = 0; pass < 4; pass++) {
		double drift = pass < 2 ? 0 : (pass == 2 ? 1 : -1) * (ft4 ? 12. : 6.);
		if (pass == 1) {
			if (used)
				analyse(residual);
			memcpy(base, mon.wf.mag, bytes);
			if (!used)
				continue;
		}
		if (pass >= 2)
			deshear(base, drift);
		int n = ftx_find_candidates(&mon.wf, pass < 2 ? 240 : 100, cand, pass ? 8 : 9);
		for (int i = 0; i < n && used < 256; i++) {
			ftx_message_t msg;
			ftx_decode_status_t st;
			if (!ftx_decode_candidate(&mon.wf, &cand[i], 40, &msg, &st))
				continue;
			char text[128];
			ftx_message_offsets_t fields;
			if (ftx_message_decode(&msg, NULL, text, &fields) != FTX_MESSAGE_RC_OK)
				continue;
			double hz = (mon.min_bin + cand[i].freq_offset +
			             (double)cand[i].freq_sub / mon.wf.freq_osr) / mon.symbol_period;
			int duplicate = 0;
			for (int k = 0; k < used; k++)
				if (fabs(frequencies[k] - hz) <= 1.5 / mon.symbol_period &&
				    !memcmp(seen[k].payload, msg.payload, sizeof msg.payload))
					duplicate = 1;
			if (duplicate)
				continue;
			seen[used] = msg;
			frequencies[used++] = hz;
			double start = (cand[i].time_offset +
				(cand[i].time_sub + 1.) / mon.wf.time_osr - 1.5) * mon.symbol_period;
			report_audio(hz, estimate(&cand[i], &msg), start - .5, text, drift);
			if (!pass)
				subtract_track(residual, &msg, hz, start);
		}
	}
	free(base);
}
int
main(int argc, char **argv)
{
	const char *name = ft4 ? "ft4dec" : "ft8dec";
	if (version_option(argc, argv, name))
		return 0;
	monitor_config_t cfg = {
	    200, 5800, 12000, 2, 2, ft4 ? FTX_PROTOCOL_FT4 : FTX_PROTOCOL_FT8};
	monitor_init(&mon, &cfg);
	int result =
	    audio_slots(argc, argv, name, ft4 ? "FT4" : "FT8", length, decode);
	monitor_free(&mon);
	return result;
}
