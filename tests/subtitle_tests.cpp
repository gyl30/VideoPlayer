#include <QtTest>
#include <QMenu>
#include <QPushButton>
#include <QSettings>
#include <QSlider>
#include <QTemporaryDir>
#include "log.h"
#include "main_window.h"
#include "media_files.h"
#include "playback_session.h"
#include "playlist_store.h"
#include "subtitle_track.h"
#include "text_encoding.h"

class subtitle_tests : public QObject
{
    Q_OBJECT

   private slots:
    void initTestCase();
    void cleanup();
    void srt_text();
    void ass_text();
    void file_encoding_data();
    void file_encoding();
    void unusable_files_data();
    void unusable_files();
    void same_name_files();
    void embedded_tracks_data();
    void embedded_tracks();
    void embedded_after_seek();
    void subtitle_file_is_shown();
    void menu_switches_tracks();
    void no_subtitle_only_offers_loading();
    void dropped_file_is_loaded();
    void unreadable_drop_reports_error();
    void shifted_by_keys();
    void language_is_remembered();
    void fullscreen_controls_do_not_cover_subtitle();

   private:
    QString write_file(const QString &name, const QByteArray &content) const;
    void run_ffmpeg(const QStringList &arguments) const;
    void open_window(const QString &media_path);
    [[nodiscard]] bool drop(const QString &path) const;
    [[nodiscard]] QWidget *overlay() const;
    [[nodiscard]] QString shown_text() const;
    [[nodiscard]] QMenu *subtitle_menu() const;

    QTemporaryDir directory_;
    std::unique_ptr<main_window> window_;
};

QString subtitle_tests::write_file(const QString &name, const QByteArray &content) const
{
    const QString path = directory_.filePath(name);
    QFile file(path);
    if (!file.open(QIODevice::WriteOnly) || file.write(content) != content.size())
    {
        qFatal("cannot write %s", qPrintable(path));
    }
    return path;
}

void subtitle_tests::run_ffmpeg(const QStringList &arguments) const
{
    QProcess ffmpeg;
    ffmpeg.start("ffmpeg", QStringList{"-nostdin", "-v", "error", "-y"} + arguments);
    QVERIFY(ffmpeg.waitForFinished());
    QVERIFY2(ffmpeg.exitCode() == 0, ffmpeg.readAllStandardError().constData());
}

void subtitle_tests::initTestCase()
{
    QVERIFY(directory_.isValid());
    QSettings::setDefaultFormat(QSettings::IniFormat);
    QSettings::setPath(QSettings::IniFormat, QSettings::UserScope, directory_.path());
    QSettings::setPath(QSettings::NativeFormat, QSettings::UserScope, directory_.path());
    QVERIFY(QSettings("gyl30", "VideoPlayer").fileName().startsWith(directory_.path()));
    set_level("err");

    run_ffmpeg({"-f", "lavfi", "-i", "color=c=gray:size=640x360:rate=10:duration=30", "-c:v", "mpeg4", "-g", "10", directory_.filePath("plain.mkv")});
    const QString first = write_file("first.txt", "1\n00:00:00,000 --> 00:00:10,000\nfirst early\n\n2\n00:00:20,000 --> 00:00:29,000\nfirst late\n");
    const QString second = write_file("second.txt", "1\n00:00:00,000 --> 00:00:29,000\nsecond\n");
    const QStringList inputs{"-i", directory_.filePath("plain.mkv"), "-f", "srt", "-i", first, "-f", "srt", "-i", second};
    const QStringList maps{
        "-map", "0:v", "-map", "1", "-map", "2", "-c:v", "copy", "-metadata:s:s:0", "language=eng", "-metadata:s:s:1", "language=chi"};
    run_ffmpeg(inputs + maps + QStringList{"-disposition:s:0", "0", "-disposition:s:1", "default", "-c:s", "srt", directory_.filePath("srt.mkv")});
    run_ffmpeg(inputs + maps + QStringList{"-c:s", "ass", directory_.filePath("ass.mkv")});
    run_ffmpeg(inputs + maps + QStringList{"-c:s", "mov_text", directory_.filePath("text.mp4")});
}

