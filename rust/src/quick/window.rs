pub fn max_window(a: &[i32], k: usize) -> Option<i32> {
    if k == 0 || k > a.len() {
        return None;
    }
    let mut sum: i32 = a[..k].iter().sum();
    let mut best = sum;
    for i in k..a.len() {
        sum += a[i] - a[i - k];
        best = best.max(sum);
    }
    Some(best)
}
