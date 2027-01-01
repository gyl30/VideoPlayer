// 只提交递增的帧号。编码与 benchmark_video.frame_id 一致，首尾两条为黑白基准。
#include <GL/gl.h>
#include <SDL2/SDL.h>
#include <stdio.h>

static int draw(SDL_Window *window)
{
    int width, height;
    SDL_GL_GetDrawableSize(window, &width, &height);
    glEnable(GL_SCISSOR_TEST);
    SDL_GL_SetSwapInterval(1);
    const Uint64 start = SDL_GetPerformanceCounter();
    const double frequency = SDL_GetPerformanceFrequency();
    for (int frame = 0; frame < 2400; ++frame) {
        SDL_PumpEvents();
        for (int band = 0; band < 16; ++band) {
            const float level = band == 15 || (band > 0 && (frame & (1 << (band - 1))));
            const int x = band * width / 16;
            glScissor(x, 0, (band + 1) * width / 16 - x, height);
            glClearColor(level, level, level, 1);
            glClear(GL_COLOR_BUFFER_BIT);
        }
        if (glGetError() != GL_NO_ERROR)
            return 1;
        SDL_GL_SwapWindow(window);
        const double elapsed = (SDL_GetPerformanceCounter() - start) / frequency;
        const double delay = (frame + 1) / 60.0 - elapsed;
        if (delay > 0)
            SDL_Delay((Uint32)(delay * 1000));
    }
    SDL_Delay(500);
    return 0;
}

int main(void)
{
    if (SDL_Init(SDL_INIT_VIDEO) < 0)
        return 1;
    SDL_GL_SetAttribute(SDL_GL_DOUBLEBUFFER, 1);
    SDL_Window *window = SDL_CreateWindow("Frame counter", 0, 0, 1280, 720,
                                          SDL_WINDOW_OPENGL | SDL_WINDOW_FULLSCREEN_DESKTOP);
    SDL_GLContext context = window ? SDL_GL_CreateContext(window) : NULL;
    if (!context)
        fprintf(stderr, "%s\n", SDL_GetError());
    int result = context ? draw(window) : 1;
    if (context)
        SDL_GL_DeleteContext(context);
    SDL_DestroyWindow(window);
    SDL_Quit();
    return result;
}
