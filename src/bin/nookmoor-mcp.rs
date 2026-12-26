fn main() {
    if let Err(error) = nookmoor_core::run_mcp_stdio() {
        eprintln!("Nookmoor MCP relay failed: {error}");
        std::process::exit(1);
    }
}
