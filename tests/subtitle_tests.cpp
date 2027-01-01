#include <QtTest>
#include <QMenu>
#include <QPushButton>
#include <QSettings>
#include <QSlider>
#include <QTemporaryDir>
#include "log.h"
#include "media_fixture.h"
#include "main_window.h"
#include "media_files.h"
#include "playback_session.h"
#include "playlist_store.h"
#include "subtitle_track.h"
#include "text_encoding.h"

namespace
{
QByteArray big_endian(quint32 value, int bytes)
{
    QByteArray result;
    for (int shift = (bytes - 1) * 8; shift >= 0; shift -= 8)
    {
        result.append(static_cast<char>((value >> shift) & 0xFF));
    }
    return result;
}

// 按蓝光字幕的格式生成一个白色方块，area 为空时表示清除画面。
QByteArray pgs_event(double seconds, const QSize &canvas, const QRect &area)
{
    const auto segment = [seconds](int type, const QByteArray &data)
    {
        const auto time = static_cast<quint32>(seconds * 90000.0);
        return "PG" + big_endian(time, 4) + big_endian(0, 4) + big_endian(static_cast<quint32>(type), 1) +
               big_endian(static_cast<quint32>(data.size()), 2) + data;
    };
    const auto number = [](int value) { return big_endian(static_cast<quint32>(value), 2); };
    const QByteArray size = number(area.width()) + number(area.height());
    const QByteArray position = number(area.x()) + number(area.y());
    QByteArray composition = number(canvas.width()) + number(canvas.height()) + QByteArray::fromHex("100000800000");
    if (area.isEmpty())
    {
        return segment(0x16, composition + '\0') + segment(0x80, {});
    }
    composition += QByteArray::fromHex("0100000000") + position;
    QByteArray pixels;
    for (int y = 0; y < area.height(); ++y)
    {
        pixels += '\0' + number(0xC000 | area.width()) + '\1' + QByteArray(2, '\0');
    }
    return segment(0x16, composition) + segment(0x17, QByteArray::fromHex("0100") + position + size) +
           segment(0x14, QByteArray::fromHex("000001eb8080ff")) +
           segment(0x15, QByteArray::fromHex("000000c0") + big_endian(static_cast<quint32>(pixels.size() + 4), 3) + size + pixels) +
           segment(0x80, {});
}

// 图像中不透明部分在控件中的范围，libass 的位图四周可能带有留白。
QRect visible_area(const subtitle_image &content)
{
    QRect area;
    for (int y = 0; y < content.image.height(); ++y)
    {
        for (int x = 0; x < content.image.width(); ++x)
        {
            if (content.image.pixelColor(x, y).alpha() > 128)
            {
                area |= QRect(x, y, 1, 1);
            }
        }
    }
    const double scale = static_cast<double>(content.geometry.width()) / content.image.width();
    return QRectF(content.geometry.x() + area.x() * scale, content.geometry.y() + area.y() * scale, area.width() * scale, area.height() * scale).toRect();
}

const subtitle_layout k_plain_layout{{0, 0, 960, 540}, {0, 0, 960, 540}, {1920, 1080}, 1.0};
}    // namespace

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
    void ass_dialogue_avoids_controls();
    void ass_keeps_style();
    void ass_survives_broken_style_data();
    void ass_survives_broken_style();
    void ass_ignores_repeated_events();
    void ass_switches_between_tracks();
    void picture_position_data();
    void picture_position();
    void oversized_picture_is_ignored();
    void picture_lasts_until_cleared();
    void picture_formats_data();
    void picture_formats();
    void picture_subtitle_is_shown();
    void picture_and_text_alternate();

   private:
    QString write_file(const QString &name, const QByteArray &content) const;
    void open_window(const QString &media_path);
    [[nodiscard]] bool drop(const QString &path) const;
    [[nodiscard]] QWidget *overlay() const;
    [[nodiscard]] QString shown_text() const;
    [[nodiscard]] QMenu *subtitle_menu() const;
    [[nodiscard]] QString write_ass(const QString &name, const QByteArray &events) const;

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

