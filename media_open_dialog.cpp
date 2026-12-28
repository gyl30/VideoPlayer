#include <QDialogButtonBox>
#include <QFileDialog>
#include <QFileIconProvider>
#include <QGridLayout>
#include <QHBoxLayout>
#include <QHeaderView>
#include <QPushButton>
#include <QScreen>
#include <QToolButton>
#include <QTreeView>
#include <algorithm>
#include "dialog_title_bar.h"
#include "icon_loader.h"
#include "media_open_dialog.h"
#include "media_files.h"
#include "message_dialog.h"
#include "style_loader.h"
#include "theme.h"

namespace
{
class media_icon_provider final : public QFileIconProvider
{
   public:
    QIcon icon(IconType type) const override
    {
        if (type == Computer || type == Drive)
        {
            return computer_;
        }
        return type == Folder ? folder_ : QFileIconProvider::icon(type);
    }

    QIcon icon(const QFileInfo &file) const override
    {
        if (file.isDir())
        {
            return folder_;
        }
        if (is_audio_file(file.filePath()))
        {
            return audio_;
        }
        return is_video_file(file.filePath()) ? video_ : QFileIconProvider::icon(file);
    }

    QString type(const QFileInfo &file) const override
    {
        return file.isDir() ? QStringLiteral("文件夹") : QFileIconProvider::type(file);
    }

   private:
    const QIcon computer_ = load_icon("computer.svg");
    const QIcon folder_ = load_icon("playlist-folder.svg");
    const QIcon audio_ = load_icon("music.svg");
    const QIcon video_ = load_icon("video-file.svg");
};

void style_navigation(QFileDialog &dialog)
{
    // 只替换 Qt 的导航图标，保留路径历史、快捷键和视图切换行为。
    const auto set_icon = [&dialog](const char *name, const char *icon, const char *label)
    {
        if (auto *button = dialog.findChild<QToolButton *>(name))
        {
            button->setIcon(load_checkable_icon(icon));
            button->setFixedSize(32, 32);
            button->setIconSize(QSize(18, 18));
            button->setToolTip(label);
            button->setAccessibleName(label);
            button->setCursor(Qt::PointingHandCursor);
        }
    };
    set_icon("backButton", "nav-back.svg", "后退");
    set_icon("forwardButton", "nav-forward.svg", "前进");
    set_icon("toParentButton", "nav-up.svg", "上一级");
    set_icon("newFolderButton", "folder-add.svg", "新建文件夹");
    set_icon("listModeButton", "view-list.svg", "列表");
    set_icon("detailModeButton", "view-details.svg", "详细信息");
}

void style_file_list(QFileDialog &dialog)
{
    auto *view = dialog.findChild<QTreeView *>();
    if (!view)
    {
        return;
    }

    // 按字体为大小、类型和修改时间留出空间，已手动加宽的列保持原宽度。
    auto *header = view->header();
    header->setStretchLastSection(true);
    const QFontMetrics metrics(view->font());
    int column = 1;
    for (const auto *sample : {"999.99 MiB", "MPEG-4 视频", "2026-12-28 23:59:59"})
    {
        view->setColumnWidth(column, std::max(view->columnWidth(column), metrics.horizontalAdvance(sample) + 24));
        ++column;
    }
}

QPushButton *add_folder_button(QFileDialog &dialog)
{
    auto *folder = new QPushButton("打开当前文件夹", &dialog);
    folder->setObjectName("openCurrentFolder");
    folder->setAutoDefault(false);
    folder->setToolTip("将当前目录及其子目录中的媒体加入播放列表");

    // 将导入整目录的操作和打开所选文件分开，保留 Qt 对默认按钮和回车键的处理。
    auto *buttons = dialog.findChild<QDialogButtonBox *>();
    auto *grid = qobject_cast<QGridLayout *>(dialog.layout());
    if (grid && buttons)
    {
        grid->removeWidget(buttons);
        buttons->setOrientation(Qt::Horizontal);
        auto *footer = new QHBoxLayout;
        footer->addWidget(folder);
        footer->addStretch();
        footer->addWidget(buttons);
        grid->addLayout(footer, grid->rowCount(), 0, 1, -1);
        for (auto *button : buttons->buttons())
        {
            button->setIcon({});
            if (buttons->buttonRole(button) == QDialogButtonBox::AcceptRole)
            {
                button->setProperty("role", "primary");
            }
        }
    }
    else
    {
        dialog.layout()->addWidget(folder);
    }
    return folder;
}
}    // namespace

media_selection select_media(QWidget *parent)
{
    media_icon_provider icons;
    QFileDialog dialog(parent);
    // 使用 Qt 的选择器，在默认的文件多选和目录导航之外提供独立的目录导入操作。
    dialog.setOption(QFileDialog::DontUseNativeDialog);
    dialog.setOption(QFileDialog::HideNameFilterDetails);
    dialog.setWindowFlag(Qt::FramelessWindowHint);
    dialog.setSizeGripEnabled(true);
    dialog.setObjectName("mediaOpenDialog");
    dialog.setWindowTitle("打开媒体");
    dialog.setIconProvider(&icons);
    dialog.setFileMode(QFileDialog::ExistingFiles);
    dialog.setNameFilter(media_file_dialog_filter());
    dialog.setLabelText(QFileDialog::LookIn, "位置");
    dialog.setLabelText(QFileDialog::FileName, "文件名");
    dialog.setLabelText(QFileDialog::FileType, "文件类型");
    dialog.setLabelText(QFileDialog::Accept, "打开");
    dialog.setLabelText(QFileDialog::Reject, "取消");

    auto *open_folder = add_folder_button(dialog);
    dialog.layout()->setMenuBar(create_dialog_title_bar(&dialog, dialog.windowTitle()));
    dialog.layout()->setContentsMargins(16, 14, 16, 16);
    dialog.layout()->setSpacing(10);
    dialog.setProperty("lightSurface", current_theme().colors.text.lightness() < 128);
    dialog.setStyleSheet(load_dialog_stylesheet(":/styles/media_open_dialog.qss"));
    style_navigation(dialog);
    style_file_list(dialog);
    dialog.resize(dialog.size().expandedTo(QSize(800, 540)).boundedTo(dialog.screen()->availableGeometry().size()));

    QString folder;
    QObject::connect(open_folder,
                     &QPushButton::clicked,
                     &dialog,
                     [&]()
                     {
                         folder = dialog.directoryUrl().toLocalFile();
                         if (!folder.isEmpty())
                         {
                             // 不走 QFileDialog::accept 的文件校验，否则选中的子目录会被当作导航目标。
                             dialog.QDialog::accept();
                         }
                     });

    if (dialog.exec() != QDialog::Accepted)
    {
        return {};
    }
    if (folder.isEmpty())
    {
        return {dialog.selectedFiles(), false};
    }

    const QStringList files = collect_media_files_from_directory(folder);
    if (files.isEmpty())
    {
        show_error_message(parent, "当前文件夹及其子文件夹中没有可用的媒体文件");
    }
    return {files, true};
}
