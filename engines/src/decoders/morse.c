/* SPDX-License-Identifier: GPL-3.0-or-later */
#include "input.h"
#include "vail.h"
#include <time.h>

/* A 128-bin engine searches its inner bins. Give adjacent engines overlap
 * but assign each RF bin to exactly one output slice. */
#define STEP 96
#define MARGIN ((VAIL_N_BINS - STEP) / 2)
#define TEXT_CAP 1504
struct track {
	struct track *next;
	int id, snr, wpm;
	uint32_t channel, hz;
	bool seen;
	unsigned unchanged;
	long dropped;
	size_t sent;
	char text[TEXT_CAP], words[TEXT_CAP * 4 + 32];
};
static uint32_t serial;
static int threshold = -100;

static void
emit(struct track *t, size_t len)
{
	if (t->snr < threshold)
		return;
	while (t->sent < len) {
		size_t n = len - t->sent;
		if (n > 900)
			n = 900;
		printf("TEXT|%u|%u|%d|%d|%.*s\n", t->channel, t->hz, t->snr,
		       t->wpm, (int)n, t->text + t->sent);
		t->sent += n;
	}
}

static void
end_track(struct track *t)
{
	emit(t, strlen(t->text));
	if (t->sent)
		printf("END|%u\n", t->channel);
}

/* Vail revises the trailing characters as timing and word boundaries
 * settle. Hold back that suffix. If an older correction reaches text
 * already sent, start a fresh channel instead of splicing two readings. */
static void
revise(struct track *t, char *text, long dropped, bool flush)
{
	size_t len = strlen(text), old = strlen(t->text);
	long shift = dropped - t->dropped;
	if (shift > 0 && (size_t)shift <= old) {
		memmove(t->text, t->text + shift, old - shift + 1);
		t->sent = t->sent > (size_t)shift ? t->sent - shift : 0;
	}
	t->dropped = dropped;
	if (strncmp(t->text, text, t->sent)) {
		printf("END|%u\n", t->channel);
		t->channel = ++serial;
		t->words[0] = 0;
		t->sent = 0;
	}
	if (shift || strcmp(t->text, text)) {
		strcpy(t->text, text);
		t->unchanged = 0;
	} else if (t->unchanged < 18)
		t->unchanged++;
	size_t stable =
	    flush || t->unchanged >= 9 ? len : (len > 3 ? len - 3 : 0);
	emit(t, stable);
}

/* Morse Skimmer vail_decoder.cpp: the first character carries the word
 * class. Send bounded snapshots because Vail can revise earlier decisions.
 * Uppercase means clear, digit is the gap after the word (2 ends an over). */
static void
words(vail_api *h, int channel, struct track *t)
{
	if (!t->sent || t->snr < threshold)
		return;
	vail_char chars[TEXT_CAP];
	int n = vail_channel_chars(h, channel, chars, TEXT_CAP);
	char buf[sizeof(t->words)];
	char *p = buf + sprintf(buf, "%ld|", t->dropped);
	bool calls = false;
	for (int i = 0; i < n;) {
		if (chars[i].ch == ' ') {
			i++;
			continue;
		}
		int type = chars[i].wordType, start = i;
		bool weak = false;
		while (i < n && chars[i].ch != ' ')
			weak |= chars[i++].lowSnr != 0;
		int end = i;
		while (i < n && chars[i].ch == ' ')
			i++;
		if (i == end || (i == n && i - end == 1 && t->unchanged < 18))
			break;
		calls |= type == VAIL_WORD_CALL;
		*p++ = type == VAIL_WORD_CALL ? (weak ? 'c' : 'C') :
		       type == VAIL_WORD_REPORT ? (weak ? 'r' : 'R') :
		       (weak ? 'g' : 'G');
		*p++ = i - end > 1 ? '2' : '1';
		for (int k = start; k < end; k++) {
			unsigned char c = chars[k].ch;
			*p++ = c > 32 && c < 127 && c != '|' ? c : '#';
		}
		*p++ = ' ';
	}
	*p = 0;
	if ((!calls && !t->words[0]) || !strcmp(buf, t->words))
		return;
	printf("WORDS|%u|%u|%d|%d|%s\n", t->channel, t->hz, t->snr, t->wpm, buf);
	strcpy(t->words, calls ? buf : "");
}

