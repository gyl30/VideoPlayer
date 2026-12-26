#include <QRandomGenerator>
#include <QSet>
#include <QtTest>
#include "play_order.h"

class play_order_tests : public QObject
{
    Q_OBJECT

   private slots:
    void rows_follow_order_data();
    void rows_follow_order();
    void shuffle_plays_each_file_once();
    void shuffle_goes_back_the_same_way();
    void shuffle_continues_after_chosen_file();
    void shuffle_adapts_to_list_changes();
    void shuffle_drops_removed_history();
    void fuzz_shuffle_navigation();
    void shuffle_handles_large_lists();
};

void play_order_tests::rows_follow_order_data()
{
    QTest::addColumn<play_order>("order");
    QTest::addColumn<int>("size");
    QTest::addColumn<int>("row");
    QTest::addColumn<int>("previous");
    QTest::addColumn<int>("next");
    QTest::addColumn<int>("following");
    QTest::newRow("播完停止") << play_order::single << 3 << 1 << 0 << 2 << -1;
    QTest::newRow("顺序播放") << play_order::sequential << 3 << 1 << 0 << 2 << 2;
    QTest::newRow("顺序播放到末尾") << play_order::sequential << 3 << 2 << 1 << -1 << -1;
    QTest::newRow("列表循环到末尾") << play_order::repeat_all << 3 << 2 << 1 << 0 << 0;
    QTest::newRow("列表循环在开头") << play_order::repeat_all << 3 << 0 << 2 << 1 << 1;
    QTest::newRow("列表循环只有一个") << play_order::repeat_all << 1 << 0 << -1 << -1 << 0;
    QTest::newRow("单曲循环") << play_order::repeat_one << 3 << 1 << 0 << 2 << 1;
    QTest::newRow("随机播放只有一个") << play_order::shuffle << 1 << 0 << -1 << -1 << 0;
    QTest::newRow("没有当前文件") << play_order::repeat_all << 3 << -1 << -1 << -1 << -1;
    QTest::newRow("行号过大") << play_order::shuffle << 3 << 3 << -1 << -1 << -1;
}

void play_order_tests::rows_follow_order()
{
    QFETCH(play_order, order);
    QFETCH(int, size);
    QFETCH(int, row);
    QStringList paths;
    for (int index = 0; index < size; ++index)
    {
        paths.append(QString::number(index));
    }
    play_navigator navigator;
    navigator.set_order(order);
    QTEST(navigator.previous_row(paths, row), "previous");
    QTEST(navigator.next_row(paths, row), "next");
    QTEST(navigator.following_row(paths, row), "following");
}

void play_order_tests::shuffle_plays_each_file_once()
{
    const QStringList paths = {"a", "b", "c", "d", "e", "f"};
    play_navigator navigator;
    navigator.set_order(play_order::shuffle);
    int row = 2;
    // 连续几轮中，每轮都不重复，换轮时也不连续播放同一个。
    for (int round = 0; round < 20; ++round)
    {
        QSet<int> played = {row};
        for (qsizetype index = 1; index < paths.size(); ++index)
        {
            const int next = navigator.following_row(paths, row);
            QVERIFY(next >= 0);
            QVERIFY(!played.contains(next));
            played.insert(next);
            row = next;
        }
        QCOMPARE(played.size(), paths.size());
    }
}

void play_order_tests::shuffle_goes_back_the_same_way()
{
    QStringList paths;
    for (int size = 1; size <= 16; ++size)
    {
        paths.append(QString::number(size));
        for (int start = 0; start < size; ++start)
        {
            play_navigator navigator;
            navigator.set_order(play_order::shuffle);
            QList<int> history = {start};
            QCOMPARE(navigator.previous_row(paths, start), -1);
            while (history.size() < size)
            {
                const int row = navigator.next_row(paths, history.last());
                QVERIFY(row >= 0 && row < size && !history.contains(row));
                history.append(row);
            }
            while (history.size() > 1)
            {
                const int row = history.takeLast();
                QVERIFY(navigator.has_next(paths, row));
                QCOMPARE(navigator.previous_row(paths, row), history.last());
                QCOMPARE(navigator.next_row(paths, history.last()), row);
            }
        }
    }
}

void play_order_tests::shuffle_continues_after_chosen_file()
{
    const QStringList paths = {"a", "b", "c", "d", "e", "f"};
    play_navigator navigator;
    navigator.set_order(play_order::shuffle);
    const int second = navigator.next_row(paths, 0);
    const int third = navigator.next_row(paths, second);
    QVERIFY(third >= 0);
    int chosen = 1;
    while (chosen == second || chosen == third)
    {
        ++chosen;
    }
    // 此时正在播放第二个文件。
    QCOMPARE(navigator.previous_row(paths, chosen), second);
    // 再点选播放过的文件，之后仍接着原来的次序。
    const int next = navigator.next_row(paths, chosen);
    QCOMPARE(navigator.next_row(paths, 0), next);
    QCOMPARE(navigator.previous_row(paths, 0), chosen);
}

