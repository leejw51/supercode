pub struct Node {
    pub value: i32,
    pub left: Option<Box<Node>>,
    pub right: Option<Box<Node>>,
}
pub fn add(root: &mut Option<Box<Node>>, value: i32) {
    match root {
        None => {
            *root = Some(Box::new(Node {
                value,
                left: None,
                right: None,
            }))
        }
        Some(n) if value < n.value => add(&mut n.left, value),
        Some(n) if value > n.value => add(&mut n.right, value),
        _ => {}
    }
}
pub fn invert(root: &mut Option<Box<Node>>) {
    if let Some(n) = root {
        std::mem::swap(&mut n.left, &mut n.right);
        invert(&mut n.left);
        invert(&mut n.right);
    }
}
