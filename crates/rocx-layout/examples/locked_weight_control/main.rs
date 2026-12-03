//! Native reference geometry and preview for the independent control pair.
mod oracle;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    serde_json::to_writer(std::io::stdout().lock(), &oracle::report())?;
    Ok(())
}
