"""运行方式见 docs/invariants.md。检查整数和实数模型，不执行播放器。"""
from z3 import And, Bools, If, Implies, Ints, Not, Or, Reals, Solver, sat, unsat


def check(name, domain, claim, *, counterexample=False):
    solver = Solver()
    solver.set(timeout=5000)
    solver.add(domain)
    if solver.check() != sat:
        raise RuntimeError(f"{name} 前提不可满足或超时")
    solver.add(Not(claim))
    result = solver.check()
    if result == sat:
        print(name, "反例", solver.model())
    elif result == unsat:
        print(name, "已证明")
    if result != (sat if counterexample else unsat):
        raise RuntimeError(f"{name} 检查失败 {result}")


# Menu::fit。焦点为空时锚点为旧页首。
anchor, cap = Ints("anchor cap")
start = anchor / cap * cap
check("页首对齐、包含锚点且重复定位不变", And(anchor >= 0, cap > 0),
      And(start >= 0, start % cap == 0, start <= anchor, anchor < start + cap,
          start / cap * cap == start))
old = If(And(anchor >= 6, anchor < 6 + cap), 6, start)
check("旧版缩放", And(anchor == 7, cap == 8), old % cap == 0, counterexample=True)

# List::remove 和 playlist_store::remove_rows。b 为选中位置之前保留的项数。
n, b = Ints("remaining kept_before")
index = If(b < n, b, n - 1)
check("删除后保留选中项或选中后继，末尾回退", And(n > 0, b >= 0, b <= n),
      And(index >= 0, index < n, If(b == n, index == n - 1, index == b)))
check("删空后 C++ 使用 -1，Rust 使用 0", And(n == 0, b == 0),
      And(index == -1, If(index < 0, 0, index) == 0))

# 对任意路径检查移动前后的集合成员关系。目标不存在时，目标集合为空。
src, dst, exists, selected = Bools("src dst exists selected")
membership = And(Implies(selected, src), Implies(dst, exists))
after_copy = Or(dst, And(selected, exists))
old_src = And(src, Not(selected))
check("旧版向缺失的目标列表移动会丢条目", membership,
      Or(src, dst) == Or(old_src, after_copy), counterexample=True)
after_move = If(exists, old_src, src)
check("移动前后并集不变且无效目标不改变原列表", membership,
      And(Or(src, dst) == Or(after_move, after_copy),
          Implies(Not(exists), after_move == src),
          Implies(And(exists, selected), And(after_copy, Not(after_move)))))

# 一轮随机播放的路径唯一，序号 i 而非文件行号决定能否后退。
i, size = Ints("i size")
round_state = And(size >= 2, i >= 0, i < size)
check("旧版在末项查询时重排", And(round_state, size == 2, i == 1),
      If(i + 1 == size, 0, i) > 0, counterexample=True)
check("旧版随机按钮始终允许后退", And(round_state, size == 2, i == 0),
      (size > 1) == (i > 0), counterexample=True)
check("轮内前进再后退可逆，跨轮从新序列第二项开始", round_state,
      And(Implies(i + 1 < size, (i + 1) - 1 == i),
          If(i + 1 < size, i + 1, 1) < size, (i > 0) == (i - 1 >= 0)))

# av_clock::advance 与 resume。只讨论同一序列、有限 PTS 和单调时间。
floor, pts, calibration, rate, elapsed, dt = Reals("floor pts calibration rate elapsed dt")
domain = And(rate > 0, elapsed >= 0, dt >= 0)


def maximum(a, b):
    return If(a > b, a, b)


before = maximum(floor, pts + rate * elapsed)
check("同一序列校准不会倒退", domain, maximum(before, calibration + rate * dt) >= before)
check("旧版重复恢复", And(domain, floor == pts, elapsed > 0, dt == 0),
      maximum(floor, pts + rate * dt) >= before, counterexample=True)
check("运行中重复恢复不会倒退", domain,
      maximum(floor, pts + rate * (elapsed + dt)) >= before)

# Picture::orient。可选的两次轴反射再交换坐标轴，逆映射先撤销交换。
w, h, x, y, mode = Ints("width height x y mode")
image = And(w > 0, h > 0, x >= 0, x < w, y >= 0, y < h, mode >= 0, mode < 8)
flip_x = Or(mode == 1, mode == 3, mode == 5, mode == 7)
flip_y = Or(mode == 2, mode == 3, mode == 6, mode == 7)
swap = mode >= 4
a, b = If(flip_x, w - 1 - x, x), If(flip_y, h - 1 - y, y)
u, v = If(swap, b, a), If(swap, a, b)
rx, ry = If(swap, v, u), If(swap, u, v)
check("八种方向均在目标矩形内且逆变换恢复原像素", image,
      And(u >= 0, u < If(swap, h, w), v >= 0, v < If(swap, w, h),
          If(flip_x, w - 1 - rx, rx) == x, If(flip_y, h - 1 - ry, ry) == y))

# 紧密 BGRA 数据在 32 位下也能表示。只对通过尺寸检查的帧成立。
check("单帧字节数和最后一个像素偏移可表示", And(image, w * h <= 4096 * 4320),
      And(4 * (y * w + x) + 3 < 4 * w * h, 8 * w * h < 2**31))

# paintGL 与 Canvas::picture 对称留边。m 是实际留白向上取整后的宽度。
# 整个被跳过的像素区间 [i,i+1] 必须位于不透明视频内。
extent, m, pixel = Ints("extent margin pixel")
gap, = Reals("gap")
check("跳过的背景像素完全在视频内部",
      And(extent > 0, gap >= 0, 2 * gap < extent, m - 1 < gap, gap <= m,
          pixel >= m, pixel < extent - m),
      And(pixel >= gap, pixel + 1 <= extent - gap))

# Rust Session::seek，已知正时长且管线接受跳转。忽略纳秒量化。
target, duration = Reals("target duration")
bounded = If(target < 0, 0, If(target > duration, duration, target))
check("旧版 Seeked 报告未截断的目标", And(duration == 10, target == -15),
      target == bounded, counterexample=True)
check("跳转位置在合法范围内", duration > 0,
      And(bounded >= 0, bounded <= duration,
          Implies(And(target >= 0, target <= duration), bounded == target)))

# safe_queue::push 允许强制入队。容量约束只能用于普通入队。
count, limit = Ints("count limit")
check("普通入队不越过容量", And(count >= 0, count < limit), count + 1 <= limit)
check("强制入队可超过容量", And(limit > 0, count == limit), count + 1 <= limit,
      counterexample=True)

# efa8012。单次阻塞、一次取消、没有 reset。时间戳表示事件全序。
# wait 是原子释放互斥量并进入等待的事件。假定取消和通知最终执行。
test, wait, abort, notify = Ints("test wait abort notify")
events = And(test < wait, abort < notify, test != abort, test != notify,
             wait != abort, wait != notify)
# 取消早于检查则谓词已为真，否则通知必须晚于进入等待。
delivered = Or(abort < test, wait < notify)
check("旧版无锁取消可丢失通知", events, delivered, counterexample=True)
# 同一把锁保护谓词检查到 wait 之间的区间，以及设置取消到通知之间的区间。
protected = Or(notify < test, wait < abort)
check("共享互斥量排除取消通知丢失的交错", And(events, protected), delivered)
