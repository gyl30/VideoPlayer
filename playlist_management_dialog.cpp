#include "playlist_management_dialog.h"

#include <QComboBox>
#include <QFileInfo>
#include <QHBoxLayout>
#include <QLabel>
#include <QListWidget>
#include <QPushButton>
#include <QScreen>
#include <QVBoxLayout>
#include "dialog_title_bar.h"
#include "icon_loader.h"
#include "media_files.h"
#include "playlist_name_dialog.h"
#include "style_loader.h"

namespace
{
QPushButton *make_button(QWidget *parent, const QString &text, const QString &role)
{
    auto *button = new QPushButton(text, parent);
    button->setProperty("role", role);
    button->setCursor(Qt::PointingHandCursor);
    button->setAutoDefault(false);
    return button;
}
}    // namespace

playlist_management_dialog::playlist_management_dialog(const playlist_store &store, QWidget *parent) : QDialog(parent), temp_store_(store)
{
    setWindowFlags(Qt::Dialog | Qt::FramelessWindowHint);
    setModal(true);
    setWindowTitle("管理播放列表");
    resize(QSize(920, 560).boundedTo(screen()->availableGeometry().size()));
    setObjectName("playlistManagementDialog");
    setProperty("lightSurface", current_theme().colors.text.lightness() < 128);
    setStyleSheet(load_stylesheet_resource(":/styles/playlist_management_dialog.qss"));

    auto *root = new QVBoxLayout(this);
    root->setContentsMargins(0, 0, 0, 0);
    root->setSpacing(0);
    root->addWidget(create_dialog_title_bar(this, windowTitle()));

    auto *body = new QHBoxLayout();
    body->setContentsMargins(20, 14, 20, 18);
    body->setSpacing(16);
    select_all_ = make_button(this, "全选", "link");
    body->addLayout(create_panel(source_, "来源列表", select_all_), 1);
    source_.files->setSelectionMode(QAbstractItemView::ExtendedSelection);

    auto *transfer = new QVBoxLayout();
    transfer->setSpacing(12);
    transfer->addStretch();
    copy_ = make_button(this, "复制", "transfer");
    move_ = make_button(this, "移动", "transfer");
    copy_->setIcon(load_icon("copy-entries.svg"));
    move_->setIcon(load_icon("transfer.svg"));
    for (auto *button : {copy_, move_})
    {
        button->setIconSize(QSize(18, 18));
        button->setMinimumWidth(94);
        transfer->addWidget(button);
    }
    copy_->setToolTip("复制到目标列表，保留来源中的文件");
    move_->setToolTip("移动到目标列表，同时从来源列表移除");
    transfer->addStretch();
    body->addLayout(transfer);

    auto *create = make_button(this, "新建列表", "link");
    create->setIcon(load_icon("playlist-add.svg", &theme_colors::accent));
    body->addLayout(create_panel(target_, "目标列表", create), 1);
    target_.files->setSelectionMode(QAbstractItemView::NoSelection);
    root->addLayout(body, 1);

    auto *footer = new QWidget(this);
    footer->setObjectName("playlistActionFooter");
    footer->setAttribute(Qt::WA_StyledBackground);
    auto *actions = new QHBoxLayout(footer);
    actions->setContentsMargins(20, 14, 20, 14);
    actions->setSpacing(12);
    remove_ = make_button(footer, "从列表移除", "remove");
    remove_->setIcon(load_icon("remove-entry.svg", &theme_colors::error));
    remove_->setToolTip("只从来源列表移除，不删除本地文件");
    status_ = new QLabel(footer);
    status_->setObjectName("managementStatus");
    status_->setWordWrap(true);
    auto *cancel = make_button(footer, "取消", "secondary");
    auto *save = make_button(footer, "保存更改", "primary");
    save->setDefault(true);
    actions->addWidget(remove_);
    actions->addWidget(status_, 1);
    actions->addWidget(cancel);
    actions->addWidget(save);
    root->addWidget(footer);

    const int active = temp_store_.active_index();
    source_.playlist->setCurrentIndex(active);
    target_.playlist->setPlaceholderText("请选择目标列表");
    target_.playlist->setCurrentIndex(temp_store_.playlist_count() < 2 ? -1 : (active == 0 ? 1 : 0));
    refresh_files(source_);
    refresh_files(target_);
    update_actions();
    setTabOrder(source_.playlist, select_all_);
    setTabOrder(select_all_, source_.files);
    setTabOrder(target_.playlist, create);
    setTabOrder(create, target_.files);
    source_.files->setFocus();

    connect(source_.playlist,
            &QComboBox::currentIndexChanged,
            this,
            [this]()
            {
                refresh_files(source_);
                update_actions();
            });
    connect(target_.playlist,
            &QComboBox::currentIndexChanged,
            this,
            [this]()
            {
                refresh_files(target_);
                update_actions();
            });
    connect(source_.files, &QListWidget::itemSelectionChanged, this, &playlist_management_dialog::update_actions);
    connect(select_all_,
            &QPushButton::clicked,
            this,
            [this]()
            {
                if (source_.files->selectedItems().size() == source_.files->count())
                {
                    source_.files->clearSelection();
                }
                else
                {
                    source_.files->selectAll();
                }
            });
    connect(create, &QPushButton::clicked, this, &playlist_management_dialog::create_target);
    connect(copy_, &QPushButton::clicked, this, [this]() { apply_operation(operation::copy); });
    connect(move_, &QPushButton::clicked, this, [this]() { apply_operation(operation::move); });
    connect(remove_, &QPushButton::clicked, this, [this]() { apply_operation(operation::remove); });
    connect(cancel, &QPushButton::clicked, this, &QDialog::reject);
    connect(save, &QPushButton::clicked, this, &QDialog::accept);
}

