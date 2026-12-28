#include "theme.h"

namespace
{
theme create_dark_theme()
{
    theme dark;
    dark.id = "dark";
    dark.name = "夜间模式";
    dark.title_bar_height = 44;
    dark.colors.text = QColor(0xf2, 0xf2, 0xf2);
    dark.colors.icon = QColor(0xf2, 0xf2, 0xf2);
    dark.colors.title_icon = QColor(0xf2, 0xf2, 0xf2);
    dark.colors.checked_icon = QColor(0x41, 0xda, 0x98);
    dark.colors.primary_icon = QColor(0x11, 0x11, 0x11);
    dark.colors.accent = QColor(0x41, 0xda, 0x98);
    dark.colors.slider_groove = QColor(0x51, 0x59, 0x65);
    dark.colors.slider_fill = QColor(0x41, 0xda, 0x98);
    dark.colors.error = QColor(0xf2, 0x60, 0x5c);
    dark.colors.warning = QColor(0xe5, 0xa8, 0x3b);
    return dark;
}

theme create_light_theme()
{
    theme light;
    light.id = "light";
    light.name = "普通模式";
    light.stylesheet = ":/styles/theme_light.qss";
    light.title_bar_height = 44;
    light.frame_width = 1;
    light.colors.text = QColor(0x1a, 0x1a, 0x1a);
    light.colors.icon = QColor(0x3c, 0x40, 0x43);
    light.colors.title_icon = QColor(0x3c, 0x40, 0x43);
    light.colors.checked_icon = QColor(0x07, 0x84, 0x3f);
    light.colors.primary_icon = QColor(0xff, 0xff, 0xff);
    light.colors.accent = QColor(0x07, 0x84, 0x3f);
    light.colors.slider_groove = QColor(0xc4, 0xc8, 0xcc);
    light.colors.slider_fill = QColor(0x07, 0x84, 0x3f);
    light.colors.slider_handle = QColor(0x07, 0x84, 0x3f);
    light.colors.error = QColor(0xb3, 0x26, 0x32);
    light.colors.warning = QColor(0xa8, 0x5f, 0x00);
    return light;
}

theme create_xp_theme()
{
    theme xp;
    xp.id = "xp";
    xp.name = "Windows XP";
    xp.stylesheet = ":/styles/theme_xp.qss";
    xp.title_bar_height = 28;
    xp.frame_width = 4;
    xp.icon_directory = "xp";
    xp.colored_icons = true;
    xp.colors.text = QColor(0x00, 0x00, 0x00);
    xp.colors.icon = QColor(0x24, 0x5e, 0xdc);
    xp.colors.selected_icon = QColor(0xff, 0xff, 0xff);
    xp.colors.title_icon = QColor(0xff, 0xff, 0xff);
    xp.colors.checked_icon = QColor(0x24, 0x5e, 0xdc);
    xp.colors.primary_icon = QColor(0xff, 0xff, 0xff);
    xp.colors.accent = QColor(0x00, 0x46, 0xd5);
    xp.colors.slider_groove = QColor(0xf0, 0xef, 0xe6);
    xp.colors.slider_fill = QColor(0x21, 0xa1, 0x21);
    xp.colors.slider_border = QColor(0x77, 0x88, 0x92);
    xp.colors.error = QColor(0xc4, 0x1e, 0x0e);
    xp.colors.warning = QColor(0xa8, 0x5f, 0x00);
    return xp;
}

theme create_macos_theme()
{
    theme macos;
    macos.id = "macos";
    macos.name = "Mac OS X";
    macos.stylesheet = ":/styles/theme_macos.qss";
    macos.title_bar_height = 28;
    macos.frame_width = 1;
    macos.title_icon_size = 10;
    macos.icon_directory = "macos";
    macos.buttons_on_left = true;
    macos.colors.text = QColor(0x1a, 0x1a, 0x1a);
    macos.colors.icon = QColor(0x33, 0x33, 0x33);
    macos.colors.icon_highlight = QColor(0xff, 0xff, 0xff, 0x99);
    macos.colors.selected_icon = QColor(0xff, 0xff, 0xff);
    macos.colors.title_icon = QColor(0x00, 0x00, 0x00, 0x99);
    macos.colors.checked_icon = QColor(0x1d, 0x4f, 0x91);
    macos.colors.primary_icon = QColor(0x10, 0x23, 0x3f);
    macos.colors.accent = QColor(0x1d, 0x4f, 0x91);
    macos.colors.slider_groove = QColor(0xec, 0xec, 0xec);
    macos.colors.slider_fill = QColor(0x5a, 0xa0, 0xe4);
    macos.colors.slider_border = QColor(0x5c, 0x5c, 0x5c);
    macos.colors.error = QColor(0xb3, 0x26, 0x1e);
    macos.colors.warning = QColor(0x9a, 0x5b, 0x00);
    return macos;
}

qsizetype current_index = 0;
}    // namespace

const QList<theme> &available_themes()
{
    static const QList<theme> themes = {create_dark_theme(), create_light_theme(), create_xp_theme(), create_macos_theme()};
    return themes;
}

const theme &current_theme() { return available_themes()[current_index]; }

void set_current_theme(const QString &id)
{
    current_index = 0;
    for (qsizetype i = 0; i < available_themes().size(); ++i)
    {
        if (available_themes()[i].id == id)
        {
            current_index = i;
        }
    }
}
