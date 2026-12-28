#include "window.h"
#include "player-cxx-qt/src/main.cxxqt.h"
#include <QApplication>
#include <QBoxLayout>
#include <QCloseEvent>
#include <QColor>
#include <QDropEvent>
#include <QInputMethodEvent>
#include <QStyle>
#include <QKeyEvent>
#include <QLabel>
#include <QMimeData>
#include <QPainter>
#include <QPushButton>
#include <QSignalBlocker>
#include <QSlider>
#include <QStyleOptionSlider>
#include <QTimer>
#include <QWheelEvent>
#include <QWindow>
#include <algorithm>
#include <array>
#include <vector>

namespace
{
QString string(const rust::String& value) { return QString::fromUtf8(value.data(), value.size()); }

class SeekBar final : public QSlider
{
    rust::Vec<double> chapters;
    double a = -1, b = -1;
    QColor accent;

    void paintEvent(QPaintEvent* event) override
    {
        QSlider::paintEvent(event);
        if (!isEnabled())
            return;
        const auto x = [this](double value) { return qBound(0, int(value * width()), qMax(0, width() - 2)); };
        QPainter painter(this);
        for (const auto value : chapters)
            if (value > 0)
                painter.fillRect(x(value), height() - 3, 2, 3, palette().windowText());
        if (a >= 0 && b >= 0)
            painter.fillRect(x(a), 0, qMax(2, x(b) - x(a)), 2, accent);
        for (const auto mark : {a, b})
            if (mark >= 0)
                painter.fillRect(x(mark), 0, 2, height(), accent);
    }

   public:
    SeekBar() : QSlider(Qt::Horizontal) {}

    void setMarks(Snapshot& state)
    {
        if (a == state.loop_a && b == state.loop_b && accent == QColor::fromRgb(state.accent) &&
            std::equal(chapters.begin(), chapters.end(), state.chapters.begin(), state.chapters.end()))
            return;
        chapters = std::move(state.chapters);
        a = state.loop_a;
        b = state.loop_b;
        accent = QColor::fromRgb(state.accent);
        update();
    }
};

class VolumeBar final : public QSlider
{
    QColor warning;

    // 只缩放绘制和指针坐标，键盘与读屏操作仍使用完整的数值范围。
    void initStyleOption(QStyleOptionSlider* option) const override
    {
        QSlider::initStyleOption(option);
        option->maximum = 100;
        option->sliderPosition = option->sliderValue = qMin(value(), 100);
    }

    void paintEvent(QPaintEvent* event) override
    {
        QSlider::paintEvent(event);
        if (value() > 100)
        {
            QPainter painter(this);
            painter.fillRect(5, height() / 2 - 2, qRound((width() - 10) * (value() - 100) / 50.), 4, warning);
            painter.setRenderHint(QPainter::Antialiasing);
            painter.setPen(Qt::NoPen);
            painter.setBrush(Qt::white);
            painter.drawEllipse(QPoint(width() - 5, height() / 2), 5, 5);
        }
    }

    void mousePressEvent(QMouseEvent* event) override
    {
        if (event->button() == Qt::LeftButton)
            mouseMoveEvent(event);
    }

    void mouseMoveEvent(QMouseEvent* event) override
    {
        if (event->buttons() & Qt::LeftButton)
            setValue(qBound(0, qRound((event->position().x() - 5) * 100 / (width() - 10)), 100));
    }

    void wheelEvent(QWheelEvent* event) override
    {
        const int delta = event->angleDelta().y();
        if (delta)
            setValue(value() + (delta > 0 ? singleStep() : -singleStep()));
        event->accept();
    }

   public:
    VolumeBar() : QSlider(Qt::Horizontal)
    {
        setAccessibleName("音量");
        setFixedWidth(72);
        setRange(0, 150);
        setSingleStep(5);
        setPageStep(5);
    }

    void sync(const Snapshot& state)
    {
        const QSignalBlocker block(this);
        if (warning != QColor::fromRgb(state.warning))
        {
            warning = QColor::fromRgb(state.warning);
            update();
        }
        setValue(state.volume);
        setToolTip(QString("音量 %1%").arg(state.volume));
    }
};

class CaptionBar final : public QWidget
{
    QImage strip;
    std::array<QPushButton*, 3> buttons{new QPushButton(this), new QPushButton(this), new QPushButton(this)};
    QPoint press;

    void toggleMaximized()
    {
        if (window()->isMaximized())
            window()->showNormal();
        else
            window()->showMaximized();
    }

    void mousePressEvent(QMouseEvent* event) override
    {
        if (event->button() == Qt::LeftButton)
            press = event->position().toPoint();
    }

