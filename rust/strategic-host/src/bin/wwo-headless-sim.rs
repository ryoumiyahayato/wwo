//! Run the complete formal world without a window or GPU.
use std::{io, path::PathBuf};
use wwo_map_lab::formal_bootstrap::headless::{days_in_years, run};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let mut years = None;
    let mut days = None;
    let mut seed = 0_u64;
    let mut output = PathBuf::from("local-artifacts/world-data-audit/wave7/headless.csv");
    while let Some(arg) = args.next() {
        if matches!(arg.as_str(), "--help" | "-h") {
            println!("wwo-headless-sim [--years 10 | --days N] [--seed 0] [--export-csv PATH]\n\
                Default: 1900-01-01 through 1910-01-01, exactly 3652 daily settlements.\n\
                Build: cargo run --release --no-default-features --bin wwo-headless-sim -- ...\n\
                WWO_DATA_DIR selects the same runtime data as the graphical formal host.\n\
                Outputs daily CSV, .performance.csv and .summary.json. Seed zero preserves the original opening.");
            return Ok(());
        }
        let value = args.next().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, format!("missing value for {arg}")))?;
        match arg.as_str() {
            "--years" => years = Some(value.parse::<u32>()?),
            "--days" => days = Some(value.parse::<u32>()?),
            "--seed" => seed = value.parse()?,
            "--export-csv" => output = value.into(),
            _ => return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("unknown option {arg}")).into()),
        }
    }
    if years.is_some() && days.is_some() { return Err(io::Error::new(io::ErrorKind::InvalidInput, "--years and --days are mutually exclusive").into()); }
    let days = days.map_or_else(|| days_in_years(years.unwrap_or(10)), Ok)?;
    run(days, seed, &output)?;
    Ok(())
}
