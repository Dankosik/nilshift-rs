fn main() -> std::process::ExitCode {
    http_api::run("standalone", standalone::router)
}