void subtitle_tests::initTestCase()
{
    QVERIFY(media_fixture::isolate_settings(directory_));
    set_level("err");

    media_fixture::run_ffmpeg(
        {"-f", "lavfi", "-i", "color=c=gray:size=640x360:rate=10:duration=30", "-c:v", "mpeg4", "-g", "10", directory_.filePath("plain.mkv")});
    const QString first = write_file("first.txt", "1\n00:00:00,000 --> 00:00:10,000\nfirst early\n\n2\n00:00:20,000 --> 00:00:29,000\nfirst late\n");
    const QString second = write_file("second.txt", "1\n00:00:00,000 --> 00:00:29,000\nsecond\n");
    const QStringList inputs{"-i", directory_.filePath("plain.mkv"), "-f", "srt", "-i", first, "-f", "srt", "-i", second};
    const QStringList maps{
        "-map", "0:v", "-map", "1", "-map", "2", "-c:v", "copy", "-metadata:s:s:0", "language=eng", "-metadata:s:s:1", "language=chi"};
    media_fixture::run_ffmpeg(inputs + maps +
                              QStringList{"-disposition:s:0", "0", "-disposition:s:1", "default", "-c:s", "srt", directory_.filePath("srt.mkv")});
    media_fixture::run_ffmpeg(inputs + maps + QStringList{"-c:s", "ass", directory_.filePath("ass.mkv")});
    if (media_fixture::has_encoder("mov_text"))
    {
        media_fixture::run_ffmpeg(inputs + maps + QStringList{"-c:s", "mov_text", directory_.filePath("text.mp4")});
    }

    const QSize canvas(1920, 1080);
    const QString pictures = write_file(
        "pictures.sup", pgs_event(0.0, canvas, {760, 980, 400, 60}) + pgs_event(6.0, canvas, {}) + pgs_event(8.0, canvas, {0, 0, 100, 50}));
    media_fixture::run_ffmpeg({"-i",
                               directory_.filePath("plain.mkv"),
                               "-i",
                               pictures,
                               "-f",
                               "srt",
                               "-i",
                               second,
                               "-map",
                               "0:v",
                               "-map",
                               "1",
                               "-map",
                               "2",
                               "-c",
                               "copy",
                               directory_.filePath("pictures.mkv")});

    const QSize small(720, 480);
    const QString converted = write_file("converted.sup", pgs_event(0.0, small, {200, 400, 200, 40}) + pgs_event(2.0, small, {}) +
                                                              pgs_event(4.0, small, {0, 0, 100, 50}) + pgs_event(5.0, small, {}));
    const QStringList convert{"-i", directory_.filePath("plain.mkv"), "-fix_sub_duration", "-i", converted, "-map", "0:v", "-map", "1", "-c:v", "copy"};
    media_fixture::run_ffmpeg(convert + QStringList{"-c:s", "dvdsub", "-s:s", "720x480", directory_.filePath("dvd.mkv")});
    media_fixture::run_ffmpeg(convert + QStringList{"-c:s", "dvbsub", directory_.filePath("dvb.mkv")});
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
    if (file == "text.mp4" && !media_fixture::has_encoder("mov_text"))
    {
        QSKIP("此项需要 FFmpeg 的 mov_text 编码器");
    }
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
    store.add_paths(store.active_playlist_id(), {media_path});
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
    QVERIFY(window_->isFullScreen());
    QTest::mouseMove(window_.get(), QPoint(40, 40));
    QTest::mouseMove(window_.get(), panel->geometry().center());
    QTRY_VERIFY(panel->isVisible());
    const auto bottom = [this]() { return overlay()->mapTo(overlay()->window(), overlay()->rect().bottomLeft()).y(); };
    QTRY_VERIFY(bottom() < panel->geometry().top());
    const QSize size = overlay()->size();

    QTest::mouseMove(overlay()->window(), QPoint(20, 20));
    QTRY_VERIFY_WITH_TIMEOUT(!panel->isVisible(), 5000);
    QTRY_VERIFY(bottom() > panel->geometry().top());
    QCOMPARE(overlay()->size(), size);
}

