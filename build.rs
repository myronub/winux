// build.rs runs before the app is compiled. It turns our .slint UI file into Rust code.
// We pick the "fluent" style so the widgets look like native Windows 11 controls,
// even when we preview the app on a Mac.
fn main() {
    let config = slint_build::CompilerConfiguration::new().with_style("fluent".into());
    slint_build::compile_with_config("ui/app.slint", config).unwrap();
}
