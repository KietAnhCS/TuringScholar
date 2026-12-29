
#[global_allocator]
static ALLOCATOR: vnsearch::eval::memory_breakdown::CountingAllocator =
    vnsearch::eval::memory_breakdown::CountingAllocator;

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match vnsearch::eval::memory_breakdown::run(&args) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            std::process::ExitCode::FAILURE
        }
    }
}
