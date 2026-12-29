#include <algorithm>
#include <array>
#include <cmath>
#include <QImage>
#include <QTransform>
#include "frame_image.h"
#include "hdr_tone_map.h"
#include "log.h"
#include "video_widget.h"

extern "C"
{
#include <libavutil/mathematics.h>
#include <libavutil/rational.h>
}

#ifndef GL_RG
#define GL_RG 0x8227
#endif

#ifndef GL_R16
#define GL_R16 0x822A
#endif

namespace
{
struct display_rect
{
    int width = 1;
    int height = 1;
};

AVRational forced_ratio(picture_fit fit)
{
    switch (fit)
    {
        case picture_fit::ratio_4_3:
            return {4, 3};
        case picture_fit::ratio_16_9:
            return {16, 9};
        case picture_fit::ratio_cinema:
            return {47, 20};
        case picture_fit::original:
        case picture_fit::crop:
        case picture_fit::stretch:
            break;
    }
    return {0, 1};
}

display_rect calculate_display_rect(int scr_width, int scr_height, int pic_width, int pic_height, AVRational pic_sar)
{
    AVRational aspect_ratio = pic_sar;
    int64_t width = 0;
    int64_t height = 0;

    if (scr_width <= 0 || scr_height <= 0 || pic_width <= 0 || pic_height <= 0)
    {
        return {};
    }

    if (av_cmp_q(aspect_ratio, av_make_q(0, 1)) <= 0)
    {
        aspect_ratio = av_make_q(1, 1);
    }

    aspect_ratio = av_mul_q(aspect_ratio, av_make_q(pic_width, pic_height));

    height = scr_height;
    width = av_rescale(height, aspect_ratio.num, aspect_ratio.den) & ~1LL;
    if (width > scr_width)
    {
        width = scr_width;
        height = av_rescale(width, aspect_ratio.den, aspect_ratio.num) & ~1LL;
    }

    return {std::max(1, static_cast<int>(width)), std::max(1, static_cast<int>(height))};
}

// 画面四周的留白用当前画面的模糊缩略图填充，压暗后不与画面本身混淆。
constexpr int k_ambient_size = 32;
constexpr GLfloat k_ambient_brightness = 0.6F;
using ambient_plane = std::array<uint8_t, static_cast<size_t>(k_ambient_size) * k_ambient_size>;

bool is_high_depth(const AVFrame *frame) { return frame->format == AV_PIX_FMT_YUV420P10; }

// 每格只取少量采样点，耗时与分辨率无关。10 位画面也折算为 8 位。
template <typename sample_type, int step = 1>
ambient_plane create_ambient_plane(const uint8_t *data, int linesize, int width, int height)
{
    constexpr int k_unit = sizeof(sample_type) == 1 ? 1 : 4;
    constexpr int k_samples = 4;
    constexpr int k_blur_radius = 3;
    constexpr int k_blur_passes = 2;
    constexpr int k_points = k_ambient_size * k_samples;
    static_assert(k_points == ambient_sampler::size);
    const auto position = [](int point, int length) { return static_cast<int>((2 * static_cast<int64_t>(point) + 1) * length / (2 * k_points)); };
    const auto index = [](int x, int y) { return (static_cast<size_t>(y) * k_ambient_size) + static_cast<size_t>(x); };

    std::array<float, std::tuple_size_v<ambient_plane>> cells{};
    for (int y = 0; y < k_points; ++y)
    {
        const auto *row = reinterpret_cast<const sample_type *>(data + (static_cast<ptrdiff_t>(position(y, height)) * linesize));
        for (int x = 0; x < k_points; ++x)
        {
            cells[index(x / k_samples, y / k_samples)] += static_cast<float>(row[step * position(x, width)]) / (k_samples * k_samples * k_unit);
        }
    }

    // 横向、纵向交替做均值模糊。
    for (int pass = 0; pass < k_blur_passes * 2; ++pass)
    {
        const auto source = cells;
        const bool horizontal = pass % 2 == 0;
        for (int y = 0; y < k_ambient_size; ++y)
        {
            for (int x = 0; x < k_ambient_size; ++x)
            {
                float sum = 0.0F;
                for (int offset = -k_blur_radius; offset <= k_blur_radius; ++offset)
                {
                    const int moved = std::clamp((horizontal ? x : y) + offset, 0, k_ambient_size - 1);
                    sum += horizontal ? source[index(moved, y)] : source[index(x, moved)];
                }
                cells[index(x, y)] = sum / (2 * k_blur_radius + 1);
            }
        }
    }

    ambient_plane plane{};
    std::transform(cells.begin(), cells.end(), plane.begin(), [](float value) { return static_cast<uint8_t>(std::min(std::lround(value), 255L)); });
    return plane;
}
}  // namespace

