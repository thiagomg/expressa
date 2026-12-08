# Bundled SDL2 passes pw_proxy* to an API that now takes pw_node*.
# Keep the ALSA and PulseAudio backends available.
set(SDL_PIPEWIRE OFF CACHE BOOL "Build SDL2 with native PipeWire audio" FORCE)
