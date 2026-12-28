#include <QAction>
#include <QDialog>
#include <QHBoxLayout>
#include <QLabel>
#include <QLineEdit>
#include <QScrollArea>
#include <QScrollBar>
#include <QShortcut>
#include <QVBoxLayout>
#include "bounded_dialog.h"
#include "dialog_title_bar.h"
#include "icon_loader.h"
#include "shortcuts_help_dialog.h"
#include "style_loader.h"

namespace
{
struct shortcut
{
    QString action;
    QString keys;
    QString aliases;
};

struct shortcut_group
{
    QString title;
    QList<shortcut> items;
};

const QList<shortcut_group> groups = {
    {"常用操作",
     {{"播放 / 暂停", "空格", "Space"},
      {"快退 / 快进 15 秒", "← / →", "Left Right"},
      {"音量增加 / 减少 5%（最高 150%）", "↑ / ↓", "Up Down"},
      {"切换全屏", "F / F11 / 双击画面", "全屏播放"},
      {"退出全屏", "Esc", "Escape"},
      {"上一帧 / 下一帧", ", / .", "逐帧"},
      {"上一章 / 下一章", "PageUp / PageDown", "章节 PgUp PgDn"},
      {"AB 循环（起点 → 终点 → 取消）", "L", "AB循环"}}},
    {"字幕与声音",
     {{"显示 / 隐藏字幕", "Ctrl+T", "开关字幕"},
      {"字幕提前 / 推后 0.2 秒", "[ / ]", "字幕延迟"},
      {"声音提前 / 推后 0.1 秒", "Ctrl+[ / Ctrl+]", "音频延迟"}}},
    {"文件与列表",
     {{"打开文件或文件夹", "Ctrl+O", "打开媒体"},
      {"最近播放", "Ctrl+H", "历史记录"},
      {"切换播放顺序", "Ctrl+L", "列表循环"},
      {"保存截图", "Ctrl+Shift+S", "截屏"}}},
    {"窗口与帮助",
     {{"窗口置顶", "T", "始终在前"},
      {"显示 / 隐藏媒体信息", "Ctrl+I", "媒体信息浮层"},
      {"打开当前区域的菜单", "Shift+F10", "右键菜单"},
      {"快捷键说明", "?", "帮助 ？"}}},
};

QWidget *create_row(const shortcut &item)
{
    auto *row = new QWidget;
    row->setObjectName("shortcutRow");
    row->setAccessibleName(item.action + "  " + item.keys);
    auto *layout = new QHBoxLayout(row);
    layout->setContentsMargins(0, 6, 0, 6);
    layout->setSpacing(5);
    auto *action = new QLabel(item.action);
    action->setObjectName("shortcutAction");
    action->setWordWrap(true);
    layout->addWidget(action, 1);

    // 加号表示同时按下，斜线分隔不同按键或操作。
    for (const auto &combination : item.keys.split(" / "))
    {
        if (layout->count() > 1)
        {
            layout->addWidget(new QLabel(" / "));
        }
        const auto keys = combination.split('+');
        for (qsizetype i = 0; i < keys.size(); ++i)
        {
            if (i > 0)
            {
                layout->addWidget(new QLabel("+"));
            }
            auto *cap = new QLabel(keys[i]);
            cap->setObjectName("shortcutKey");
            cap->setAlignment(Qt::AlignCenter);
            layout->addWidget(cap, 0, Qt::AlignVCenter);
        }
    }
    return row;
}

class shortcut_list : public QScrollArea
{
   public:
    shortcut_list()
    {
        setObjectName("shortcutList");
        setAccessibleName("快捷键列表");
        setWidgetResizable(true);
        setFocusPolicy(Qt::StrongFocus);
        setHorizontalScrollBarPolicy(Qt::ScrollBarAlwaysOff);
        auto *content = new QWidget;
        columns_ = new QBoxLayout(QBoxLayout::TopToBottom, content);
        columns_->setContentsMargins(16, 2, 12, 14);
        columns_->setAlignment(Qt::AlignTop);
        columns_->setSpacing(0);
        QVBoxLayout *layout = nullptr;
        for (const auto &group : groups)
        {
            if (sections_.size() % 2 == 0)
            {
                layout = new QVBoxLayout;
                layout->setSpacing(0);
                layout->setAlignment(Qt::AlignTop);
                columns_->addLayout(layout, 1);
            }
            auto *heading = new QLabel(group.title);
            heading->setObjectName("shortcutHeading");
            layout->addWidget(heading);
            auto &section = sections_.emplaceBack(section_widgets{heading, {}});
            for (const auto &item : group.items)
            {
                auto *row = create_row(item);
                layout->addWidget(row);
                const QString terms = group.title + " " + item.action + " " + item.keys + " " + item.aliases;
                section.rows.append({row, terms.toLower().remove(' '), item.keys.toLower().replace('+', ' ').split(' ')});
            }
        }
        setWidget(content);
    }

