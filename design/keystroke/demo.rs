fn partition(a: &mut [i32]) -> usize {
    let pivot = a.len() - 1;
    let mut i = 0;
    for j in 0..pivot {
        if a[j] < a[pivot] {
            a.swap(i, j);
            i += 1;
        }
    }
    a.swap(i, pivot);
    i
}

fn main() {
    let mut data = [7, 2, 9, 4, 5];
    let p = partition(&mut data);
    assert_eq!(data, [2, 4, 5, 7, 9]);
    println!("pivot {}    {:?}", data[p], data);
}
