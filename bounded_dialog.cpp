#include <QDialog>
#include <QMouseEvent>
#include <QShortcut>
#include <QSizeGrip>
#include <algorithm>
#include <utility>
#include "bounded_dialog.h"

namespace
{
class dialog_bounds : public QObject
{
   public:
    dialog_bounds(QDialog &dialog, QWidget *title_bar, QSize preferred, QSize minimum)
        : dialog_(dialog), owner_(dialog.parentWidget()), title_(title_bar), preferred_(preferred), minimum_(minimum)
    {
        // 命中区域独立于内容布局，缩放时不会挤动搜索框或列表。
        for (int y = -1; y <= 1; ++y)
        {
            for (int x = -1; x <= 1; ++x)
            {
                if (x == 0 && y == 0)
                {
                    continue;
                }
                auto *handle = x == 1 && y == 1 ? new QSizeGrip(&dialog_) : new QWidget(&dialog_);
                handle->setCursor(x == 0 ? Qt::SizeVerCursor : y == 0 ? Qt::SizeHorCursor : x == y ? Qt::SizeFDiagCursor : Qt::SizeBDiagCursor);
                handle->installEventFilter(this);
                handles_.append({handle, x, y});
            }
        }
        owner_->installEventFilter(this);
        title_->installEventFilter(this);
        dialog_.installEventFilter(this);
        update_limits();
        reset();
        place_handles();
        new QShortcut(Qt::CTRL | Qt::Key_Equal, &dialog_, this, [this]() { scale(1); });
        new QShortcut(QKeySequence::ZoomIn, &dialog_, this, [this]() { scale(1); });
        new QShortcut(QKeySequence::ZoomOut, &dialog_, this, [this]() { scale(-1); });
        new QShortcut(Qt::CTRL | Qt::Key_0, &dialog_, this, [this]() { reset(); });
    }

   private:
    struct handle
    {
        QWidget *widget;
        int x;
        int y;
    };

    QRect bounds() const { return QRect(owner_->mapToGlobal(QPoint()), owner_->size()); }

    void update_limits()
    {
        dialog_.setMinimumSize(minimum_.boundedTo(owner_->size()));
        dialog_.setMaximumSize(owner_->size());
    }

    void fit(QRect rect)
    {
        const QRect area = bounds();
        rect.setSize(rect.size().expandedTo(dialog_.minimumSize()).boundedTo(area.size()));
        rect.moveLeft(std::clamp(rect.left(), area.left(), area.right() - rect.width() + 1));
        rect.moveTop(std::clamp(rect.top(), area.top(), area.bottom() - rect.height() + 1));
        if (dialog_.geometry() != rect)
        {
            dialog_.setGeometry(rect);
        }
    }

    void reset()
    {
        QRect rect(QPoint(), preferred_.boundedTo(owner_->size() - QSize(32, 32)).expandedTo(dialog_.minimumSize()));
        rect.moveCenter(bounds().center());
        fit(rect);
    }

    void scale(int direction)
    {
        QRect rect = dialog_.geometry();
        const QSize size = rect.size() + QSize(48, 40) * direction;
        rect.setSize(size.expandedTo(dialog_.minimumSize()).boundedTo(owner_->size()));
        rect.moveCenter(dialog_.geometry().center());
        fit(rect);
    }

    void place_handles()
    {
        constexpr int border = 5;
        constexpr int corner = 14;
        const auto span = [corner](int side, int length, int thickness)
        {
            return side == 0 ? std::pair{corner, length - 2 * corner} : std::pair{side < 0 ? 0 : length - thickness, thickness};
        };
        for (const auto &grip : handles_)
        {
            const int thickness = grip.x && grip.y ? corner : border;
            const auto [x, width] = span(grip.x, dialog_.width(), thickness);
            const auto [y, height] = span(grip.y, dialog_.height(), thickness);
            grip.widget->setGeometry(x, y, width, height);
            grip.widget->raise();
        }
    }

