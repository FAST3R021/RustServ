fn main() {
    if cfg!(target_os = "windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/rustserv.ico");
        res.compile().unwrap();
    }
    println!("cargo:rerun-if-changed=assets/rustserv.ico");
}