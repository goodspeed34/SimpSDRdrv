/* SPDX-License-Identifier: GPL-3.0-or-later */
#ifdef _WIN32
#include <io.h>
#include <fcntl.h>
#endif
#include "input.h"
bool
number(const char *s, uint32_t *n)
{
	uint64_t v = 0;
	if (!*s)
		return false;
	while (*s) {
		if (*s < '0' || *s > '9')
			return false;
		v = v * 10 + (*s++ - '0');
		if (v > UINT32_MAX)
			return false;
	}
	*n = v;
	return true;
}

static const char *
env(const char *name)
{
	const char *s = getenv(name);
	return s ? s : "";
}

struct input
decoder_input(bool iq)
{
	struct input in;
	const char *side = env("SKIM_SIDEBAND");
	if (strcmp(env("SKIM_STREAM"), iq ? "iq" : "af") ||
	    strcmp(env("SKIM_FORMAT"), iq ? "cf32" : "s16le") ||
	    !number(env("SKIM_SAMPLE_RATE"), &in.rate) ||
	    !number(env("SKIM_CENTER_HZ"), &in.dial) || !in.dial ||
	    (!iq && *side && strcmp(side, "usb") && strcmp(side, "lsb")) ||
	    (iq ? (in.rate < 8000 || in.rate > 384000) : in.rate != 12000)) {
		fprintf(stderr,
			"expected SKIM_CENTER_HZ and %s in the SKIM_* "
			"environment\n",
			iq ? "cf32 IQ at 8000 to 384000 pairs/s"
			   : "s16le audio at 12000 Hz");
		exit(2);
	}
	in.sign = !strcmp(side, "lsb") ? -1 : 1;
	return in;
}
void
hello(const char *name, const char *mode)
{
#ifdef _WIN32
	_setmode(_fileno(stdin), _O_BINARY);
	/* The Windows CRT treats line buffering as full buffering on pipes. */
	setvbuf(stdout, NULL, _IONBF, 0);
#else
	setvbuf(stdout, NULL, _IOLBF, 0);
#endif
	printf("HELLO|1|%s|%s\n", name, mode);
}
bool
version_option(int argc, char **argv, const char *name)
{
	if (argc != 2 ||
	    (strcmp(argv[1], "--version") && strcmp(argv[1], "-V")))
		return false;
	printf("%s %s\n", name, "simpsdr-0.1");
	return true;
}
