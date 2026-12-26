#include "window.h"
#include "player-cxx-qt/src/main.cxxqt.h"
#include <QApplication>
#include <QBoxLayout>
#include <QColor>
#include <QDropEvent>
#include <QInputMethodEvent>
#include <QKeyEvent>
#include <QLabel>
#include <QMimeData>
#include <QPushButton>
#include <QSlider>
#include <QTimer>
#include <QWheelEvent>
#include <QWindow>
#include <vector>

namespace
{
QString string(const rust::String& value) { return QString::fromUtf8(value.data(), value.size()); }

class Window final : public QWidget
{
    Controller controller;
    QLabel* video = new QLabel;
    QWidget* controls = new QWidget;
    QLabel* elapsed = new QLabel;
    QLabel* duration = new QLabel;
    QSlider* seek = new QSlider(Qt::Horizontal);
    QSlider* volume = new QSlider(Qt::Horizontal);
    QHBoxLayout* groups[3] = {new QHBoxLayout, new QHBoxLayout, new QHBoxLayout};
    std::vector<QPushButton*> buttons;
    bool menuOpen = false;
    QRgb accent = 0;

    void send(Command command, double x = 0, double y = 0) { controller.dispatch(command, x, y); }

    void updateButtons(const rust::Vec<Button>& items)
    {
        for (size_t i = 0; i < items.size(); ++i)
        {
            const auto& item = items[i];
            if (i == buttons.size())
            {
                auto* button = new QPushButton;
                button->setFixedSize(item.width, 36);
                button->setIconSize(QSize(22, 22));
                if (item.primary)
                    button->setObjectName("toggle");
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
            button->setText(string(item.text));
            if (!item.icon.empty())
            {
                const QImage image(item.icon.data(), 22, 22, QImage::Format_RGBA8888);
                button->setIcon(QPixmap::fromImage(image.copy()));
            }
        }
    }

    void refresh()
    {
        static const bool wayland = QApplication::platformName().startsWith("wayland");
        const auto state = controller.update_ui(video->width(), video->height(), wayland);
        if (state.quit)
        {
            close();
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
            state.fullscreen ? showFullScreen() : showNormal();
        if (auto* handle = windowHandle(); handle && handle->flags().testFlag(Qt::WindowStaysOnTopHint) != state.on_top)
            handle->setFlag(Qt::WindowStaysOnTopHint, state.on_top);
        setAttribute(Qt::WA_InputMethodEnabled, state.editing);
        controls->setVisible(state.controls);
        menuOpen = state.menu_open;
        updateButtons(state.buttons);
        elapsed->setText(string(state.elapsed));
        duration->setText(string(state.duration));
        seek->setEnabled(state.can_seek);
        volume->setVisible(!state.compact);
        volume->setToolTip(QString("音量 %1%").arg(state.volume));
        if (!seek->isSliderDown())
            seek->setValue(qRound(state.progress * seek->maximum()));
        if (!volume->isSliderDown())
            volume->setValue(state.volume);
        if (accent != state.accent)
        {
            accent = state.accent;
            const auto buttonText = qGray(accent) > 120 ? "#101915" : "#ffffff";
            controls->setStyleSheet(QString(R"(
                QWidget { color: %1; background: %2; font-size: 14px; }
                QLabel { font-size: 12px; }
                QPushButton { padding: 0; border: none; border-radius: 5px; }
                QPushButton:hover { background: %4; }
                QPushButton:focus, QSlider:focus { border: 2px solid %3; }
                QPushButton#toggle:enabled { color: %5; background: %3; }
                QSlider::groove:horizontal { height: 4px; background: #76787a; }
                QSlider::handle:horizontal { width: 12px; margin: -4px 0; border-radius: 6px; background: white; }
                QSlider::sub-page:horizontal { background: %3; }
            )")
                                        .arg(QColor::fromRgb(state.foreground).name(),
                                             QColor::fromRgb(state.background).name(),
                                             QColor::fromRgb(accent).name(),
                                             QColor::fromRgb(state.hover).name(),
                                             buttonText));
        }
        video->setToolTip(string(state.title));
    }

    bool eventFilter(QObject* object, QEvent* event) override
    {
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
        if (event->type() == QEvent::MouseMove)
            send(Command::Motion);
        if (object == video)
        {
            if (event->type() == QEvent::MouseButtonDblClick)
                send(Command::Fullscreen);
            if (event->type() == QEvent::MouseButtonPress)
            {
                setFocus();
                auto* mouse = static_cast<QMouseEvent*>(event);
                const auto point = mouse->position();
                if (mouse->button() == Qt::RightButton)
                    send(Command::Menu);
                else
                    send(Command::Pointer, point.x() / video->width(), point.y() / video->height());
            }
        }
        if (object == seek)
        {
            if (event->type() == QEvent::Leave)
                send(Command::Leave);
            if (event->type() == QEvent::MouseMove || event->type() == QEvent::MouseButtonPress)
            {
                auto* mouse = static_cast<QMouseEvent*>(event);
                const double fraction = qBound(0., mouse->position().x() / seek->width(), 1.);
                send(Command::Hover, fraction);
                if (mouse->buttons() & Qt::LeftButton)
                {
                    send(Command::Seek, fraction);
                    return true;
                }
            }
        }
        return false;
    }

    void inputMethodEvent(QInputMethodEvent* event) override
    {
        controller.key({}, event->commitString().toStdString());
        event->accept();
    }

    void keyPressEvent(QKeyEvent* event) override
    {
        QString key = QKeySequence(event->keyCombination()).toString(QKeySequence::PortableText);
        if (event->key() == Qt::Key_Backtab)
            key = "Shift+Tab";
        if (event->key() == Qt::Key_Question)
            key = "?";
        if (event->key() == Qt::Key_PageDown)
            key = "PageDown";
        if (event->key() == Qt::Key_PageUp)
            key = "PageUp";
        if (event->key() == Qt::Key_Escape)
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
        resize(1000, 650);
        setWindowTitle("VideoPlayer · cxx-qt");
        setAcceptDrops(true);
        auto* layout = new QVBoxLayout(this);
        layout->setContentsMargins(0, 0, 0, 0);
        layout->setSpacing(0);
        video->setScaledContents(true);
        video->setSizePolicy(QSizePolicy::Ignored, QSizePolicy::Ignored);
        video->setStyleSheet("background:black");
        layout->addWidget(video, 1);
        layout->addWidget(controls);
        auto* panel = new QVBoxLayout(controls);
        seek->setRange(0, 10000);
        setMinimumSize(500, 320);
        setFocusPolicy(Qt::StrongFocus);
        setFocus();
        installEventFilter(this);
        controls->setFixedHeight(82);
        panel->setContentsMargins(12, 0, 12, 8);
        panel->setSpacing(0);
        auto* timeline = new QHBoxLayout;
        timeline->setSpacing(0);
        elapsed->setFixedWidth(72);
        duration->setFixedWidth(72);
        duration->setAlignment(Qt::AlignRight | Qt::AlignVCenter);
        seek->setAccessibleName("播放进度");
        timeline->addWidget(elapsed);
        timeline->addWidget(seek, 1);
        timeline->addWidget(duration);
        panel->addLayout(timeline, 1);
        connect(seek, &QSlider::actionTriggered, this, [this] { send(Command::Seek, double(seek->sliderPosition()) / seek->maximum()); });
        for (auto* target : {static_cast<QWidget*>(video), static_cast<QWidget*>(seek)})
        {
            target->setMouseTracking(true);
            target->installEventFilter(this);
        }
        auto* row = new QHBoxLayout;
        panel->addLayout(row);
        row->setSpacing(0);
        for (auto* group : groups)
        {
            group->setSpacing(2);
            row->addLayout(group, group == groups[1] ? 0 : 1);
        }
        groups[0]->setAlignment(Qt::AlignLeft);
        groups[2]->setAlignment(Qt::AlignRight);
        volume->setAccessibleName("音量");
        volume->setFixedWidth(88);
        volume->setRange(0, 150);
        volume->installEventFilter(this);
        connect(volume, &QSlider::actionTriggered, this, [this] { send(Command::Volume, volume->sliderPosition()); });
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
