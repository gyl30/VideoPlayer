#ifndef MEDIA_OPEN_DIALOG_H
#define MEDIA_OPEN_DIALOG_H

#include <QStringList>

class QWidget;

struct media_selection
{
    QStringList files;
    bool from_folder = false;
};

[[nodiscard]] media_selection select_media(QWidget *parent);

#endif
