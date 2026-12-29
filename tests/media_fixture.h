#pragma once

#include <QProcess>
#include <QSettings>
#include <QTemporaryDir>
#include <QtTest>

namespace media_fixture
{
inline bool isolate_settings(const QTemporaryDir &directory)
{
    if (!directory.isValid())
    {
        return false;
    }
    QSettings::setDefaultFormat(QSettings::IniFormat);
    for (const auto format : {QSettings::IniFormat, QSettings::NativeFormat})
    {
        QSettings::setPath(format, QSettings::UserScope, directory.path());
    }
    return QSettings("gyl30", "VideoPlayer").fileName().startsWith(directory.path() + '/');
}

inline bool has_encoder(const QByteArray &name)
{
    QProcess ffmpeg;
    ffmpeg.start("ffmpeg", {"-hide_banner", "-encoders"});
    return ffmpeg.waitForFinished() && ffmpeg.readAllStandardOutput().contains(' ' + name + ' ');
}

inline void run_ffmpeg(const QStringList &arguments)
{
    QProcess ffmpeg;
    ffmpeg.start("ffmpeg", QStringList{"-nostdin", "-v", "error", "-y"} + arguments);
    QVERIFY(ffmpeg.waitForFinished());
    QCOMPARE(ffmpeg.exitStatus(), QProcess::NormalExit);
    QVERIFY2(ffmpeg.exitCode() == 0, ffmpeg.readAllStandardError().constData());
}
}  // namespace media_fixture