QString subtitle_tests::write_ass(const QString &name, const QByteArray &events) const
{
    return write_file(name,
                      "[Script Info]\nScriptType: v4.00+\nPlayResX: 1920\nPlayResY: 1080\n\n[V4+ Styles]\n"
                      "Format: Name, Fontname, Fontsize, PrimaryColour, OutlineColour, BackColour, BorderStyle, Outline, Shadow, Alignment, "
                      "MarginL, MarginR, MarginV\n"
                      "Style: Default,sans-serif,80,&H0000FF00,&H00000000,&H00000000,1,0,0,2,20,20,40\n\n[Events]\n"
                      "Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n" +
                          events);
}

void subtitle_tests::ass_dialogue_avoids_controls()
{
    const auto engine = ass_engine::create();
    if (engine == nullptr)
    {
        QSKIP("编译时没有 libass");
    }
    const auto dialogue = subtitle_track::from_file(write_ass("d.ass", "Dialogue: 0,0:00:00.00,0:00:09.00,Default,,0,0,0,,HH\n"), {}, engine);
    const auto sign =
        subtitle_track::from_file(write_ass("s.ass", "Dialogue: 0,0:00:00.00,0:00:09.00,Default,,0,0,0,,{\\pos(960,1060)}HH\n"), {}, engine);
    const QRect sign_before = sign->image_at(1.0, k_plain_layout).geometry;
    subtitle_layout layout = k_plain_layout;
    layout.covered_height = 100;
    QVERIFY(dialogue->image_at(1.0, layout).geometry.bottom() < 440);
    QVERIFY(dialogue->image_at(1.0, layout).geometry.top() > 340);
    QCOMPARE(sign->image_at(1.0, layout).geometry, sign_before);
}

void subtitle_tests::ass_keeps_style()
{
    const auto engine = ass_engine::create();
    if (engine == nullptr)
    {
        QSKIP("编译时没有 libass");
    }
    const QString path = write_ass("style.ass",
                                   "Dialogue: 0,0:00:01.00,0:00:02.00,Default,,0,0,0,,HHHH\n"
                                   "Dialogue: 0,0:00:03.00,0:00:04.00,Default,,0,0,0,,{\\an7\\pos(0,0)\\c&HFF0000&\\p1}m 0 0 l 200 0 200 100 0 100\n");
    const auto track = subtitle_track::from_file(path, {}, engine);
    QVERIFY(track != nullptr);
    QVERIFY(track->is_drawn());
    QVERIFY(track->image_at(0.5, k_plain_layout).image.isNull());

    // 默认样式为底部居中的绿字。
    const subtitle_image text = track->image_at(1.5, k_plain_layout);
    QVERIFY(!text.image.isNull());
    QVERIFY(std::abs(visible_area(text).center().x() - 480) <= 3);
    QVERIFY(text.geometry.top() > 460 && text.geometry.bottom() < 540);
    // 字体和 libass 的位图留白会改变笔画位置，检查整幅字形的实色部分。
    int opaque = 0;
    for (int y = 0; y < text.image.height(); ++y)
    {
        for (int x = 0; x < text.image.width(); ++x)
        {
            const QColor pixel = text.image.pixelColor(x, y);
            if (pixel.alpha() == 255)
            {
                QCOMPARE(pixel, QColor(0, 255, 0));
                ++opaque;
            }
        }
    }
    QVERIFY(opaque > 10);
    // 内容不变时沿用同一张图像。
    QCOMPARE(track->image_at(1.6, k_plain_layout).image.cacheKey(), text.image.cacheKey());

    // 图形画在指定位置，并随画面移动和缩放。
    subtitle_layout layout = k_plain_layout;
    QCOMPARE(visible_area(track->image_at(3.5, layout)), QRect(0, 0, 100, 50));
    QCOMPARE(track->image_at(3.5, layout).image.pixelColor(50, 25), QColor(0, 0, 255));
    layout.picture = QRect(100, 60, 480, 270);
    QCOMPARE(visible_area(track->image_at(3.5, layout)), QRect(100, 60, 50, 25));
    layout.pixel_ratio = 2.0;
    QCOMPARE(visible_area(track->image_at(3.5, layout)), QRect(100, 60, 50, 25));
    QVERIFY(track->image_at(3.5, layout).image.width() >= 100);
}