    void mouseMoveEvent(QMouseEvent* event) override
    {
        if (event->buttons().testFlag(Qt::LeftButton) &&
            (event->position().toPoint() - press).manhattanLength() >= QApplication::startDragDistance())
            window()->windowHandle()->startSystemMove();
    }

    void mouseDoubleClickEvent(QMouseEvent* event) override
    {
        if (event->button() == Qt::LeftButton)
            toggleMaximized();
    }

    void paintEvent(QPaintEvent*) override
    {
        QPainter painter(this);
        painter.drawImage(rect(), strip);
    }

   public:
    explicit CaptionBar(QWidget* parent) : QWidget(parent)
    {
        setStyleSheet("QPushButton { background: transparent; border: 2px solid transparent; }"
                      "QPushButton:focus { border-color: palette(highlight); }");
        for (auto* button : buttons)
            button->setFocusPolicy(Qt::TabFocus);
        connect(buttons[0], &QPushButton::clicked, parent, &QWidget::showMinimized);
        connect(buttons[1], &QPushButton::clicked, this, &CaptionBar::toggleMaximized);
        connect(buttons[2], &QPushButton::clicked, parent, &QWidget::close);
    }

    void setMedia(const QString& value)
    {
        setAccessibleName(value);
        setToolTip(value.toHtmlEscaped());
    }

    void refresh(Controller& controller)
    {
        size_t hover = buttons.size(), pressed = buttons.size();
        for (size_t i = 0; i < buttons.size(); ++i)
        {
            if (buttons[i]->underMouse())
                hover = i;
            if (buttons[i]->isDown())
                pressed = i;
        }
        const auto spec = controller.caption(width(), window()->isActiveWindow(), window()->isMaximized(), hover, pressed);
        if (spec.pixels.empty())
            return;
        strip = QImage(spec.pixels.data(), spec.width, spec.height, QImage::Format_RGBA8888).copy();
        setFixedHeight(spec.height);
        for (size_t i = 0; i < buttons.size(); ++i)
        {
            auto* button = buttons[i];
            const auto& item = spec.buttons.at(i);
            button->setGeometry(item.x, 0, item.width, spec.height);
            const auto label = string(item.label);
            if (button->accessibleName() != label)
            {
                button->setToolTip(label);
                button->setAccessibleName(label);
            }
        }
        update();
    }
};

class Window final : public QWidget
{
    Controller controller;
    CaptionBar* caption = new CaptionBar(this);
    bool restoreMaximized = false;
    QVBoxLayout* content = new QVBoxLayout;
    QLabel* video = new QLabel;
    QWidget* controls = new QWidget(this);
    QLabel* elapsed = new QLabel;
    QLabel* duration = new QLabel;
    SeekBar* seek = new SeekBar;
    VolumeBar* volume = new VolumeBar;
    QHBoxLayout* groups[3] = {new QHBoxLayout, new QHBoxLayout, new QHBoxLayout};
    std::vector<QPushButton*> buttons;
    bool menuOpen = false;
    bool scrubbing = false;
    QRgb accent = 0;

    void send(Command command, double x = 0, double y = 0) { controller.dispatch(command, x, y); }

    void closeEvent(QCloseEvent* event) override
    {
        if (controller.handle_close_request())
        {
            event->ignore();
            return;
        }
        QWidget::closeEvent(event);
    }

    void updateButtons(const rust::Vec<Button>& items)
    {
        for (size_t i = 0; i < items.size(); ++i)
        {
            const auto& item = items[i];
            if (i == buttons.size())
            {
                auto* button = new QPushButton;
                button->setFixedSize(item.width, item.primary ? 40 : 36);
                button->setIconSize(QSize(item.icon_size, item.icon_size));
                if (item.primary)
                    button->setObjectName("toggle");
                button->setCheckable(item.playlist);
                button->setFocusPolicy(Qt::TabFocus);
                button->installEventFilter(this);
                connect(button, &QPushButton::clicked, this, [this, i] { controller.activate(i); });
                groups[item.group]->addWidget(button);
                buttons.push_back(button);
                if (item.group == 0 && i + 1 < items.size() && items[i + 1].group != 0)
                    groups[0]->addWidget(volume);
            }
            auto* button = buttons[i];
            button->setToolTip(string(item.label));
            button->setAccessibleName(string(item.label));
            button->setEnabled(item.enabled);
            button->setChecked(item.pressed);
            button->setText(string(item.text));
            if (!item.icon.empty())
            {
                const QImage image(item.icon.data(), item.icon_size, item.icon_size, QImage::Format_RGBA8888);
                button->setIcon(QPixmap::fromImage(image.copy()));
            }
        }
    }

