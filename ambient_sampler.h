#ifndef AMBIENT_SAMPLER_H
#define AMBIENT_SAMPLER_H

#include <array>
#include <cstdint>
#include <memory>
#include <QOpenGLFramebufferObject>
#include <QOpenGLShaderProgram>

class ambient_sampler
{
   public:
    static constexpr int size = 128;
    std::array<uint8_t, size * size * 4> pixels{};

    [[nodiscard]] bool sample(const GLuint (&textures)[3], int width, int height);
    void reset();

   private:
    std::unique_ptr<QOpenGLShaderProgram> program_;
    std::unique_ptr<QOpenGLFramebufferObject> target_;
};

#endif
