#ifndef VIDEO_WIDGET_H
#define VIDEO_WIDGET_H

#include <memory>
#include <utility>
#include <QOpenGLWidget>
#include <QOpenGLFunctions>
#include <QOpenGLContext>
#include <QOpenGLShaderProgram>
#include <QOpenGLTexture>
#include <QMatrix4x4>
#include <QImage>
#include "ambient_sampler.h"
#include "cuda_texture.h"
#include "hardware_frame.h"

extern "C"
{
#include <libavutil/pixfmt.h>
#include "libavutil/pixdesc.h"
}

class QString;

// 画面在窗口中的摆放方式，前几种保持指定的宽高比。
enum class picture_fit
{
    original,
    ratio_4_3,
    ratio_16_9,
    ratio_cinema,
    crop,
    stretch,
};

class video_widget : public QOpenGLWidget, protected QOpenGLFunctions
{
    Q_OBJECT

   public:
    explicit video_widget(QWidget *parent = nullptr);
    ~video_widget() override;

   public:
    void clear();
    [[nodiscard]] bool has_frame() const;
    // 设置当前媒体的顺时针旋转角度（90 的倍数）和容器像素宽高比，容器比例无效时采用帧自带的比例。
    void set_stream_display(int rotation, AVRational sample_aspect_ratio);
    void set_picture_fit(picture_fit fit);
    // 画面在控件中的位置，裁剪填满时会超出控件；没有画面时为空。
    [[nodiscard]] QRect picture_rect() const;
    // 旋转后的影片尺寸。
    [[nodiscard]] QSize picture_size() const;
    // 按屏幕显示的颜色、比例和方向生成当前画面，没有画面时返回空图像。
    [[nodiscard]] QImage capture_frame() const;

   signals:
    void cuda_output_failed();

   public slots:
    void on_frame_ready(std::shared_ptr<media_frame> frame);

   protected:
    void initializeGL() override;
    void resizeGL(int w, int h) override;
    void paintGL() override;

   private:
    void cleanup_gl_resources();
    // 画面占控件宽高的比例。
    [[nodiscard]] QSizeF picture_scale() const;
    [[nodiscard]] AVRational display_aspect(const AVFrame *frame) const;
    bool prepare_textures(bool margins);
    void upload_frame(const AVFrame *frame);
    void upload_ambient_light(const AVFrame *frame);
    void draw_picture(const GLuint (&textures)[3], GLfloat x_scale, GLfloat y_scale, GLfloat brightness);
    static QMatrix4x4 get_color_matrix(AVColorSpace space, AVColorRange range);

   private:
    int tex_width_ = 0;
    int tex_height_ = 0;
    int tex_format_ = AV_PIX_FMT_NONE;
    cuda_texture cuda_;
    ambient_sampler sampler_;
    GLuint textures_[3] = {0, 0, 0};
    GLuint ambient_textures_[3] = {0, 0, 0};
    bool frame_uploaded_ = false;
    bool ambient_uploaded_ = false;
    QOpenGLShaderProgram *program_ = nullptr;
    std::shared_ptr<media_frame> current_frame_ = nullptr;
    int rotation_ = 0;
    picture_fit fit_ = picture_fit::original;
    AVRational stream_aspect_{0, 1};
    int matrix_uniform_loc_ = -1;
};

#endif
