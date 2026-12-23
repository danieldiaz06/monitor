fn main() {
    println!("cargo:rerun-if-changed=assets/monitor.ico");
    winresource::WindowsResource::new()
        .set_icon("assets/monitor.ico")
        .set("ProductName", "Monitor")
        .set("FileDescription", "Monitor")
        .compile()
        .expect("no se ha podido incluir el icono");
}
