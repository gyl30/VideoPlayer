#include <QFontMetrics>
#include <QLabel>
#include <QVBoxLayout>
#include <algorithm>
#include "audio_placeholder.h"
#include "icon_loader.h"

audio_placeholder::audio_placeholder(QWidget *parent) : QWidget(parent)
{
    setObjectName("audioPlaceholder");
    setAttribute(Qt::WA_StyledBackground, true);
    setAttribute(Qt::WA_TransparentForMouseEvents);

    artwork_ = new QLabel(this);
    artwork_->setObjectName("placeholderArtwork");
    title_ = new QLabel(this);
    title_->setObjectName("placeholderTitle");
    title_->setTextFormat(Qt::PlainText);
    // 长文件名按可用宽度省略，不撑宽窗口。
    title_->setSizePolicy(QSizePolicy::Ignored, QSizePolicy::Preferred);
    hint_ = new QLabel(this);
    hint_->setObjectName("placeholderHint");

    auto *layout = new QVBoxLayout(this);
    layout->setSpacing(10);
    layout->addStretch(1);
    for (QLabel *label : {artwork_, title_, hint_})
    {
        label->setAlignment(Qt::AlignCenter);
        layout->addWidget(label);
    }
    layout->addStretch(1);
    hide();
}

void audio_placeholder::apply_theme()
{
    const auto icon = load_icon("music.svg", &theme_colors::accent);
    artwork_->setPixmap(icon.pixmap(QSize(56, 56), devicePixelRatioF()));
    update_title();
}

void audio_placeholder::set_title(const QString &title)
{
    full_title_ = title;
    update_title();
}

void audio_placeholder::set_hint(const QString &hint) { hint_->setText(hint); }

void audio_placeholder::resizeEvent(QResizeEvent *event)
{
    QWidget::resizeEvent(event);
    update_title();
}

void audio_placeholder::update_title()
{
    constexpr int margin = 24;
    title_->setText(title_->fontMetrics().elidedText(full_title_, Qt::ElideMiddle, std::max(0, width() - margin * 2)));
}
