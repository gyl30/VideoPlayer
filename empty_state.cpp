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

    constexpr int icon_size = 56;
    auto *icon = new QLabel(this);
    icon->setPixmap(load_icon(":/icons/open-media.svg", &theme_colors::placeholder).pixmap(QSize(icon_size, icon_size), devicePixelRatioF()));
    icon->setAlignment(Qt::AlignCenter);
    auto *title = new QLabel("打开文件开始播放", this);
    title->setObjectName("placeholderTitle");
    title->setAlignment(Qt::AlignCenter);
    auto *hint = new QLabel("也可以把文件或文件夹拖放到这里", this);
    hint->setObjectName("placeholderHint");
    hint->setAlignment(Qt::AlignCenter);

    auto *open_file = new QPushButton("打开文件", this);
    open_file->setObjectName("emptyStatePrimary");
    auto *open_folder = new QPushButton("打开文件夹", this);
    open_folder->setObjectName("emptyStateSecondary");
    auto *buttons = new QHBoxLayout();
    buttons->setSpacing(10);
    buttons->addStretch(1);
    for (QPushButton *button : {open_file, open_folder})
    {
        button->setCursor(Qt::PointingHandCursor);
        buttons->addWidget(button);
    }
    buttons->addStretch(1);

    auto *layout = new QVBoxLayout(this);
    layout->setSpacing(10);
    layout->addStretch(1);
    layout->addWidget(icon);
    layout->addWidget(title);
    layout->addWidget(hint);
    layout->addSpacing(10);
    layout->addLayout(buttons);
    layout->addStretch(1);

    connect(open_file, &QPushButton::clicked, this, &empty_state::open_file_requested);
    connect(open_folder, &QPushButton::clicked, this, &empty_state::open_folder_requested);
}
