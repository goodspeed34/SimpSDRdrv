// SPDX-License-Identifier: GPL-3.0-or-later
// SimpSDRdrv adaptation. The parent sends 10 ms of stereo I/Q per record.
#pragma once
#include "desktop_audio.h"
#include <array>
#include <deque>
#include <cstdlib>
#include <stdexcept>
#ifdef _WIN32
#include <windows.h>
#else
#include <unistd.h>
#include <fcntl.h>
#include <cerrno>
#endif

struct V7Block {
    std::uint32_t center, rate, pin, activation;
    std::int16_t iq[1920];
};
static_assert(sizeof(V7Block) == 3856);

static bool attachV7 = false;
extern "C" void simpsdr_attach() { attachV7 = true; }

class V7Input {
    std::size_t used = 0;
    V7Block block{};
public:
    bool attached = attachV7;
    bool remote = false;
    bool closed = false;
    std::deque<std::int16_t> samples;
    V7Input() {
#ifndef _WIN32
        if (attached && fcntl(0, F_SETFL, fcntl(0, F_GETFL) | O_NONBLOCK) < 0)
            throw std::runtime_error("Could not open V7 feed");
#endif
    }
    const V7Block* next() {
        while (used < sizeof block) {
            auto dest = reinterpret_cast<char*>(&block) + used;
#ifdef _WIN32
            auto h = GetStdHandle(STD_INPUT_HANDLE);
            DWORD available, n;
            if (!PeekNamedPipe(h, nullptr, 0, nullptr, &available, nullptr)) { closed = true; return nullptr; }
            if (!available) return nullptr;
            if (!ReadFile(h, dest, std::min<DWORD>(available, sizeof block - used), &n, nullptr)) n = 0;
#else
            auto n = ::read(0, dest, sizeof block - used);
            if (n < 0 && (errno == EAGAIN || errno == EINTR)) return nullptr;
#endif
            if (n <= 0) { closed = true; return nullptr; }
            used += n;
        }
        used = 0;
        if (block.rate != 48000 && block.rate != 96000) { closed = true; return nullptr; }
        return &block;
    }
};

class V7Capture final : public DesktopAudioCapture {
    V7Input& source;
public:
    explicit V7Capture(V7Input& input) : source(input) { source.samples.clear(); }
    std::size_t read(std::int16_t* out, std::size_t frames) override {
        auto& q = source.samples;
        if (q.size() < frames * 2) return 0;
        std::copy_n(q.begin(), frames * 2, out);
        q.erase(q.begin(), q.begin() + frames * 2);
        return frames;
    }
};