video_widget::video_widget(QWidget *parent) : QOpenGLWidget(parent) { LOG_INFO("video widget constructed"); }

video_widget::~video_widget()
{
    LOG_INFO("video widget destroying");
    if (context() != nullptr)
    {
        disconnect(context(), &QOpenGLContext::aboutToBeDestroyed, this, &video_widget::cleanup_gl_resources);
    }
    cleanup_gl_resources();
}

void video_widget::cleanup_gl_resources()
{
    const bool has_context = context() != nullptr && program_ != nullptr;
    if (has_context)
    {
        makeCurrent();
        sampler_.reset();
        cuda_.reset();
        glDeleteTextures(3, textures_);
        glDeleteTextures(3, ambient_textures_);
    }
    delete program_;
    program_ = nullptr;
    frame_uploaded_ = ambient_uploaded_ = false;
    std::fill(std::begin(textures_), std::end(textures_), 0);
    std::fill(std::begin(ambient_textures_), std::end(ambient_textures_), 0);
    tex_width_ = tex_height_ = 0;
    if (has_context)
    {
        doneCurrent();
    }
}

void video_widget::clear()
{
    if (context() && isValid())
    {
        makeCurrent();
        cuda_.reset();
        doneCurrent();
    }
    current_frame_ = nullptr;
    update();
}

bool video_widget::has_frame() const { return current_frame_ != nullptr && current_frame_->raw() != nullptr; }

void video_widget::set_stream_display(int rotation, AVRational sample_aspect_ratio)
{
    rotation_ = rotation;
    stream_aspect_ = sample_aspect_ratio;
    update();
}

void video_widget::set_picture_fit(picture_fit fit)
{
    fit_ = fit;
    update();
}

AVRational video_widget::display_aspect(const AVFrame *frame) const
{
    if (const AVRational ratio = forced_ratio(fit_); ratio.num > 0)
    {
        // 指定的是旋转后所见的宽高比，换算为旋转前的像素比例。
        const AVRational pixels = av_make_q(frame->height, frame->width);
        return av_mul_q(rotation_ % 180 != 0 ? av_inv_q(ratio) : ratio, pixels);
    }
    for (const AVRational aspect : {stream_aspect_, frame->sample_aspect_ratio})
    {
        if (aspect.num > 0 && aspect.den > 0)
        {
            return aspect;
        }
    }
    return AVRational{1, 1};
}

QImage video_widget::capture_frame() const
{
    if (!has_frame())
    {
        return {};
    }

    const AVFrame *raw = current_frame_->raw();
    std::shared_ptr<media_frame> downloaded;
    if (raw->format == AV_PIX_FMT_CUDA)
    {
        downloaded = cuda_download_pool{}.download(raw);
        if (!downloaded)
        {
            return {};
        }
        raw = downloaded->raw();
    }
    QImage image = render_frame(raw, {raw->width, raw->height});
    if (image.isNull())
    {
        return {};
    }

    const AVRational aspect = display_aspect(raw);
    const int target_width = std::max(1, static_cast<int>(std::lround(static_cast<double>(raw->width) * av_q2d(aspect))));
    if (target_width != image.width())
    {
        image = image.scaled(target_width, image.height(), Qt::IgnoreAspectRatio, Qt::SmoothTransformation);
    }
    return rotation_ == 0 ? image : image.transformed(QTransform().rotate(rotation_));
}