void subtitle_tests::cleanup()
{
    window_.reset();
    QSettings("gyl30", "VideoPlayer").clear();
}

void subtitle_tests::srt_text()
{
    const QString path = write_file("sample.srt",
                                    "1\n00:00:01,000 --> 00:00:02,500\n<i>one</i>\ntwo\n\n"
                                    "2\n00:00:02,000 --> 00:00:03,000\nthree\n\n");
    const auto track = subtitle_track::from_file(path, {"eng", "srt"});
    QVERIFY(track != nullptr);
    QCOMPARE(track->label().name, QString("srt"));
    QCOMPARE(track->stream_index(), -1);
    QCOMPARE(track->text_at(0.9), QString());
    QCOMPARE(track->text_at(1.0), QString("one\ntwo"));
    QCOMPARE(track->text_at(2.2), QString("one\ntwo\nthree"));
    QCOMPARE(track->text_at(2.8), QString("three"));
    QCOMPARE(track->text_at(3.0), QString());
}

void subtitle_tests::ass_text()
{
    const QString path = write_file("sample.ass",
                                    "[Script Info]\nScriptType: v4.00+\n\n[V4+ Styles]\n"
                                    "Format: Name, Fontname, Fontsize\nStyle: Default,Arial,20\n\n[Events]\n"
                                    "Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n"
                                    "Dialogue: 0,0:00:05.00,0:00:06.00,Default,,0,0,0,,later\n"
                                    "Dialogue: 0,0:00:01.00,0:00:02.00,Default,,0,0,0,,{\\an8\\pos(1,2)}Hello, world\\Nnext\\hline\n"
                                    "Dialogue: 1,0:00:01.00,0:00:02.00,Default,,0,0,0,,{\\blur3}Hello, world\\Nnext\\hline\n"
                                    "Dialogue: 0,0:00:01.00,0:00:02.00,Default,,0,0,0,,{\\p1}m 0 0 l 10 10{\\p0}\n");
    const auto track = subtitle_track::from_file(path, {});
    QVERIFY(track != nullptr);
    QCOMPARE(track->text_at(1.5), QString("Hello, world\nnext line"));
    QCOMPARE(track->text_at(5.5), QString("later"));
}

void subtitle_tests::file_encoding_data()
{
    QTest::addColumn<QByteArray>("text");
    const QString chinese = QString::fromUtf8("中文字幕");
    QTest::newRow("utf8") << chinese.toUtf8();
    QTest::newRow("utf8 bom") << QByteArray("\xef\xbb\xbf") + chinese.toUtf8();
    QTest::newRow("gbk") << QByteArray::fromHex("d6d0cec4d7d6c4bb");
    QTest::newRow("utf16") << QByteArray("utf16");
}

void subtitle_tests::file_encoding()
{
    QFETCH(QByteArray, text);
    const QByteArray timing = "1\n00:00:00,000 --> 00:00:01,000\n";
    QByteArray content;
    if (text == "utf16")
    {
        QStringEncoder encoder(QStringConverter::Utf16LE, QStringConverter::Flag::WriteBom);
        content = encoder(QString::fromUtf8(timing) + QString::fromUtf8("中文字幕\n"));
    }
    else
    {
        const bool bom = text.startsWith("\xef\xbb\xbf");
        content = (bom ? text.left(3) : QByteArray()) + timing + (bom ? text.mid(3) : text) + "\n";
    }
    const auto track = subtitle_track::from_file(write_file("encoded.srt", content), {});
    QVERIFY(track != nullptr);
    QCOMPARE(track->text_at(0.5), QString::fromUtf8("中文字幕"));
}

