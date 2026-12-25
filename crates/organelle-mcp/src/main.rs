//! organelle-mcp binary: thin stdio shell over `organelle_mcp::serve`.
use std::io;
fn main() -> io::Result<()> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    organelle_mcp::serve(stdin.lock(), io::BufWriter::new(stdout.lock()))
}
