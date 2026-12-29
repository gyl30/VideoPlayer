#include "ambient_sampler.h"
#include <QOpenGLContext>
#include <QScopeGuard>

#if !QT_CONFIG(opengles2)
#include <QOpenGLFunctions_3_0>
#include <QOpenGLVersionFunctionsFactory>

namespace
{
constexpr auto vertex = R"(#version 130
void main() {
    vec2 p = vec2((gl_VertexID << 1) & 2, gl_VertexID & 2);
    gl_Position = vec4(2.0 * p - 1.0, 0.0, 1.0);
})";
constexpr auto fragment = R"(#version 130
uniform sampler2D luma;
uniform sampler2D chroma;
uniform int samples;
uniform int radius;
uniform int size;
uniform int pass;
uniform int last;
uniform int weight;
ivec2 center(sampler2D plane, ivec2 point) {
    return (2 * point + 1) * textureSize(plane, 0) / (2 * size * samples);
}
void main() {
    ivec2 cell = ivec2(gl_FragCoord.xy);
    vec3 sum = vec3(0);
    if (pass == 0) {
        for (int y = 0; y < samples; ++y) {
            for (int x = 0; x < samples; ++x) {
                ivec2 p = cell * samples + ivec2(x, y);
                vec3 yuv = vec3(texelFetch(luma, center(luma, p), 0).r, texelFetch(chroma, center(chroma, p), 0).rg);
                sum += round(yuv * 255.0);
            }
        }
    } else {
        ivec2 axis = ivec2(pass & 1, 1 - (pass & 1));
        for (int i = -radius; i <= radius; ++i)
            sum += texelFetch(luma, clamp(cell + i * axis, ivec2(0), ivec2(size - 1)), 0).rgb;
    }
    if (pass == last) {
        vec3 yuv = vec3((ivec3(sum) + weight / 2) / weight) / 255.0;
        gl_FragData[0] = vec4(yuv.x);
        gl_FragData[1] = vec4(yuv.y);
        gl_FragData[2] = vec4(yuv.z);
    } else {
        gl_FragData[0] = vec4(sum, 1.0);
    }
})";
}  // namespace
#endif

void ambient_sampler::reset() { *this = ambient_sampler{}; }

bool ambient_sampler::sample(const GLuint (&textures)[3])
{
#if QT_CONFIG(opengles2)
    Q_UNUSED(textures);
    return false;
#else
    auto *context = QOpenGLContext::currentContext();
    if (!context || context->isOpenGLES() || context->format().profile() == QSurfaceFormat::CoreProfile)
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
    const auto restore = qScopeGuard(
        [&]
        {
            gl->glUseProgram(program);
            gl->glBindFramebuffer(GL_DRAW_FRAMEBUFFER, draw);
            gl->glBindFramebuffer(GL_READ_FRAMEBUFFER, read);
            gl->glPopAttrib();
        });

    if (!program_)
    {
        auto shader = std::make_unique<QOpenGLShaderProgram>();
        if (!shader->addShaderFromSourceCode(QOpenGLShader::Vertex, vertex) ||
            !shader->addShaderFromSourceCode(QOpenGLShader::Fragment, fragment) || !shader->link() || !shader->bind())
        {
            return false;
        }
        shader->setUniformValue("luma", 0);
        shader->setUniformValue("chroma", 1);
        shader->setUniformValue("samples", samples);
        shader->setUniformValue("size", size);
        shader->setUniformValue("radius", radius);
        shader->setUniformValue("last", passes);
        shader->setUniformValue("weight", weight);

        static_assert(weight * 255 < (1 << 24));
        for (auto &buffer : scratch_)
        {
            buffer = std::make_unique<QOpenGLFramebufferObject>(size, size, QOpenGLFramebufferObject::NoAttachment, GL_TEXTURE_2D, GL_RGBA32F);
            if (!buffer->isValid())
            {
                return false;
            }
        }
        target_ = std::make_unique<QOpenGLFramebufferObject>(size, size, QOpenGLFramebufferObject::NoAttachment, GL_TEXTURE_2D, GL_R8);
        target_->addColorAttachment(size, size, GL_R8);
        target_->addColorAttachment(size, size, GL_R8);
        const auto output = target_->textures();
        if (!target_->bind() || output.size() != 3)
        {
            return false;
        }
        constexpr GLenum attachments[] = {GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT1, GL_COLOR_ATTACHMENT2};
        gl->glDrawBuffers(3, attachments);
        for (int i = 0; i < 3; ++i)
        {
            textures_[i] = output[i];
            gl->glBindTexture(GL_TEXTURE_2D, textures_[i]);
            gl->glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR);
            gl->glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR);
            gl->glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
            gl->glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);
        }
        program_ = std::move(shader);
    }
    else if (!program_->bind())
    {
        return false;
    }
    gl->glDisable(GL_SCISSOR_TEST);
    gl->glDisable(GL_BLEND);
    gl->glDisable(GL_DITHER);
    gl->glViewport(0, 0, size, size);
    gl->glActiveTexture(GL_TEXTURE1);
    gl->glBindTexture(GL_TEXTURE_2D, textures[1]);
    gl->glActiveTexture(GL_TEXTURE0);
    const int pass_location = program_->uniformLocation("pass");
    GLuint source = textures[0];
    for (int pass = 0; pass <= passes; ++pass)
    {
        auto &out = pass == passes ? target_ : scratch_[pass % 2];
        if (!out->bind())
        {
            return false;
        }
        gl->glBindTexture(GL_TEXTURE_2D, source);
        program_->setUniformValue(pass_location, pass);
        gl->glDrawArrays(GL_TRIANGLES, 0, 3);
        source = out->texture();
    }
    return gl->glGetError() == GL_NO_ERROR;
#endif
}
