#include <QDialog>
#include <QHeaderView>
#include <QTableWidget>
#include <QVBoxLayout>
#include "dialog_title_bar.h"
#include "shortcuts_help_dialog.h"
#include "style_loader.h"

void show_shortcuts_help_dialog(QWidget *parent)
{
    const QList<QPair<QString, QString>> shortcut_items = {{"Ctrl+O", "打开文件或文件夹"},
                                                           {"Ctrl+H", "最近播放"},
                                                           {"Ctrl+Shift+S", "截图"},
                                                           {"Ctrl+L", "切换播放顺序"},
                                                           {"Ctrl+I", "媒体信息浮层"},
                                                           {"Ctrl+T", "显示 / 隐藏字幕"},
                                                           {"[ / ]", "字幕提前 / 推后 0.2 秒"},
                                                           {"Ctrl+[ / Ctrl+]", "声音提前 / 推后 0.1 秒"},
                                                           {", / .", "上一帧 / 下一帧"},
                                                           {"L", "依次设置 AB 循环的起点、终点，再按取消"},
                                                           {"PageUp / PageDown", "上一章 / 下一章"},
                                                           {"?", "显示快捷键说明"},
                                                           {"Space", "播放/暂停"},
                                                           {"Left / Right", "快退 / 快进 15 秒"},
                                                           {"Up / Down", "音量加 / 减，最大 150%"},
                                                           {"T", "窗口置顶"},
                                                           {"F / F11 / 双击画面", "切换全屏"},
                                                           {"Esc", "退出全屏"}};

    QDialog dialog(parent);
    dialog.setWindowFlags(Qt::Dialog | Qt::FramelessWindowHint);
    dialog.setWindowTitle("快捷键说明");
    dialog.resize(520, 420);
    dialog.setObjectName("shortcutsHelpDialog");
    dialog.setStyleSheet(load_stylesheet_resource(":/styles/shortcuts_help_dialog.qss"));

    auto *table = new QTableWidget(static_cast<int>(shortcut_items.size()), 2, &dialog);
    table->verticalHeader()->setVisible(false);
    table->horizontalHeader()->setVisible(false);
    table->horizontalHeader()->setSectionResizeMode(QHeaderView::Stretch);
    table->setEditTriggers(QAbstractItemView::NoEditTriggers);
    table->setSelectionMode(QAbstractItemView::NoSelection);
    table->setFocusPolicy(Qt::NoFocus);
    table->setHorizontalScrollBarPolicy(Qt::ScrollBarAlwaysOff);
    table->setWordWrap(false);
    for (int row = 0; row < table->rowCount(); ++row)
    {
        auto *shortcut_item = new QTableWidgetItem(shortcut_items[row].first);
        auto *action_item = new QTableWidgetItem(shortcut_items[row].second);
        shortcut_item->setTextAlignment(Qt::AlignCenter);
        action_item->setTextAlignment(Qt::AlignVCenter | Qt::AlignLeft);
        table->setItem(row, 0, shortcut_item);
        table->setItem(row, 1, action_item);
        table->setRowHeight(row, 34);
    }

    auto *layout = new QVBoxLayout(&dialog);
    layout->setContentsMargins(0, 0, 0, 0);
    layout->setSpacing(0);
    layout->addWidget(create_dialog_title_bar(&dialog, dialog.windowTitle()));
    layout->addWidget(table, 1);

    dialog.move(parent->frameGeometry().center() - dialog.rect().center());
    dialog.exec();
}
