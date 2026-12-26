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

namespace
{
QString string(const rust::String& value) { return QString::fromUtf8(value.data(), value.size()); }

class Window final : public QWidget
{
    Controller controller;
    QLabel* video = new QLabel;
    QWidget* controls = new QWidget;
    QLabel* time = new QLabel;
    QSlider* seek = new QSlider(Qt::Horizontal);
    QSlider* volume = new QSlider(Qt::Horizontal);
    QPushButton* toggle;
    QPushButton* rate;
    QPushButton* fullscreen;
    QRgb accent = 0;

    void send(Command command, double x = 0, double y = 0) { controller.dispatch(command, x, y); }

    void refresh()
    {
        const auto state = controller.update_ui(video->width(), video->height());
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
        toggle->setText(state.playing ? "暂停" : "播放");
        rate->setText(string(state.rate));
        fullscreen->setText(state.fullscreen ? "退出" : "全屏");
        time->setText(string(state.time));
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
                QPushButton { padding: 8px 10px; border: none; border-radius: 5px; }
                QPushButton:hover { background: %4; }
                QPushButton#toggle { color: %5; background: %3; }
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
        if (event->type() == QEvent::MouseMove)
            send(Command::Motion);
        if (object == video)
        {
            if (event->type() == QEvent::MouseButtonDblClick)
                send(Command::Fullscreen);
            if (event->type() == QEvent::MouseButtonPress)
            {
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
        panel->addWidget(seek);
        for (auto* target : {static_cast<QWidget*>(video), static_cast<QWidget*>(seek)})
        {
            target->setMouseTracking(true);
            target->installEventFilter(this);
        }
        auto* row = new QHBoxLayout;
        panel->addLayout(row);
        auto button = [&](const QString& label, Command action)
        {
            auto* item = new QPushButton(label);
            item->setFocusPolicy(Qt::NoFocus);
            connect(item, &QPushButton::clicked, this, [this, action] { send(action); });
            row->addWidget(item);
            return item;
        };
        button("打开", Command::Open);
        button("上一个", Command::Previous);
        button("−15", Command::Back);
        toggle = button("播放", Command::Toggle);
        toggle->setObjectName("toggle");
        button("+15", Command::Forward);
        button("下一个", Command::Next);
        button("停止", Command::Stop);
        row->addWidget(time, 1, Qt::AlignCenter);
        button("静音", Command::Mute);
        volume->setFixedWidth(96);
        volume->setRange(0, 150);
        volume->setFocusPolicy(Qt::NoFocus);
        seek->setFocusPolicy(Qt::NoFocus);
        connect(volume, &QSlider::actionTriggered, this, [this] { send(Command::Volume, volume->sliderPosition()); });
        row->addWidget(volume);
        rate = button("倍速", Command::Speed);
        button("列表", Command::Playlist);
        button("更多", Command::Menu);
        fullscreen = button("全屏", Command::Fullscreen);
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