    void refresh()
    {
        static const bool wayland = QApplication::platformName().startsWith("wayland");
        const auto xid = QApplication::platformName() == "xcb" ? static_cast<quint32>(internalWinId()) : 0;
        auto state = controller.update_ui(video->width(), video->height(), width(), WindowStatus{xid, wayland, isActiveWindow(), isMaximized()});
        if (state.quit)
        {
            QApplication::exit(0);
            return;
        }
        if (state.raise)
        {
            setWindowState(windowState() & ~Qt::WindowMinimized);
            raise();
            activateWindow();
        }
        if (!state.pixels.empty())
        {
            const QImage image(state.pixels.data(), state.width, state.height, QImage::Format_RGBA8888);
            video->setPixmap(QPixmap::fromImage(image.copy()));
        }
        if (state.fullscreen != isFullScreen())
        {
            caption->setVisible(!state.fullscreen);
            if (state.fullscreen)
            {
                restoreMaximized = isMaximized();
                showFullScreen();
            }
            else if (restoreMaximized)
                showMaximized();
            else
                showNormal();
        }
        if (!state.fullscreen)
            caption->refresh(controller);
        if (auto* handle = windowHandle(); handle && handle->flags().testFlag(Qt::WindowStaysOnTopHint) != state.on_top)
            handle->setFlag(Qt::WindowStaysOnTopHint, state.on_top);
        setAttribute(Qt::WA_InputMethodEnabled, state.editing);
        const int frame = state.frame_width;
        content->setContentsMargins(frame, 0, frame, frame + (state.controls && !state.fullscreen ? controls->height() : 0));
        auto colors = palette();
        const auto border = QColor::fromRgb(state.frame_color);
        if (colors.color(QPalette::Window) != border)
        {
            colors.setColor(QPalette::Window, border);
            setPalette(colors);
        }
        placeControls();
        controls->setVisible(state.controls);
        const auto cursor = state.controls ? Qt::ArrowCursor : Qt::BlankCursor;
        if (video->cursor().shape() != cursor)
            video->setCursor(cursor);
        menuOpen = state.menu_open;
        updateButtons(state.buttons);
        elapsed->setText(string(state.elapsed));
        duration->setText(string(state.duration));
        seek->setEnabled(state.can_seek);
        seek->setMarks(state);
        volume->setVisible(!state.compact);
        volume->sync(state);
        if (!seek->isSliderDown())
            seek->setValue(qRound(state.progress * seek->maximum()));
        if (accent != state.accent)
        {
            accent = state.accent;
            const auto buttonText = qGray(accent) > 120 ? "#101915" : "#ffffff";
            controls->setStyleSheet(QString(R"(
                QWidget { color: %1; background: transparent; font-size: 14px; }
                QWidget#panel { background: %2; }
                QWidget#timeline { background: %6; }
                QLabel { font-size: 12px; }
                QPushButton { padding: 0; border: none; border-radius: 5px; }
                QPushButton:checked, QPushButton:hover { background: %4; }
                QPushButton:focus, QSlider:focus { border: 2px solid %3; }
                QPushButton#toggle:enabled { border-radius: 8px; color: %5; background: %3; }
                QSlider::groove:horizontal { height: 4px; background: %7; }
                QSlider::handle:horizontal { width: 10px; margin: -3px 0; border-radius: 5px; background: white; }
                QSlider#seek::handle:horizontal { margin: -5px 0; border: 2px solid %3; border-radius: 7px; }
                QSlider::sub-page:horizontal { background: %3; }
            )")
                                        .arg(QColor::fromRgb(state.foreground).name(),
                                             QColor::fromRgb(state.background).name(),
                                             QColor::fromRgb(accent).name(),
                                             QColor::fromRgb(state.hover).name(),
                                             buttonText,
                                             QColor::fromRgb(state.seek_row).name(),
                                             QColor::fromRgb(state.slider_groove).name()));
        }
        if (windowTitle() != string(state.title))
        {
            setWindowTitle(string(state.title));
            caption->setMedia(string(state.filename));
        }
        video->setAccessibleName(string(state.accessible_text));
    }

