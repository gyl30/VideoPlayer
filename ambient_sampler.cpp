#include "ambient_sampler.h"
#include <QOpenGLContext>
#include <QScopeGuard>

#if !QT_CONFIG(opengles2)
#include <QOpenGLFunctions_3_0>
#include <QOpenGLVersionFunctionsFactory>
#endif

void ambient_sampler::reset()
{
    target_.reset();
    program_.reset();
}

bool ambient_sampler::sample(const GLuint (&textures)[3], int width, int height)
{
#if QT_CONFIG(opengles2)
    Q_UNUSED(textures);
    Q_UNUSED(width);
    Q_UNUSED(height);
    return false;
#else
    auto *context = QOpenGLContext::currentContext();
    if (!context || context->isOpenGLES() || context->format().profile() == QSurfaceFormat::CoreProfile || width < 2 || height < 2)
    {
        return false;
    }
    auto *gl = QOpenGLVersionFunctionsFactory::get<QOpenGLFunctions_3_0>(context);
    if (!gl)
    {
        return false;
    }

    GLint program, draw, read;
    gl->glGetIntegerv(GL_CURRENT_PROGRAM, &program);
    gl->glGetIntegerv(GL_DRAW_FRAMEBUFFER_BINDING, &draw);
    gl->glGetIntegerv(GL_READ_FRAMEBUFFER_BINDING, &read);
    gl->glPushAttrib(GL_TEXTURE_BIT | GL_VIEWPORT_BIT | GL_ENABLE_BIT);
    gl->glPushClientAttrib(GL_CLIENT_PIXEL_STORE_BIT);
    const auto restore = qScopeGuard(
        [&]
        {
            gl->glUseProgram(program);
            gl->glBindFramebuffer(GL_DRAW_FRAMEBUFFER, draw);
            gl->glBindFramebuffer(GL_READ_FRAMEBUFFER, read);
            gl->glPopClientAttrib();
            gl->glPopAttrib();
        });

    if (!program_)
    {
        static constexpr auto vertex = R"(#version 130
void main() {
    vec2 p = vec2((gl_VertexID << 1) & 2, gl_VertexID & 2);
    gl_Position = vec4(2.0 * p - 1.0, 0.0, 1.0);
})";
        static constexpr auto fragment = R"(#version 130
uniform sampler2D luma;
uniform sampler2D chroma;
uniform int grid;
ivec2 center(sampler2D plane) {
    return (2 * ivec2(gl_FragCoord.xy) + 1) * textureSize(plane, 0) / (2 * grid);
}
void main() {
    gl_FragColor = vec4(texelFetch(luma, center(luma), 0).r, texelFetch(chroma, center(chroma), 0).rg, 1.0);
})";
        program_ = std::make_unique<QOpenGLShaderProgram>();
        if (!program_->addShaderFromSourceCode(QOpenGLShader::Vertex, vertex) ||
            !program_->addShaderFromSourceCode(QOpenGLShader::Fragment, fragment) || !program_->link())
        {
            return false;
        }
        target_ = std::make_unique<QOpenGLFramebufferObject>(size, size);
    }
    if (!target_ || !target_->isValid() || !target_->bind() || !program_->bind())
    {
        return false;
    }

    gl->glDisable(GL_SCISSOR_TEST);
    gl->glDisable(GL_BLEND);
    gl->glDisable(GL_DITHER);
    gl->glViewport(0, 0, size, size);
    gl->glActiveTexture(GL_TEXTURE0);
    gl->glBindTexture(GL_TEXTURE_2D, textures[0]);
    gl->glActiveTexture(GL_TEXTURE1);
    gl->glBindTexture(GL_TEXTURE_2D, textures[1]);
    program_->setUniformValue("luma", 0);
    program_->setUniformValue("chroma", 1);
    program_->setUniformValue("grid", size);
    gl->glDrawArrays(GL_TRIANGLES, 0, 3);

    gl->glBindBuffer(GL_PIXEL_PACK_BUFFER, 0);
    gl->glPixelStorei(GL_PACK_ROW_LENGTH, 0);
    gl->glPixelStorei(GL_PACK_SKIP_ROWS, 0);
    gl->glPixelStorei(GL_PACK_SKIP_PIXELS, 0);
    gl->glReadPixels(0, 0, size, size, GL_RGBA, GL_UNSIGNED_BYTE, pixels.data());
    return gl->glGetError() == GL_NO_ERROR;
#endif
}
