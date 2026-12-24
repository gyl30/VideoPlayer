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
    title_bar->setFixedHeight(44);

    auto *label = new QLabel(title, title_bar);
    label->setObjectName("dialogTitleLabel");

    auto *btn_close = new QPushButton(load_icon(":/icons/title-close.svg"), QString(), title_bar);
    btn_close->setObjectName("dialogCloseButton");
    btn_close->setCursor(Qt::PointingHandCursor);
    btn_close->setIconSize(QSize(14, 14));
    btn_close->setToolTip("关闭");
    btn_close->setAccessibleName("关闭");
    btn_close->setFocusPolicy(Qt::NoFocus);
    QObject::connect(btn_close, &QPushButton::clicked, dialog, &QDialog::reject);

    auto *layout = new QHBoxLayout(title_bar);
    layout->setContentsMargins(14, 0, 0, 0);
    layout->setSpacing(0);
    layout->addWidget(label);
    layout->addStretch(1);
    layout->addWidget(btn_close);
    return title_bar;
}
