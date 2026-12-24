pub fn collect_messages(values: Vec<i32>) -> Vec<i32> {
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::scope(|scope| {
        for value in values {
            let tx = sender.clone();
            scope.spawn(move || tx.send(value).unwrap());
        }
    });
    drop(sender);
    let mut messages: Vec<_> = receiver.into_iter().collect();
    messages.sort_unstable();
    messages
}