void subtitle_tests::ass_survives_broken_style_data()
{
    QTest::addColumn<QByteArray>("header");
    const QByteArray style = "[V4+ Styles]\nFormat: Name, Fontname, Fontsize, Outline\nStyle: Default,Arial,";
    QTest::newRow("negative size") << "[Script Info]\nPlayResX: 960\nPlayResY: 540\n" + style + "-40,2\n";
    QTest::newRow("negative size without canvas") << style + "-1,2\n";
    QTest::newRow("huge size") << "[Script Info]\nPlayResX: 960\nPlayResY: 540\n" + style + "99999,2\n";
    QTest::newRow("huge outline") << "[Script Info]\nPlayResX: 960\nPlayResY: 540\n" + style + "40,99999\n";
    QTest::newRow("tiny canvas") << "[Script Info]\nPlayResY: 1\n" + style + "20,2\n";
}

void subtitle_tests::ass_survives_broken_style()
{
    QFETCH(QByteArray, header);
    const auto engine = ass_engine::create();
    if (engine == nullptr)
    {
        QSKIP("编译时没有 libass");
    }
    ass_script script(engine, header);
    script.add_event("0,0,Default,,0,0,0,,HHHH", 0.0, 5.0);
    const subtitle_image shown = script.render(1.0, k_plain_layout);
    QVERIFY(!shown.image.isNull());
    QVERIFY(shown.geometry.intersects(k_plain_layout.visible));
}

void subtitle_tests::ass_ignores_repeated_events()
{
    const auto engine = ass_engine::create();
    if (engine == nullptr)
    {
        QSKIP("编译时没有 libass");
    }
    ass_script script(engine, "[Script Info]\nPlayResX: 1920\nPlayResY: 1080\n");
    const char *event = "0,0,Default,,0,0,0,,{\\an7\\pos(0,0)\\1a&H80&\\bord0\\shad0\\p1}m 0 0 l 200 0 200 100 0 100";
    script.add_event(event, 0.0, 5.0);
    const QColor once = script.render(1.0, k_plain_layout).image.pixelColor(20, 20);
    script.add_event(event, 0.0, 5.0);
    // 重复叠加会让半透明的图形变深。
    QCOMPARE(script.render(2.0, k_plain_layout).image.pixelColor(20, 20), once);
    QVERIFY(std::abs(once.alpha() - 127) <= 2);
}

void subtitle_tests::ass_switches_between_tracks()
{
    const auto engine = ass_engine::create();
    if (engine == nullptr)
    {
        QSKIP("编译时没有 libass");
    }
    const auto first = subtitle_track::from_file(write_ass("a.ass", "Dialogue: 0,0:00:00.00,0:00:09.00,Default,,0,0,0,,HH\n"), {}, engine);
    const auto second = subtitle_track::from_file(write_ass("b.ass", "Dialogue: 0,0:00:00.00,0:00:09.00,Default,,0,0,0,,HHHHHH\n"), {}, engine);
    const int narrow = first->image_at(1.0, k_plain_layout).geometry.width();
    const int wide = second->image_at(1.0, k_plain_layout).geometry.width();
    QVERIFY(wide > narrow * 2);
    QCOMPARE(first->image_at(1.0, k_plain_layout).geometry.width(), narrow);
    QCOMPARE(second->image_at(1.0, k_plain_layout).geometry.width(), wide);
}

