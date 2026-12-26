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
    const QStringList paths = {"a", "b", "c", "d", "e", "f"};
    play_navigator navigator;
    navigator.set_order(play_order::shuffle);
    const int first = 0;
    QCOMPARE(navigator.previous_row(paths, first), -1);
    const int second = navigator.next_row(paths, first);
    const int third = navigator.next_row(paths, second);
    QCOMPARE(navigator.previous_row(paths, third), second);
    QCOMPARE(navigator.previous_row(paths, second), first);
    QCOMPARE(navigator.next_row(paths, first), second);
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