    void resizeEvent(QResizeEvent *event) override
    {
        // 以滚动区外宽为准，避免滚动条出现或消失时在两种布局间反复切换。
        const bool wide = width() >= 840;
        columns_->setDirection(wide ? QBoxLayout::LeftToRight : QBoxLayout::TopToBottom);
        columns_->setSpacing(wide ? 36 : 0);
        QScrollArea::resizeEvent(event);
    }

    int filter(QString query)
    {
        query = query.toLower().remove(' ');
        // 单个字母按键精确匹配，避免搜 T 时列出所有带 Ctrl 的组合键。
        const bool letter = query.size() == 1 && query.front() >= 'a' && query.front() <= 'z';
        int count = 0;
        for (const auto &section : sections_)
        {
            const int before = count;
            for (const auto &row : section.rows)
            {
                const bool matches = letter ? row.keys.contains(query) : row.terms.contains(query);
                row.widget->setVisible(matches);
                count += matches;
            }
            section.heading->setVisible(count > before);
        }
        verticalScrollBar()->setValue(0);
        return count;
    }

   private:
    struct row_widgets
    {
        QWidget *widget;
        QString terms;
        QStringList keys;
    };
    struct section_widgets
    {
        QLabel *heading;
        QList<row_widgets> rows;
    };
    QBoxLayout *columns_;
    QList<section_widgets> sections_;
};
}    // namespace

void show_shortcuts_help_dialog(QWidget *parent)
{
    QDialog dialog(parent);
    dialog.setWindowFlags(Qt::Dialog | Qt::FramelessWindowHint);
    dialog.setWindowTitle("快捷键说明");
    dialog.setObjectName("shortcutsHelpDialog");
    dialog.setStyleSheet(load_dialog_stylesheet(":/styles/shortcuts_help_dialog.qss"));

    auto *layout = new QVBoxLayout(&dialog);
    layout->setContentsMargins(0, 0, 0, 0);
    layout->setSpacing(0);
    auto *title_bar = create_dialog_title_bar(&dialog, dialog.windowTitle());
    layout->addWidget(title_bar);

    auto *search = new QLineEdit;
    search->setObjectName("shortcutSearch");
    search->setAccessibleName("搜索功能或按键");
    search->setPlaceholderText("搜索功能或按键");
    search->setClearButtonEnabled(true);
    auto *magnifier = search->addAction(load_icon("search.svg"), QLineEdit::LeadingPosition);
    QObject::connect(magnifier, &QAction::triggered, search, [search]() { search->setFocus(); });
    auto *count = new QLabel;
    count->setObjectName("shortcutCount");
    count->setAlignment(Qt::AlignRight | Qt::AlignVCenter);
    count->setFixedWidth(count->fontMetrics().horizontalAdvance("99 项") + 6);
    auto *toolbar = new QHBoxLayout;
    toolbar->setContentsMargins(18, 12, 18, 4);
    toolbar->setSpacing(12);
    toolbar->addWidget(search, 1);
    toolbar->addWidget(count);
    layout->addLayout(toolbar);

    auto *list = new shortcut_list;
    layout->addWidget(list, 1);
    auto *empty = new QLabel("没有匹配的快捷键\n请换个功能名或按键试试");
    empty->setObjectName("shortcutEmpty");
    empty->setAlignment(Qt::AlignCenter);
    empty->hide();
    layout->addWidget(empty, 1);
    const auto filter = [list, empty, count](const QString &text)
    {
        const int matches = list->filter(text);
        count->setText(QString("%1 项").arg(matches));
        list->setVisible(matches > 0);
        empty->setVisible(matches == 0);
    };
    filter({});
    QObject::connect(search, &QLineEdit::textChanged, list, filter);
    // 输入框保留焦点时也能翻页，不打断搜索。
    for (const auto key : {Qt::Key_PageUp, Qt::Key_PageDown})
    {
        auto *page = new QShortcut(key, search);
        page->setContext(Qt::WidgetShortcut);
        QObject::connect(page, &QShortcut::activated, list, [list, key]()
        {
            list->verticalScrollBar()->triggerAction(key == Qt::Key_PageUp ? QAbstractSlider::SliderPageStepSub : QAbstractSlider::SliderPageStepAdd);
        });
    }
    auto *find = new QShortcut(QKeySequence::Find, &dialog);
    QObject::connect(find, &QShortcut::activated, search, [search]()
    {
        search->setFocus();
        search->selectAll();
    });
    search->setFocus();

    exec_bounded_dialog(dialog, title_bar, QSize(640, 560), QSize(400, 280));
}
