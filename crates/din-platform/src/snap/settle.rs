//! 识别结果何时算稳定、多久复查一次。只做计算，不碰系统接口。

use std::time::Duration;

use din_core::{is_coarse_hit, PhysicalPoint, PhysicalRect, SnapElement};

/// 只认到整窗时最多复查到这么久。刚启动的浏览器要先建好元素树才答得出来，常常超过半秒。
pub const SETTLE_LIMIT: Duration = Duration::from_secs(2);
/// 元素树节点少于这个数，说明应用还没准备好。
pub const SPARSE_NODES: usize = 40;

/// Chromium 的 `accHitTest` 先返回近似值，真实命中异步算好后留给下一次调用，
/// 因此光标停稳后需按此间隔复查数次。
const PROBE_RECHECKS: [u64; 4] = [15, 40, 80, 200];
/// 前几次仍只认到整窗时，改用这个间隔低频复查。
const PROBE_SLOW: u64 = 200;
const RESCAN_DELAYS: [u64; 2] = [150, 300];
const RESCAN_SLOW: u64 = 350;

/// 第 `recheck` 次点查询复查前要等多久；`None` 表示不用再查。
///
/// `waited` 从光标停到当前位置算起，`fine` 表示已经认出比整窗更细的元素。
pub fn probe_delay(recheck: usize, waited: Duration, fine: bool) -> Option<Duration> {
    if let Some(&ms) = PROBE_RECHECKS.get(recheck) {
        return Some(Duration::from_millis(ms));
    }
    (!fine && waited < SETTLE_LIMIT).then_some(Duration::from_millis(PROBE_SLOW))
}

/// 第 `round` 轮整窗补扫前要等多久；`None` 表示暂时没有要扫的窗口。
///
/// 头两轮照顾所有节点过少的窗口，之后只扫光标所在、仍没认出元素的窗口；
/// `hovered` 是光标进入该窗口多久了，超过上限就不再打扰它。
pub fn rescan_delay(round: usize, sparse: bool, fine: bool, hovered: Duration) -> Option<Duration> {
    let unsettled = !fine && hovered < SETTLE_LIMIT;
    match RESCAN_DELAYS.get(round) {
        Some(&ms) if sparse || unsettled => Some(Duration::from_millis(ms)),
        None if unsettled => Some(Duration::from_millis(RESCAN_SLOW)),
        _ => None,
    }
}

/// 点查询的结果（由内到外）是否已经细到某个元素。
pub fn chain_is_fine(chain: &[PhysicalRect], window: &PhysicalRect) -> bool {
    chain.first().is_some_and(|r| !is_coarse_hit(r, window))
}

/// 元素树在该点能选到几层；最细的一层仍接近整窗时返回 0。
pub fn tree_levels(elements: &[SnapElement], pt: PhysicalPoint, window: &PhysicalRect) -> usize {
    let hits = || elements.iter().filter(|e| e.rect.contains(pt));
    if hits().any(|e| !is_coarse_hit(&e.rect, window)) {
        hits().count()
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIN: PhysicalRect = PhysicalRect::new(0, 0, 1000, 800);
    const PAGE: PhysicalRect = PhysicalRect::new(0, 80, 1000, 720);
    const BUTTON: PhysicalRect = PhysicalRect::new(100, 100, 80, 32);

    /// 模拟一次停住不动的截图，返回每次复查的时刻（毫秒）。`ready` 之后应用才答得出元素。
    fn probe_times(ready: u64) -> Vec<u64> {
        let (mut now, mut times) = (0, vec![0]);
        while let Some(delay) =
            probe_delay(times.len() - 1, Duration::from_millis(now), now >= ready)
        {
            now += delay.as_millis() as u64;
            times.push(now);
        }
        times
    }

    #[test]
    fn slow_app_keeps_being_probed_until_it_answers() {
        // 旧版在 335 毫秒后就不再查询，1.2 秒才准备好的窗口永远只能框到整窗。
        let times = probe_times(1200);
        let answered = times.iter().find(|&&t| t >= 1200).unwrap();
        assert!(*answered <= 1200 + PROBE_SLOW, "{times:?}");
        // 认出来就停，不再打扰目标窗口。
        assert_eq!(times.last(), Some(answered));
    }

    #[test]
    fn quick_app_is_probed_exactly_as_before() {
        assert_eq!(probe_times(0), [0, 15, 55, 135, 335]);
    }

    #[test]
    fn app_without_elements_is_left_alone_after_the_limit() {
        let times = probe_times(u64::MAX);
        let last = *times.last().unwrap();
        assert!((2000..2000 + PROBE_SLOW).contains(&last), "{times:?}");
        assert!(times.len() <= 15, "{times:?}");
    }

    #[test]
    fn rescans_go_on_only_for_the_unsettled_window_under_the_cursor() {
        let ms = Duration::from_millis;
        // 光标下已认出元素：节点少的窗口仍补扫两轮，与旧版一致。
        assert_eq!(rescan_delay(0, true, true, ms(0)), Some(ms(150)));
        assert_eq!(rescan_delay(1, true, true, ms(150)), Some(ms(300)));
        assert_eq!(rescan_delay(2, true, true, ms(450)), None);
        assert_eq!(rescan_delay(0, false, true, ms(0)), None);
        // 浏览器外框自带几十个节点，不算“节点过少”，但网页内容还没出来，也要补扫。
        assert_eq!(rescan_delay(0, false, false, ms(0)), Some(ms(150)));
        assert_eq!(rescan_delay(5, false, false, ms(1500)), Some(ms(350)));
        assert_eq!(rescan_delay(8, false, false, ms(2000)), None);
    }

    #[test]
    fn only_a_smaller_element_counts_as_recognised() {
        assert!(!chain_is_fine(&[], &WIN));
        assert!(!chain_is_fine(&[PAGE], &WIN));
        assert!(chain_is_fine(&[BUTTON, PAGE], &WIN));

        let at = PhysicalPoint::new(110, 110);
        let mut tree = vec![SnapElement {
            rect: PAGE,
            parent: None,
        }];
        assert_eq!(tree_levels(&tree, at, &WIN), 0);
        tree.push(SnapElement {
            rect: BUTTON,
            parent: Some(0),
        });
        assert_eq!(tree_levels(&tree, at, &WIN), 2);
        assert_eq!(tree_levels(&tree, PhysicalPoint::new(500, 500), &WIN), 0);
    }
}
