fn main() {
    let args: Vec<String> = std::env::args().collect();
    std::process::exit(openiboot::tools::mk8900image::run(&args));
}
