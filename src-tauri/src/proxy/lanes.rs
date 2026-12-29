//! 每把 Key 现在有几个请求在进行，最多能同时几个。
//!
//! 平时不限制。平台拒绝时如果这把 Key 还有别的请求在进行，多半是同时太多，不是用得太勤：
//! 记住它能同时跑几个，后来的换别的 Key 或排队，不让这把 Key 休息。
//! 只记在内存里，过一阵子就忘掉重新试，猜错了也不会一直慢下去。

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::sync::futures::Notified;
use tokio::sync::Notify;

/// 记住的数量多久后忘掉
const FORGET: Duration = Duration::from_secs(10 * 60);
/// 已经知道有数量限制时，上一个刚说完平台可能还没反应过来，这么久以内被拒绝也算同时太多
const GRACE: Duration = Duration::from_secs(3);

#[derive(Default)]
struct Lane {
    running: usize,
    /// 最多同时几个，什么时候知道的
    limit: Option<(usize, Instant)>,
    /// 上一个正常结束的时间（被拒绝的不算）
    finished: Option<Instant>,
}

#[derive(Default)]
pub struct Lanes {
    all: Mutex<HashMap<i64, Lane>>,
    freed: Notify,
}

impl Lanes {
    /// 占一个位置；满了返回 None。
    pub fn take(self: &Arc<Self>, key: i64) -> Option<Seat> {
        let mut all = self.all.lock().unwrap();
        let lane = all.entry(key).or_default();
        if lane.limit.is_some_and(|(_, at)| at.elapsed() >= FORGET) {
            lane.limit = None;
        }
        if lane.limit.is_some_and(|(n, _)| lane.running >= n) {
            return None;
        }
        lane.running += 1;
        Some(Seat { lanes: self.clone(), key, started: Instant::now(), refused: false })
    }

    /// 不管满没满都占一个，只给用户手动测试用。
    pub fn squeeze_in(self: &Arc<Self>, key: i64) -> Seat {
        self.all.lock().unwrap().entry(key).or_default().running += 1;
        Seat { lanes: self.clone(), key, started: Instant::now(), refused: false }
    }

    /// 等有人让出位置。要在看有没有位置之前拿，才不会错过。
    pub fn freed(&self) -> Notified<'_> {
        self.freed.notified()
    }

    #[cfg(test)]
    pub fn look(&self, key: i64) -> (usize, Option<usize>) {
        let all = self.all.lock().unwrap();
        all.get(&key).map_or((0, None), |l| (l.running, l.limit.map(|(n, _)| n)))
    }
    #[cfg(test)]
    pub fn forget(&self) {
        self.all.lock().unwrap().values_mut().for_each(|l| l.limit = None);
    }
}

/// 一个正在进行的请求占的位置。回答说完、出错或软件断开时自动让出来。
pub struct Seat {
    lanes: Arc<Lanes>,
    key: i64,
    started: Instant,
    refused: bool,
}

impl Seat {
    /// 平台说“太多了”。`maybe`：从它说的话看，有可能是同时太多。
    /// 是同时太多就记住数量，返回 true；只有自己一个还被拒绝，返回 false。
    pub fn refused(&mut self, maybe: bool) -> bool {
        self.refused = true;
        if !maybe {
            return false;
        }
        let mut all = self.lanes.all.lock().unwrap();
        let Some(lane) = all.get_mut(&self.key) else { return false };
        let others = lane.running - 1;
        // 我开始以后才说完的，说明刚才是同时在进行
        let grace = if lane.limit.is_some() { GRACE } else { Duration::ZERO };
        let overlapped = lane.finished.is_some_and(|t| t + grace > self.started);
        if others == 0 && !overlapped {
            return false;
        }
        let known = lane.limit.map_or(usize::MAX, |(n, _)| n);
        lane.limit = Some((others.clamp(1, known), Instant::now()));
        true
    }
}

impl Drop for Seat {
    fn drop(&mut self) {
        {
            let mut all = self.lanes.all.lock().unwrap();
            let Some(lane) = all.get_mut(&self.key) else { return };
            lane.running -= 1;
            if self.refused {
                return; // 上限也跟着少了一个，没有空出位置
            }
            lane.finished = Some(Instant::now());
        }
        self.lanes.freed.notify_waiters();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn learns_how_many_fit() {
        let l = Arc::new(Lanes::default());
        let mut five: Vec<Seat> = (0..5).map(|_| l.take(1).unwrap()).collect();
        // 能同时 2 个：后面 3 个被拒绝
        for _ in 0..3 {
            let mut s = five.pop().unwrap();
            assert!(s.refused(true));
        }
        assert_eq!(l.look(1), (2, Some(2)));
        assert!(l.take(1).is_none(), "满了");
        assert!(l.take(2).is_some(), "不影响别的 Key");
        five.pop();
        assert!(l.take(1).is_some(), "让出一个就能进");
        l.forget();
        assert!((0..9).map(|_| l.take(1)).collect::<Vec<_>>().iter().all(Option::is_some));
    }

    #[test]
    fn alone_and_still_refused_is_not_crowding() {
        let l = Arc::new(Lanes::default());
        assert!(!l.take(1).unwrap().refused(true));
        // 一起来的全被拒绝：最后一个会发现不是同时太多
        let mut all: Vec<Seat> = (0..3).map(|_| l.take(1).unwrap()).collect();
        let said: Vec<bool> = std::iter::from_fn(|| all.pop()).map(|mut s| s.refused(true)).collect();
        assert_eq!(said, [true, true, false]);
        // 一个接一个地来，没有同时：是用得太勤
        drop(l.take(2).unwrap());
        assert!(!l.take(2).unwrap().refused(true));
        // 我还在等回应，另一个先说完了：刚才是同时的
        let (one, mut two) = (l.take(3).unwrap(), l.take(3).unwrap());
        drop(one);
        assert!(two.refused(true));
        assert_eq!(l.look(3).1, Some(1));
        drop(two);
        // 知道只能 1 个以后，上一个刚说完就被拒绝，再等等
        drop(l.take(3).unwrap());
        assert!(l.take(3).unwrap().refused(true));
        // 平台明说是每分钟太多，就不是
        let _other = l.take(4).unwrap();
        assert!(!l.take(4).unwrap().refused(false));
    }
}
