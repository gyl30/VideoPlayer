#include <QLabel>
#include <QPushButton>
#include <QVBoxLayout>
#include "empty_state.h"
#include "icon_loader.h"

empty_state::empty_state(QWidget *parent) : QWidget(parent)
{
    setObjectName("emptyState");
    setAttribute(Qt::WA_StyledBackground, true);

    artwork_ = new QLabel(this);
    artwork_->setObjectName("placeholderArtwork");
    artwork_->setFixedSize(88, 88);
    auto *title = new QLabel("选择媒体开始播放", this);
    title->setObjectName("placeholderTitle");
    title->setAlignment(Qt::AlignCenter);
    auto *hint = new QLabel("将视频、音频或文件夹拖到这里", this);
    hint->setObjectName("placeholderHint");
    hint->setAlignment(Qt::AlignCenter);

    auto *open_media = new QPushButton(load_icon("open-media.svg", &theme_colors::primary_icon), "打开媒体", this);
    open_media->setObjectName("emptyStatePrimary");
    open_media->setCursor(Qt::PointingHandCursor);
    open_media->setIconSize(QSize(18, 18));
    open_media->setToolTip("打开文件或文件夹 (Ctrl+O)");

    auto *layout = new QVBoxLayout(this);
    layout->setSpacing(8);
    layout->addStretch(1);
    layout->addWidget(artwork_, 0, Qt::AlignCenter);
    layout->addWidget(title);
    layout->addWidget(hint);
    layout->addSpacing(14);
    layout->addWidget(open_media, 0, Qt::AlignCenter);
    layout->addStretch(1);

    connect(open_media, &QPushButton::clicked, this, &empty_state::open_media_requested);
}

void empty_state::apply_theme()
{
    const QIcon artwork(":/icons/" + current_theme().id + "/media-stack.svg");
    artwork_->setPixmap(artwork.pixmap(artwork_->size(), devicePixelRatioF()));
}
