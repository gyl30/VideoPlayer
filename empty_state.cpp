#include <QHBoxLayout>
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

    auto *open_file = new QPushButton(load_icon("video-file.svg", &theme_colors::primary_icon), "打开文件", this);
    open_file->setObjectName("emptyStatePrimary");
    auto *open_folder = new QPushButton(load_icon("playlist-folder.svg", &theme_colors::icon), "打开文件夹", this);
    open_folder->setObjectName("emptyStateSecondary");
    auto *buttons = new QHBoxLayout();
    buttons->setSpacing(10);
    buttons->addStretch(1);
    for (QPushButton *button : {open_file, open_folder})
    {
        button->setCursor(Qt::PointingHandCursor);
        button->setIconSize(QSize(18, 18));
        buttons->addWidget(button);
    }
    buttons->addStretch(1);

    auto *layout = new QVBoxLayout(this);
    layout->setSpacing(8);
    layout->addStretch(1);
    layout->addWidget(artwork_, 0, Qt::AlignCenter);
    layout->addWidget(title);
    layout->addWidget(hint);
    layout->addSpacing(14);
    layout->addLayout(buttons);
    layout->addStretch(1);

    connect(open_file, &QPushButton::clicked, this, &empty_state::open_file_requested);
    connect(open_folder, &QPushButton::clicked, this, &empty_state::open_folder_requested);
}

void empty_state::apply_theme()
{
    const QIcon artwork(":/icons/" + current_theme().id + "/media-stack.svg");
    artwork_->setPixmap(artwork.pixmap(artwork_->size(), devicePixelRatioF()));
}