    void drag(QPoint delta)
    {
        if (direction_.isNull())
        {
            fit(start_.translated(delta));
            return;
        }
        // 保持对边不动，只限制当前拖动的边。
        const QRect area = bounds();
        QRect next = start_;
        if (direction_.x() < 0)
        {
            next.setLeft(std::clamp(start_.left() + delta.x(), area.left(), start_.right() - dialog_.minimumWidth() + 1));
        }
        if (direction_.x() > 0)
        {
            next.setRight(std::clamp(start_.right() + delta.x(), start_.left() + dialog_.minimumWidth() - 1, area.right()));
        }
        if (direction_.y() < 0)
        {
            next.setTop(std::clamp(start_.top() + delta.y(), area.top(), start_.bottom() - dialog_.minimumHeight() + 1));
        }
        if (direction_.y() > 0)
        {
            next.setBottom(std::clamp(start_.bottom() + delta.y(), start_.top() + dialog_.minimumHeight() - 1, area.bottom()));
        }
        fit(next);
    }

    bool eventFilter(QObject *watched, QEvent *event) override
    {
        const auto type = event->type();
        if (watched == owner_)
        {
            if (type == QEvent::Move || type == QEvent::Resize)
            {
                dragging_ = false;
                QRect next = dialog_.geometry();
                if (type == QEvent::Move)
                {
                    auto *move = static_cast<QMoveEvent *>(event);
                    next.translate(move->pos() - move->oldPos());
                }
                update_limits();
                fit(next);
            }
            return false;
        }
        if (watched == &dialog_)
        {
            if (type == QEvent::WindowDeactivate)
            {
                dragging_ = false;
            }
            if (type == QEvent::Resize)
            {
                place_handles();
            }
            if (type == QEvent::Move || type == QEvent::Resize)
            {
                fit(dialog_.geometry());
            }
            return false;
        }
        if (type == QEvent::MouseButtonDblClick && watched == title_ && static_cast<QMouseEvent *>(event)->button() == Qt::LeftButton)
        {
            dragging_ = false;
            if (dialog_.geometry() == bounds())
            {
                if (restore_.isValid())
                {
                    fit(restore_.translated(bounds().topLeft()));
                }
                else
                {
                    reset();
                }
            }
            else
            {
                restore_ = dialog_.geometry().translated(-bounds().topLeft());
                fit(bounds());
            }
            return true;
        }
        if (type == QEvent::MouseButtonPress && static_cast<QMouseEvent *>(event)->button() == Qt::LeftButton)
        {
            direction_ = {};
            for (const auto &grip : handles_)
            {
                if (watched == grip.widget)
                {
                    direction_ = QPoint(grip.x, grip.y);
                }
            }
            start_ = dialog_.geometry();
            origin_ = static_cast<QMouseEvent *>(event)->globalPosition().toPoint();
            dragging_ = true;
            return true;
        }
        if (type == QEvent::MouseMove && dragging_)
        {
            auto *mouse = static_cast<QMouseEvent *>(event);
            dragging_ = mouse->buttons().testFlag(Qt::LeftButton);
            if (dragging_)
            {
                drag(mouse->globalPosition().toPoint() - origin_);
                return true;
            }
        }
        if (type == QEvent::MouseButtonRelease || type == QEvent::UngrabMouse)
        {
            dragging_ = false;
        }
        return false;
    }

    QDialog &dialog_;
    QWidget *owner_;
    QWidget *title_;
    QSize preferred_;
    QSize minimum_;
    QList<handle> handles_;
    bool dragging_ = false;
    QPoint direction_;
    QPoint origin_;
    QRect start_;
    QRect restore_;
};
}    // namespace

void exec_bounded_dialog(QDialog &dialog, QWidget *title_bar, const QSize &preferred, const QSize &minimum)
{
    dialog_bounds bounds(dialog, title_bar, preferred, minimum);
    dialog.exec();
}