void video_widget::on_frame_ready(std::shared_ptr<media_frame> frame)
{
    if (frame == nullptr)
    {
        return;
    }

    frame_uploaded_ = ambient_uploaded_ = false;
    current_frame_ = std::move(frame);
    update();
}

void video_widget::initializeGL()
{
    LOG_INFO("video widget initialize gl");
    initializeOpenGLFunctions();

    if (context() != nullptr)
    {
        connect(context(), &QOpenGLContext::aboutToBeDestroyed, this, &video_widget::cleanup_gl_resources, Qt::UniqueConnection);
    }

    if (program_ != nullptr)
    {
        cleanup_gl_resources();
        makeCurrent();
    }

    program_ = new QOpenGLShaderProgram(this);
    program_->addShaderFromSourceCode(QOpenGLShader::Vertex,
                                      "#version 120\n"
                                      "attribute vec4 position;\n"
                                      "attribute vec2 texCoord;\n"
                                      "varying vec2 vTexCoord;\n"
                                      "void main() {\n"
                                      "    gl_Position = position;\n"
                                      "    vTexCoord = texCoord;\n"
                                      "}\n");

    program_->addShaderFromSourceCode(QOpenGLShader::Fragment,
                                      QString("#version 120\n") + k_tone_map_shader +
                                      "varying vec2 vTexCoord;\n"
                                      "uniform sampler2D texY;\n"
                                      "uniform sampler2D texU;\n"
                                      "uniform sampler2D texV;\n"
                                      "uniform bool nv12;\n"
                                      "uniform float sampleScale;\n"
                                      "uniform mat4 colorMatrix;\n"
                                      "uniform float brightness;\n"
                                      "void main() {\n"
                                      "    vec3 yuv;\n"
                                      "    yuv.x = texture2D(texY, vTexCoord).r;\n"
                                      "    yuv.yz = texture2D(texU, vTexCoord).rg;\n"
                                      "    if (!nv12) yuv.z = texture2D(texV, vTexCoord).r;\n"
                                      "    vec4 color = clamp(colorMatrix * vec4(yuv * sampleScale, 1.0), 0.0, 1.0);\n"
                                      "    gl_FragColor = vec4(tone_map(color.rgb) * brightness, 1.0);\n"
                                      "}\n");

    if (!program_->link())
    {
        LOG_ERROR("video widget shader link failed");
    }
    else
    {
        LOG_INFO("video widget shader linked successfully");
    }

    matrix_uniform_loc_ = program_->uniformLocation("colorMatrix");
    glGenTextures(3, textures_);
    glGenTextures(3, ambient_textures_);
    tex_width_ = 0;
    tex_height_ = 0;
    frame_uploaded_ = ambient_uploaded_ = false;
    for (const auto *planes : {textures_, ambient_textures_})
    {
        for (int i = 0; i < 3; ++i)
        {
            glBindTexture(GL_TEXTURE_2D, planes[i]);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);
        }
    }
}

void video_widget::resizeGL(int w, int h) { glViewport(0, 0, w, h); }

