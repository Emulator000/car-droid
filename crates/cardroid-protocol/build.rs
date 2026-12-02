//! Compiles the Android Auto protobuf schema with protox (pure Rust, no `protoc`).

fn main() {
    println!("cargo:rerun-if-changed=proto");
    let fds = protox::compile(["proto/protos.proto"], ["proto"]).expect("compile proto schema");
    prost_build::Config::new()
        .compile_fds(fds)
        .expect("generate Rust code from proto schema");
}
