#include <QDialog>
#include <QHBoxLayout>
#include <QLabel>
#include <QPushButton>
#include "dialog_title_bar.h"
#include "icon_loader.h"

QWidget *create_dialog_title_bar(QDialog *dialog, const QString &title)
{
    auto *title_bar = new QWidget(dialog);
    title_bar->setObjectName("dialogTitleBar");
    title_bar->setFixedHeight(current_theme().title_bar_height);
    // 留出主题边框，避免被内容盖住。
    const int frame = current_theme().frame_width;
    dialog->setContentsMargins(frame, frame, frame, frame);

    auto *label = new QLabel(title, title_bar);
    label->setObjectName("dialogTitleLabel");

    auto *btn_close = new QPushButton(load_icon(":/icons/title-close.svg", &theme_colors::title_icon), QString(), title_bar);
    btn_close->setObjectName("dialogCloseButton");
    btn_close->setCursor(Qt::PointingHandCursor);
    btn_close->setIconSize(QSize(current_theme().title_icon_size, current_theme().title_icon_size));
    btn_close->setToolTip("关闭");
    btn_close->setAccessibleName("关闭");
    btn_close->setFocusPolicy(Qt::NoFocus);
    QObject::connect(btn_close, &QPushButton::clicked, dialog, &QDialog::reject);

    auto *layout = new QHBoxLayout(title_bar);
    layout->setSpacing(0);
    if (current_theme().buttons_on_left)
    {
        // 右侧留出与关闭按钮相同的宽度，使标题居中。
        constexpr int k_side_width = 32;
        layout->setContentsMargins(6, 0, k_side_width - 6, 0);
        layout->addWidget(btn_close);
        label->setAlignment(Qt::AlignCenter);
        layout->addWidget(label, 1);
    }
    else
    {
        layout->setContentsMargins(14, 0, 0, 0);
        layout->addWidget(label);
        layout->addStretch(1);
        layout->addWidget(btn_close);
    }
    return title_bar;
}
