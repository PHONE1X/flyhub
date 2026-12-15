//! Run only with all other clients stopped and one USB controller.
use flyhub_core::proto::pad::{legacy_led::Backup, PadHandle};
use std::io::Write;
fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let mode = args.first().and_then(|s| s.to_str()).unwrap_or("");
    if args.len() != 2 || !matches!(mode, "snapshot" | "verify" | "flash-off") {
        return Err("usage: led snapshot|verify|flash-off FILE".into());
    }
    let _lock = flyhub_core::proto::pad::legacy_led::transaction_lock()?;
    let nodes = flyhub_core::hid::list_flydigi()?;
    if nodes
        .iter()
        .filter(|n| n.product_id == 0x2401 && n.usage_page == 0xffa0)
        .count()
        != 1
    {
        return Err("need exactly one Vader 5 Pro".into());
    }
    let p = PadHandle::open()?;
    if mode == "snapshot" {
        let b = p.led_snapshot()?;
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut f = opts.open(&args[1]).map_err(|e| e.to_string())?;
        f.write_all(&serde_json::to_vec(&b).map_err(|e| e.to_string())?)
            .and_then(|_| f.sync_all())
            .map_err(|e| e.to_string())?;
        println!("{}; private backup, DO NOT share", b.summary());
        return Ok(());
    }
    let b: Backup = serde_json::from_slice(&std::fs::read(&args[1]).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    if mode == "verify" {
        p.led_cold_check(&b)?;
        println!("off, profile and macro store match");
        return Ok(());
    }
    let live = p.led_snapshot()?;
    println!("{}; experimental. A6 commits the ENTIRE current working configuration. No rollback.\nType COMMIT-LED-OFF to accept or Enter to cancel.",live.summary());
    let mut line = String::new();
    std::io::stdin()
        .read_line(&mut line)
        .map_err(|e| e.to_string())?;
    if line.trim() != "COMMIT-LED-OFF" {
        return Err("cancelled".into());
    }
    p.led_flash_off(&b)?;
    println!("ACK and readback OK; verify after power cycle");
    Ok(())
}
