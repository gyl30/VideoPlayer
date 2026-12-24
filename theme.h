#ifndef THEME_H
#define THEME_H

#include <QColor>
#include <QList>
#include <QString>

// 样式表覆盖不到的颜色，供图标和自绘控件使用。
struct theme_colors
{
    QColor text;
    QColor icon;
    // 图标下方一像素处的亮边，形成凹刻效果，无效时不画。
    QColor icon_highlight;
    // 列表选中行上的图标，无效时与未选中相同。
    QColor selected_icon;
    QColor title_icon;
    QColor checked_icon;
    QColor play_icon;
    QColor accent;
    QColor slider_groove;
    QColor slider_fill;
    // 无效时不画边框。
    QColor slider_border;
    QColor slider_handle = QColor(0xff, 0xff, 0xff);
    QColor error;
    QColor warning;
    // 画面区在各主题下都是黑底，提示图标不随主题变化。
    QColor placeholder = QColor(0x8a, 0x8a, 0x8a);
};

struct theme
{
    // 写入配置的标识，不可更改。
    QString id;
    QString name;
    // 追加在各样式表之后的覆盖规则，默认主题为空。
    QString stylesheet;
    int title_bar_height = 0;
    int frame_width = 0;
    int title_icon_size = 14;
    // 主题专用图标在 :/icons 下的子目录，其中没有的图标使用公共图标。
    QString icon_directory;
    // 专用图标自带颜色，不按主题颜色着色。
    bool colored_icons = false;
    // 窗口按钮按关闭、最小化、最大化的顺序放在左侧，标题栏只显示居中的标题。
    bool buttons_on_left = false;
    theme_colors colors;
};

const QList<theme> &available_themes();
const theme &current_theme();
// 未知的标识使用默认主题。
void set_current_theme(const QString &id);

#endif
