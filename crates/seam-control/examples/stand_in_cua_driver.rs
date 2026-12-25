use std::{
    io::{self, Write},
    thread::sleep,
    time::Duration,
};

use serde_json::{Value, json};

fn main() -> io::Result<()> {
    let pin: Value = serde_json::from_str(include_str!("../../../cua-driver.json"))?;
    let done = std::env::current_exe()?.with_file_name("done.txt");
    for line in io::stdin().lines() {
        let call: Value = serde_json::from_str(&line?)?;
        let result = match call["method"].as_str() {
            Some("initialize") => json!({ "serverInfo": { "version": pin["version"] } }),
            Some("tools/call") => {
                let session = call["params"]["arguments"]["session"].to_string();
                if session.contains("Slow") {
                    sleep(Duration::from_secs(1));
                }
                let mut done = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&done)?;
                writeln!(done, "{session}")?;
                json!({ "structuredContent": { "effect": "confirmed" } })
            }
            _ => continue,
        };
        println!("{}", json!({ "id": call["id"], "result": result }));
    }
    Ok(())
}
