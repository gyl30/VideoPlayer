#ifndef CUDA_TEXTURE_H
#define CUDA_TEXTURE_H

#include <memory>
#include <QtGui/qopengl.h>

struct AVFrame;

class cuda_texture
{
   public:
    cuda_texture();
    ~cuda_texture();

    [[nodiscard]] static bool supported();
    [[nodiscard]] bool upload(const AVFrame *frame);
    [[nodiscard]] const GLuint (&textures() const)[3];
    void reset();

   private:
    struct state;
    std::unique_ptr<state> state_;
};

#endif
