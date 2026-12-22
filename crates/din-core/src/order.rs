/// 按 `key` 升序插入，键相同时排在已有元素之后；逐个插入的结果与稳定排序一致。
///
/// 仅用于几个到几十个元素的短列表：标准库 `sort_by_key` 会为每种元素类型展开约 4 KB 代码，
/// 而 `din.exe` 有 2 MiB 上限。
pub fn insert_by_key<T, K: PartialOrd>(list: &mut Vec<T>, item: T, key: impl Fn(&T) -> K) {
    let new = key(&item);
    let at = list.iter().position(|x| key(x) > new).unwrap_or(list.len());
    list.insert(at, item);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_stable_sort_including_ties() {
        // 伪随机小数列，键只取 0..5 以制造大量并列；下标用于检验并列项的先后。
        let mut seed = 7u32;
        for len in 0..40usize {
            let items: Vec<(u32, usize)> = (0..len)
                .map(|i| {
                    seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                    ((seed >> 16) % 5, i)
                })
                .collect();
            let mut inserted = Vec::new();
            for &item in &items {
                insert_by_key(&mut inserted, item, |x| x.0);
            }
            let mut sorted = items;
            sorted.sort_by_key(|x| x.0);
            assert_eq!(inserted, sorted);
        }
    }
}