static void
collect(vail_api *h, struct track **list, int start, int bins, double step,
	double origin, bool flush)
{
	for (struct track *t = *list; t; t = t->next)
		t->seen = false;
	for (int j = 0; j < vail_channel_count_all(h); j++) {
		char text[TEXT_CAP];
		int pitch, id;
		int n =
		    vail_channel_text(h, j, text, sizeof(text), &pitch, &id);
		if (n <= 0)
			continue;
		/* Vail reports a local pitch on its fixed 200 Hz / 7.8125 Hz
		 * grid. */
		int bin = (int)lround((pitch - 200) / 7.8125);
		if (bin < MARGIN || bin >= MARGIN + STEP || start + bin >= bins)
			continue;
		double hz = origin + (start + bin) * step;
		if (hz < 1 || hz > UINT32_MAX)
			continue;
		for (int k = 0; k < n; k++)
			if ((unsigned char)text[k] < 32 || text[k] == 127)
				text[k] = ' ';
		struct track *t = *list;
		while (t && t->id != id)
			t = t->next;
		if (!t) {
			t = calloc(1, sizeof(*t));
			if (!t)
				exit(1);
			t->id = id;
			t->channel = ++serial;
			t->next = *list;
			*list = t;
		}
		t->seen = true;
		t->hz = (uint32_t)llround(hz);
		vail_channel_stats(h, j, &t->snr, &t->wpm, NULL);
		revise(t, text, vail_channel_dropped(h, j), flush);
		words(h, j, t);
	}
	while (*list) {
		struct track *t = *list;
		if (!t->seen || flush) {
			end_track(t);
			*list = t->next;
			free(t);
		} else
			list = &t->next;
	}
}

static void
feed(vail_api *h, const float *power, const float *spectrum, int start,
     int bins)
{
	float outside = 0, pad[2 * VAIL_N_BINS] = {0};
	for (int k = 1; k <= MARGIN; k++) {
		int lo = start - k, hi = start + VAIL_N_BINS - 1 + k;
		if (lo >= 0 && power[lo] > outside)
			outside = power[lo];
		if (hi < bins && power[hi] > outside)
			outside = power[hi];
	}
	if (start < 0 || start + VAIL_N_BINS > bins) {
		for (int k = 0; k < VAIL_N_BINS; k++)
			if (start + k >= 0 && start + k < bins)
				memcpy(pad + 2 * k, spectrum + 2 * (start + k),
				       2 * sizeof(float));
		API_FeedBins(h, pad, outside);
	} else
		API_FeedBins(h, spectrum + 2 * start, outside);
}

/* SimpSDRdrv prefixes each 10 ms block with an absolute frequency or
 * zero to release the lock. Retain raw cf32 stdin for standalone use. */
static size_t
read_iq(float *samples, size_t need, unsigned rate, uint32_t *target)
{
	static size_t remaining;
	size_t got = 0;
	while (got < need) {
		if (!remaining) {
			unsigned char b[4];
			if (fread(b, 1, 4, stdin) != 4)
				break;
			*target = (uint32_t)b[0] | (uint32_t)b[1] << 8 |
			          (uint32_t)b[2] << 16 | (uint32_t)b[3] << 24;
			remaining = 2 * (rate / 100);
		}
		size_t n = need - got < remaining ? need - got : remaining;
		size_t count = fread(samples + got, sizeof(float), n, stdin);
		got += count;
		remaining -= count;
		if (count != n)
			break;
	}
	return got;
}

static int
pin(vail_api **engines, int old, uint32_t hz, double origin, int bins, double step)
{
	if (old >= 0) {
		int state = API_State(engines[old]);
		if (state == API_STATE_LOCKED_PAUSE || state == API_STATE_LOCKED_DECODING)
			API_PitchLock(engines[old], API_Pitch(engines[old]));
	}
	if (!hz || !bins)
		return -1;
	long bin = lround((hz - origin) / step);
	if (bin < 0)
		bin = 0;
	if (bin >= bins)
		bin = bins - 1;
	/* Invert collect()'s mapping from the overlapping Vail grids to RF. */
	int engine = (int)bin / STEP;
	int pitch = (int)lround(200 + (bin % STEP + MARGIN) * 7.8125);
	API_PitchLock(engines[engine], pitch);
	return engine;
}

