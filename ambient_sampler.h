#ifndef AMBIENT_SAMPLER_H
#define AMBIENT_SAMPLER_H

#include <memory>
#include <QOpenGLFramebufferObject>
#include <QOpenGLShaderProgram>

class ambient_sampler
{
   public:
    static constexpr int size = 32;
    static constexpr int samples = 4;
    static constexpr int radius = 3;
    static constexpr int passes = 4;
    static constexpr int weight = []
    {
        int total = samples * samples;
        for (int i = 0; i < passes; ++i)
        {
            total *= 2 * radius + 1;
        }
        return total;
    }();

    [[nodiscard]] bool sample(const GLuint (&textures)[3]);
    [[nodiscard]] const GLuint (&textures() const)[3] { return textures_; }
    void reset();

   private:
    std::unique_ptr<QOpenGLShaderProgram> program_;
    std::unique_ptr<QOpenGLFramebufferObject> scratch_[2];
    std::unique_ptr<QOpenGLFramebufferObject> target_;
    GLuint textures_[3]{};
};

#endif
