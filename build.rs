fn main() {
    let debug_info = std::env::var("PROFILE").is_ok_and(|profile| profile == "debug")
        || std::env::var_os("SLINT_EMIT_DEBUG_INFO").is_some();
    let config = slint_build::CompilerConfiguration::new()
        .with_style("material".into())
        .with_debug_info(debug_info);
    slint_build::compile_with_config("ui/app.slint", config).expect("failed to compile Slint UI");
}