void video_widget::paintGL()
{
    glClearColor(0.0F, 0.0F, 0.0F, 1.0F);
    glClear(GL_COLOR_BUFFER_BIT);

    if (current_frame_ == nullptr)
    {
        return;
    }

    if (!program_->bind())
    {
        LOG_ERROR("video widget failed to bind shader program");
        return;
    }

    const QSizeF scale = picture_scale();
    const bool margins = scale.width() < 1.0 || scale.height() < 1.0;
    if (!prepare_textures(margins))
    {
        program_->release();
        return;
    }
    const auto *raw = current_frame_->raw();
    program_->setUniformValue("texY", 0);
    program_->setUniformValue("texU", 1);
    program_->setUniformValue("texV", 2);

    const hdr_parameters hdr = read_hdr_parameters(raw);
    program_->setUniformValue("hdrTransfer", static_cast<GLint>(hdr.transfer));
    program_->setUniformValue("hdrPeak", hdr.peak);
    program_->setUniformValue("hdrGamut", hdr.gamut);

    if (matrix_uniform_loc_ >= 0)
    {
        program_->setUniformValue(matrix_uniform_loc_, get_color_matrix(raw->colorspace, raw->color_range));
    }

    const auto x_scale = static_cast<GLfloat>(scale.width());
    const auto y_scale = static_cast<GLfloat>(scale.height());
    if (margins)
    {
        program_->setUniformValue("nv12", 0);
        program_->setUniformValue("sampleScale", 1.0F);
        // 着色器只需处理留边。按实际帧缓冲像素向上取整，覆盖边界像素。
        const auto draw = [this] { draw_picture(ambient_textures_, 1.0F, 1.0F, k_ambient_brightness); };
        if (glIsEnabled(GL_SCISSOR_TEST))
        {
            draw();
        }
        else
        {
            GLint viewport[4];
            glGetIntegerv(GL_VIEWPORT, viewport);
            const auto [x, y, w, h] = viewport;
            const bool sides = x_scale < 1.0F;
            const int margin = static_cast<int>(std::ceil((sides ? w * (1.0 - x_scale) : h * (1.0 - y_scale)) / 2));
            glEnable(GL_SCISSOR_TEST);
            glScissor(x, y, sides ? margin : w, sides ? h : margin);
            draw();
            glScissor(sides ? x + w - margin : x, sides ? y : y + h - margin, sides ? margin : w, sides ? h : margin);
            draw();
            glDisable(GL_SCISSOR_TEST);
        }
    }
    // 10 位数据存放在 16 位纹理的低位，折算成与 8 位相同的刻度。
    const bool direct = raw->format == AV_PIX_FMT_CUDA;
    program_->setUniformValue("nv12", direct || raw->format == AV_PIX_FMT_NV12 ? 1 : 0);
    program_->setUniformValue("sampleScale", is_high_depth(raw) ? 65535.0F / 1020.0F : 1.0F);
    draw_picture(direct ? cuda_.textures() : textures_, x_scale, y_scale, 1.0F);
    program_->release();
}

QSizeF video_widget::picture_scale() const
{
    const AVFrame *raw = current_frame_->raw();
    if (fit_ == picture_fit::stretch)
    {
        return {1.0, 1.0};
    }
    const int widget_width = std::max(width(), 1);
    const int widget_height = std::max(height(), 1);
    const AVRational aspect = display_aspect(raw);
    const bool sideways = rotation_ % 180 != 0;
    const display_rect rect = sideways ? calculate_display_rect(widget_width, widget_height, raw->height, raw->width, av_inv_q(aspect))
                                       : calculate_display_rect(widget_width, widget_height, raw->width, raw->height, aspect);
    const QSizeF scale(static_cast<double>(rect.width) / widget_width, static_cast<double>(rect.height) / widget_height);
    // 裁剪时放大到较窄的一边也占满，超出控件的部分不会显示。
    return fit_ == picture_fit::crop ? scale / std::min(scale.width(), scale.height()) : scale;
}

QRect video_widget::picture_rect() const
{
    if (!has_frame())
    {
        return {};
    }
    const QSizeF scale = picture_scale();
    const QSizeF size(width() * scale.width(), height() * scale.height());
    return QRectF((width() - size.width()) / 2.0, (height() - size.height()) / 2.0, size.width(), size.height()).toRect();
}

QSize video_widget::picture_size() const
{
    if (!has_frame())
    {
        return {};
    }
    const QSize size(current_frame_->raw()->width, current_frame_->raw()->height);
    return rotation_ % 180 != 0 ? size.transposed() : size;
}

