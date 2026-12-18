fn main() {
    let args: Vec<String> = std::env::args().collect();
    std::process::exit(openiboot::tools::pcf::run(&args));
}