void play_order_tests::shuffle_adapts_to_list_changes()
{
    play_navigator navigator;
    navigator.set_order(play_order::shuffle);
    // 旧配置中可能有同一路径的多份记录，随机播放按文件去重。
    const QStringList duplicates = {"a", "a"};
    QVERIFY(!navigator.has_next(duplicates, 0));
    QCOMPARE(navigator.next_row(duplicates, 0), -1);
    QCOMPARE(navigator.previous_row(duplicates, 0), -1);
    QCOMPARE(navigator.next_row({"a", "a", "b"}, 0), 2);
    navigator.set_order(play_order::shuffle);
    QStringList paths = {"a", "b", "c"};
    int row = navigator.next_row(paths, 0);
    const QString current = paths[row];
    paths.removeAll("a");
    paths.append({"d", "e", "a2"});
    row = static_cast<int>(paths.indexOf(current));
    QSet<QString> played = {current};
    while (played.size() < paths.size())
    {
        row = navigator.next_row(paths, row);
        QVERIFY(row >= 0 && row < paths.size());
        QVERIFY(!played.contains(paths[row]));
        played.insert(paths[row]);
    }
}

void play_order_tests::shuffle_drops_removed_history()
{
    play_navigator navigator;
    navigator.set_order(play_order::shuffle);
    QCOMPARE(navigator.previous_row({"a", "b"}, 0), -1);
    QCOMPARE(navigator.previous_row({"c", "b"}, 0), -1);

    // 先播放 a 和第二项，再移除第二项。任一待播文件成为当前项后，上一项都是 a。
    navigator.set_order(play_order::shuffle);
    QStringList paths = {"a", "b", "c", "d"};
    const int second = navigator.next_row(paths, 0);
    QVERIFY(second > 0 && second < paths.size());
    QCOMPARE(navigator.previous_row(paths, second), 0);
    paths.removeAt(second);
    for (int selected : {1, 2})
    {
        auto after_removal = navigator;
        QCOMPARE(after_removal.previous_row(paths, selected), 0);
    }
}

void play_order_tests::fuzz_shuffle_navigation()
{
    const bool replay = qEnvironmentVariableIsSet("VP_UI_SEED");
    const auto first = qEnvironmentVariable("VP_UI_SEED", "0").toUInt();
    const int cases = qEnvironmentVariable("VP_UI_CASES", replay ? "1" : "32").toInt();
    QVERIFY(cases > 0);
    for (int sample = 0; sample < cases; ++sample)
    {
        const auto seed = first + static_cast<unsigned>(sample);
        QRandomGenerator random(seed);
        play_navigator navigator;
        navigator.set_order(play_order::shuffle);
        QStringList paths = {"a", "b", "c", "d"};
        QStringList history = {paths.front()};
        for (int step = 0; step < 128; ++step)
        {
            const auto context = QString("VP_UI_SEED=%1 第 %2 步").arg(seed).arg(step).toUtf8();
            const int row = static_cast<int>(paths.indexOf(history.last()));
            const int previous = navigator.previous_row(paths, row);
            const auto expected = history.size() > 1 ? paths.indexOf(history.at(history.size() - 2)) : -1;
            QVERIFY2(previous == expected, context.constData());
            QVERIFY2(navigator.has_next(paths, row) == (paths.size() > 1), context.constData());

            // 种子决定动作。随机播放顺序由播放器选择，只记录它实际返回的文件。
            const int action = random.bounded(6);
            if (action == 0)
            {
                paths.append(QString::number(step));
            }
            else if (action == 1 && paths.size() > 1)
            {
                paths.removeOne(history.takeAt(random.bounded(history.size())));
                if (history.isEmpty())
                {
                    paths.append(QString::number(step));
                    history.append(paths.last());
                }
            }
            else if (action == 2)
            {
                navigator.set_order(play_order::sequential);
                QVERIFY2(navigator.previous_row(paths, row) == row - 1, context.constData());
                navigator.set_order(play_order::shuffle);
                history = {paths.at(row)};
            }
            else if (action == 3 && previous >= 0)
            {
                history.removeLast();
            }
            else if (paths.size() > 1)
            {
                const int next = action == 4 ? navigator.next_row(paths, row) : navigator.following_row(paths, row);
                QVERIFY2(next >= 0 && next < paths.size(), context.constData());
                if (history.size() == paths.size())
                {
                    history = {paths.at(row)};
                }
                QVERIFY2(!history.contains(paths.at(next)), context.constData());
                history.append(paths.at(next));
            }
        }
    }
}

void play_order_tests::shuffle_handles_large_lists()
{
    QStringList paths;
    for (int index = 0; index < 20000; ++index)
    {
        paths.append(QString("/home/user/music/a rather long folder name/track_%1.mp3").arg(index, 6, 10, QChar('0')));
    }
    play_navigator navigator;
    navigator.set_order(play_order::shuffle);
    QElapsedTimer timer;
    timer.start();
    QVERIFY(navigator.next_row(paths, 0) > 0);
    // 路径哈希冲突时需要数秒。
    QVERIFY(timer.elapsed() < 3000);
}

QTEST_GUILESS_MAIN(play_order_tests)
#include "play_order_tests.moc"
