#![forbid(unsafe_code)]

use portalapp::{create, unpack, Result};
use std::{fs::File, io};

const USAGE: &str = "Usage: portalapp pack ID VERSION TARGET PROTOCOL MIN_PORTAL WORKER DIRECTORY
       portalapp inspect FILE";

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [cmd, id, version, target, api, min, worker, out] if cmd == "pack" => {
            let path = create(
                id,
                version.parse()?,
                target,
                api,
                min.parse()?,
                worker.as_ref(),
                out.as_ref(),
            )?;
            println!("{}", path.display());
        }
        [cmd, file] if cmd == "inspect" => {
            let manifest = unpack(File::open(file)?, io::sink())?;
            println!("{}", serde_json::to_string_pretty(&manifest)?);
        }
        _ => return Err(USAGE.into()),
    }
    Ok(())
}
