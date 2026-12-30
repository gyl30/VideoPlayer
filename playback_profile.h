#ifndef PLAYBACK_PROFILE_H
#define PLAYBACK_PROFILE_H

#include <chrono>
#include <cstdlib>
#include "log.h"

class playback_profile
{
    using clock = std::chrono::steady_clock;

   public:
    playback_profile() : start_(enabled() ? clock::now() : clock::time_point{}) {}

    void record(const char *stage) const
    {
        if (enabled())
        {
            const auto us = std::chrono::duration_cast<std::chrono::microseconds>(clock::now() - start_);
            LOG_INFO("playback profile {} {} us", stage, us.count());
        }
    }

    static bool enabled()
    {
        static const bool active = std::getenv("VIDEOPLAYER_PROFILE") != nullptr;
        return active;
    }

   private:
    clock::time_point start_;
};

#endif
