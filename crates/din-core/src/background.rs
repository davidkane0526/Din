/// 在后台线程执行一段不需要等结果的工作。
///
/// 各处直接用 `std::thread::spawn` 时，每个闭包都会多展开一份约 1.5 KB 的线程启动代码，
/// 而 `din.exe` 有 2 MiB 上限；装箱后共用同一份。
pub fn background(job: impl FnOnce() + Send + 'static) {
    fn start(job: Box<dyn FnOnce() + Send>) {
        std::thread::spawn(job);
    }
    start(Box::new(job));
}