    bool eventFilter(QObject* object, QEvent* event) override
    {
        if (event->type() == QEvent::MouseButtonPress && !isFullScreen() && !isMaximized())
        {
            const auto* mouse = static_cast<QMouseEvent*>(event);
            const auto pos = mapFromGlobal(mouse->globalPosition());
            const auto edges = Qt::Edges::fromInt(controller.resize_edges(pos.x(), pos.y(), width(), height()));
            if (edges && mouse->button() == Qt::LeftButton && windowHandle()->startSystemResize(edges))
                return true;
        }
        if (event->type() == QEvent::KeyPress)
        {
            auto* key = static_cast<QKeyEvent*>(event);
            if (menuOpen)
            {
                keyPressEvent(key);
                return true;
            }
            if (auto* button = qobject_cast<QPushButton*>(object); button && (key->key() == Qt::Key_Return || key->key() == Qt::Key_Enter))
            {
                button->click();
                return true;
            }
        }
        const auto type = event->type();
        if (object == this && type == QEvent::WindowDeactivate)
        {
            scrubbing = false;
            send(Command::CancelSeek);
            send(Command::Leave);
            send(Command::SurfaceLeave);
            send(Command::ControlsHover);
            send(Command::ControlsFocus);
        }
        if (object == controls && (type == QEvent::Enter || type == QEvent::Leave))
            send(Command::ControlsHover, type == QEvent::Enter);
        if (object != this && (type == QEvent::FocusIn || type == QEvent::FocusOut))
        {
            const auto reason = static_cast<QFocusEvent*>(event)->reason();
            send(Command::ControlsFocus, type == QEvent::FocusIn && (reason == Qt::TabFocusReason || reason == Qt::BacktabFocusReason));
        }
        if (object == video && type == QEvent::Leave)
            send(Command::SurfaceLeave);
        if (object == seek)
        {
            if (type == QEvent::Leave)
                send(Command::Leave);
            if (scrubbing && (type == QEvent::UngrabMouse || type == QEvent::Hide || !seek->isEnabled()))
            {
                scrubbing = false;
                send(Command::CancelSeek);
            }
        }
        if (type == QEvent::MouseMove || type == QEvent::MouseButtonPress || type == QEvent::MouseButtonRelease ||
            type == QEvent::MouseButtonDblClick)
        {
            auto* mouse = static_cast<QMouseEvent*>(event);
            if (object == video)
                surfaceEvent(mouse);
            if (object == seek && seek->isEnabled())
                return seekEvent(mouse);
        }
        return false;
    }

    void surfaceEvent(const QMouseEvent* mouse)
    {
        const auto point = mouse->position();
        const auto x = qBound(0., point.x() / video->width(), 1.);
        const auto y = qBound(0., point.y() / video->height(), 1.);
        if (mouse->type() == QEvent::MouseMove)
            return send(Command::Move, x, y);
        if (mouse->type() == QEvent::MouseButtonRelease)
        {
            if (mouse->button() == Qt::LeftButton)
                send(Command::Up, x, y);
            return;
        }
        setFocus();
        if (mouse->button() == Qt::RightButton)
            return send(Command::Context, x, y);
        if (mouse->button() != Qt::LeftButton)
            return;
        if (mouse->modifiers() & Qt::ControlModifier)
            send(Command::Toggle, x, y);
        else if (mouse->modifiers() & Qt::ShiftModifier)
            send(Command::Range, x, y);
        else if (mouse->type() == QEvent::MouseButtonDblClick)
            send(Command::Double, x, y);
        else
        {
            send(Command::Down, x, y);
            send(Command::Pointer, x, y);
        }
    }

    bool seekEvent(const QMouseEvent* mouse)
    {
        const auto type = mouse->type();
        const double fraction = qBound(0., mouse->position().x() / seek->width(), 1.);
        if ((type == QEvent::MouseButtonPress || type == QEvent::MouseButtonDblClick) && mouse->button() == Qt::LeftButton)
            scrubbing = true;
        if (!scrubbing)
        {
            if (type == QEvent::MouseMove)
                send(Command::Hover, fraction);
            return false;
        }
        send(Command::Scrub, fraction);
        if (type == QEvent::MouseButtonRelease && mouse->button() == Qt::LeftButton)
        {
            scrubbing = false;
            send(Command::CommitSeek);
        }
        return true;
    }

    void placeControls()
    {
        const int frame = content->contentsMargins().left();
        controls->setGeometry(frame, height() - frame - controls->height(), width() - 2 * frame, controls->height());
    }

    void resizeEvent(QResizeEvent* event) override
    {
        QWidget::resizeEvent(event);
        placeControls();
    }

    void inputMethodEvent(QInputMethodEvent* event) override
    {
        controller.key({}, event->commitString().toStdString());
        event->accept();
    }

