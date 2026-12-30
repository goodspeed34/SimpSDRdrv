/* SPDX-License-Identifier: GPL-3.0-or-later */
#include "audio.h"
#include "input.h"
#include <time.h>
#include <pthread.h>

static struct input input;
static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t wake = PTHREAD_COND_INITIALIZER;
static int16_t *pending;
/* Owned by the active decoder until pending is released under lock. */
static uint64_t slot_ms;
static bool finished;
static void (*engine)(const int16_t *);

void
report_audio(double offset, double snr, double dt, const char *message, double drift)
{
	double hz = input.dial + input.sign * offset;
	if (!isfinite(hz) || hz < 1 || hz > UINT32_MAX || !isfinite(snr) ||
	    !isfinite(dt) || !*message || strpbrk(message, "\r\n"))
		return;
	printf("MSG|%u|%.1f|%.3f|%s|%llu|%.0f\n", (uint32_t)llround(hz), snr, dt,
	       message, (unsigned long long)slot_ms, drift);
}

/* The reader owns one slot while the engine owns the other. Keep draining
 * stdin if a particularly busy band takes more than a slot to decode. */
static void *
consume(void *unused)
{
	(void)unused;
	pthread_mutex_lock(&lock);
	for (;;) {
		while (!pending && !finished)
			pthread_cond_wait(&wake, &lock);
		if (!pending)
			break;
		int16_t *samples = pending;
		pthread_mutex_unlock(&lock);
		engine(samples);
		pthread_mutex_lock(&lock);
		pending = NULL;
	}
	pthread_mutex_unlock(&lock);
	return NULL;
}
static size_t
phase(size_t count, size_t received, uint64_t *origin)
{
	struct timespec t;
	clock_gettime(CLOCK_REALTIME, &t);
	uint64_t n = (uint64_t)t.tv_sec * 12000 +
		     (uint64_t)t.tv_nsec * 12000 / 1000000000;
	n -= received;
	*origin = n - n % count;
	return n % count;
}

int
audio_slots(int argc, char **argv, const char *name, const char *mode,
	    size_t count, void (*decode)(const int16_t *))
{
	if (version_option(argc, argv, name))
		return 0;
	bool aligned = argc == 2 && !strcmp(argv[1], "--aligned");
	if (argc != 1 && !aligned) {
		fprintf(stderr, "usage: %s [--aligned]\n", name);
		return 2;
	}
	input = decoder_input(false);
	engine = decode;
	int16_t *storage = calloc(count * 2, sizeof(*storage));
	pthread_t thread;
	if (!storage)
		return 1;
	if (!aligned && pthread_create(&thread, NULL, consume, NULL)) {
		free(storage);
		return 1;
	}
	hello(name, mode);
	unsigned char bytes[1200];
	int16_t *slot = storage;
	size_t pos = 0, skip = 0, got;
	bool first = true;
	uint64_t start = 0;
	while ((got = fread(bytes, 1, sizeof(bytes), stdin)) != 0) {
		if (got % 2) {
			fprintf(stderr, "truncated PCM sample\n");
			break;
		}
		got /= 2;
		if (!aligned) {
			uint64_t origin;
			size_t actual = phase(count, got, &origin);
			size_t expected = skip ? count - skip : pos;
			size_t delta = (actual + count - expected) % count;
			if (first || (delta > 3600 && count - delta > 3600)) {
				/* Anchor the first block to UTC. Reacquire
				 * after a gap such as a paused receiver or a
				 * stalled network. */
				first = false;
				start = origin + count;
				pos = 0;
				skip = (count - actual) % count;
				if (actual < 2400) {
					skip = 0;
					start = origin;
					pos = actual;
					memset(slot, 0, pos * sizeof(*slot));
				}
			}
		}
		for (size_t i = 0; i < got; i++) {
			if (skip) {
				skip--;
				continue;
			}
			slot[pos++] =
			    (int16_t)(bytes[2 * i] | (uint16_t)bytes[2 * i + 1]
							 << 8);
			if (pos < count)
				continue;
			pos = 0;
			uint64_t stamp = start / 12;
			start += count;
			if (aligned) {
				slot_ms = stamp;
				decode(slot);
				continue;
			}
			pthread_mutex_lock(&lock);
			if (pending)
				fprintf(stderr, "slot dropped, decoder busy\n");
			else {
				slot_ms = stamp;
				pending = slot;
				slot =
				    slot == storage ? storage + count : storage;
				pthread_cond_signal(&wake);
			}
			pthread_mutex_unlock(&lock);
		}
	}
	if (!aligned) {
		pthread_mutex_lock(&lock);
		finished = true;
		pthread_cond_signal(&wake);
		pthread_mutex_unlock(&lock);
		pthread_join(thread, NULL);
	}
	free(storage);
	return ferror(stdin) ? 1 : 0;
}