void subtitle_tests::unusable_files_data()
{
    QTest::addColumn<QString>("name");
    QTest::addColumn<QByteArray>("content");
    QTest::newRow("empty srt") << "bad.srt" << QByteArray();
    QTest::newRow("empty ass") << "bad.ass" << QByteArray();
    QTest::newRow("binary srt") << "bad.srt" << QByteArray::fromHex("00ff80fe0a0d00").repeated(500);
    QTest::newRow("binary ass") << "bad.ass" << QByteArray::fromHex("00ff80fe0a0d00").repeated(500);
}

void subtitle_tests::unusable_files()
{
    QFETCH(QString, name);
    QFETCH(QByteArray, content);
    QVERIFY(subtitle_track::from_file(write_file(name, content), {}) == nullptr);
    QVERIFY(subtitle_track::from_file(directory_.filePath("missing.srt"), {}) == nullptr);
}

void subtitle_tests::same_name_files()
{
    QVERIFY(QDir(directory_.path()).mkpath("names"));
    for (const char *name :
         {"影片[1].mp4", "影片[1].srt", "影片[1].ZH.ass", "影片[1].简体.srt", "影片[1].2.srt", "影片[1].txt", "影片.srt", "影片[1]2.srt"})
    {
        write_file(QString("names/") + name, "x");
    }
    QStringList names;
    for (const subtitle_file &file : find_subtitle_files(directory_.filePath("names/影片[1].mp4")))
    {
        QVERIFY(QFileInfo::exists(file.path));
        names.append(file.name);
    }
    QCOMPARE(names, QStringList({"srt", "ZH.ass", "简体.srt"}));
}

void subtitle_tests::embedded_tracks_data()
{
    QTest::addColumn<QString>("file");
    QTest::newRow("srt in mkv") << "srt.mkv";
    QTest::newRow("ass in mkv") << "ass.mkv";
    QTest::newRow("text in mp4") << "text.mp4";
}

void subtitle_tests::embedded_tracks()
{
    QFETCH(QString, file);
    playback_session session;
    QVERIFY(session.open(directory_.filePath(file).toStdString(), {}));
    QCOMPARE(session.subtitles().size(), size_t(2));
    QCOMPARE(session.subtitles()[0]->label().name, QString("英语"));
    QCOMPARE(session.subtitles()[1]->label().name, QString("中文"));
    QTRY_COMPARE(session.subtitles()[0]->text_at(1.0), QString("first early"));
    QCOMPARE(session.subtitles()[1]->text_at(1.0), QString("second"));
}

void subtitle_tests::embedded_after_seek()
{
    playback_session session;
    QVERIFY(session.open(directory_.filePath("srt.mkv").toStdString(), {}));
    session.seek(22.0);
    session.seek(19.5);
    QTRY_COMPARE(session.subtitles()[0]->text_at(21.0), QString("first late"));
    session.seek(0.0);
    QTRY_COMPARE(session.subtitles()[0]->text_at(1.0), QString("first early"));
    QCOMPARE(session.subtitles()[0]->text_at(21.0), QString("first late"));
}

void subtitle_tests::open_window(const QString &media_path)
{
    window_.reset();
    QSettings settings("gyl30", "VideoPlayer");
    playlist_store store;
    store.ensure_default_playlist();
    store.add_path(store.active_playlist_id(), media_path);
    store.save(settings);
    settings.sync();

    window_ = std::make_unique<main_window>();
    window_->show();
    window_->activateWindow();
    QVERIFY(QTest::qWaitForWindowActive(window_.get()));
    QVERIFY(QMetaObject::invokeMethod(window_.get(), "on_toggle_pause", Qt::DirectConnection));
    QVERIFY(window_->findChild<QSlider *>("seekSlider")->isEnabled());
}

bool subtitle_tests::drop(const QString &path) const
{
    QMimeData data;
    data.setUrls({QUrl::fromLocalFile(path)});
    QDragEnterEvent enter(QPoint(50, 50), Qt::CopyAction, &data, Qt::LeftButton, Qt::NoModifier);
    enter.ignore();
    QApplication::sendEvent(window_.get(), &enter);
    QDropEvent event(QPointF(50, 50), Qt::CopyAction, &data, Qt::LeftButton, Qt::NoModifier);
    event.ignore();
    QApplication::sendEvent(window_.get(), &event);
    return enter.isAccepted() && event.isAccepted();
}