const playlist_store &playlist_management_dialog::result_store() const { return temp_store_; }

QString playlist_management_dialog::panel::id() const { return playlist->currentData().toString(); }

QVBoxLayout *playlist_management_dialog::create_panel(panel &side, const QString &title, QPushButton *action)
{
    auto *layout = new QVBoxLayout();
    layout->setSpacing(10);
    auto *heading = new QHBoxLayout();
    auto *label = new QLabel(title, this);
    label->setProperty("sectionTitle", true);
    side.count = new QLabel(this);
    side.count->setObjectName("fileCount");
    heading->addWidget(label);
    heading->addWidget(side.count, 1);
    heading->addWidget(action);
    layout->addLayout(heading);

    side.playlist = new QComboBox(this);
    side.playlist->setAccessibleName(title);
    side.playlist->setSizeAdjustPolicy(QComboBox::AdjustToMinimumContentsLengthWithIcon);
    side.playlist->setCursor(Qt::PointingHandCursor);
    side.playlist->setIconSize(QSize(20, 20));
    const auto folder = load_icon("playlist-folder.svg");
    for (const playlist_entry &entry : temp_store_.playlists())
    {
        side.playlist->addItem(folder, entry.name, entry.id);
    }
    label->setBuddy(side.playlist);
    layout->addWidget(side.playlist);

    side.files = new QListWidget(this);
    side.files->setAccessibleName(title + "中的文件");
    side.files->setVerticalScrollMode(QAbstractItemView::ScrollPerPixel);
    side.files->setHorizontalScrollBarPolicy(Qt::ScrollBarAlwaysOff);
    side.files->setTextElideMode(Qt::ElideMiddle);
    side.files->setUniformItemSizes(true);
    side.files->setIconSize(QSize(18, 18));
    auto *placeholder = new QVBoxLayout(side.files->viewport());
    side.empty = new QLabel(side.files->viewport());
    side.empty->setObjectName("emptyFiles");
    side.empty->setAlignment(Qt::AlignCenter);
    side.empty->setWordWrap(true);
    side.empty->setAttribute(Qt::WA_TransparentForMouseEvents);
    placeholder->addWidget(side.empty);
    layout->addWidget(side.files, 1);
    return layout;
}