int
main(int argc, char **argv)
{
	if (version_option(argc, argv, "morsedec"))
		return 0;
	if (argc == 3 && !strcmp(argv[1], "--snr")) {
		char *end;
		long n = strtol(argv[2], &end, 10);
		if (!*argv[2] || *end || n < -100 || n > 100)
			return 2;
		threshold = (int)n;
	} else if (argc != 1) {
		fprintf(stderr, "usage: morsedec [--snr dB]\n");
		return 2;
	}
	struct input in = decoder_input(true);
	vail_iq *iq = vail_iq_new(in.rate);
	if (!iq)
		return 1;
	int total = vail_iq_bins(iq);
	double step = vail_iq_bin_hz(iq);
	/* Slice both FFT arrays before the overlapping engines see them.
	 * Use the same rounded RF labels as collect(), including at the edges. */
	const char *lo = getenv("SIMP_CW_LOW"), *hi = getenv("SIMP_CW_HIGH");
	uint32_t low = lo ? strtoul(lo, NULL, 10) : 1;
	uint32_t high = hi ? strtoul(hi, NULL, 10) : UINT32_MAX;
	if (low >= high)
		return 2;
	int first = 0, stop = total;
	while (first < total && llround(in.dial + (first - total / 2) * step) < low)
		first++;
	while (stop > first && llround(in.dial + (stop - 1 - total / 2) * step) >= high)
		stop--;
	double origin = in.dial + (first - total / 2) * step;
	int bins = stop - first, count = (bins + STEP - 1) / STEP;
	if (!bins) {
		/* A sliver of overlap may contain no bin centers. */
		float discard[1024];
		hello("morsedec", "CW");
		while (fread(discard, 1, sizeof(discard), stdin))
			;
		vail_iq_free(iq);
		return ferror(stdin) ? 1 : 0;
	}
	vail_api **engines = calloc(count, sizeof(*engines));
	struct track **tracks = calloc(count, sizeof(*tracks));
	size_t block = 2 * (vail_iq_hop(iq) + 1);
	float *samples = calloc(block, sizeof(float));
	if (!engines || !tracks || !samples)
		return 1;
	hello("morsedec", "CW");
	for (int i = 0; i < count; i++) {
		engines[i] = API_New();
		if (!engines[i])
			return 1;
		API_BinGrid(engines[i], (i * STEP - MARGIN + first - total / 2) * step,
			    step);
	}
	_Static_assert(sizeof(float) == 4, "cf32 requires 32-bit float");
	const uint16_t one = 1;
	unsigned frame = 0, silent = 0;
	const bool framed = getenv("SIMP_CW_PIN") != NULL;
	/* Measure DSP only, excluding the wait for IQ. Leave headroom for
	 * bursts on busy bands and restore weak-signal effort gradually. */
	const bool adaptive = getenv("SIMP_CW_REALTIME") != NULL;
	int effort = 16000;
	double work = 0, duration = 0;
	uint32_t target = 0, previous = 0;
	int pinned = -1;
	for (;;) {
		size_t need = 2 * vail_iq_hop(iq);
		size_t got = framed ? read_iq(samples, need, in.rate, &target)
		                    : fread(samples, sizeof(float), need, stdin);
		if (target < low || target >= high)
			target = 0;
		if (target != previous) {
			pinned = pin(engines, pinned, target, origin, bins, step);
			previous = target;
			printf("PIN|%u\n", pinned < 0 ? 0 : target);
		}
		if (!got && ++silent > VAIL_FE_DELAY)
			break;
		if (got < need)
			memset(samples + got, 0, (need - got) * sizeof(float));
		if (!*(const unsigned char *)&one) {
			for (size_t j = 0; j < got; j++) {
				unsigned char *b = (unsigned char *)&samples[j];
				uint32_t bits = b[0] | (uint32_t)b[1] << 8 |
						(uint32_t)b[2] << 16 |
						(uint32_t)b[3] << 24;
				memcpy(&samples[j], &bits, 4);
			}
		}
		struct timespec begin, end;
		bool timed = adaptive && clock_gettime(CLOCK_MONOTONIC, &begin) == 0;
		const float *power = vail_iq_process(iq, samples);
		const float *spectrum = vail_iq_complex(iq);
		if (frame % 8 == 0)
			vail_share_effort(engines, count, effort);
		for (int i = 0; i < count; i++) {
			int start = i * STEP - MARGIN;
			feed(engines[i], power + first, spectrum + 2 * first, start, bins);
			if (frame % 8 == 0)
				collect(engines[i], &tracks[i], start, bins,
					step, origin, false);
		}
		frame++;
		if (timed && clock_gettime(CLOCK_MONOTONIC, &end) == 0) {
			work += (end.tv_sec - begin.tv_sec) +
			        (end.tv_nsec - begin.tv_nsec) * 1e-9;
			duration += (double)need / (2 * in.rate);
			if (frame % 16 == 0) {
				if (work > 0.85 * duration)
					effort = (int)fmax(1500, effort * 0.70 * duration / work);
				else if (work < 0.65 * duration && effort < 16000)
					effort = (int)fmin(16000, effort + 500);
				duration = work = 0;
			}
		}
	}
	for (int i = 0; i < count; i++) {
		API_Flush(engines[i], VAIL_FE_DELAY);
		collect(engines[i], &tracks[i], i * STEP - MARGIN, bins, step,
			origin, true);
		API_Free(engines[i]);
	}
	free(tracks);
	free(engines);
	free(samples);
	vail_iq_free(iq);
	return ferror(stdin) ? 1 : 0;
}