bool video_widget::prepare_textures(bool margins)
{
    const AVFrame *frame = current_frame_->raw();
    if (frame->format == AV_PIX_FMT_CUDA)
    {
        if (frame_uploaded_ || cuda_.upload(frame))
        {
            frame_uploaded_ = true;
            if (!margins || ambient_uploaded_)
            {
                return true;
            }
            if (sampler_.sample(cuda_.textures(), frame->width, frame->height))
            {
                upload_ambient_light(frame);
                ambient_uploaded_ = true;
                return true;
            }
            LOG_WARN("CUDA ambient sampling failed, using host transfer");
        }
        emit cuda_output_failed();
        auto downloaded = cuda_download_pool{}.download(frame);
        if (!downloaded)
        {
            LOG_ERROR("CUDA frame download failed");
            return false;
        }
        current_frame_ = std::move(downloaded);
        frame = current_frame_->raw();
        frame_uploaded_ = false;
    }
    if (!frame_uploaded_)
    {
        upload_frame(frame);
        frame_uploaded_ = true;
    }
    if (margins && !ambient_uploaded_)
    {
        upload_ambient_light(frame);
        ambient_uploaded_ = true;
    }
    return true;
}

void video_widget::upload_frame(const AVFrame *frame)
{
    const bool high_depth = is_high_depth(frame);
    const bool nv12 = frame->format == AV_PIX_FMT_NV12;
    const GLenum type = high_depth ? GL_UNSIGNED_SHORT : GL_UNSIGNED_BYTE;
    const bool resize = frame->width != tex_width_ || frame->height != tex_height_ || frame->format != tex_format_;
    tex_width_ = frame->width;
    tex_height_ = frame->height;
    tex_format_ = frame->format;
    glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
    for (int i = 0; i < (nv12 ? 2 : 3); ++i)
    {
        const GLenum format = nv12 && i == 1 ? GL_RG : GL_RED;
        const int w = i == 0 ? tex_width_ : (tex_width_ + 1) / 2;
        const int h = i == 0 ? tex_height_ : (tex_height_ + 1) / 2;
        glBindTexture(GL_TEXTURE_2D, textures_[i]);
        if (resize)
        {
            glTexImage2D(GL_TEXTURE_2D, 0, high_depth ? GL_R16 : static_cast<GLint>(format), w, h, 0, format, type, nullptr);
        }
        glPixelStorei(GL_UNPACK_ROW_LENGTH, frame->linesize[i] / (high_depth || format == GL_RG ? 2 : 1));
        glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, w, h, format, type, frame->data[i]);
    }
    glPixelStorei(GL_UNPACK_ROW_LENGTH, 0);
}

void video_widget::upload_ambient_light(const AVFrame *frame)
{
    for (int i = 0; i < 3; ++i)
    {
        const int width = (i == 0) ? frame->width : (frame->width + 1) / 2;
        const int height = (i == 0) ? frame->height : (frame->height + 1) / 2;
        ambient_plane plane;
        if (frame->format == AV_PIX_FMT_CUDA)
        {
            constexpr int size = ambient_sampler::size;
            plane = create_ambient_plane<uint8_t, 4>(sampler_.pixels.data() + i, size * 4, size, size);
        }
        else if (frame->format == AV_PIX_FMT_NV12 && i != 0)
        {
            plane = create_ambient_plane<uint8_t, 2>(frame->data[1] + (i - 1), frame->linesize[1], width, height);
        }
        else
        {
            plane = is_high_depth(frame) ? create_ambient_plane<uint16_t>(frame->data[i], frame->linesize[i], width, height)
                                         : create_ambient_plane<uint8_t>(frame->data[i], frame->linesize[i], width, height);
        }
        glBindTexture(GL_TEXTURE_2D, ambient_textures_[i]);
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RED, k_ambient_size, k_ambient_size, 0, GL_RED, GL_UNSIGNED_BYTE, plane.data());
    }
}