QWidget *subtitle_tests::overlay() const
{
    for (QWidget *widget : QApplication::allWidgets())
    {
        if (widget->objectName() == "subtitleOverlay")
        {
            return widget;
        }
    }
    return nullptr;
}

QString subtitle_tests::shown_text() const { return overlay()->isVisible() ? overlay()->accessibleName() : QString(); }

QMenu *subtitle_tests::subtitle_menu() const
{
    for (auto *menu : window_->findChildren<QMenu *>())
    {
        if (menu->title() == "字幕")
        {
            return menu;
        }
    }
    return nullptr;
}

void subtitle_tests::subtitle_file_is_shown()
{
    const QString media = directory_.filePath("movie.mkv");
    QVERIFY(QFile::exists(media) || QFile::copy(directory_.filePath("srt.mkv"), media));
    write_file("movie.srt", "1\n00:00:00,000 --> 00:00:29,000\nfrom file\n");
    open_window(media);
    QTRY_COMPARE(shown_text(), QString("from file"));
    const QRect area = overlay()->parentWidget()->rect();
    QVERIFY(area.contains(overlay()->geometry()));
    QVERIFY(std::abs(overlay()->geometry().center().x() - area.center().x()) <= 1);
    QVERIFY(overlay()->geometry().top() > area.height() / 2);

    for (auto *button : window_->findChildren<QPushButton *>())
    {
        if (button->toolTip() == "停止")
        {
            button->click();
        }
    }
    QCOMPARE(shown_text(), QString());
    QVERIFY(!subtitle_menu()->isEnabled());
}

void subtitle_tests::menu_switches_tracks()
{
    open_window(directory_.filePath("srt.mkv"));
    QStringList names;
    for (const QAction *action : subtitle_menu()->actions())
    {
        if (!action->isSeparator())
        {
            names.append(action->text().section('\t', 0, 0));
        }
    }
    QCOMPARE(names, QStringList({"不显示", "英语", "中文", "载入字幕文件…", "字幕提前 0.2 秒", "字幕推后 0.2 秒", "恢复字幕时间"}));
    // 影片把中文标记为默认。
    QTRY_COMPARE(shown_text(), QString("second"));
    QVERIFY(subtitle_menu()->actions().at(3)->isChecked());

    subtitle_menu()->actions().at(2)->trigger();
    QCOMPARE(shown_text(), QString("first early"));
    QTest::keyClick(window_.get(), Qt::Key_T, Qt::ControlModifier);
    QCOMPARE(shown_text(), QString());
    QVERIFY(subtitle_menu()->actions().at(0)->isChecked());
    QTest::keyClick(window_.get(), Qt::Key_T, Qt::ControlModifier);
    QCOMPARE(shown_text(), QString("first early"));
    QVERIFY(subtitle_menu()->actions().at(2)->isChecked());

    // 关闭后对之后打开的文件同样有效。
    subtitle_menu()->actions().at(0)->trigger();
    open_window(directory_.filePath("srt.mkv"));
    QTest::qWait(300);
    QCOMPARE(shown_text(), QString());
    QVERIFY(subtitle_menu()->actions().at(0)->isChecked());
}

void subtitle_tests::no_subtitle_only_offers_loading()
{
    open_window(directory_.filePath("plain.mkv"));
    QCOMPARE(subtitle_menu()->actions().size(), 1);
    QCOMPARE(subtitle_menu()->actions().front()->text(), QString("载入字幕文件…"));
    QTest::keyClick(window_.get(), Qt::Key_T, Qt::ControlModifier);
    QTest::keyClick(window_.get(), Qt::Key_BracketLeft);
    QTest::qWait(100);
    QCOMPARE(shown_text(), QString());
}

