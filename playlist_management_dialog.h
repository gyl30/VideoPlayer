#ifndef PLAYLIST_MANAGEMENT_DIALOG_H
#define PLAYLIST_MANAGEMENT_DIALOG_H

#include <QDialog>
#include "playlist_store.h"

class QComboBox;
class QLabel;
class QListWidget;
class QPushButton;
class QVBoxLayout;

class playlist_management_dialog : public QDialog
{
    Q_OBJECT

   public:
    explicit playlist_management_dialog(const playlist_store &store, QWidget *parent = nullptr);
    [[nodiscard]] const playlist_store &result_store() const;

   private:
    struct panel
    {
        QComboBox *playlist;
        QListWidget *files;
        QLabel *empty;
        QLabel *count;

        [[nodiscard]] QString id() const;
    };

    enum class operation
    {
        copy,
        move,
        remove
    };

    QVBoxLayout *create_panel(panel &side, const QString &title, QPushButton *action);
    void refresh_files(panel &side);
    void update_actions();
    void create_target();
    void apply_operation(operation action);

    playlist_store temp_store_;
    panel source_{};
    panel target_{};
    QPushButton *select_all_;
    QPushButton *copy_;
    QPushButton *move_;
    QPushButton *remove_;
    QLabel *status_;
};

#endif