void playlist_management_dialog::refresh_files(panel &side)
{
    side.files->clear();
    side.playlist->setToolTip(side.playlist->currentText());
    const playlist_entry *entry = temp_store_.playlist_by_id(side.id());
    if (entry != nullptr)
    {
        const auto video = load_icon("video-file.svg");
        const auto audio = load_icon("music.svg");
        for (const QString &path : entry->paths)
        {
            auto *item = new QListWidgetItem(is_audio_file(path) ? audio : video, QFileInfo(path).fileName(), side.files);
            item->setToolTip(path);
        }
    }
    side.count->setText(QString("%1 个文件").arg(side.files->count()));
    side.empty->setText(entry == nullptr ? "点击「新建列表」创建目标" : "此列表暂无文件");
    side.empty->setVisible(side.files->count() == 0);
}

void playlist_management_dialog::update_actions()
{
    const int total = source_.files->count();
    const auto selected = source_.files->selectedItems().size();
    const bool can_transfer = selected > 0 && !target_.id().isEmpty() && source_.id() != target_.id();
    copy_->setEnabled(can_transfer);
    move_->setEnabled(can_transfer);
    remove_->setEnabled(selected > 0);
    select_all_->setEnabled(total > 0);
    select_all_->setText(total > 0 && selected == total ? "取消全选" : "全选");
    select_all_->setToolTip(select_all_->text() + "来源列表中的文件");
    source_.count->setText(selected > 0 ? QString("已选 %1 / %2").arg(selected).arg(total) : QString("%1 个文件").arg(total));
    if (selected == 0)
    {
        status_->setText(total > 0 ? "按住 Ctrl 或 Shift 可多选文件" : "来源列表中没有文件");
    }
    else if (!can_transfer)
    {
        status_->setText("请选择其他目标列表或新建列表");
    }
    else
    {
        status_->setText("操作只影响播放列表，不会更改本地文件");
    }
}

void playlist_management_dialog::create_target()
{
    bool accepted = false;
    const QString name = playlist_name_dialog::get_text(this, "新建播放列表", "播放列表名称", "创建", {}, &accepted);
    if (!accepted || name.isEmpty())
    {
        return;
    }
    const QString id = temp_store_.create_playlist(name);
    const auto folder = load_icon("playlist-folder.svg");
    for (auto *combo : {source_.playlist, target_.playlist})
    {
        combo->addItem(folder, name, id);
    }
    target_.playlist->setCurrentIndex(target_.playlist->count() - 1);
    status_->setText("已新建目标列表，保存后生效");
}

void playlist_management_dialog::apply_operation(operation action)
{
    QList<int> rows;
    for (const auto *item : source_.files->selectedItems())
    {
        rows.append(source_.files->row(item));
    }
    const QString source = source_.id();
    const QString target = target_.id();
    if (rows.isEmpty() || (action != operation::remove && (target.isEmpty() || target == source)))
    {
        return;
    }

    QString message;
    if (action == operation::copy)
    {
        const int before = target_.files->count();
        if (!temp_store_.copy_rows(source, rows, target))
        {
            status_->setText("所选文件已在目标列表中");
            return;
        }
        refresh_files(target_);
        message = QString("已复制 %1 个文件").arg(target_.files->count() - before);
    }
    else
    {
        if (action == operation::move)
        {
            temp_store_.move_rows(source, rows, target);
            message = QString("已移动 %1 个文件").arg(rows.size());
        }
        else
        {
            temp_store_.remove_rows(source, rows);
            message = QString("已移除 %1 个文件").arg(rows.size());
        }
        refresh_files(source_);
        if (target == source || action == operation::move)
        {
            refresh_files(target_);
        }
    }
    update_actions();
    status_->setText(message + "，保存后生效");
}