    void keyPressEvent(QKeyEvent* event) override
    {
        QString key = QKeySequence(event->keyCombination()).toString(QKeySequence::PortableText);
        const auto modifiers = event->modifiers();
        const bool plain = modifiers == Qt::NoModifier;
        if ((plain || modifiers == Qt::ShiftModifier) && event->key() == Qt::Key_Backtab)
            key = "Shift+Tab";
        if ((plain || modifiers == Qt::ShiftModifier) && event->key() == Qt::Key_Question)
            key = "?";
        if (plain && event->key() == Qt::Key_PageDown)
            key = "PageDown";
        if (plain && event->key() == Qt::Key_PageUp)
            key = "PageUp";
        if (plain && event->key() == Qt::Key_Escape)
            key = "Escape";
        const auto text = event->text();
        controller.key(key.toStdString(), !text.isEmpty() && text.front().isPrint() ? text.toStdString() : std::string());
    }

    void wheelEvent(QWheelEvent* event) override { send(Command::Scroll, event->angleDelta().y()); }

    void dragEnterEvent(QDragEnterEvent* event) override
    {
        if (event->mimeData()->hasUrls())
            event->acceptProposedAction();
    }

    void dropEvent(QDropEvent* event) override
    {
        rust::Vec<rust::String> paths;
        for (const auto& url : event->mimeData()->urls())
            if (url.isLocalFile())
                paths.push_back(url.toLocalFile().toStdString());
        controller.files(std::move(paths));
        event->acceptProposedAction();
    }

   public:
    Window()
    {
        setWindowFlag(Qt::FramelessWindowHint);
        resize(1000, 650);
        setWindowTitle("VideoPlayer · cxx-qt");
        const auto icon = controller.app_icon();
        setWindowIcon(QPixmap::fromImage(QImage(icon.data(), 22, 22, QImage::Format_RGBA8888).copy()));
        setAcceptDrops(true);
        auto* layout = new QVBoxLayout(this);
        layout->setContentsMargins(0, 0, 0, 0);
        layout->setSpacing(0);
        video->setScaledContents(true);
        video->setSizePolicy(QSizePolicy::Ignored, QSizePolicy::Ignored);
        video->setStyleSheet("background:black");
        layout->addWidget(caption);
        layout->addLayout(content, 1);
        content->addWidget(video);
        controls->setObjectName("panel");
        controls->raise();
        auto* panel = new QVBoxLayout(controls);
        seek->setRange(0, 10000);
        seek->setFocusPolicy(Qt::TabFocus);
        volume->setFocusPolicy(Qt::TabFocus);
        setMinimumSize(500, 320);
        setFocusPolicy(Qt::StrongFocus);
        setFocus();
        installEventFilter(this);
        controls->setFixedHeight(96);
        panel->setContentsMargins(0, 0, 0, 15);
        panel->setSpacing(0);
        auto* track = new QWidget;
        track->setObjectName("timeline");
        auto* timeline = new QHBoxLayout(track);
        timeline->setContentsMargins(12, 0, 12, 0);
        timeline->setSpacing(0);
        elapsed->setFixedSize(72, 28);
        seek->setFixedHeight(24);
        duration->setFixedWidth(72);
        duration->setAlignment(Qt::AlignRight | Qt::AlignVCenter);
        seek->setObjectName("seek");
        seek->setAccessibleName("播放进度");
        timeline->addWidget(elapsed);
        timeline->addWidget(seek, 1);
        timeline->addWidget(duration);
        panel->addWidget(track);
        panel->addSpacing(13);
        connect(seek, &QSlider::actionTriggered, this, [this] { send(Command::Seek, double(seek->sliderPosition()) / seek->maximum()); });
        video->setMouseTracking(true);
        seek->setMouseTracking(true);
        auto* row = new QHBoxLayout;
        panel->addLayout(row);
        row->setContentsMargins(12, 0, 12, 0);
        row->setSpacing(0);
        for (auto* group : groups)
        {
            group->setSpacing(2);
            row->addLayout(group, group == groups[1] ? 0 : 1);
        }
        groups[0]->setAlignment(Qt::AlignLeft);
        groups[2]->setAlignment(Qt::AlignRight);
        connect(volume, &QSlider::valueChanged, this, [this](int value) { send(Command::Volume, value); });
        for (auto* child : findChildren<QWidget*>())
            child->installEventFilter(this);
        auto* timer = new QTimer(this);
        connect(timer, &QTimer::timeout, this, &Window::refresh);
        timer->start(33);
    }
};
}    // namespace

int run_window()
{
    int argc = 1;
    char name[] = "player-cxx-qt";
    char* argv[] = {name, nullptr};
    QApplication application(argc, argv);
    Window window;
    window.show();
    return application.exec();
}