void subtitle_tests::dropped_file_is_loaded()
{
    const QString path = write_file("other name.srt", "1\n00:00:00,000 --> 00:00:29,000\ndropped\n");
    open_window(directory_.filePath("srt.mkv"));
    QTRY_COMPARE(shown_text(), QString("second"));
    QTest::keyClick(window_.get(), Qt::Key_T, Qt::ControlModifier);
    QVERIFY(drop(path));
    QTRY_COMPARE(shown_text(), QString("dropped"));
    const qsizetype count = subtitle_menu()->actions().size();

    // 修改后再次拖入会重新读取，不会多出一条。
    write_file("other name.srt", "1\n00:00:00,000 --> 00:00:29,000\nedited\n");
    QVERIFY(drop(path));
    QTRY_COMPARE(shown_text(), QString("edited"));
    QCOMPARE(subtitle_menu()->actions().size(), count);
    // 不影响内嵌字幕继续读取。
    subtitle_menu()->actions().at(2)->trigger();
    QCOMPARE(shown_text(), QString("first early"));
}

void subtitle_tests::unreadable_drop_reports_error()
{
    const QString path = write_file("broken.srt", "nothing");
    open_window(directory_.filePath("srt.mkv"));
    bool reported = false;
    QTimer::singleShot(300,
                       this,
                       [&reported]()
                       {
                           if (auto *dialog = QApplication::activeModalWidget(); dialog != nullptr)
                           {
                               reported = true;
                               dialog->close();
                           }
                       });
    QVERIFY(drop(path));
    QTRY_VERIFY(reported);
    QTRY_COMPARE(shown_text(), QString("second"));
}

void subtitle_tests::shifted_by_keys()
{
    const QString path = write_file("late.srt", "1\n00:00:12,000 --> 00:00:29,000\nlate\n");
    open_window(directory_.filePath("plain.mkv"));
    QVERIFY(drop(path));
    QTRY_VERIFY(subtitle_menu()->actions().size() > 4);
    QCOMPARE(shown_text(), QString());
    const QAction *reset = subtitle_menu()->actions().back();
    QVERIFY(!reset->isEnabled());
    for (int i = 0; i < 60; ++i)
    {
        QTest::keyClick(window_.get(), Qt::Key_BracketLeft);
    }
    QCOMPARE(shown_text(), QString("late"));
    QVERIFY(reset->isEnabled());
    for (int i = 0; i < 30; ++i)
    {
        QTest::keyClick(window_.get(), Qt::Key_BracketRight);
    }
    QCOMPARE(shown_text(), QString());
    subtitle_menu()->actions().back()->trigger();
    QVERIFY(!reset->isEnabled());
}

void subtitle_tests::language_is_remembered()
{
    open_window(directory_.filePath("srt.mkv"));
    QTRY_COMPARE(shown_text(), QString("second"));
    subtitle_menu()->actions().at(2)->trigger();
    open_window(directory_.filePath("ass.mkv"));
    QVERIFY(subtitle_menu()->actions().at(2)->isChecked());
    QTRY_COMPARE(shown_text(), QString("first early"));
}

void subtitle_tests::fullscreen_controls_do_not_cover_subtitle()
{
    open_window(directory_.filePath("srt.mkv"));
    QTRY_COMPARE(shown_text(), QString("second"));
    const QPointer<QWidget> panel = window_->findChild<QWidget *>("controlPanel");
    QTest::keyClick(window_.get(), Qt::Key_F);
    QVERIFY(!window_->isVisible());
    QVERIFY(panel->isVisible());
    const auto bottom = [this]() { return overlay()->mapTo(overlay()->window(), overlay()->rect().bottomLeft()).y(); };
    QTRY_VERIFY(bottom() < panel->geometry().top());
    const QSize size = overlay()->size();

    QTest::mouseMove(overlay()->window(), QPoint(20, 20));
    QTRY_VERIFY_WITH_TIMEOUT(!panel->isVisible(), 5000);
    QTRY_VERIFY(bottom() > panel->geometry().top());
    QCOMPARE(overlay()->size(), size);
}

QTEST_MAIN(subtitle_tests)
#include "subtitle_tests.moc"