void subtitle_tests::picture_position_data()
{
    QTest::addColumn<QSize>("canvas");
    QTest::addColumn<QRect>("area");
    QTest::addColumn<QSize>("video");
    QTest::addColumn<QRect>("picture");
    QTest::addColumn<QRect>("expected");
    QTest::newRow("尺寸相同") << QSize(1920, 1080) << QRect(760, 980, 400, 60) << QSize(1920, 1080) << QRect(0, 0, 960, 540)
                              << QRect(380, 490, 200, 30);
    QTest::newRow("影片裁掉了黑边") << QSize(1920, 1080) << QRect(760, 900, 400, 60) << QSize(1920, 800) << QRect(0, 70, 960, 400)
                                    << QRect(380, 450, 200, 30);
    QTest::newRow("超出窗口时上移") << QSize(1920, 1080) << QRect(760, 1000, 400, 60) << QSize(1920, 800) << QRect(0, 0, 960, 400)
                                    << QRect(380, 370, 200, 30);
    QTest::newRow("标清画面拉伸") << QSize(720, 480) << QRect(180, 400, 360, 40) << QSize(720, 480) << QRect(0, 0, 960, 540)
                                  << QRect(240, 450, 480, 45);
    QTest::newRow("避开控制栏") << QSize(1920, 1080) << QRect(760, 980, 400, 60) << QSize(1920, 1080) << QRect(0, 0, 960, 541)
                                << QRect(380, 411, 200, 30);
    QTest::newRow("没有画布尺寸") << QSize() << QRect(320, 300, 320, 30) << QSize(640, 360) << QRect(0, 0, 960, 540)
                                  << QRect(480, 450, 480, 45);
}

void subtitle_tests::picture_position()
{
    QFETCH(QSize, canvas);
    QFETCH(QRect, area);
    QFETCH(QSize, video);
    QFETCH(QRect, picture);
    QFETCH(QRect, expected);
    std::vector<uint8_t> pixels(static_cast<size_t>(area.width() * area.height()), 1);
    uint32_t palette[256] = {0, 0x80FF0000};
    AVSubtitleRect rect{};
    rect.type = SUBTITLE_BITMAP;
    rect.x = area.x();
    rect.y = area.y();
    rect.w = area.width();
    rect.h = area.height();
    rect.nb_colors = 2;
    rect.data[0] = pixels.data();
    rect.data[1] = reinterpret_cast<uint8_t *>(palette);
    rect.linesize[0] = area.width();
    AVSubtitleRect *rects[] = {&rect};
    AVSubtitle subtitle{};
    subtitle.num_rects = 1;
    subtitle.rects = rects;

    picture_subtitle pictures;
    pictures.add(subtitle, 1.0, 2.0, canvas);
    // 高度为 541 的一组模拟底部有 100 像素高的控制栏。
    const int covered = picture.height() == 541 ? 100 : 0;
    const subtitle_layout layout{picture, picture | QRect(0, 0, 960, picture.top() > 0 ? 540 : picture.height()), video, 1.0, covered};
    QVERIFY(pictures.render(0.9, layout).image.isNull());
    QVERIFY(pictures.render(2.0, layout).image.isNull());
    const subtitle_image shown = pictures.render(1.5, layout);
    QCOMPARE(shown.image.size(), area.size());
    QCOMPARE(shown.image.pixelColor(3, 3), QColor(255, 0, 0, 128));
    QCOMPARE(shown.geometry, expected);
}

void subtitle_tests::oversized_picture_is_ignored()
{
    // 两张小图相距很远，合起来的范围才过大。
    uint8_t pixel = 1;
    uint32_t palette[256] = {0, 0xFFFFFFFF};
    AVSubtitleRect visible{};
    visible.type = SUBTITLE_BITMAP;
    visible.w = visible.h = 1;
    visible.nb_colors = 2;
    visible.data[0] = &pixel;
    visible.data[1] = reinterpret_cast<uint8_t *>(palette);
    visible.linesize[0] = 1;
    AVSubtitleRect distant = visible;
    distant.x = distant.y = 8000;
    AVSubtitleRect *rects[] = {&visible, &distant};
    AVSubtitle subtitle{};
    subtitle.num_rects = 2;
    subtitle.rects = rects;

    picture_subtitle pictures;
    pictures.add(subtitle, 1.0, 2.0, {1920, 1080});
    QCOMPARE(pictures.render(1.5, k_plain_layout).image.size(), QSize(1, 1));
}