void video_widget::draw_picture(const GLuint (&textures)[3], GLfloat x_scale, GLfloat y_scale, GLfloat brightness)
{
    for (int i = 0; i < 3; ++i)
    {
        glActiveTexture(static_cast<GLenum>(GL_TEXTURE0 + i));
        glBindTexture(GL_TEXTURE_2D, textures[i]);
    }
    program_->setUniformValue("brightness", brightness);

    const GLfloat vertices[] = {-x_scale, -y_scale, x_scale, -y_scale, -x_scale, y_scale, x_scale, y_scale};
    // 顶点顺序为左下、右下、左上、右上，每行对应顺时针旋转 0、90、180、270 度。
    static const GLfloat texCoords[4][8] = {
        {0.0F, 1.0F, 1.0F, 1.0F, 0.0F, 0.0F, 1.0F, 0.0F},
        {1.0F, 1.0F, 1.0F, 0.0F, 0.0F, 1.0F, 0.0F, 0.0F},
        {1.0F, 0.0F, 0.0F, 0.0F, 1.0F, 1.0F, 0.0F, 1.0F},
        {0.0F, 0.0F, 0.0F, 1.0F, 1.0F, 0.0F, 1.0F, 1.0F},
    };

    const int posLoc = program_->attributeLocation("position");
    program_->enableAttributeArray(posLoc);
    program_->setAttributeArray(posLoc, vertices, 2);

    const int texLoc = program_->attributeLocation("texCoord");
    program_->enableAttributeArray(texLoc);
    program_->setAttributeArray(texLoc, texCoords[rotation_ / 90], 2);

    glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);

    program_->disableAttributeArray(posLoc);
    program_->disableAttributeArray(texLoc);
}

QMatrix4x4 video_widget::get_color_matrix(AVColorSpace space, AVColorRange range)
{
    QMatrix4x4 mat;

    float kr = 0.299F;
    float kb = 0.114F;

    if (space == AVCOL_SPC_BT709)
    {
        kr = 0.2126F;
        kb = 0.0722F;
    }
    else if (space == AVCOL_SPC_BT2020_NCL || space == AVCOL_SPC_BT2020_CL)
    {
        kr = 0.2627F;
        kb = 0.0593F;
    }

    const float kg = 1.0F - kr - kb;

    const float uv_off = 128.0F / 255.0F;
    float y_off = 0.0F;
    float y_scale = 1.0F;
    float uv_scale = 1.0F;

    if (range != AVCOL_RANGE_JPEG)
    {
        y_off = 16.0F / 255.0F;
        y_scale = 255.0F / (235.0F - 16.0F);
        uv_scale = 255.0F / (240.0F - 16.0F);
    }

    const float r_v = 2.0F * (1.0F - kr);
    const float b_u = 2.0F * (1.0F - kb);
    const float g_u = -(b_u * kb) / kg;
    const float g_v = -(r_v * kr) / kg;

    const float r_y_coeff = y_scale;
    const float r_v_coeff = r_v * uv_scale;
    const float r_const = -(y_scale * y_off) - (r_v * uv_scale * uv_off);

    const float g_y_coeff = y_scale;
    const float g_u_coeff = g_u * uv_scale;
    const float g_v_coeff = g_v * uv_scale;
    const float g_const = -(y_scale * y_off) - (g_u * uv_scale * uv_off) - (g_v * uv_scale * uv_off);

    const float b_y_coeff = y_scale;
    const float b_u_coeff = b_u * uv_scale;
    const float b_const = -(y_scale * y_off) - (b_u * uv_scale * uv_off);

    mat.setRow(0, QVector4D(r_y_coeff, 0.0F, r_v_coeff, r_const));
    mat.setRow(1, QVector4D(g_y_coeff, g_u_coeff, g_v_coeff, g_const));
    mat.setRow(2, QVector4D(b_y_coeff, b_u_coeff, 0.0F, b_const));
    mat.setRow(3, QVector4D(0.0F, 0.0F, 0.0F, 1.0F));

    return mat;
}
