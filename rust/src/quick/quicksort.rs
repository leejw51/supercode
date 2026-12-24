pub fn qsort(a: &mut [i32]) {
    if a.len() < 2 {
        return;
    }
    let pivot = a[a.len() / 2];
    let (mut lo, mut i, mut hi) = (0, 0, a.len());
    while i < hi {
        if a[i] < pivot {
            a.swap(i, lo);
            lo += 1;
            i += 1;
        } else if a[i] > pivot {
            hi -= 1;
            a.swap(i, hi);
        } else {
            i += 1;
        }
    }
    qsort(&mut a[..lo]);
    qsort(&mut a[hi..]);
}