void subtitle_tests::picture_lasts_until_cleared()
{
    playback_session session;
    QVERIFY(session.open(directory_.filePath("pictures.mkv").toStdString(), {}));
    QCOMPARE(session.subtitles().size(), size_t(2));
    subtitle_track &track = *session.subtitles()[0];
    QVERIFY(track.is_drawn());
    QTRY_COMPARE(track.image_at(8.5, k_plain_layout).geometry, QRect(0, 0, 50, 25));
    QCOMPARE(track.image_at(5.9, k_plain_layout).geometry, QRect(380, 490, 200, 30));
    QCOMPARE(track.image_at(5.9, k_plain_layout).image.pixelColor(10, 10), QColor(Qt::white));
    QVERIFY(track.image_at(6.1, k_plain_layout).image.isNull());
    QCOMPARE(track.image_at(29.0, k_plain_layout).geometry, QRect(0, 0, 50, 25));
}

void subtitle_tests::picture_formats_data()
{
    QTest::addColumn<QString>("name");
    QTest::newRow("DVD") << "dvd.mkv";
    QTest::newRow("DVB") << "dvb.mkv";
}

void subtitle_tests::picture_formats()
{
    QFETCH(QString, name);
    playback_session session;
    QVERIFY(session.open(directory_.filePath(name).toStdString(), {}));
    QCOMPARE(session.subtitles().size(), size_t(1));
    subtitle_track &track = *session.subtitles()[0];
    QVERIFY(track.is_drawn());
    const subtitle_layout layout{{0, 0, 720, 480}, {0, 0, 720, 480}, {720, 480}, 1.0};
    QTRY_COMPARE(track.image_at(4.5, layout).geometry, QRect(0, 0, 100, 50));
    QVERIFY(track.image_at(3.0, layout).image.isNull());
    const subtitle_image shown = track.image_at(1.0, layout);
    QVERIFY(!shown.image.isNull());
    QCOMPARE(shown.geometry, QRect(200, 400, 200, 40));
    QCOMPARE(shown.image.pixelColor(shown.image.rect().center()), QColor(Qt::white));
}

void subtitle_tests::picture_subtitle_is_shown()
{
    open_window(directory_.filePath("pictures.mkv"));
    QTRY_VERIFY(overlay()->isVisible());
    const QRect area = overlay()->parentWidget()->rect();
    QVERIFY(area.contains(overlay()->geometry()));
    QVERIFY(std::abs(overlay()->geometry().center().x() - area.center().x()) <= 2);
    const QImage picture = overlay()->grab().toImage();
    QCOMPARE(picture.pixelColor(picture.rect().center()), QColor(Qt::white));

    QTest::keyClick(window_.get(), Qt::Key_T, Qt::ControlModifier);
    QTRY_VERIFY(!overlay()->isVisible());
    QTest::keyClick(window_.get(), Qt::Key_T, Qt::ControlModifier);
    QTRY_VERIFY(overlay()->isVisible());
    window_->seek_to(6.5);
    QTRY_VERIFY(!overlay()->isVisible());
    window_->seek_to(1.0);
    QTRY_VERIFY(overlay()->isVisible());
}

void subtitle_tests::picture_and_text_alternate()
{
    open_window(directory_.filePath("pictures.mkv"));
    QTRY_VERIFY(overlay()->isVisible());
    const auto choose = [this](const QString &name)
    {
        for (QAction *action : subtitle_menu()->actions())
        {
            if (action->text() == name)
            {
                action->trigger();
            }
        }
    };
    choose("字幕 2");
    QTRY_COMPARE(shown_text(), QString("second"));
    choose("字幕 1");
    QTRY_VERIFY(overlay()->isVisible() && shown_text().isEmpty());
    // 此时没有图片，切换前的文字不能残留。
    choose("字幕 2");
    window_->seek_to(6.5);
    QTRY_COMPARE(shown_text(), QString("second"));
    QTest::qWait(200);
    choose("字幕 1");
    QTRY_VERIFY(!overlay()->isVisible());
}

QTEST_MAIN(subtitle_tests)
#include "subtitle_tests.moc"
